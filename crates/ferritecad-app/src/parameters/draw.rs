// SPDX-License-Identifier: MIT
use ferritecad_document::ObjectPayload;
use ferritecad_ui::{ModelAction, ModelNavigation};

use super::{Draft, EditChange, Editor, Field, ObjectId, Request, Source, parameter, words};
use crate::commands::{self, Availability, Command};

impl Editor {
    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        source: &Source,
        tab: u64,
        navigation: &mut ModelNavigation,
        available: Availability,
        chosen: &mut commands::Chosen,
    ) {
        self.document_arrived(Some(source));
        let Some(draft) = &mut self.draft else { return };
        draft.select(navigation.selected, source);
        let can_apply = draft.can_apply(available, source).is_ok();
        let mut close = false;
        let height = ui.ctx().content_rect().height() * 0.75;
        crate::form_window(ui, "Parameters")
            .default_width(if source.sizes.is_some() { 690. } else { 440. })
            .max_height(height)
            .show(ui.ctx(), |ui| {
                if source.sizes.is_some() {
                    ui.set_min_width((ui.ctx().content_rect().width() - 48.).clamp(0., 660.));
                }
                if ui
                    .add_enabled(
                        draft.pending.is_none() && !self.sizes.dirty(source),
                        egui::Button::new("Close"),
                    )
                    .clicked()
                {
                    close = true;
                }
                egui::ScrollArea::vertical()
                    .id_salt("parameter fields")
                    .max_height((height - 48.).max(0.))
                    .show(ui, |ui| {
                        ui.add_enabled_ui(can_apply, |ui| {
                            if let Some(action) = self.sizes.draw(ui, source, tab) {
                                chosen.parameter = Some(action);
                            }
                        });
                        draft.error(ui, Field::Sizes);
                        if self.sizes.files.active() {
                            return;
                        }
                        ui.separator();
                        draft.table(ui, source, navigation);
                        // A table click is a tree selection, visible to the fields in this frame.
                        draft.select(navigation.selected, source);
                        if let Some(row) = navigation.selected
                            && parameter(source, row.0).is_some()
                        {
                            let offers: Vec<_> = commands::offers_in(
                                source,
                                row,
                                available,
                                ferritecad_ui::Language::from_ui(ui),
                            )
                            .into_iter()
                            .filter(|offer| {
                                matches!(
                                    offer.command,
                                    Command::Delete | Command::DeleteWithDependents
                                )
                            })
                            .collect();
                            if let Some(edit) = ferritecad_ui::model_commands(ui, &offers) {
                                chosen.model = Some(ModelAction {
                                    tab,
                                    epoch: navigation.epoch,
                                    row,
                                    edit,
                                });
                            }
                        }
                        ui.add_enabled_ui(can_apply && !self.sizes.dirty(source), |ui| {
                            if let Some(request) = draft.fields(ui, source) {
                                chosen.parameter = Some(request);
                            }
                        });
                    });
            });
        if close {
            self.draft = None;
        }
    }
}

impl Draft {
    fn table(&self, ui: &mut egui::Ui, source: &Source, navigation: &mut ModelNavigation) {
        let mut rows: Vec<_> = source
            .objects
            .iter()
            .filter_map(|object| {
                if let ObjectPayload::Parameter(parameter) = &object.payload {
                    Some((object.id, parameter))
                } else {
                    None
                }
            })
            .collect();
        rows.sort_by(|(_, a), (_, b)| a.name.as_bytes().cmp(b.name.as_bytes()));
        egui::ScrollArea::vertical()
            .id_salt("parameter rows")
            .max_height(144.)
            .show(ui, |ui| {
                egui::Grid::new("parameters")
                    .striped(true)
                    .max_col_width(180.)
                    .show(ui, |ui| {
                        for label in ["Name", "Expression", "Value", "Consumers"] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        for (id, parameter) in rows {
                            if ui
                                .selectable_label(self.selected == Some(id), &parameter.name)
                                .clicked()
                                && let Some(row) =
                                    source.model_tree.rows.iter().find(|r| r.id.0 == id)
                            {
                                navigation.picture = false;
                                commands::select_row(source, navigation, row.id);
                            }
                            ui.label(crate::quantity::parameter_text(
                                &parameter.expression,
                                crate::quantity::unit(source.sketch_units, parameter.dimension),
                            ));
                            ui.label(
                                source
                                    .unbuilt_statuses
                                    .iter()
                                    .find(|(object, _)| *object == id)
                                    .map(|(_, reason)| reason.clone())
                                    .unwrap_or_else(|| {
                                        words::value(
                                            source.sketch_units,
                                            parameter.expression.value(),
                                            parameter.dimension,
                                        )
                                    }),
                            );
                            match &source.parameter_consumers {
                                Ok(consumers) => {
                                    let count = consumers
                                        .iter()
                                        .filter(|c| c.parameter == id)
                                        .map(|c| c.object)
                                        .collect::<std::collections::BTreeSet<_>>()
                                        .len();
                                    ui.label(count.to_string());
                                }
                                Err(reason) => {
                                    ui.label("Unavailable").on_hover_text(reason);
                                }
                            }
                            ui.end_row();
                        }
                    });
            });
    }

    fn fields(&mut self, ui: &mut egui::Ui, source: &Source) -> Option<Request> {
        let mut submitted = None;
        if let Some(id) = self.selected {
            if let Some(saved) = parameter(source, id) {
                ui.separator();
                self.consumers(ui, source, id);
                if let Some(table) = &source.sizes {
                    if table.column(id).is_some() {
                        ui.strong(format!(
                            "Editing the expression changes size {} only.",
                            table.active
                        ));
                    } else {
                        ui.label("This parameter is shared by all sizes.");
                    }
                }
                ui.label("Parameter name");
                ui.text_edit_singleline(&mut self.name);
                if ui
                    .add_enabled(self.name != saved.name, egui::Button::new("Rename"))
                    .clicked()
                {
                    submitted = Some((
                        Field::Name(id),
                        EditChange::RenameParameter {
                            object: id,
                            name: self.name.clone(),
                        },
                    ));
                }
                self.error(ui, Field::Name(id));
                let unit = crate::quantity::unit(source.sketch_units, saved.dimension);
                ui.horizontal(|ui| {
                    ui.label("Parameter expression");
                    if !unit.symbol().is_empty() {
                        ui.label(format!("({unit})"));
                    }
                });
                ui.add(ferritecad_ui::number(egui::TextEdit::singleline(
                    &mut self.text,
                )));
                if ui
                    .add_enabled(
                        self.text != crate::quantity::parameter_text(&saved.expression, unit),
                        egui::Button::new("Apply parameter"),
                    )
                    .clicked()
                {
                    submitted = Some((
                        Field::Text(id),
                        EditChange::SetParameter {
                            object: id,
                            expression: crate::quantity::source(&self.text, unit),
                        },
                    ));
                }
                self.error(ui, Field::Text(id));
            } else {
                ui.separator();
                ui.heading("Values");
                let status = source
                    .unbuilt_statuses
                    .iter()
                    .find(|(object, _)| *object == id)
                    .map(|(_, status)| status);
                if let Some(status) = status {
                    ui.label(status);
                }
                if self.slots.is_empty() {
                    ui.label("The selected object has no value slots.");
                }
                for index in 0..self.slots.len() {
                    let (slot, text) = &mut self.slots[index];
                    let Some(saved) = source.expression_slot(id, *slot) else {
                        continue;
                    };
                    let field = Field::Slot(id, *slot);
                    ui.push_id((id, index), |ui| {
                        let unit = crate::quantity::unit(source.sketch_units, saved.dimension);
                        ui.horizontal(|ui| {
                            ui.label(words::slot(source, id, *slot));
                            if !unit.symbol().is_empty() {
                                ui.label(format!("({unit})"));
                            }
                        });
                        if status.is_none() {
                            ui.label(words::value(
                                source.sketch_units,
                                saved.expression.value(),
                                saved.dimension,
                            ));
                        }
                        ui.add(ferritecad_ui::number(egui::TextEdit::singleline(text)));
                        if ui
                            .add_enabled(
                                *text != crate::quantity::parameter_text(&saved.expression, unit),
                                egui::Button::new("Apply value"),
                            )
                            .clicked()
                        {
                            submitted = Some((
                                field,
                                EditChange::SetExpressionText {
                                    object: id,
                                    slot: *slot,
                                    source: crate::quantity::source(text, unit),
                                },
                            ));
                        }
                    });
                    self.error(ui, field);
                }
            }
        } else {
            ui.label("Choose a parameter or another object in Model to edit its values.");
        }
        ui.separator();
        ui.heading("Add parameter");
        ui.label("New name");
        ui.text_edit_singleline(&mut self.add_name);
        ui.horizontal(|ui| {
            for (dimension, label) in [
                (super::Dimension::Length, "Length"),
                (super::Dimension::Angle, "Angle"),
                (super::Dimension::Scalar, "Scalar"),
            ] {
                ui.radio_value(&mut self.dimension, dimension, label);
            }
        });
        let unit = crate::quantity::unit(source.sketch_units, self.dimension);
        ui.horizontal(|ui| {
            ui.label("New expression");
            if !unit.symbol().is_empty() {
                ui.label(format!("({unit})"));
            }
        });
        ui.add(ferritecad_ui::number(egui::TextEdit::singleline(
            &mut self.add_text,
        )));
        if ui.button("Add parameter").clicked() {
            submitted = Some((
                Field::Add,
                EditChange::AddParameter {
                    object: ObjectId::new(),
                    name: self.add_name.clone(),
                    dimension: self.dimension,
                    expression: crate::quantity::source(&self.add_text, unit),
                },
            ));
        }
        self.error(ui, Field::Add);
        submitted.map(|(field, change)| Request {
            expected: source.version,
            field,
            change,
        })
    }

    fn error(&self, ui: &mut egui::Ui, field: Field) {
        if let Some((failed, reason)) = &self.refusal
            && *failed == field
        {
            ui.colored_label(ui.visuals().error_fg_color, &reason.text);
            reason.disclosure(ui);
        }
    }

    fn consumers(&self, ui: &mut egui::Ui, source: &Source, id: ObjectId) {
        ui.label("Consumers");
        match &source.parameter_consumers {
            Ok(consumers) => {
                for consumer in consumers.iter().filter(|consumer| consumer.parameter == id) {
                    if let Some(object) = source.objects.iter().find(|o| o.id == consumer.object) {
                        let slot = consumer
                            .slot
                            .map(|s| words::slot(source, object.id, s))
                            .unwrap_or_else(|| "Parameter expression".into());
                        ui.label(format!(
                            "{} · {} · {slot}",
                            source.object_name(object.id),
                            object
                                .payload
                                .kind()
                                .map(|k| k.label())
                                .unwrap_or("Unknown object"),
                        ));
                    }
                }
            }
            Err(reason) => {
                ui.label(reason);
            }
        }
    }
}
