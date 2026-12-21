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
            .enumerate()
            .filter(|(_, o)| {
                source.datum_planes.iter().any(|(id, _)| *id == o.id)
                    || draft.is_some_and(|d| d.plane == o.id)
            })
            .map(|(i, o)| {
                let label = match &o.name {
                    Some(name) => format!("{} · {name}", i + 1),
                    None => format!("Datum plane {}", i + 1),
                };
                (o.id, label)
            })
            .collect();
        Self {
            plane: saved.map(|s| s.0).or_else(|| planes.first().map(|p| p.0)),
            reversed: saved.is_some_and(|s| s.1),
            saved,
            planes,
        }
    }
    pub(super) fn plane(&self) -> Result<ObjectId> {
        self.plane
            .ok_or_else(|| CadError::input("Choose a neutral datum plane."))
    }
    pub(super) fn unchanged(&self) -> bool {
        self.saved
            .is_some_and(|(plane, reversed)| self.plane == Some(plane) && self.reversed == reversed)
    }
    pub(super) fn append_changes(
        &self,
        object: ObjectId,
        changes: &mut Vec<EditChange>,
    ) -> Result<()> {
        let Some((old, direction)) = self.saved else {
            return Ok(());
        };
        let plane = self.plane()?;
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
        let before = (self.plane, self.reversed);
        ui.label("Neutral plane");
        let current = self
            .planes
            .iter()
            .find(|(id, _)| Some(*id) == self.plane)
            .map_or("No datum plane", |(_, name)| name.as_str());
        egui::ComboBox::from_id_salt("neutral plane")
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (id, name) in &self.planes {
                    ui.selectable_value(&mut self.plane, Some(*id), name);
                }
            });
        ui.checkbox(&mut self.reversed, "Reversed");
        before != (self.plane, self.reversed)
    }
}
