// SPDX-License-Identifier: MIT
//! The endpoint stays in the draft when the viewport selection moves away.
use super::*;
use crate::feature_facts::PickedEntity;
use ferritecad_document::VariableFillet;

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Variable {
    pub enabled: bool,
    start: Option<PickedEntity>,
    end: String,
}

impl Variable {
    pub fn from_saved(saved: Option<&VariableFillet>) -> Self {
        match saved {
            None => Self::default(),
            Some(v) => Self {
                enabled: true,
                start: Some(PickedEntity {
                    reference: v.start,
                    description: String::new(),
                }),
                end: v.end_radius_mm.value().to_string(),
            },
        }
    }

    pub fn complete(&self) -> bool {
        !self.enabled || (self.start.is_some() && !self.end.trim().is_empty())
    }

    pub fn value(&self, saved: Option<&VariableFillet>) -> Result<Option<VariableFillet>> {
        if !self.enabled {
            return Ok(None);
        }
        let picked = self
            .start
            .as_ref()
            .ok_or_else(|| CadError::input("choose the start vertex"))?
            .reference;
        let start = saved
            .filter(|v| v.start.meaning == picked.meaning)
            .map_or(picked, |v| v.start);
        let end_radius_mm = match saved {
            Some(v) if number(&v.end_radius_mm).matches(&self.end, |mm| mm) => {
                v.end_radius_mm.clone()
            }
            _ => Expression::constant(
                self.end
                    .trim()
                    .parse::<f64>()
                    .map_err(|_| CadError::input("enter a finite end radius in mm"))?,
            )?,
        };
        Ok(Some(VariableFillet {
            start,
            end_radius_mm,
        }))
    }

    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        picker: &mut crate::edge_selection::Picker,
        labels: &crate::edge_selection::Labels,
        saved: Option<&VariableFillet>,
        refusal: &mut Option<String>,
    ) -> bool {
        let mut changed = ui.checkbox(&mut self.enabled, "Variable radius").changed();
        if self.enabled {
            if let Some(choice) = picker.input(ui, crate::edge_selection::Kind::Vertex) {
                match choice {
                    Ok(item) => {
                        self.start = Some(item);
                        changed = true;
                    }
                    Err(reason) => *refusal = Some(reason),
                }
            }
            if let Some(start) = &self.start {
                picker.row(ui, start, format!("Start: {}", labels.describe(start)));
            }
            if let Some(formula) = saved
                .map(|v| number(&v.end_radius_mm))
                .as_ref()
                .and_then(SavedNumber::formula)
            {
                ui.label(format!(
                    "End radius is the expression '{formula}'; change it in Parameters."
                ));
            } else {
                ui.horizontal(|ui| {
                    ui.label("End radius (mm):");
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut self.end)
                                .id_salt("fillet-end-radius")
                                .char_limit(32)
                                .desired_width(110.),
                        )
                        .changed();
                });
            }
        }
        if changed {
            *refusal = None;
        }
        changed
    }
}

pub(super) fn number(value: &Expression) -> SavedNumber {
    SavedNumber::new(Some(value), value.value().to_string())
}
