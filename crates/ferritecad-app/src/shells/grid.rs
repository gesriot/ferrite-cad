// SPDX-License-Identifier: MIT
use super::*;
use crate::feature_field::Field;
use ferritecad_document::{CellShape, Grid, GridDimensions};

#[derive(Debug)]
pub(super) struct Form {
    cell: CellShape,
    pub through: bool,
    saved: (CellShape, bool),
    size: Field,
    wall: Field,
    margin: Field,
    pub depth: Field,
}
impl Form {
    pub fn new(source: &Source, edit: Option<(ObjectId, &Grid)>) -> Box<Self> {
        let inputs = source.inputs();
        let field = |slot, value| Field::new(&inputs, source, edit.map(|e| e.0), slot, value);
        let saved = edit.map_or((CellShape::Hexagon, true), |(_, g)| (g.cell, g.through));
        Box::new(Self {
            cell: saved.0,
            through: saved.1,
            saved,
            size: field(ExpressionSlot::GridSize, 6.),
            wall: field(ExpressionSlot::GridWall, 1.),
            margin: field(ExpressionSlot::GridMargin, 2.),
            depth: field(ExpressionSlot::GridDepth, 1.),
        })
    }
    fn dimensions(&self) -> Result<GridDimensions> {
        let d = GridDimensions {
            size: self.size.expression()?,
            wall: self.wall.expression()?,
            margin: self.margin.expression()?,
            depth: self.depth.expression()?,
        };
        d.validate(self.through)?;
        Ok(d)
    }
    pub fn feature(&self, faces: Vec<EntityReference>) -> Result<FeatureAddition> {
        Ok(FeatureAddition::Grid {
            faces,
            cell: self.cell,
            through: self.through,
            dimensions: Box::new(self.dimensions()?),
        })
    }
    fn fields(&self) -> [&Field; 4] {
        [&self.size, &self.wall, &self.margin, &self.depth]
    }
    pub fn edit(&self, id: ObjectId, changes: &mut Vec<EditChange>) -> Result<()> {
        self.dimensions()?;
        if self.saved != (self.cell, self.through) {
            changes.push(EditChange::SetGridOptions {
                object: id,
                cell: self.cell,
                through: self.through,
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
        self.saved == (self.cell, self.through)
            && self.fields().iter().all(|f| {
                f.saved
                    .as_ref()
                    .is_some_and(|old| f.expression().is_ok_and(|new| &new == old))
            })
    }
    pub fn draw(&mut self, ui: &mut egui::Ui) -> bool {
        let old = (self.cell, self.through);
        ui.label("Keep clear of the outline, holes and mounting pads.");
        ui.horizontal_wrapped(|ui| {
            for (cell, label) in [
                (CellShape::Hexagon, "Hexagon"),
                (CellShape::Circle, "Circle"),
                (CellShape::Square, "Square"),
                (CellShape::Triangle, "Triangle"),
            ] {
                ui.radio_value(&mut self.cell, cell, label);
            }
        });
        ui.checkbox(&mut self.through, "Through");
        let mut changed = (old != (self.cell, self.through))
            | self.size.draw(ui, "Cell size")
            | self.wall.draw(ui, "Wall")
            | self.margin.draw(ui, "Margin");
        if !self.through {
            changed |= self.depth.draw(ui, "Depth");
        }
        changed
    }
}
