// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::Draft;

#[derive(Debug)]
pub(super) struct Pull {
    planes: Vec<(ObjectId, String)>,
    saved: Option<(ObjectId, bool)>,
    plane: Option<ObjectId>,
    pub(super) reversed: bool,
}

impl Pull {
    pub(super) fn new(source: &Source, draft: Option<&Draft>) -> Self {
        let saved = draft.map(|d| (d.plane, d.reversed));
        let planes: Vec<_> = source
            .objects
            .iter()
            .filter(|o| matches!(o.payload, ObjectPayload::DatumPlane(_)))
            .filter(|o| {
                source.datum_planes.iter().any(|(id, _)| *id == o.id)
                    || draft.is_some_and(|d| d.plane == o.id)
            })
            .map(|o| (o.id, source.object_name(o.id).to_owned()))
            .collect();
        Self {
            plane: saved.map(|s| s.0).or_else(|| planes.first().map(|p| p.0)),
            reversed: saved.is_some_and(|s| s.1),
            saved,
            planes,
        }
    }
    pub(super) fn plane(&self, lang: ferritecad_ui::Language) -> Result<ObjectId> {
        self.plane.ok_or_else(|| {
            CadError::input(crate::language::tr!(lang, "Choose a neutral datum plane."))
        })
    }
    pub(super) fn unchanged(&self) -> bool {
        self.saved
            .is_some_and(|(plane, reversed)| self.plane == Some(plane) && self.reversed == reversed)
    }
    pub(super) fn append_changes(
        &self,
        object: ObjectId,
        changes: &mut Vec<EditChange>,
        lang: ferritecad_ui::Language,
    ) -> Result<()> {
        let Some((old, direction)) = self.saved else {
            return Ok(());
        };
        let plane = self.plane(lang)?;
        if old != plane {
            changes.push(EditChange::SetDraftPlane { object, plane });
        }
        if direction != self.reversed {
            changes.push(EditChange::SetDraftDirection {
                object,
                reversed: self.reversed,
            });
        }
        Ok(())
    }
    pub(super) fn draw(&mut self, ui: &mut egui::Ui) -> bool {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let before = (self.plane, self.reversed);
        ui.label(tr!(lang, "Neutral plane"));
        let current = self
            .planes
            .iter()
            .find(|(id, _)| Some(*id) == self.plane)
            .map_or(tr!(lang, "No datum plane"), |(_, name)| name.as_str());
        egui::ComboBox::from_id_salt("neutral plane")
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (id, name) in &self.planes {
                    crate::references::plane_choice(ui, &mut self.plane, *id, name);
                }
            });
        ui.checkbox(&mut self.reversed, tr!(lang, "Reversed"));
        before != (self.plane, self.reversed)
    }
}
