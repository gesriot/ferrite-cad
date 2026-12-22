// SPDX-License-Identifier: MIT
use super::*;

impl Field {
    fn draw(&mut self, ui: &mut egui::Ui, label: &str) -> bool {
        if let Some(formula) = self.saved.formula() {
            ui.label(format!("{label} = {formula}. Edit in Parameters."));
            return false;
        }
        ui.push_id(label, |ui| {
            ui.horizontal(|ui| {
                ui.label(label);
                ui.add(egui::TextEdit::singleline(&mut self.text).desired_width(82.))
                    .changed()
            })
            .inner
        })
        .inner
    }
}

impl Form {
    fn controls(&mut self, ui: &mut egui::Ui) -> bool {
        let previous = (self.body, self.profile);
        let selected = self
            .bodies
            .iter()
            .find(|b| Some(b.0) == self.body)
            .map_or("Choose body…", |b| b.1.as_str());
        if self.bodies.len() > 1 {
            egui::ComboBox::from_id_salt("hole body")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for (id, label) in &self.bodies {
                        ui.selectable_value(&mut self.body, Some(*id), label);
                    }
                });
        } else {
            ui.label(format!("Body {selected}"));
        }
        let mut changed = self.diameter.draw(ui, "Diameter (mm)");
        let p = &mut self.profile;
        ui.horizontal(|ui| {
            ui.radio_value(&mut p.blind, true, "Blind");
            ui.radio_value(&mut p.blind, false, "Through all");
        });
        if p.blind {
            changed |= self.depth.draw(ui, "Depth (mm)");
            ui.horizontal(|ui| {
                ui.radio_value(&mut p.drill, false, "Flat");
                ui.radio_value(&mut p.drill, true, "Drill");
            });
            if p.drill {
                changed |= self.tip_angle.draw(ui, "Drill angle (°)");
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut p.head, Head::Simple, "Simple");
            ui.radio_value(&mut p.head, Head::Counterbore, "Counterbore");
            ui.radio_value(&mut p.head, Head::Countersink, "Countersink");
        });
        if p.head != Head::Simple {
            changed |= self.head_diameter.draw(ui, "Head diameter (mm)");
            changed |= match p.head {
                Head::Counterbore => self.head_depth.draw(ui, "Head depth (mm)"),
                Head::Countersink => self.head_angle.draw(ui, "Sink angle (°)"),
                Head::Simple => false,
            };
        }
        ui.checkbox(&mut p.reversed, "Reversed");
        changed || previous != (self.body, self.profile)
    }
}

impl Editor {
    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        outcome: crate::sessions::Outcome<&str>,
    ) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        let adding = form.saved.is_none();
        if adding {
            ui.heading("Hole");
        } else {
            ui.heading(format!("Edit Hole · {}", form.name));
        }
        ui.label(format!("Centres in {}", form.drawing));
        ui.label(format!(
            "{} {}",
            form.count,
            if form.count == 1 { "hole" } else { "holes" }
        ));
        if form.dismissed.as_deref() != Some(outcome.text) {
            form.dismissed = None;
        }
        let mut cancel = false;
        ui.add_enabled_ui(!running, |ui| {
            if form.controls(ui) {
                form.refusal = None;
                form.dismissed = Some(outcome.text.into());
            }
            let changed = if adding {
                form.body.is_some()
            } else {
                !form.changes().is_ok_and(|changes| changes.is_empty())
            };
            ui.horizontal(|ui| {
                let label = if adding { "Add hole" } else { "Apply" };
                if ui
                    .add_enabled(self.can_apply && changed, egui::Button::new(label))
                    .clicked()
                {
                    match form.changes() {
                        Ok(changes) => {
                            form.refusal = None;
                            form.dismissed = None;
                            self.pending = Some(EditRequest {
                                source: form.path.clone(),
                                expected: form.version,
                                changes,
                                destination: PathBuf::new(),
                            });
                        }
                        Err(error) => {
                            form.refusal = Some(format!("Could not apply the change: {error}"))
                        }
                    }
                }
                cancel = ui.button("Cancel").clicked();
            });
        });
        if let Some(reason) = &form.refusal {
            ui.label(reason);
        } else if form.dismissed.is_none() {
            outcome.draw(ui, "");
        }
        if cancel {
            *self = Self::default();
        }
    }
}
