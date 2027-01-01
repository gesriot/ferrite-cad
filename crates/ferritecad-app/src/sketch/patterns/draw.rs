// SPDX-License-Identifier: MIT
use super::*;
use crate::operation::{Action, Panel, message};

impl Number {
    pub(super) fn draw(&mut self, ui: &mut egui::Ui, label: &str, unit: &str) {
        ui.horizontal(|ui| {
            ui.label(format!("{label}{unit}"));
            ui.add(ferritecad_ui::number(egui::TextEdit::singleline(
                &mut self.text,
            )));
        });
    }
}

impl Form {
    fn title(&self, lang: ferritecad_ui::Language) -> &'static str {
        use crate::language::tr;
        match (&self.target, self.kind) {
            (Target::Add(_), Kind::Mirror) => tr!(lang, "Mirror"),
            (Target::Add(_), _) => tr!(lang, "Pattern"),
            (_, Kind::Mirror) => tr!(lang, "Edit Mirror"),
            (_, Kind::Linear) => tr!(lang, "Edit Pattern (Linear)"),
            (_, Kind::Along) => tr!(lang, "Edit Pattern (Along curve)"),
            (_, Kind::Circular) => tr!(lang, "Edit Pattern (Circular)"),
        }
    }

    /// Whether the feature can be a source of this pattern.
    pub(super) fn check(
        &self,
        source: &Source,
        id: ObjectId,
    ) -> std::result::Result<(), crate::language::Localized> {
        let find = |key| source.objects.iter().find(|o| o.id == key);
        if find(id).is_some_and(|o| o.suppressed) {
            return Err(crate::language::text!("Unsuppress the source feature first.").into());
        }
        ferritecad_document::Pattern::check_source(self.previous, id, |key| {
            find(key).map(|o| &o.payload)
        })
        .map_err(|error| {
            error
                .to_string()
                .replace(&id.to_string(), source.object_name(id))
                .into()
        })
    }

    fn sources(&mut self, ui: &mut egui::Ui, source: &Source, selected: Option<ModelKey>) {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.checkbox(&mut self.whole, tr!(lang, "Whole body"));
        ui.add_enabled_ui(!self.whole, |ui| {
            if ui.button(tr!(lang, "Add selected feature")).clicked() {
                self.refusal = match selected {
                    None => Some(tr!(lang, "select a feature in Model first").into()),
                    Some((id, ..)) if self.features.contains(&id) => {
                        Some(tr!(lang, "this feature is already a source").into())
                    }
                    Some((id, ..)) => match self.check(source, id) {
                        Ok(()) => {
                            self.features.push(id);
                            None
                        }
                        Err(reason) => Some(reason.as_str(lang).to_owned()),
                    },
                };
            }
            let mut remove = None;
            for (index, &id) in self.features.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.button(tr!(lang, "Remove feature")).clicked() {
                        remove = Some(index);
                    }
                    ui.label(source.object_name(id));
                });
            }
            if let Some(index) = remove {
                self.features.remove(index);
                self.refusal = None;
            }
        });
    }

    fn mirror(&mut self, ui: &mut egui::Ui, source: &Source) {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let name = |id| source.object_name(id);
        egui::ComboBox::from_label(tr!(lang, "Plane"))
            .selected_text(self.plane.map(name).unwrap_or(tr!(lang, "Select plane")))
            .show_ui(ui, |ui| {
                for object in &source.objects {
                    if matches!(object.payload, ObjectPayload::DatumPlane(_)) {
                        ui.push_id(object.id, |ui| {
                            crate::references::plane_choice(
                                ui,
                                &mut self.plane,
                                object.id,
                                name(object.id),
                            );
                        });
                    }
                }
            });
    }

    fn placement(&mut self, ui: &mut egui::Ui, source: &Source) {
        use crate::language::{text, tr};
        let lang = ferritecad_ui::Language::from_ui(ui);
        if matches!(self.target, Target::Add(_)) {
            ui.horizontal(|ui| {
                for (kind, label, axis) in [
                    (Kind::Linear, text!("Linear"), Vec3::X),
                    (Kind::Circular, text!("Circular"), Vec3::Z),
                    (Kind::Along, text!("Along curve"), Vec3::X),
                ] {
                    if ui
                        .selectable_value(&mut self.kind, kind, label.get(lang))
                        .changed()
                    {
                        self.direction = (kind != Kind::Along).then_some(axis);
                        self.axis = None;
                        if kind == Kind::Along
                            && self.guide.is_none()
                            && let Some(edge) = self.edge.clone()
                        {
                            self.use_edge(edge);
                        }
                    }
                }
            });
        }
        if self.kind == Kind::Along {
            return self.along_fields(ui, source);
        }
        if !source.axes.is_empty() {
            egui::ComboBox::from_id_salt("datum_axis")
                .selected_text(
                    self.axis
                        .map_or(tr!(lang, "Use datum axis…"), |id| source.object_name(id)),
                )
                .show_ui(ui, |ui| {
                    for &id in source.axes.keys() {
                        if !self.history.blocked(id)
                            && ui
                                .selectable_label(self.axis == Some(id), source.object_name(id))
                                .clicked()
                        {
                            self.axis = Some(id);
                            self.direction = None;
                        }
                    }
                });
        }
        if let Some(d) = self.direction
            && ![Vec3::X, Vec3::Y, Vec3::Z].contains(&d)
        {
            ui.label(format!(
                "{}: ({}, {}, {})",
                tr!(lang, "Saved"),
                d.x,
                d.y,
                d.z
            ));
        }
        ui.horizontal(|ui| {
            for (axis, label) in [(Vec3::X, "X"), (Vec3::Y, "Y"), (Vec3::Z, "Z")] {
                if ui
                    .selectable_label(self.direction == Some(axis), label)
                    .clicked()
                {
                    self.direction = Some(axis);
                    self.axis = None;
                }
            }
            if ui
                .selectable_label(
                    self.direction.is_none() && self.axis.is_none(),
                    tr!(lang, "Selected edge"),
                )
                .clicked()
            {
                self.direction = None;
                self.axis = None;
            }
        });
        if self.direction.is_none() && self.axis.is_none() {
            self.picker.begin_frame();
            for choice in self.picker.input(ui, crate::edge_selection::Kind::Edge) {
                match choice {
                    Ok(edge) => self.use_edge(edge),
                    Err(reason) => self.refusal = Some(reason),
                }
            }
            if let Some(edge) = &self.edge {
                self.picker.row(ui, edge, self.labels.describe(edge));
            }
        } else if self.kind == Kind::Circular && self.axis.is_none() {
            ui.label(match lang {
                ferritecad_ui::Language::English => {
                    format!("Axis point ({}) · numbers only", self.inputs.length())
                }
                ferritecad_ui::Language::Russian => {
                    format!("Точка оси ({}) · только числа", self.inputs.length())
                }
            });
            ui.horizontal(|ui| {
                for (label, field) in ["x", "y", "z"].into_iter().zip(&mut self.origin) {
                    ui.label(label);
                    ui.add(ferritecad_ui::number(
                        egui::TextEdit::singleline(field).desired_width(65.),
                    ));
                }
            });
        }
        ui.checkbox(&mut self.reversed, tr!(lang, "Reversed"));
        self.count.draw(ui, tr!(lang, "Count"), "");
        match self.kind {
            Kind::Linear => {
                let unit = format!(" ({})", self.inputs.length());
                self.spacing.draw(ui, tr!(lang, "Spacing"), &unit);
                ui.checkbox(&mut self.rows, tr!(lang, "Second direction"));
                if self.rows {
                    ui.horizontal(|ui| {
                        for (axis, label) in [
                            (Vec3::X, text!("Row X")),
                            (Vec3::Y, text!("Row Y")),
                            (Vec3::Z, text!("Row Z")),
                        ] {
                            ui.selectable_value(&mut self.row_axis, axis, label.get(lang));
                        }
                    });
                    if ![Vec3::X, Vec3::Y, Vec3::Z].contains(&self.row_axis) {
                        let v = self.row_axis;
                        ui.label(format!(
                            "{}: ({}, {}, {})",
                            tr!(lang, "Saved"),
                            v.x,
                            v.y,
                            v.z
                        ));
                    }
                    ui.checkbox(&mut self.row_reversed, tr!(lang, "Reverse rows"));
                    self.row_count.draw(ui, tr!(lang, "Rows"), "");
                    self.row_spacing.draw(ui, tr!(lang, "Row spacing"), &unit);
                }
            }
            Kind::Circular => self.angle.draw(
                ui,
                tr!(lang, "Angle"),
                &format!(" ({})", self.inputs.angle()),
            ),
            Kind::Along | Kind::Mirror => unreachable!("mirrors use the plane list"),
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
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let panel = Panel::fields(ui, form.title(lang), running, |ui| {
            if let Target::Edit { object, .. } = &form.target {
                ui.label(source.object_name(*object));
            }
            if form.kind != Kind::Mirror {
                form.picker.status(ui);
            }
            form.sources(ui, source, selected);
            ui.separator();
            if form.kind == Kind::Mirror {
                form.mirror(ui, source);
            } else {
                form.placement(ui, source);
            }
        });
        let changes = form.changes(lang);
        let changed = !matches!(&changes,Ok(c) if c.is_empty());
        let action = panel.finish(
            ui,
            preview,
            form.version,
            &changes,
            self.can_apply && changed && (form.whole || !form.features.is_empty()),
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
                            &form.inputs.units.error(error)
                        )
                        .as_ref()
                    ));
                }
                message(ui, problem, Some(&outcome));
            },
        );
        match action {
            Action::Apply => match changes {
                Ok(changes) => {
                    form.refusal = None;

                    self.pending = Some(EditRequest {
                        source: form.path.clone(),
                        expected: form.version,
                        changes,
                        destination: PathBuf::new(),
                    });
                }
                Err(error) => form.refusal = Some(form.inputs.units.error(&error)),
            },
            Action::Cancel => *self = Self::default(),
            Action::None => {}
        }
    }
}
