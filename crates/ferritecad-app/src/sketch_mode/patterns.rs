// SPDX-License-Identifier: MIT
//! The pattern owns its instances. Only the original strokes can be selected.
use super::{Draft, Selection};
use ferritecad_document::{
    Point2, Sketch, SketchConstraint, SketchConstraintRule as Rule, SketchPattern,
};
use ferritecad_types::{Result, StableEntityId, Unit};

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
enum Layout {
    #[default]
    Bolts,
    Circular,
    Rectangular,
}

#[derive(Debug)]
pub(super) struct Fields {
    pub open: bool,
    kind: Layout,
    center_point: Option<ferritecad_document::SketchPointRef>,
    x: String,
    y: String,
    diameter: String,
    columns: String,
    rows: String,
    dx: String,
    dy: String,
    step: String,
    count: String,
}

impl Default for Fields {
    fn default() -> Self {
        Self {
            open: false,
            kind: Layout::Bolts,
            center_point: None,
            x: "0".into(),
            y: "0".into(),
            diameter: "44 mm".into(),
            columns: "4".into(),
            rows: "3".into(),
            dx: "10 mm".into(),
            dy: "10 mm".into(),
            step: String::new(),
            count: "6".into(),
        }
    }
}

fn sources(draft: &Draft) -> Vec<StableEntityId> {
    let mut ids = Vec::new();
    for selected in &draft.state.selected {
        let id = match selected {
            Selection::Point(p) => p.curve,
            Selection::Curve(id) => *id,
            Selection::Constraint(_) => continue,
        };
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

impl Fields {
    fn read(&self, draft: &Draft) -> Result<SketchPattern> {
        let length = |s: &str| draft.inputs.value(s, draft.inputs.length(), None);
        let count = |s: &str| draft.inputs.value(s, Unit::Unitless, None);
        let center = || {
            if let Some(point) = self.center_point {
                return super::rules::position(&draft.state.curves, point).ok_or_else(|| {
                    ferritecad_types::CadError::input(crate::language::tr!(
                        draft.lang,
                        "Choose a center in this sketch."
                    ))
                });
            }
            Point2::new(
                crate::quantity::number(&self.x, draft.inputs.length())?,
                crate::quantity::number(&self.y, draft.inputs.length())?,
            )
        };
        Ok(match self.kind {
            Layout::Rectangular => SketchPattern::Rectangular {
                sources: sources(draft),
                columns: count(&self.columns)?,
                rows: count(&self.rows)?,
                x_step: length(&self.dx)?,
                y_step: length(&self.dy)?,
            },
            Layout::Circular => SketchPattern::Circular {
                sources: sources(draft),
                center: center()?,
                center_point: self.center_point,
                count: count(&self.count)?,
                step: if self.step.trim().is_empty() {
                    None
                } else {
                    Some(draft.inputs.value(&self.step, draft.inputs.angle(), None)?)
                },
            },
            Layout::Bolts => SketchPattern::BoltCircle {
                center: center()?,
                center_point: self.center_point,
                diameter: length(&self.diameter)?,
                count: count(&self.count)?,
            },
        })
    }

    pub fn panel(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> bool {
        use crate::language::{phrases, tr};
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.kind, Layout::Bolts, tr!(lang, "Bolt circle"));
            ui.selectable_value(&mut self.kind, Layout::Circular, tr!(lang, "Circular"));
            ui.selectable_value(
                &mut self.kind,
                Layout::Rectangular,
                tr!(lang, "Rectangular"),
            );
        });
        if self.kind != Layout::Bolts {
            ui.small(phrases::shift_click_selected(lang, sources(draft).len()));
        }
        let pair = |ui: &mut egui::Ui, a: &str, x: &mut String, b: &str, y: &mut String| {
            ui.horizontal_wrapped(|ui| {
                for (name, text) in [(a, x), (b, y)] {
                    ui.label(name);
                    ui.add(ferritecad_ui::number(
                        egui::TextEdit::singleline(text).desired_width(65.),
                    ));
                }
            });
        };
        let unit = draft.inputs.length();
        if self.kind == Layout::Rectangular {
            pair(
                ui,
                tr!(lang, "Columns"),
                &mut self.columns,
                tr!(lang, "Rows"),
                &mut self.rows,
            );
            pair(
                ui,
                &format!("X ({unit})"),
                &mut self.dx,
                &format!("Y ({unit})"),
                &mut self.dy,
            );
        } else {
            let labels = draft.labels();
            let numeric = tr!(lang, "Coordinates");
            let current = self
                .center_point
                .map(|p| labels.point(p))
                .unwrap_or_else(|| numeric.into());
            egui::ComboBox::from_label(tr!(lang, "Center"))
                .selected_text(current)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.center_point, None, numeric);
                    for c in &draft.state.curves {
                        use ferritecad_document::SketchGeometry as G;
                        if matches!(
                            c.geometry,
                            G::Point { .. } | G::Ellipse { .. } | G::Circle { .. } | G::Line { .. }
                        ) {
                            for (p, _) in super::rules::handles(c) {
                                ui.selectable_value(
                                    &mut self.center_point,
                                    Some(p),
                                    labels.point(p),
                                );
                            }
                        }
                    }
                });
            if self.center_point.is_none() {
                pair(
                    ui,
                    &format!("{} X ({unit})", tr!(lang, "Center")),
                    &mut self.x,
                    "Y",
                    &mut self.y,
                );
            }
            if self.kind == Layout::Bolts {
                pair(
                    ui,
                    &format!("{} ({unit})", tr!(lang, "Diameter")),
                    &mut self.diameter,
                    tr!(lang, "Count"),
                    &mut self.count,
                );
            } else {
                pair(
                    ui,
                    &format!("{} ({})", tr!(lang, "Step"), draft.inputs.angle()),
                    &mut self.step,
                    tr!(lang, "Count"),
                    &mut self.count,
                );
                ui.small(tr!(lang, "Leave step empty for a full turn."));
            }
        }
        let rule = self.read(draft).and_then(|p| {
            p.validate()?;
            Ok(p)
        });
        if let Err(e) = &rule {
            ui.small(e.to_string());
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(rule.is_ok(), egui::Button::new(tr!(lang, "Add pattern")))
                .clicked()
                && let Ok(pattern) = rule
            {
                let mut next = draft.state.clone();
                next.constraints.push(SketchConstraint {
                    id: StableEntityId::new(),
                    rule: Rule::Pattern { pattern },
                });
                next.selected.clear();
                match Sketch::pattern_copies(&next.curves, &next.constraints) {
                    Ok(_) => self.open = !draft.accept(next, false),
                    Err(e) => draft.message = e.to_string(),
                }
            }
            if ui.button(tr!(lang, "Close")).clicked() {
                self.open = false;
            }
        });
        let mut remove = None;
        for c in &draft.state.constraints {
            if let Rule::Pattern { pattern } = &c.rule {
                ui.horizontal_wrapped(|ui| {
                    ui.label(phrases::sketch_pattern_label(lang, pattern))
                        .on_hover_text(tr!(lang, "Change dimensions in Parameters."));
                    if ui.small_button(tr!(lang, "Remove")).clicked() {
                        remove = Some(c.id);
                    }
                });
            }
        }
        if let Some(id) = remove {
            let mut next = draft.state.clone();
            next.constraints.retain(|c| c.id != id);
            next.selected.clear();
            draft.accept(next, false);
            self.open = false;
        }
        self.open
    }
}
