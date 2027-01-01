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

#[derive(Debug, Default)]
pub(super) struct Cache {
    pair: pair::Tool,
    version: Option<DocumentVersion>,
    pending: Option<(
        MeasureTarget,
        mpsc::Receiver<std::result::Result<Measured, String>>,
    )>,
    answers: BTreeMap<MeasureTarget, std::result::Result<Measured, String>>,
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
        let lang = ferritecad_ui::Language::of(ctx);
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
            return format_answer(answer, lang).into();
        }
        // Coalesce rapid picks. The reply wakes the window, which checks the latest selection.
        if self.pending.is_none() {
            let (tx, rx) = mpsc::channel();
            self.pending = Some((target, rx));
            let wake = ctx.clone();
            port.measure(version, target, move |result| {
                let answer = match result {
                    Ok(m) => Ok(m),
                    Err(CadError::Input { message, .. }) => Err(message.to_string()),
                    Err(reason) => Err(reason.to_string()),
                };
                if tx.send(answer).is_ok() {
                    wake.request_repaint();
                }
            });
        }
        ferritecad_ui::Text::new("Measuring…", "Измерение…")
            .get(lang)
            .into()
    }
}

fn format_answer(
    answer: &std::result::Result<Measured, String>,
    lang: ferritecad_ui::Language,
) -> String {
    match answer {
        Ok(m) => lines(m, lang),
        Err(reason) => match lang {
            ferritecad_ui::Language::English => format!("Cannot measure: {reason}"),
            ferritecad_ui::Language::Russian => format!(
                "Не удалось измерить: {}",
                crate::language::messages::diagnostic(lang, reason)
            ),
        },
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
        let target = if nav.selected.is_none()
            && matches!(scene.selection, Selection::Nothing)
            && let [only] = source.mass.bodies.as_slice()
        {
            // Read the lone body's dimensions in Part without manufacturing
            // a selection for a later modelling or measurement command.
            MeasureTarget {
                body: only.body,
                entity: None,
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
            let lang = ferritecad_ui::Language::of(ctx);
            let SceneItem::Body(body) = entry.item else {
                nav.readout = Some(
                    ferritecad_ui::Text::new(
                        "No retained solid geometry for this imported definition.",
                        "Для этого импортированного объекта нет твёрдой геометрии.",
                    )
                    .get(lang)
                    .into(),
                );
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
                        ferritecad_ui::Text::new(
                            "Cannot measure this selection without a unique geometric name.",
                            "Нельзя измерить выбор без однозначного имени элемента.",
                        )
                        .get(lang)
                        .into(),
                    );
                    return;
                }
            };
            MeasureTarget { body, entity }
        };
        let lang = ferritecad_ui::Language::of(ctx);
        nav.readout = Some(match &mut self.owner {
            Some(owner) => owner
                .measurements
                .read(&owner.port, source.version, target, ctx),
            None => crate::language::tr!(lang, "No live geometry is available for this selection.")
                .into(),
        });
    }
}

fn trimmed(text: String) -> String {
    if !text.contains('.') {
        return text;
    }
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn lines(measured: &Measured, lang: ferritecad_ui::Language) -> String {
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
    let radius_word = crate::language::tr!(lang, "Radius");
    let radius = |r: Option<f64>| {
        r.map_or_else(String::new, |r| {
            format!("\n{radius_word}  {} {unit}", number(r))
        })
    };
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
            let [x, y, z] = dimensions.map(number);
            match lang {
                ferritecad_ui::Language::English => format!(
                    "Size (X × Y × Z)\n{x} × {y} × {z} {unit}\n\
                     Volume  {} {unit}³\nArea  {} {unit}²\n\
                     Solids  {solids}\nCavities  {cavities}\nCavity volume  {} {unit}³",
                    amount(*volume),
                    amount(*area),
                    amount(*cavity_volume)
                ),
                ferritecad_ui::Language::Russian => format!(
                    "Габариты (X × Y × Z)\n{x} × {y} × {z} {unit}\n\
                     Объём  {} {unit}³\nПлощадь  {} {unit}²\n\
                     Твёрдых тел  {solids}\nПолостей  {cavities}\nОбъём полостей  {} {unit}³",
                    amount(*volume),
                    amount(*area),
                    amount(*cavity_volume)
                ),
            }
        }
        Measurement::Face {
            surface,
            area,
            radius: r,
        } => match lang {
            ferritecad_ui::Language::English => format!(
                "Surface  {surface}\nArea  {} {unit}²{}",
                amount(*area),
                radius(*r)
            ),
            ferritecad_ui::Language::Russian => format!(
                "Поверхность  {}\nПлощадь  {} {unit}²{}",
                surface_ru(surface),
                amount(*area),
                radius(*r)
            ),
        },
        Measurement::Edge { length, radius: r } => format!(
            "{}  {} {unit}{}",
            crate::language::tr!(lang, "Length"),
            number(*length),
            radius(*r)
        ),
        Measurement::Vertex { point } => {
            let [x, y, z] = point.map(number);
            format!("X  {x} {unit}\nY  {y} {unit}\nZ  {z} {unit}")
        }
    }
}

fn surface_ru(surface: &str) -> &str {
    match surface {
        "Plane" => "Плоскость",
        "Cylinder" => "Цилиндр",
        "Cone" => "Конус",
        "Sphere" => "Сфера",
        "Torus" => "Тор",
        "Freeform" | "B-spline" | "BSpline" => "Свободная",
        "Extrusion" => "Вытягивание",
        "Revolution" => "Вращение",
        other => other,
    }
}

#[cfg(test)]
mod tests;
