// SPDX-License-Identifier: MIT
use super::*;
use crate::feature_field::Field;
use ferritecad_document::{Material, SnapDimensions, SnapStyle};

#[derive(Debug)]
pub(super) struct Form {
    pub selection: lip::Selection,
    catch: ObjectId,
    material: Option<Material>,
    style: SnapStyle,
    saved: SnapStyle,
    x: Field,
    y: Field,
    direction: Field,
    pub length: Field,
    thickness: Field,
    width: Field,
    reach: Field,
    entry: Field,
    release: Field,
    clearance: Field,
    count: Field,
    pitch: Field,
}

impl Form {
    pub fn new(source: &Source, body: ObjectId, edit: Option<(ObjectId, SnapStyle)>) -> Box<Self> {
        let inputs = source.inputs();
        let field = |slot, default| Field::new(&inputs, source, edit.map(|p| p.0), slot, default);
        let style = edit.map_or(SnapStyle::Window, |p| p.1);
        Box::new(Self {
            selection: lip::Selection::new(source),
            catch: ObjectId::new(),
            material: source.objects.iter().find_map(|o| match &o.payload {
                ObjectPayload::Body(b) if o.id == body => b.material.clone(),
                _ => None,
            }),
            style,
            saved: style,
            x: field(ExpressionSlot::SnapX, 0.0),
            y: field(ExpressionSlot::SnapY, 0.0),
            direction: field(ExpressionSlot::SnapDirection, 0.0),
            length: field(ExpressionSlot::SnapLength, 10.0),
            thickness: field(ExpressionSlot::SnapThickness, 1.5),
            width: field(ExpressionSlot::SnapWidth, 5.0),
            reach: field(ExpressionSlot::SnapReach, 1.0),
            entry: field(ExpressionSlot::SnapEntry, 30.0),
            release: field(ExpressionSlot::SnapRelease, 60.0),
            clearance: field(ExpressionSlot::SnapClearance, 0.2),
            count: field(ExpressionSlot::SnapCount, 1.0),
            pitch: field(ExpressionSlot::SnapPitch, 10.0),
        })
    }
    fn dimensions(&self) -> Result<SnapDimensions> {
        let dimensions = SnapDimensions {
            x: self.x.expression()?,
            y: self.y.expression()?,
            direction: self.direction.expression()?,
            length: self.length.expression()?,
            thickness: self.thickness.expression()?,
            width: self.width.expression()?,
            reach: self.reach.expression()?,
            entry: self.entry.expression()?,
            release: self.release.expression()?,
            clearance: self.clearance.expression()?,
            count: self.count.expression()?,
            pitch: self.pitch.expression()?,
        };
        dimensions.validate()?;
        Ok(dimensions)
    }

    pub fn pair(
        &self,
        base: &EdgeTarget,
        id: ObjectId,
        faces: Vec<EntityReference>,
    ) -> Result<Vec<EditChange>> {
        let (wall, pick) = self
            .selection
            .lid
            .as_ref()
            .ok_or_else(|| CadError::input("Choose a wall for the catch on another body."))?;
        let mut changes = base.addition_for(
            id,
            FeatureAddition::Hook {
                faces,
                style: self.style,
                dimensions: Box::new(self.dimensions()?),
            },
            "Hook",
        )?;
        changes.extend(wall.addition_for(
            self.catch,
            FeatureAddition::Catch {
                faces: vec![pick.reference],
                hook: id,
            },
            "Catch",
        )?);
        Ok(changes)
    }
    fn fields(&self) -> [&Field; 12] {
        [
            &self.x,
            &self.y,
            &self.direction,
            &self.length,
            &self.thickness,
            &self.width,
            &self.reach,
            &self.entry,
            &self.release,
            &self.clearance,
            &self.count,
            &self.pitch,
        ]
    }
    pub fn edit(&self, id: ObjectId, changes: &mut Vec<EditChange>) -> Result<()> {
        self.dimensions()?;
        if self.saved != self.style {
            changes.push(EditChange::SetSnapStyle {
                object: id,
                style: self.style,
            });
        }
        for field in self.fields() {
            if let Some(old) = &field.saved {
                let value = field.expression()?;
                if &value != old {
                    changes.push(crate::quantity::change(id, field.slot, old, value));
                }
            }
        }
        Ok(())
    }
    pub fn unchanged(&self) -> bool {
        self.saved == self.style
            && self.fields().iter().all(|f| {
                f.saved
                    .as_ref()
                    .is_some_and(|e| f.expression().is_ok_and(|v| &v == e))
            })
    }
    pub fn draw(&mut self, ui: &mut egui::Ui) -> bool {
        let previous = self.style;
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.style, SnapStyle::Window, "Window");
            ui.radio_value(&mut self.style, SnapStyle::Ledge, "Ledge");
        });
        ui.label("Place the point at the wall and aim into it.");
        let changed = (previous != self.style)
            | self.x.draw(ui, "X")
            | self.y.draw(ui, "Y")
            | self.direction.draw(ui, "Direction")
            | self.length.draw(ui, "Length")
            | self.thickness.draw(ui, "Thickness")
            | self.width.draw(ui, "Width")
            | self.reach.draw(ui, "Reach")
            | self.entry.draw(ui, "Entry")
            | self.release.draw(ui, "Release")
            | self.clearance.draw(ui, "Clearance")
            | self.pitch.draw(ui, "Pitch")
            | ui.horizontal(|ui| {
                ui.label("Count");
                ui.add(ferritecad_ui::number(
                    egui::TextEdit::singleline(&mut self.count.text).desired_width(82.),
                ))
                .changed()
            })
            .inner;
        if let Ok(d) = self.dimensions() {
            ui.label(d.strain_note(self.material.as_ref()));
        }
        changed
    }
}
