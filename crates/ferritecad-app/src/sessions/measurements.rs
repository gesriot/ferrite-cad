// SPDX-License-Identifier: MIT
//! One outstanding read per tab. Edits and draw requests use the same owner queue.
mod pair;
use super::{Sessions, owner::Port};
use ferritecad_document::DocumentVersion;
use ferritecad_eval::{MeasureTarget, Measured};
use ferritecad_kernel::Measurement;
use ferritecad_scene::{SceneItem, Selection};
use ferritecad_types::CadError;
use ferritecad_ui::ModelNavigation;
use std::{
    collections::BTreeMap,
    sync::{Arc, mpsc},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reading {
    Selection(MeasureTarget),
    Part,
}

#[derive(Debug, Default)]
pub(super) struct Cache {
    pair: pair::Tool,
    version: Option<DocumentVersion>,
    pending: Option<(Reading, mpsc::Receiver<Arc<str>>)>,
    answers: BTreeMap<Reading, Arc<str>>,
}

impl Cache {
    pub(super) fn cancel(&mut self) {
        self.pair.reset();
    }

    pub(super) fn read(
        &mut self,
        port: &Port,
        version: DocumentVersion,
        target: MeasureTarget,
        ctx: &egui::Context,
    ) -> Arc<str> {
        self.request(version, Reading::Selection(target), ctx, |reply| {
            port.measure(version, target, move |result| {
                reply(result.map(|m| lines(&m)))
            });
        })
    }

    fn part(
        &mut self,
        port: &Port,
        source: &crate::sketch_facts::Source,
        catalogue: &[ferritecad_scene::CatalogueEntry],
        ctx: &egui::Context,
    ) -> Arc<str> {
        self.request(source.version, Reading::Part, ctx, |reply| {
            let claimed = source
                .assembly
                .as_ref()
                .map(ferritecad_document::Assembly::claimed_bodies)
                .unwrap_or_default();
            let bodies: Vec<_> = catalogue
                .iter()
                .filter(|entry| entry.geometry_omission.is_none())
                .filter_map(|entry| match entry.item {
                    SceneItem::Body(id) if !claimed.contains(&id) => Some(id),
                    _ => None,
                })
                .collect();
            let unit = source.sketch_units.length_unit();
            port.inspect(
                source.version,
                move |model, kernel| part_size(model, kernel, &bodies, unit),
                reply,
            );
        })
    }

    fn request(
        &mut self,
        version: DocumentVersion,
        target: Reading,
        ctx: &egui::Context,
        start: impl FnOnce(Box<dyn FnOnce(ferritecad_types::Result<String>) + Send>),
    ) -> Arc<str> {
        if self.version != Some(version) {
            self.answers.clear();
            self.pending = None;
            self.version = Some(version);
        }
        if let Some((asked, rx)) = &self.pending
            && let Ok(answer) = rx.try_recv()
        {
            self.answers.insert(*asked, answer);
            self.pending = None;
        }
        if let Some(answer) = self.answers.get(&target) {
            return Arc::clone(answer);
        }
        // Coalesce rapid picks. The reply wakes the window, which checks the latest selection.
        if self.pending.is_none() {
            let (tx, rx) = mpsc::channel();
            self.pending = Some((target, rx));
            let wake = ctx.clone();
            start(Box::new(move |result| {
                let message = match result {
                    Ok(message) => message,
                    Err(CadError::Input { message, .. }) => format!("Cannot measure: {message}"),
                    Err(reason) => format!("Cannot measure: {reason}"),
                };
                if tx.send(message.into()).is_ok() {
                    wake.request_repaint();
                }
            }));
        }
        "Measuring…".into()
    }
}

impl Sessions {
    pub(crate) fn measure_selection<P>(
        &mut self,
        scene: &crate::LiveScene<P>,
        snapshot: &crate::RenderSnapshot,
        nav: &mut ModelNavigation,
        ctx: &egui::Context,
    ) {
        nav.readout = None;
        nav.measurement_status = None;
        nav.dimension = None;
        nav.step_plane = None;
        let Some(source) = &scene.edit_source else {
            return;
        };
        let view = match self.displayed_trial().and_then(|s| s.edit_source.as_ref()) {
            Some(s) => pair::View::Trial(s.version),
            None if matches!(self.preview_feedback(), super::preview::Feedback::Pending) => {
                pair::View::Pending
            }
            None => pair::View::Accepted,
        };
        if let Some(snapshot) = self.export_source()
            && let Some(owner) = &mut self.owner
            && owner.measurements.pair.show(
                &owner.port,
                snapshot,
                view,
                source.sketch_units,
                nav,
                ctx,
            )
        {
            return;
        }
        let target = if nav.selected.is_none() && matches!(scene.selection, Selection::Nothing) {
            // STEP definitions have no retained native body. Part marks
            // their combined mesh extent as approximate.
            if scene
                .catalogue
                .iter()
                .any(|e| matches!(e.item, SceneItem::Imported(_)))
            {
                return;
            }
            if let [only] = source.mass.bodies.as_slice()
                && source.assembly.is_none()
            {
                // The existing readout includes the exact dimensions.
                MeasureTarget {
                    body: only.body,
                    entity: None,
                }
            } else {
                if let Some(owner) = &mut self.owner
                    && source.bounds.is_some()
                {
                    nav.readout = Some(owner.measurements.part(
                        &owner.port,
                        source,
                        &scene.catalogue,
                        ctx,
                    ));
                }
                return;
            }
        } else if !nav.picture
            && let Some((id, _, _)) = nav.selected
        {
            let Some(row) = source.model_tree.rows.iter().find(|r| r.id.0 == id) else {
                return;
            };
            if row.kind != "body" {
                return;
            }
            let target = MeasureTarget {
                body: id,
                entity: None,
            };
            if let Some(owner) = &mut self.owner {
                owner.measurements.pair.body(target);
            }
            target
        } else {
            let Some(index) = scene.selection.owning_definition(snapshot) else {
                return;
            };
            let Some(entry) = scene.catalogue.get(index) else {
                return;
            };
            let SceneItem::Body(body) = entry.item else {
                nav.readout =
                    Some("No retained solid geometry for this imported definition.".into());
                return;
            };
            let meanings = match &scene.selection {
                Selection::Face(s) => Some(s.meanings()),
                Selection::Edge(s) => Some(s.meanings()),
                Selection::Vertex(s) => Some(s.meanings()),
                Selection::Definition(_) => None,
                Selection::Nothing => return,
            };
            let entity = match meanings {
                None => None,
                Some([name]) => Some((name.feature, name.kind, name.digest)),
                Some(_) => {
                    nav.readout = Some(
                        "Cannot measure this selection without a unique geometric name.".into(),
                    );
                    return;
                }
            };
            MeasureTarget { body, entity }
        };
        nav.readout = Some(match &mut self.owner {
            Some(owner) => owner
                .measurements
                .read(&owner.port, source.version, target, ctx),
            None => "No live geometry is available for this selection.".into(),
        });
    }
}

/// Measure each placed solid in world axes. Rotating a local bounding
/// box would include empty corners. Run on the owner after publication
/// so even an expensive trimmed surface never holds up the first frame.
fn part_size(
    model: &ferritecad_eval::RebuildResult,
    kernel: &mut dyn ferritecad_kernel::GeometryKernel,
    bodies: &[ferritecad_types::ObjectId],
    unit: ferritecad_types::Unit,
) -> ferritecad_types::Result<String> {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    let mut include = |shape, placement| -> ferritecad_types::Result<()> {
        let [lo, hi] =
            kernel.measurement_bounds(ferritecad_kernel::DrawingPart { shape, placement })?;
        for i in 0..3 {
            low[i] = low[i].min(lo[i]);
            high[i] = high[i].max(hi[i]);
        }
        Ok(())
    };
    for &id in bodies {
        if let Some(shape) = model.shape(id) {
            include(shape, ferritecad_types::Transform::IDENTITY)?;
        }
    }
    if let Some(assembly) = model.assembly() {
        for instance in assembly.instances.values().filter(|i| i.visible) {
            if let Some(shape) = assembly.component(instance.component).and_then(|c| c.shape) {
                include(shape, instance.world)?;
            }
        }
    }
    if !low[0].is_finite() {
        return Err(CadError::input("no body to measure"));
    }
    let dimensions = [0, 1, 2].map(|i| (high[i] - low[i]) / unit.per_base_unit());
    Ok(size_line(dimensions, unit))
}

fn size_line(dimensions: [f64; 3], unit: ferritecad_types::Unit) -> String {
    let places = (6. + unit.per_base_unit().log10()).round() as usize;
    let [x, y, z] = dimensions.map(|v| trimmed(format!("{v:.places$}")));
    format!("Size (X × Y × Z)\n{x} × {y} × {z} {unit}")
}

fn trimmed(text: String) -> String {
    if !text.contains('.') {
        return text;
    }
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn lines(measured: &Measured) -> String {
    let unit = measured.unit.symbol();
    // Lengths are exact to 1e-7 mm. Print one digit less, so that a residue
    // such as 20.00000003 or 6e-16 does not look like geometry.
    let places = (6. + measured.unit.per_base_unit().log10()).round() as usize;
    let number = |v: f64| match trimmed(format!("{v:.places$}")) {
        text if text == "-0" => "0".to_owned(),
        text => text,
    };
    // Nine significant digits for areas and volumes, exact to 1e-7 relative.
    let amount = |v: f64| {
        if v != 0. && v.abs() < 1e-6 {
            return format!("{v:.8e}");
        }
        let digits = if v == 0. { 0. } else { v.abs().log10().floor() };
        trimmed(format!("{v:.*}", (8. - digits).max(0.) as usize))
    };
    let radius =
        |r: Option<f64>| r.map_or_else(String::new, |r| format!("\nRadius  {} {unit}", number(r)));
    match &measured.geometry {
        Measurement::Body {
            dimensions,
            area,
            volume,
            solids,
            cavities,
            cavity_volume,
            ..
        } => {
            let size = size_line(*dimensions, measured.unit);
            format!(
                "{size}\n\
                 Volume  {} {unit}³\nArea  {} {unit}²\n\
                 Solids  {solids}\nCavities  {cavities}\nCavity volume  {} {unit}³",
                amount(*volume),
                amount(*area),
                amount(*cavity_volume)
            )
        }
        Measurement::Face {
            surface,
            area,
            radius: r,
        } => format!(
            "Surface  {surface}\nArea  {} {unit}²{}",
            amount(*area),
            radius(*r)
        ),
        Measurement::Edge { length, radius: r } => {
            format!("Length  {} {unit}{}", number(*length), radius(*r))
        }
        Measurement::Vertex { point } => {
            let [x, y, z] = point.map(number);
            format!("X  {x} {unit}\nY  {y} {unit}\nZ  {z} {unit}")
        }
    }
}

#[cfg(test)]
mod tests;
