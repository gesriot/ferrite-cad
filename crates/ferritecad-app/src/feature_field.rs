// SPDX-License-Identifier: MIT
//! Dimension text, expression identity and units shared by sketch feature forms.
use crate::sketch_facts::Source;
use ferritecad_document::{Expression, ExpressionSlot};
use ferritecad_types::{ObjectId, Result};
pub(crate) fn targets(source: &Source) -> impl Iterator<Item = ObjectId> + '_ {
    source.model_tree.rows.iter().filter_map(|row| {
        (row.solid_count.is_some_and(|n| n > 0) && row.id.1.is_none()).then_some(row.id.0)
    })
}

#[derive(Debug)]
pub(crate) struct Field {
    pub(crate) slot: ExpressionSlot,
    pub(crate) text: String,
    initial: String,
    pub(crate) saved: Option<Expression>,
    pub(crate) unit: ferritecad_types::Unit,
    pub(crate) inputs: crate::quantity::Inputs,
}
impl Field {
    pub(crate) fn new(
        inputs: &crate::quantity::Inputs,
        source: &Source,
        id: Option<ObjectId>,
        slot: ExpressionSlot,
        default: f64,
    ) -> Self {
        let unit = crate::quantity::unit(source.sketch_units, slot.dimension());
        let saved = id
            .and_then(|id| source.expression_slot(id, slot))
            .map(|s| s.expression.clone());
        let base = if slot.dimension() == ferritecad_types::Dimension::Angle {
            default.to_radians()
        } else {
            default
        };
        let text = saved.as_ref().map_or_else(
            || crate::quantity::shown(base, unit),
            |e| crate::quantity::text(e, unit),
        );
        Self {
            slot,
            initial: text.clone(),
            text,
            saved,
            unit,
            inputs: inputs.clone(),
        }
    }
    pub(crate) fn changed(&self) -> bool {
        self.text != self.initial
    }
    pub(crate) fn expression(&self) -> Result<Expression> {
        self.inputs
            .value(&self.text, self.unit, self.saved.as_ref())
    }
}

impl Field {
    pub(crate) fn draw(&mut self, ui: &mut egui::Ui, label: &str) -> bool {
        ui.push_id(label, |ui| {
            ui.horizontal(|ui| {
                // Keep the value column fixed across intervening option rows.
                let width = (ui.available_width() - 96.).clamp(72., 152.);
                ui.allocate_ui_with_layout(
                    egui::vec2(width, ui.spacing().interact_size.y),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_min_width(width);
                        ui.add(egui::Label::new(format!("{label} ({})", self.unit)).wrap())
                    },
                );
                ui.add(ferritecad_ui::number(
                    egui::TextEdit::singleline(&mut self.text).desired_width(82.),
                ))
                .changed()
            })
            .inner
        })
        .inner
    }
}
