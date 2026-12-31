// SPDX-License-Identifier: MIT
use super::*;
use crate::feature_field::Field;
use ferritecad_document::JointDimensions;

#[derive(Debug)]
pub(super) struct Form {
    pub selection: lip::Selection,
    sockets: ObjectId,
    count: Field,
    width: Field,
    pub clearance: Field,
    radius: Field,
}

impl Form {
    pub fn new(source: &Source, id: Option<ObjectId>) -> Box<Self> {
        let inputs = source.inputs();
        let field = |slot, value| Field::new(&inputs, source, id, slot, value);
        Box::new(Self {
            selection: lip::Selection::new(source),
            sockets: ObjectId::new(),
            count: field(ExpressionSlot::JointCount, 4.),
            width: field(ExpressionSlot::JointWidth, 0.),
            clearance: field(ExpressionSlot::JointClearance, 0.2),
            radius: field(ExpressionSlot::JointRadius, 0.),
        })
    }

    pub fn pair(
        &self,
        wall: &EdgeTarget,
        id: ObjectId,
        faces: Vec<EntityReference>,
    ) -> Result<Vec<EditChange>> {
        let (lid, pick) =
            self.selection.lid.as_ref().ok_or_else(|| {
                CadError::input("Choose a face on a second body for the sockets.")
            })?;
        let dimensions = Box::new(JointDimensions {
            count: self.count.expression()?,
            width: self.width.expression()?,
            clearance: self.clearance.expression()?,
            radius: self.radius.expression()?,
        });
        let mut changes = wall.addition_for(
            id,
            FeatureAddition::Fingers { faces, dimensions },
            "Fingers",
        )?;
        changes.extend(lid.addition_for(
            self.sockets,
            FeatureAddition::Sockets {
                faces: vec![pick.reference],
                fingers: id,
            },
            "Sockets",
        )?);
        Ok(changes)
    }
    pub fn edit(&self, id: ObjectId, changes: &mut Vec<EditChange>) -> Result<()> {
        for field in [&self.count, &self.width, &self.clearance, &self.radius] {
            if let Some(old) = &field.saved {
                let new = field.expression()?;
                if &new != old {
                    changes.push(crate::quantity::change(id, field.slot, old, new));
                }
            }
        }
        Ok(())
    }
    pub fn unchanged(&self) -> bool {
        [&self.count, &self.width, &self.clearance, &self.radius]
            .iter()
            .all(|f| {
                f.saved
                    .as_ref()
                    .is_some_and(|old| f.expression().as_ref().is_ok_and(|v| v == old))
            })
    }
    pub fn draw(&mut self, ui: &mut egui::Ui) -> bool {
        ui.label("Set either Count or Width to zero. The joint uses the other value.");
        ui.horizontal(|ui| {
            ui.label("Count");
            ui.add(ferritecad_ui::number(
                egui::TextEdit::singleline(&mut self.count.text).desired_width(82.),
            ))
            .changed()
        })
        .inner
            | self.width.draw(ui, "Width")
            | self.clearance.draw(ui, "Clearance")
            | self.radius.draw(ui, "Cutter radius")
    }
}
