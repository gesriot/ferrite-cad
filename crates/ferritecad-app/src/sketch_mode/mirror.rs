// SPDX-License-Identifier: MIT
//! Keep the source selection out of history until the axis pick succeeds.
use super::{Draft, Tool};
use ferritecad_document::EditChange;
use ferritecad_types::StableEntityId as Id;
use std::collections::BTreeSet;

#[derive(Default, Debug)]
pub(super) struct Mirror {
    pub selected: BTreeSet<Id>,
    pub axis: bool,
}

impl Mirror {
    pub fn start(&mut self, draft: &mut Draft) {
        self.selected = draft
            .state
            .selected
            .drain(..)
            .filter_map(|s| s.whole())
            .collect();
        self.axis = !self.selected.is_empty();
    }

    pub fn escape(&mut self) -> bool {
        if self.axis {
            self.axis = false;
            true
        } else if !self.selected.is_empty() {
            self.selected.clear();
            true
        } else {
            false
        }
    }

    pub fn panel(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> bool {
        use crate::language::{phrases, tr};
        let lang = ferritecad_ui::Language::from_ui(ui);
        let mut lines = draft
            .state
            .curves
            .iter()
            .filter(|c| {
                c.construction
                    && matches!(c.geometry, ferritecad_document::SketchGeometry::Line { .. })
                    && !self.selected.contains(&c.id)
            })
            .map(|c| c.id);
        let suggested = lines.next().filter(|_| lines.next().is_none());
        if let Some(id) = suggested
            && !self.selected.is_empty()
            && ui.button(tr!(lang, "Mirror about centerline")).clicked()
        {
            self.axis = true;
            if let Err(why) = self.click(draft, Some(id)) {
                draft.message = why;
            }
        }
        ui.horizontal(|ui| {
            ui.label(phrases::selected_count(lang, self.selected.len()));
            if self.axis {
                if ui.button(tr!(lang, "Change selection")).clicked() {
                    self.axis = false;
                }
            } else if ui
                .add_enabled(
                    !self.selected.is_empty(),
                    egui::Button::new(tr!(lang, "Choose axis")),
                )
                .clicked()
            {
                self.axis = true;
            }
        });
        ui.label(if self.axis {
            tr!(lang, "Pick a line to mirror across.")
        } else {
            tr!(lang, "Click curves to add or remove them.")
        });
        !self.selected.is_empty()
    }

    pub fn click(&mut self, draft: &mut Draft, pick: Option<Id>) -> Result<(), String> {
        use crate::language::tr;
        let lang = draft.lang;
        draft.clear_message();
        if !self.axis {
            let id = pick.ok_or_else(|| tr!(lang, "Pick a curve to mirror."))?;
            if !self.selected.insert(id) {
                self.selected.remove(&id);
            }
            return Ok(());
        }
        let axis = pick.ok_or_else(|| tr!(lang, "Pick a line to mirror across."))?;
        let curves = draft
            .state
            .curves
            .iter()
            .filter(|c| self.selected.contains(&c.id))
            .map(|c| c.id)
            .collect();
        draft.apply_curve(EditChange::MirrorCurves {
            sketch: draft.sketch,
            curves,
            axis,
        })?;
        *self = Self::default();
        draft.tool = Tool::Select;
        Ok(())
    }
}
