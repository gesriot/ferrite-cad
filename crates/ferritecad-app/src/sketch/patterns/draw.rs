// SPDX-License-Identifier: MIT
use super::*;

impl Number {
    fn draw(&mut self, ui: &mut egui::Ui, label: &str, unit: &str) {
        if let Some(source) = self.saved.as_ref().and_then(SavedNumber::formula) {
            ui.label(format!(
                "{label} is the expression '{source}'; change it in Parameters."
            ));
        } else {
            ui.horizontal(|ui| {
                ui.label(format!("{label}{unit}"));
                ui.text_edit_singleline(&mut self.text);
            });
        }
    }
}

impl Form {
    fn title(&self) -> &'static str {
        match (&self.target, self.kind) {
            (Target::Add(_), Kind::Mirror) => "Mirror",
            (Target::Add(_), _) => "Pattern",
            (_, Kind::Mirror) => "Edit Mirror",
            (_, Kind::Linear) => "Edit Pattern (Linear)",
            (_, Kind::Circular) => "Edit Pattern (Circular)",
        }
    }

    fn sources(&mut self, ui: &mut egui::Ui, source: &Source, selected: Option<ModelKey>) {
        ui.checkbox(&mut self.whole, "Whole body");
        ui.add_enabled_ui(!self.whole, |ui| {
            if ui.button("Add selected feature").clicked() {
                self.refusal = match selected {
                    None => Some("select a feature in Model first".into()),
                    Some((id, ..)) if self.features.contains(&id) => {
                        Some("this feature is already a source".into())
                    }
                    Some((id, ..)) => {
                        self.features.push(id);
                        None
                    }
                };
            }
            let mut remove = None;
            for (index, &id) in self.features.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.button("Remove feature").clicked() {
                        remove = Some(index);
                    }
                    if let Some(row) = source.model_tree.rows.iter().find(|r| r.id.0 == id) {
                        ui.label(format!("{} · {}", row.name, row.kind));
                    } else {
                        ui.label(id.to_string());
                    }
                });
            }
            if let Some(index) = remove {
                self.features.remove(index);
                self.refusal = None;
            }
        });
    }

    fn mirror(&mut self, ui: &mut egui::Ui, source: &Source) {
        let name = |id| {
            source
                .model_tree
                .rows
                .iter()
                .find(|r| r.id.0 == id)
                .map_or_else(|| id.to_string(), |row| row.name.clone())
        };
        egui::ComboBox::from_label("Plane")
            .selected_text(
                self.plane
                    .map(name)
                    .unwrap_or_else(|| "Select plane".into()),
            )
            .show_ui(ui, |ui| {
                for object in &source.objects {
                    if matches!(object.payload, ObjectPayload::DatumPlane(_)) {
                        ui.push_id(object.id, |ui| {
                            ui.selectable_value(&mut self.plane, Some(object.id), name(object.id));
                        });
                    }
                }
            });
    }

    fn placement(&mut self, ui: &mut egui::Ui) {
        if matches!(self.target, Target::Add(_)) {
            ui.horizontal(|ui| {
                for (kind, label, axis) in [
                    (Kind::Linear, "Linear", Vec3::X),
                    (Kind::Circular, "Circular", Vec3::Z),
                ] {
                    if ui.selectable_value(&mut self.kind, kind, label).changed() {
                        self.direction = Some(axis);
                    }
                }
            });
        }
        if let Some(d) = self.direction
            && ![Vec3::X, Vec3::Y, Vec3::Z].contains(&d)
        {
            ui.label(format!("Saved: ({}, {}, {})", d.x, d.y, d.z));
        }
        ui.horizontal(|ui| {
            for (axis, label) in [(Vec3::X, "X"), (Vec3::Y, "Y"), (Vec3::Z, "Z")] {
                ui.selectable_value(&mut self.direction, Some(axis), label);
            }
            ui.selectable_value(&mut self.direction, None, "Selected edge");
        });
        if self.direction.is_none() {
            if ui
                .add_enabled(
                    self.selected.is_some(),
                    egui::Button::new("Use selected edge"),
                )
                .clicked()
            {
                self.use_edge();
            }
            if let Some(edge) = &self.edge {
                ui.add(egui::Label::new(&edge.description).truncate())
                    .on_hover_text(&edge.description);
            }
        } else if self.kind == Kind::Circular {
            ui.label("Axis point (mm)");
            ui.horizontal(|ui| {
                for (label, field) in ["x", "y", "z"].into_iter().zip(&mut self.origin) {
                    ui.label(label);
                    ui.add(egui::TextEdit::singleline(field).desired_width(65.));
                }
            });
        }
        ui.checkbox(&mut self.reversed, "Reversed");
        self.count.draw(ui, "Count", "");
        match self.kind {
            Kind::Linear => self.spacing.draw(ui, "Spacing", " (mm)"),
            Kind::Circular => self.angle.draw(ui, "Angle", " (deg)"),
            Kind::Mirror => unreachable!("mirrors use the plane list"),
        }
    }
}

impl Editor {
    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        preview: &mut crate::sketch::Preview,
        source: &Source,
        selected: Option<ModelKey>,
        running: bool,
        outcome: crate::sessions::Outcome<&str>,
    ) {
        let Some(form) = &mut self.form else { return };
        let mut cancel = false;
        let height = ui.ctx().content_rect().height() * 0.75;
        crate::form_window(ui, form.title())
            .default_width(340.)
            .max_height(height)
            .show(ui.ctx(), |ui| {
                ui.add_enabled_ui(!running, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(height * 0.65)
                        .show(ui, |ui| {
                            form.sources(ui, source, selected);
                            ui.separator();
                            if form.kind == Kind::Mirror {
                                form.mirror(ui, source);
                            } else {
                                form.placement(ui);
                            }
                        });
                    ui.horizontal(|ui| {
                        let edit =
                            matches!(form.target, Target::Edit { .. }).then(|| form.changes());
                        let changed = !matches!(&edit, Some(Ok(changes)) if changes.is_empty());
                        let button = match (&form.target, form.kind) {
                            (Target::Edit { .. }, _) => "Apply",
                            (_, Kind::Mirror) => "Add mirror",
                            _ => "Add pattern",
                        };
                        if ui
                            .add_enabled(self.can_apply && changed, egui::Button::new(button))
                            .clicked()
                        {
                            match edit.unwrap_or_else(|| form.changes()) {
                                Ok(changes) => {
                                    form.refusal = None;
                                    self.pending = Some(EditRequest {
                                        source: form.path.clone(),
                                        expected: form.version,
                                        changes,
                                        destination: PathBuf::new(),
                                    });
                                }
                                Err(error) => form.refusal = Some(error.to_string()),
                            }
                        }
                        cancel = ui.button("Cancel").clicked();
                    });
                });
                preview.draw(
                    ui,
                    form.changes()
                        .map(|changes| crate::sessions::preview::Request {
                            expected: form.version,
                            changes,
                        }),
                );
                egui::ScrollArea::vertical()
                    .id_salt("pattern messages")
                    .max_height(height * 0.2)
                    .show(ui, |ui| {
                        if let Some(reason) = &form.refusal {
                            ui.label(reason);
                        }
                        outcome.draw(ui, "");
                    });
            });
        if cancel {
            *self = Self::default();
        }
    }
}
