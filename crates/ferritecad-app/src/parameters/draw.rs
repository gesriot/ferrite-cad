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
        let lang = ferritecad_ui::Language::from_ui(ui);
        let can_apply = draft.can_apply(available, source, lang).is_ok();
        let mut close = false;
        let height = ui.ctx().content_rect().height() * 0.75;
        crate::form_window(
            ui,
            ferritecad_ui::Text::new("Parameters", "Параметры").get(lang),
        )
        .default_width(if source.sizes.is_some() { 690. } else { 440. })
        .max_height(height)
        .show(ui.ctx(), |ui| {
            if source.sizes.is_some() {
                ui.set_min_width((ui.ctx().content_rect().width() - 48.).clamp(0., 660.));
            }
            if ui
                .add_enabled(
                    draft.pending.is_none() && !self.sizes.dirty(source),
                    egui::Button::new(crate::language::tr!(lang, "Close")),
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
                        let offers: Vec<_> = commands::offers(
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
        let lang = ferritecad_ui::Language::from_ui(ui);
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
                        for label in [
                            crate::language::tr!(lang, "Name"),
                            ferritecad_ui::Text::new("Expression", "Выражение").get(lang),
                            ferritecad_ui::Text::new("Value", "Значение").get(lang),
                            crate::language::tr!(lang, "Consumers"),
                        ] {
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
                                            lang,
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
                                    ui.label(crate::language::tr!(lang, "Unavailable"))
                                        .on_hover_text(
                                            crate::language::messages::diagnostic(lang, reason)
                                                .as_ref(),
                                        );
                                }
                            }
                            ui.end_row();
                        }
                    });
            });
    }

    fn fields(&mut self, ui: &mut egui::Ui, source: &Source) -> Option<Request> {
        let lang = ferritecad_ui::Language::from_ui(ui);
        let mut submitted = None;
        if let Some(id) = self.selected {
            if let Some(saved) = parameter(source, id) {
                ui.separator();
                self.consumers(ui, source, id);
                if let Some(table) = &source.sizes {
                    if table.column(id).is_some() {
                        let note = match lang {
                            ferritecad_ui::Language::English => format!(
                                "Editing the expression changes size {} only.",
                                table.active
                            ),
                            ferritecad_ui::Language::Russian => {
                                format!("Правка выражения меняет только размер «{}».", table.active)
                            }
                        };
                        ui.strong(note);
                    } else {
                        ui.label(crate::language::tr!(
                            lang,
                            "This parameter is shared by all sizes."
                        ));
                    }
                }
                ui.label(crate::language::tr!(lang, "Parameter name"));
                ui.text_edit_singleline(&mut self.name);
                if ui
                    .add_enabled(
                        self.name != saved.name,
                        egui::Button::new(
                            ferritecad_ui::Text::new("Rename", "Переименовать").get(lang),
                        ),
                    )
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
                    ui.label(crate::language::tr!(lang, "Parameter expression"));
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
                        egui::Button::new(
                            ferritecad_ui::Text::new("Apply parameter", "Применить параметр")
                                .get(lang),
                        ),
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
                ui.heading(crate::language::tr!(lang, "Values"));
                let status = source
                    .unbuilt_statuses
                    .iter()
                    .find(|(object, _)| *object == id)
                    .map(|(_, status)| status);
                if let Some(status) = status {
                    ui.label(status);
                }
                if self.slots.is_empty() {
                    ui.label(crate::language::tr!(
                        lang,
                        "The selected object has no value slots."
                    ));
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
                            ui.label(words::slot(source, id, *slot, lang));
                            if !unit.symbol().is_empty() {
                                ui.label(format!("({unit})"));
                            }
                        });
                        if status.is_none() {
                            ui.label(words::value(
                                source.sketch_units,
                                saved.expression.value(),
                                saved.dimension,
                                lang,
                            ));
                        }
                        ui.add(ferritecad_ui::number(egui::TextEdit::singleline(text)));
                        if ui
                            .add_enabled(
                                *text != crate::quantity::parameter_text(&saved.expression, unit),
                                egui::Button::new(
                                    ferritecad_ui::Text::new("Apply value", "Применить значение")
                                        .get(lang),
                                ),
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
            ui.label(crate::language::tr!(
                lang,
                "Choose a parameter or another object in Model to edit its values."
            ));
        }
        ui.separator();
        ui.heading(crate::language::tr!(lang, "Add parameter"));
        ui.label(crate::language::tr!(lang, "New name"));
        ui.text_edit_singleline(&mut self.add_name);
        ui.horizontal(|ui| {
            for (dimension, label) in [
                (
                    super::Dimension::Length,
                    crate::language::tr!(lang, "Length"),
                ),
                (super::Dimension::Angle, crate::language::tr!(lang, "Angle")),
                (
                    super::Dimension::Scalar,
                    ferritecad_ui::Text::new("Scalar", "Число").get(lang),
                ),
            ] {
                ui.radio_value(&mut self.dimension, dimension, label);
            }
        });
        let unit = crate::quantity::unit(source.sketch_units, self.dimension);
        ui.horizontal(|ui| {
            ui.label(crate::language::tr!(lang, "New expression"));
            if !unit.symbol().is_empty() {
                ui.label(format!("({unit})"));
            }
        });
        ui.add(ferritecad_ui::number(egui::TextEdit::singleline(
            &mut self.add_text,
        )));
        if ui
            .button(crate::language::tr!(lang, "Add parameter"))
            .clicked()
        {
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
            ui.colored_label(
                ui.visuals().error_fg_color,
                crate::language::messages::diagnostic(
                    ferritecad_ui::Language::from_ui(ui),
                    &reason.text,
                )
                .as_ref(),
            );
            reason.disclosure(ui);
        }
    }

    fn consumers(&self, ui: &mut egui::Ui, source: &Source, id: ObjectId) {
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.label(crate::language::tr!(lang, "Consumers"));
        match &source.parameter_consumers {
            Ok(consumers) => {
                for consumer in consumers.iter().filter(|consumer| consumer.parameter == id) {
                    if let Some(object) = source.objects.iter().find(|o| o.id == consumer.object) {
                        let slot = consumer
                            .slot
                            .map(|s| words::slot(source, object.id, s, lang))
                            .unwrap_or_else(|| {
                                crate::language::tr!(lang, "Parameter expression").into()
                            });
                        let kind = object.payload.kind().map_or_else(
                            || {
                                ferritecad_ui::Text::new("Unknown object", "Неизвестный объект")
                                    .get(lang)
                            },
                            |k| ferritecad_ui::i18n::model_kind(k.label(), lang),
                        );
                        ui.label(format!(
                            "{} · {kind} · {slot}",
                            source.object_name(object.id),
                        ));
                    }
                }
            }
            Err(reason) => {
                ui.label(
                    crate::language::messages::diagnostic(
                        ferritecad_ui::Language::from_ui(ui),
                        reason,
                    )
                    .as_ref(),
                );
            }
        }
    }
}
