// SPDX-License-Identifier: MIT
//! One outstanding read per tab. Edits and draw requests use the same owner queue.
use super::{Sessions, owner::Port};
use ferritecad_document::DocumentVersion;
use ferritecad_eval::{MeasureTarget, Measured};
use ferritecad_kernel::Measurement;
use ferritecad_scene::{SceneItem, Selection};
use ferritecad_ui::ModelNavigation;
use std::{
    collections::BTreeMap,
    sync::{Arc, mpsc},
};

#[derive(Debug, Default)]
pub(super) struct Cache {
    version: Option<DocumentVersion>,
    pending: Option<(MeasureTarget, mpsc::Receiver<Arc<str>>)>,
    answers: BTreeMap<MeasureTarget, Arc<str>>,
}

impl Cache {
    pub(super) fn read(
        &mut self,
        port: &Port,
        version: DocumentVersion,
        target: MeasureTarget,
        ctx: &egui::Context,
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
            port.measure(version, target, move |result| {
                let message = match result {
                    Ok(m) => lines(&m),
                    Err(reason) => format!("Cannot measure: {reason}"),
                };
                if tx.send(message.into()).is_ok() {
                    wake.request_repaint();
                }
            });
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
        let Some(source) = &scene.edit_source else {
            return;
        };
        let target = if !nav.picture
            && let Some((id, _, _)) = nav.selected
        {
            let Some(row) = source.model_tree.rows.iter().find(|r| r.id.0 == id) else {
                return;
            };
            if row.kind != "body" {
                return;
            }
            MeasureTarget {
                body: id,
                entity: None,
            }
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

fn lines(measured: &Measured) -> String {
    let unit = measured.unit.symbol();
    let number = |v: f64| {
        let text = format!("{v:.9}");
        let short = text.trim_end_matches('0').trim_end_matches('.');
        if v == 0. {
            "0".to_owned()
        } else if v.abs() < 1e-6 {
            format!("{v:.8e}")
        } else {
            short.to_owned()
        }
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
        } => {
            let [x, y, z] = dimensions.map(number);
            format!(
                "Size (X × Y × Z)\n{x} × {y} × {z} {unit}\n\
                 Volume  {} {unit}³\nArea  {} {unit}²\n\
                 Solids  {solids}\nCavities  {cavities}\nCavity volume  {} {unit}³",
                number(*volume),
                number(*area),
                number(*cavity_volume)
            )
        }
        Measurement::Face {
            surface,
            area,
            radius: r,
        } => format!(
            "Surface  {surface}\nArea  {} {unit}²{}",
            number(*area),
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
