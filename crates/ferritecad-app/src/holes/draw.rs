// SPDX-License-Identifier: MIT
use super::*;
use crate::operation::{Action, Panel, message};

impl Field {
    fn draw(&mut self, ui: &mut egui::Ui, label: &str) -> bool {
        ui.push_id(label, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("{label} ({})", self.unit));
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
        let mut changed = self.diameter.draw(ui, "Diameter");
        let p = &mut self.profile;
        ui.horizontal(|ui| {
            ui.radio_value(&mut p.blind, true, "Blind");
            ui.radio_value(&mut p.blind, false, "Through all");
        });
        if p.blind {
            changed |= self.depth.draw(ui, "Depth");
            ui.horizontal(|ui| {
                ui.radio_value(&mut p.drill, false, "Flat");
                ui.radio_value(&mut p.drill, true, "Drill");
            });
            if p.drill {
                changed |= self.tip_angle.draw(ui, "Drill angle");
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut p.head, Head::Simple, "Simple");
            ui.radio_value(&mut p.head, Head::Counterbore, "Counterbore");
            ui.radio_value(&mut p.head, Head::Countersink, "Countersink");
        });
        if p.head != Head::Simple {
            changed |= self.head_diameter.draw(ui, "Head diameter");
            changed |= match p.head {
                Head::Counterbore => self.head_depth.draw(ui, "Head depth"),
                Head::Countersink => self.head_angle.draw(ui, "Sink angle"),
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
        preview: &mut crate::sketch::Preview,
    ) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        let adding = form.saved.is_none();
        let title = if adding {
            "Hole".to_owned()
        } else {
            format!("Edit Hole · {}", form.name)
        };
        let panel = Panel::fields(ui, &title, running, |ui| {
            ui.label(format!("Centres in {}", form.drawing));
            ui.label(format!(
                "{} {}",
                form.count,
                if form.count == 1 { "hole" } else { "holes" }
            ));
            if form.dismissed.as_deref() != Some(outcome.text) {
                form.dismissed = None;
            }
            if form.controls(ui) {
                form.refusal = None;
                form.dismissed = Some(outcome.text.into());
            }
        });
        let changes = form.changes();
        let changed = if adding {
            form.body.is_some()
        } else {
            !matches!(&changes, Ok(c) if c.is_empty())
        };
        let action = panel.finish(
            ui,
            preview,
            form.version,
            &changes,
            self.can_apply && changed,
            |ui| {
                let problem = form.refusal.as_deref();
                if problem.is_none()
                    && let Err(error) = &changes
                {
                    ui.label(format!(
                        "Preview unavailable: {}",
                        crate::quantity::refusal(&error.to_string(), form.diameter.inputs.units)
                    ));
                }
                message(ui, problem, form.dismissed.is_none().then_some(&outcome));
            },
        );
        match action {
            Action::Apply => match changes {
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
                    form.refusal = Some(format!(
                        "Could not apply the change: {}",
                        crate::quantity::refusal(&error.to_string(), form.diameter.inputs.units)
                    ))
                }
            },
            Action::Cancel => *self = Self::default(),
            Action::None => {}
        }
    }
}
