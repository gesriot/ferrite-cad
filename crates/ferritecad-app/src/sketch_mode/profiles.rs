// SPDX-License-Identifier: MIT
use super::draft::{Draft, Pending, Tool};
use ferritecad_document::{Point2, SketchProfile};

#[derive(Debug)]
pub(super) struct Fields {
    width: String,
    pub(super) sides: String,
    circumscribed: bool,
}

impl Default for Fields {
    fn default() -> Self {
        Self {
            width: "5".into(),
            sides: "6".into(),
            circumscribed: false,
        }
    }
}

impl Fields {
    pub(super) fn panel(&mut self, ui: &mut egui::Ui, draft: &Draft) {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let placing = draft.pending.is_some();
        if draft.tool == Tool::Slot {
            if !placing {
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "{} ({}) · {}",
                        tr!(lang, "Width"),
                        draft.units.length_unit(),
                        tr!(lang, "number only")
                    ));
                    ui.add(ferritecad_ui::number(
                        egui::TextEdit::singleline(&mut self.width).desired_width(76.),
                    ));
                });
            }
            ui.label(if placing {
                tr!(lang, "Pick the second end center.")
            } else {
                tr!(lang, "Pick the first end center.")
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(tr!(lang, "Sides"));
                ui.add(ferritecad_ui::number(
                    egui::TextEdit::singleline(&mut self.sides).desired_width(60.),
                ));
            });
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.circumscribed, false, tr!(lang, "Inscribed"));
                ui.selectable_value(&mut self.circumscribed, true, tr!(lang, "Circumscribed"));
            });
            ui.label(if !placing {
                tr!(lang, "Pick the center.")
            } else if self.circumscribed {
                tr!(lang, "Pick a side midpoint.")
            } else {
                tr!(lang, "Pick a vertex.")
            });
        }
        if !ferritecad_eval::solver_available() {
            ui.label(tr!(
                lang,
                "Geometry only. Automatic rules need the sketch solver."
            ));
        }
    }

    pub(super) fn profile(
        &self,
        unit: ferritecad_types::Unit,
        tool: Tool,
        first: Point2,
        point: Point2,
        lang: ferritecad_ui::Language,
    ) -> Result<SketchProfile, String> {
        if tool == Tool::Slot {
            let width = crate::quantity::number(&self.width, unit).map_err(|e| e.to_string())?;
            SketchProfile::slot(first, point, width)
        } else {
            let sides = self.sides.trim().parse::<u8>().map_err(|_| {
                crate::language::tr!(lang, "Enter a whole number of sides from 3 to 255.")
            })?;
            SketchProfile::polygon(first, point, sides, self.circumscribed)
        }
        .map_err(|e| e.to_string())
    }

    pub(super) fn click(&self, draft: &mut Draft, point: Point2) {
        let Some(Pending::Profile(first)) = draft.pending else {
            draft.pending = Some(Pending::Profile(point));
            draft.clear_message();
            return;
        };
        let profile = match self.profile(
            draft.units.length_unit(),
            draft.tool,
            first,
            point,
            draft.lang,
        ) {
            Ok(profile) => profile,
            Err(message) => {
                draft.message = message;
                return;
            }
        };
        Self::place(draft, profile);
    }

    pub(super) fn place(draft: &mut Draft, profile: SketchProfile) {
        let solve = ferritecad_eval::solver_available();
        let mut next = draft.state.clone();
        for mut curve in profile.curves {
            if curve.construction && !solve {
                continue;
            }
            curve.construction |= draft.construction;
            next.curves.push(curve);
        }
        if solve {
            next.constraints.extend(profile.constraints);
        }
        next.selected.clear();
        draft.placed(next, solve);
    }
}
