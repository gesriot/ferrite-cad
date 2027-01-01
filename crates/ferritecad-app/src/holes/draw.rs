// SPDX-License-Identifier: MIT
use super::*;
use crate::operation::{Action, Panel, message};

impl Form {
    fn fill_screw(&mut self) {
        let Some(screw) = self.profile.screw else {
            return;
        };
        let set =
            |field: &mut Field, value: f64| field.text = crate::quantity::shown(value, field.unit);
        match screw.dimensions(self.profile.head) {
            Ok((bore, head)) => {
                set(&mut self.diameter, bore.value());
                match head {
                    HoleHead::Simple => {}
                    HoleHead::Counterbore { diameter, depth } => {
                        set(&mut self.head_diameter, diameter.value());
                        set(&mut self.head_depth, depth.value());
                    }
                    HoleHead::Countersink { diameter, angle } => {
                        set(&mut self.head_diameter, diameter.value());
                        set(&mut self.head_angle, angle.value());
                    }
                }
            }
            Err(_) => {
                if let Ok((bore, _)) = screw.dimensions(Head::Simple) {
                    set(&mut self.diameter, bore.value());
                }
                self.head_diameter.text.clear();
            }
        }
    }

    fn screw_controls(&mut self, ui: &mut egui::Ui) {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let selected = &mut self.profile.screw;
        let size = selected.map_or(5., Screw::size);
        let Ok(row) = MetricSize::get(size) else {
            return;
        };
        let title = match selected {
            None => tr!(lang, "Custom"),
            Some(Screw::Clearance { .. }) => tr!(lang, "Clearance for"),
            Some(Screw::Tapped { .. }) => tr!(lang, "Tapped"),
        };
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("hole type")
                .width(132.)
                .selected_text(title)
                .show_ui(ui, |ui| {
                    ui.selectable_value(selected, None, tr!(lang, "Custom"));
                    ui.selectable_value(
                        selected,
                        Some(Screw::Clearance {
                            size,
                            fit: Fit::Normal,
                        }),
                        format!("{} M{size}", tr!(lang, "Clearance for")),
                    );
                    ui.selectable_value(
                        selected,
                        Some(Screw::Tapped {
                            size,
                            pitch: row.taps[0].0,
                        }),
                        format!("{} M{size}", tr!(lang, "Tapped")),
                    );
                });
            let Some(screw) = *selected else { return };
            egui::ComboBox::from_id_salt("screw size")
                .width(68.)
                .selected_text(format!("M{size}"))
                .show_ui(ui, |ui| {
                    for r in METRIC {
                        let size = r.size;
                        let choice = match screw {
                            Screw::Clearance { fit, .. } => Screw::Clearance { size, fit },
                            Screw::Tapped { pitch, .. } => {
                                let pitch = if pitch != row.taps[0].0 && r.tap_drill(pitch).is_ok()
                                {
                                    pitch
                                } else {
                                    r.taps[0].0
                                };
                                Screw::Tapped { size, pitch }
                            }
                        };
                        ui.selectable_value(selected, Some(choice), format!("M{size}"));
                    }
                });
        });
        match selected {
            Some(Screw::Clearance { fit, .. }) => {
                ui.horizontal_wrapped(|ui| {
                    ui.radio_value(
                        fit,
                        Fit::Close,
                        ferritecad_ui::Text::new("Close", "Точная").get(lang),
                    );
                    ui.radio_value(
                        fit,
                        Fit::Normal,
                        ferritecad_ui::Text::new("Normal", "Средняя").get(lang),
                    );
                    ui.radio_value(fit, Fit::Loose, tr!(lang, "Loose"));
                });
            }
            Some(Screw::Tapped { size, pitch }) => {
                let Ok(row) = MetricSize::get(*size) else {
                    return;
                };
                // The pitch belongs to the metric designation in any document.
                egui::ComboBox::from_label(tr!(lang, "Pitch"))
                    .selected_text(format!("{pitch} {}", ferritecad_types::Unit::Millimeter))
                    .show_ui(ui, |ui| {
                        for &(p, _) in row.taps {
                            ui.selectable_value(
                                pitch,
                                p,
                                format!("{p} {}", ferritecad_types::Unit::Millimeter),
                            );
                        }
                    });
            }
            None => {}
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui) -> bool {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let previous = (self.body, self.profile);
        let selected = self
            .bodies
            .iter()
            .find(|b| Some(b.0) == self.body)
            .map_or(tr!(lang, "Choose body…"), |b| b.1.as_str());
        if self.bodies.len() > 1 {
            egui::ComboBox::from_id_salt("hole body")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for (id, label) in &self.bodies {
                        ui.selectable_value(&mut self.body, Some(*id), label);
                    }
                });
        } else {
            ui.label(crate::language::phrases::body_target(lang, selected));
        }
        // A viewport size handle can also change the text between frames.
        if let Some(s) = self.profile.screw
            && let Ok((d, _)) = s.dimensions(Head::Simple)
            && self.diameter.text != crate::quantity::shown(d.value(), self.diameter.unit)
        {
            self.profile.screw = None;
        }
        let before = self.profile.screw;
        self.screw_controls(ui);
        if self.profile.screw != before {
            self.fill_screw();
        }
        let mut changed = self.diameter.draw(ui, tr!(lang, "Diameter"));
        if changed {
            self.profile.screw = None;
        }
        let p = &mut self.profile;
        ui.horizontal(|ui| {
            ui.radio_value(&mut p.blind, true, tr!(lang, "Blind"));
            ui.radio_value(&mut p.blind, false, tr!(lang, "Through all"));
        });
        if p.blind {
            changed |= self.depth.draw(ui, tr!(lang, "Depth"));
            ui.horizontal(|ui| {
                ui.radio_value(&mut p.drill, false, tr!(lang, "Flat"));
                ui.radio_value(&mut p.drill, true, tr!(lang, "Drill"));
            });
            if p.drill {
                changed |= self.tip_angle.draw(ui, tr!(lang, "Drill angle"));
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut p.head, Head::Simple, tr!(lang, "Simple"));
            ui.radio_value(&mut p.head, Head::Counterbore, tr!(lang, "Counterbore"));
            ui.radio_value(&mut p.head, Head::Countersink, tr!(lang, "Countersink"));
        });
        if previous.1.head != p.head {
            self.fill_screw();
        }
        let p = &mut self.profile;
        if p.head != Head::Simple {
            let mut custom = self.head_diameter.draw(ui, tr!(lang, "Head diameter"));
            custom |= match p.head {
                Head::Counterbore => self.head_depth.draw(ui, tr!(lang, "Head depth")),
                Head::Countersink => self.head_angle.draw(ui, tr!(lang, "Sink angle")),
                Head::Simple => false,
            };
            if custom {
                p.screw = None;
                changed = true;
            }
        }
        crate::operation::direction(
            ui,
            &mut p.reversed,
            self.support.is_some() && self.support == self.body,
            true,
        );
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
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let adding = form.saved.is_none();
        let title = if adding {
            tr!(lang, "Hole").to_owned()
        } else {
            match lang {
                ferritecad_ui::Language::English => format!("Edit Hole · {}", form.name),
                ferritecad_ui::Language::Russian => format!("Правка отверстия · {}", form.name),
            }
        };
        let panel = Panel::fields(ui, &title, running, |ui| {
            ui.label(match lang {
                ferritecad_ui::Language::English => format!("Centres in {}", form.drawing),
                ferritecad_ui::Language::Russian => format!("Центры в «{}»", form.drawing),
            });
            ui.label(match lang {
                ferritecad_ui::Language::English => format!(
                    "{} {}",
                    form.count,
                    if form.count == 1 { "hole" } else { "holes" }
                ),
                ferritecad_ui::Language::Russian => {
                    let word = match ferritecad_ui::plural_ru(form.count as u64) {
                        ferritecad_ui::PluralRu::One => "отверстие",
                        ferritecad_ui::PluralRu::Few => "отверстия",
                        ferritecad_ui::PluralRu::Many => "отверстий",
                    };
                    format!("{} {word}", form.count)
                }
            });
            if form.dismissed.as_deref() != Some(outcome.text) {
                form.dismissed = None;
            }
            if form.controls(ui) {
                form.refusal = None;
                form.dismissed = Some(outcome.text.into());
            }
        });
        let changes = form.changes(lang);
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
                        "{}: {}",
                        tr!(lang, "Preview unavailable"),
                        crate::language::messages::diagnostic(
                            ferritecad_ui::Language::from_ui(ui),
                            &form.diameter.inputs.units.error(error)
                        )
                        .as_ref()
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
                        "{}: {}",
                        tr!(lang, "Could not apply the change"),
                        form.diameter.inputs.units.error(&error)
                    ))
                }
            },
            Action::Cancel => *self = Self::default(),
            Action::None => {}
        }
    }
}
