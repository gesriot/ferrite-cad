// SPDX-License-Identifier: MIT
use super::*;
use crate::feature_field::Field;
use ferritecad_document::JointDimensions;

#[derive(Debug)]
pub(super) struct Form {
    pub selection: lip::Selection,
    sockets: ObjectId,
    fitted: bool,
    by_width: bool,
    other: String,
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
            other: String::new(),
            fitted: false,
            by_width: id
                .and_then(|id| source.expression_slot(id, ExpressionSlot::JointWidth))
                .is_some_and(|s| s.expression.value() > 0.),
            count: field(ExpressionSlot::JointCount, 4.),
            width: field(ExpressionSlot::JointWidth, 0.),
            clearance: field(ExpressionSlot::JointClearance, 0.2),
            radius: field(ExpressionSlot::JointRadius, 0.),
        })
    }

    pub fn fit(&mut self, stock: &fitting::Stock, face: fitting::Face) {
        self.selection.suggest(stock, face, true);
        if std::mem::replace(&mut self.fitted, true) {
            return;
        }
        let [a, b] = stock.spans(face);
        let count = (a.max(b) / 10.).round().clamp(1., 1000.);
        let gap = 0.2_f64.min(a.max(b) / (8. * count));
        self.clearance.text = crate::quantity::shown(gap, self.clearance.unit);
        if !self.by_width {
            self.count.text = count.to_string();
        }
    }

    pub fn pair(
        &self,
        wall: &EdgeTarget,
        id: ObjectId,
        faces: Vec<EntityReference>,
        lang: ferritecad_ui::Language,
    ) -> Result<Vec<EditChange>> {
        use crate::language::{phrases::object_prefix, tr};
        let (lid, pick) = self.selection.lid.as_ref().ok_or_else(|| {
            CadError::input(tr!(lang, "Choose a face on a second body for the sockets."))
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
            object_prefix(lang, "Fingers"),
        )?;
        changes.extend(lid.addition_for(
            self.sockets,
            FeatureAddition::Sockets {
                faces: vec![pick.reference],
                fingers: id,
            },
            object_prefix(lang, "Sockets"),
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
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let old = self.by_width;
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.by_width, false, tr!(lang, "By count"));
            ui.radio_value(&mut self.by_width, true, tr!(lang, "By width"));
        });
        if old != self.by_width {
            // Only one input can drive the joint. Keep the other text, including
            // a saved formula, available if the user switches back.
            let (inactive, active, default) = if self.by_width {
                (&mut self.count, &mut self.width, 5.)
            } else {
                (&mut self.width, &mut self.count, 4.)
            };
            let previous = std::mem::replace(&mut inactive.text, "0".into());
            active.text = if self.other.is_empty() {
                crate::quantity::shown(default, active.unit)
            } else {
                std::mem::take(&mut self.other)
            };
            self.other = previous;
        }
        let changed = if self.by_width {
            self.width.draw(ui, tr!(lang, "Width"))
        } else {
            ui.horizontal(|ui| {
                ui.label(tr!(lang, "Count"));
                ui.add(ferritecad_ui::number(
                    egui::TextEdit::singleline(&mut self.count.text).desired_width(82.),
                ))
                .changed()
            })
            .inner
        };
        (old != self.by_width)
            | changed
            | self.clearance.draw(ui, tr!(lang, "Clearance"))
            | self.radius.draw(ui, tr!(lang, "Cutter radius"))
    }
}
