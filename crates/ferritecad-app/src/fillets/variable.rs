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
    pub fn from_saved(saved: Option<&VariableFillet>, unit: ferritecad_types::Unit) -> Self {
        match saved {
            None => Self::default(),
            Some(v) => Self {
                enabled: true,
                start: Some(PickedEntity {
                    reference: v.start,
                    description: String::new(),
                }),
                end: crate::quantity::text(&v.end_radius_mm, unit),
            },
        }
    }

    pub fn complete(&self) -> bool {
        !self.enabled || (self.start.is_some() && !self.end.trim().is_empty())
    }

    pub fn value(
        &self,
        inputs: &crate::quantity::Inputs,
        saved: Option<&VariableFillet>,
    ) -> Result<Option<VariableFillet>> {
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
        let end_radius_mm =
            inputs.value(&self.end, inputs.length(), saved.map(|v| &v.end_radius_mm))?;
        Ok(Some(VariableFillet {
            start,
            end_radius_mm,
        }))
    }

    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        unit: ferritecad_types::Unit,
        picker: &mut crate::edge_selection::Picker,
        labels: &crate::edge_selection::Labels,

        refusal: &mut Option<String>,
    ) -> bool {
        let mut changed = ui.checkbox(&mut self.enabled, "Variable radius").changed();
        if self.enabled {
            for choice in picker.input(ui, crate::edge_selection::Kind::Vertex) {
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
            {
                ui.horizontal(|ui| {
                    ui.label(format!("End radius ({unit}):"));
                    changed |= ui
                        .add(ferritecad_ui::number(
                            egui::TextEdit::singleline(&mut self.end)
                                .id_salt("fillet-end-radius")
                                .desired_width(110.),
                        ))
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
