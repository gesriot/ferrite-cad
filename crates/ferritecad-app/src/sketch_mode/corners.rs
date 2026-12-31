// SPDX-License-Identifier: MIT
//! A vertex pick is shorthand for two side picks. At a branch the two
//! sides must be explicit, and the first one owns the first setback.
use super::{Camera, Draft, Tool, geometry, rules};
use ferritecad_document::{EditChange, Point2, SketchGeometry as G, SketchPointSelector as At};
use ferritecad_types::{StableEntityId as Id, Tolerance};

#[derive(Debug)]
pub(super) struct Corners {
    radius: String,
    distances: [String; 2],
    unequal: bool,
    pub first: Option<Id>,
}

impl Default for Corners {
    fn default() -> Self {
        Self {
            radius: "5".into(),
            distances: ["2".into(), "1".into()],
            unequal: false,
            first: None,
        }
    }
}

fn parameter(draft: &Draft, r: &ferritecad_document::Expression) -> String {
    let lengths = &draft.state.lengths;
    if let Some((name, _)) = lengths
        .iter()
        .find(|(name, (_, v))| name.starts_with("Fillet") && v == r)
    {
        return name.clone();
    }
    (1..)
        .map(|i| format!("Fillet{i}"))
        .find(|name| !draft.parameter_names.contains(name) && !lengths.contains_key(name))
        .expect("free parameter name")
}

impl Corners {
    pub fn panel(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> bool {
        use crate::language::{phrases, tr};
        let lang = ferritecad_ui::Language::from_ui(ui);
        let unit = draft.units.length_unit();
        let tool = draft.tool;
        let mut field = |ui: &mut egui::Ui, label: &str, value: &mut String| {
            ui.label(format!("{label} ({unit})"));
            if ui
                .add(ferritecad_ui::number(
                    egui::TextEdit::singleline(value).desired_width(70.),
                ))
                .changed()
            {
                draft.clear_message();
            }
        };
        if tool == Tool::Fillet {
            ui.horizontal(|ui| field(ui, tr!(lang, "Radius"), &mut self.radius));
            if !ferritecad_eval::solver_available() {
                ui.small(tr!(lang, "Numbers only"));
            }
            if ferritecad_eval::solver_available()
                && let Ok(r) = draft.inputs.value(&self.radius, unit, None)
            {
                ui.label(phrases::edit_in_parameters_param(
                    lang,
                    &parameter(draft, &r),
                ));
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                field(ui, tr!(lang, "Distance"), &mut self.distances[0]);
                ui.checkbox(&mut self.unequal, tr!(lang, "Two distances"));
            });
            ui.small(tr!(lang, "Numbers only"));
            if self.unequal {
                ui.horizontal(|ui| field(ui, tr!(lang, "Second"), &mut self.distances[1]));
            }
        }
        ui.label(if self.first.is_some() {
            tr!(lang, "Pick the second side. Esc clears the first.")
        } else {
            tr!(lang, "Pick a corner or two sides in order.")
        });
        self.first.is_some()
    }

    pub fn point(
        &mut self,
        draft: &mut Draft,
        camera: &Camera,
        plane: ferritecad_kernel::SketchPlane,
        at: [f64; 2],
        click: bool,
    ) -> Result<Option<G>, String> {
        let eps = Tolerance::default().linear();
        let ends: Vec<_> = draft
            .state
            .curves
            .iter()
            .flat_map(rules::handles)
            .filter(|(p, _)| matches!(p.at, At::Start | At::End))
            .collect();
        let near = |p: Point2| {
            geometry::screen(camera, plane, p)
                .map_or(f64::INFINITY, |q| (q[0] - at[0]).hypot(q[1] - at[1]))
        };
        let same = |p: Point2, q: Point2| (p.x - q.x).hypot(p.y - q.y) <= eps;
        let mut hit = ends
            .iter()
            .filter(|(_, p)| near(*p) <= geometry::PICK_PIXELS)
            .min_by(|a, b| near(a.1).total_cmp(&near(b.1)))
            .map(|(_, p)| {
                ends.iter()
                    .filter(|(_, q)| same(*p, *q))
                    .map(|(p, _)| *p)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let pick = geometry::pick(&draft.state, camera, plane, at);
        let lang = draft.lang;
        if let Some(first) = self.first {
            let other = pick
                .filter(|&id| id != first)
                .ok_or_else(|| crate::language::tr!(lang, "Pick the second side."))?;
            let (a, b) = ends
                .iter()
                .filter(|(a, _)| a.curve == first)
                .filter_map(|(a, p)| {
                    let (b, _) = ends
                        .iter()
                        .find(|(b, q)| b.curve == other && same(*p, *q))?;
                    Some(((*a, *b), near(*p)))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .ok_or_else(|| crate::language::tr!(lang, "Pick two sides meeting at an end."))?
                .0;
            hit = vec![a, b];
        }
        let &[a, b] = hit.as_slice() else {
            if hit.len() > 2 {
                return Err(crate::language::tr!(
                    lang,
                    "Several ends meet here. Pick two sides away from the vertex."
                )
                .into());
            }
            if click {
                let id = pick
                    .filter(|id| ends.iter().any(|(p, _)| p.curve == *id))
                    .ok_or_else(|| crate::language::tr!(lang, "Pick a corner or a line or arc."))?;
                self.first = Some(id);
                draft.clear_message();
            }
            return Ok(None);
        };
        let sketch = draft.sketch;
        let length = |text: &str| {
            crate::quantity::number(text, draft.units.length_unit()).map_err(|e| e.to_string())
        };
        let mut expression = None;
        let change = if draft.tool == Tool::Fillet {
            if ferritecad_eval::solver_available() {
                expression = Some(
                    draft
                        .inputs
                        .value(&self.radius, draft.units.length_unit(), None)
                        .map_err(|e| e.to_string())?,
                );
            }
            let radius = match &expression {
                Some(e) => e.value(),
                None => length(&self.radius)?,
            };
            EditChange::FilletCorner {
                sketch,
                a,
                b,
                radius,
                parameter: expression.as_ref().map(|e| parameter(draft, e)),
            }
        } else {
            EditChange::ChamferCorner {
                sketch,
                a,
                b,
                distance: length(&self.distances[0])?,
                second: self
                    .unequal
                    .then(|| length(&self.distances[1]))
                    .transpose()?,
            }
        };
        if !click {
            return change
                .corner_preview(&draft.state.curves, eps, draft.units)
                .map(Some)
                .map_err(|e| e.to_string());
        }
        draft.apply_with_length(change, expression)?;
        self.first = None;
        Ok(None)
    }
}
