// SPDX-License-Identifier: MIT
//! A tab owns the ordered body picks. The accepted document owns their names
//! and the history in which a saved Combine lives.
mod consumers;
mod paint;
#[cfg(test)]
pub(crate) mod tests;
use crate::{
    feature_input::Target,
    operation::{Action, Panel, message},
    sketch_facts::Source,
};
pub(crate) use consumers::Consumers;
use egui::{Color32, RichText};
use ferritecad_document::{
    Combine, DocumentVersion, EditChange, FeatureAddition, ObjectPayload, SolidOperation,
};
use ferritecad_jobs::EditRequest;
use ferritecad_types::{CadError, ImportedSourceId, ObjectId, Result};
use std::path::{Path, PathBuf};

const TARGET: Color32 = Color32::from_rgb(32, 186, 255);
const TOOL: Color32 = Color32::from_rgb(255, 166, 43);

#[derive(Debug, Default)]
pub(crate) struct Editor {
    form: Option<Box<Form>>,
    pub(crate) pending: Option<EditRequest>,
    pub(crate) can_apply: bool,
    pub(crate) blocked: Option<String>,
}

#[derive(Debug)]
struct Choice {
    id: ObjectId,
    import: Option<ImportedSourceId>,
    empty: bool,
}

#[derive(Debug)]
struct Form {
    path: PathBuf,
    version: DocumentVersion,
    names: ferritecad_document::ObjectLabels,
    choices: Vec<Choice>,
    definitions: Vec<Option<ObjectId>>,
    object: ObjectId,
    name: String,
    saved: Option<(Target, Combine)>,
    body: Option<ObjectId>,
    tools: Vec<ObjectId>,
    operation: SolidOperation,
    keep_tools: bool,
    picking_target: bool,
    lang: ferritecad_ui::Language,
    problem: Option<String>,
    hot: Option<ObjectId>,
}

impl Editor {
    pub(crate) fn active(&self) -> bool {
        self.form.is_some()
    }
    pub(crate) fn target(&self) -> Option<Target> {
        Some(self.form.as_ref()?.saved.as_ref()?.0)
    }

    pub(crate) fn begin(
        &mut self,
        path: &Path,
        source: &Source,
        body: Option<ObjectId>,
        lang: ferritecad_ui::Language,
    ) -> bool {
        if self.active() {
            return false;
        }
        let choices: Vec<_> = source
            .objects
            .iter()
            .filter_map(|o| {
                let (import, empty) = match &o.payload {
                    ObjectPayload::Body(b) => (None, b.shown_feature().is_none()),
                    ObjectPayload::ImportedStep(s) => (Some(s.source), false),
                    _ => return None,
                };
                Some(Choice {
                    id: o.id,
                    import,
                    empty,
                })
            })
            .collect();
        let body = body.filter(|id| {
            choices
                .iter()
                .any(|c| c.id == *id && c.import.is_none() && !c.empty)
        });
        self.form = Some(Box::new(Form {
            path: path.into(),
            version: source.version,
            names: source.model_tree.labels.clone(),
            choices,
            definitions: vec![],
            object: ObjectId::new(),
            name: crate::object_names::next(&source.objects, "Combine", lang),
            saved: None,
            body,
            tools: vec![],
            operation: SolidOperation::Add,
            keep_tools: false,
            picking_target: body.is_none(),
            lang,
            problem: None,
            hot: None,
        }));
        true
    }

    pub(crate) fn edit(
        &mut self,
        path: &Path,
        source: &Source,
        id: ObjectId,
        lang: ferritecad_ui::Language,
    ) -> bool {
        let Some(ObjectPayload::Combine(c)) = source
            .objects
            .iter()
            .find(|o| o.id == id)
            .map(|o| &o.payload)
        else {
            return false;
        };
        let Some(body) = source.body_of(id) else {
            return false;
        };
        if !self.begin(path, source, Some(body), lang) {
            return false;
        }
        let form = self.form.as_mut().expect("just opened");
        form.object = id;
        form.name = source.object_name(id).into();
        form.saved = Some((Target::new(source, body, id), c.clone()));
        form.tools.clone_from(&c.tools);
        form.operation = c.operation;
        form.keep_tools = c.keep_tools;
        self.blocked =
            Some(crate::language::tr!(lang, "Preparing the model before this feature…").into());
        true
    }

    pub(crate) fn hover(&mut self, id: Option<ObjectId>) {
        if let Some(form) = &mut self.form
            && id.is_some()
        {
            form.hot = id;
        }
    }

    pub(crate) fn choose(&mut self, id: ObjectId) {
        if self.blocked.is_none()
            && let Some(form) = &mut self.form
        {
            form.choose(id);
        }
    }

    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        outcome: crate::sessions::Outcome<&str>,
        preview: &mut crate::sketch::Preview,
    ) {
        let Some(form) = &mut self.form else { return };
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        form.lang = lang;
        let title = if form.saved.is_some() {
            match lang {
                ferritecad_ui::Language::English => format!("Edit Combine · {}", form.name),
                ferritecad_ui::Language::Russian => {
                    format!("Правка булевой операции · {}", form.name)
                }
            }
        } else {
            crate::language::phrases::object_prefix(lang, "Combine").into()
        };
        let panel = Panel::fields(ui, &title, running, |ui| {
            ui.add_enabled_ui(self.blocked.is_none(), |ui| form.fields(ui));
        });
        let changes = if let Some(reason) = &self.blocked {
            Err(CadError::input(reason.clone()))
        } else {
            form.changes()
        };
        let enabled = self.can_apply && matches!(&changes,Ok(c) if !c.is_empty());
        let action = panel.finish(ui, preview, form.version, &changes, enabled, |ui| {
            if form.problem.is_none() {
                match &changes {
                    Ok(c) if c.is_empty() => {
                        ui.small(tr!(lang, "The form matches the saved Combine."));
                    }
                    Err(e) => {
                        if let Some(reason) = &self.blocked {
                            ui.label(crate::language::messages::diagnostic(lang, reason).as_ref());
                        } else if form.body.is_some() {
                            ui.label(crate::language::messages::error(
                                ferritecad_ui::Language::from_ui(ui),
                                e,
                            ));
                        }
                    }
                    _ => {}
                }
            }
            message(ui, form.problem.as_deref(), Some(&outcome));
        });
        match action {
            Action::Apply => {
                self.pending = Some(EditRequest {
                    source: form.path.clone(),
                    destination: PathBuf::new(),
                    expected: form.version,
                    changes: changes.expect("enabled"),
                })
            }
            Action::Cancel => *self = Self::default(),
            Action::None => {}
        }
    }
}

impl Form {
    fn refusal(&self, c: &Choice) -> Option<String> {
        use crate::language::tr;
        let lang = self.lang;
        let tool = self.names.get(c.id);
        if self.picking_target {
            return if c.import.is_some() || c.empty {
                Some(tr!(lang, "Select a native Body with a solid as the target.").into())
            } else {
                None
            };
        }
        let body = self.body?;
        let target = self.names.get(body);
        let text = match lang {
            ferritecad_ui::Language::English => {
                let reason = if c.id == body {
                    "cannot use itself as a tool"
                } else if c.empty {
                    "cannot use an empty Body"
                } else if c.import.is_some() {
                    "cannot use an imported STEP object directly, select a native Body"
                } else {
                    return None;
                };
                format!("Combine on ‘{target}’ with ‘{tool}’ {reason}")
            }
            ferritecad_ui::Language::Russian => {
                let reason = if c.id == body {
                    "нельзя использовать тело как собственный инструмент"
                } else if c.empty {
                    "нельзя использовать пустое тело"
                } else if c.import.is_some() {
                    "нельзя использовать импортированный объект STEP напрямую, выберите собственное тело"
                } else {
                    return None;
                };
                format!("Булева операция на «{target}» с «{tool}»: {reason}")
            }
        };
        Some(if lang == ferritecad_ui::Language::English {
            CadError::input(text).to_string()
        } else {
            text
        })
    }

    fn choose(&mut self, id: ObjectId) {
        let Some(choice) = self.choices.iter().find(|c| c.id == id) else {
            return;
        };
        self.problem = self.refusal(choice);
        if self.problem.is_some() {
            return;
        }
        if self.picking_target {
            self.body = Some(id);
            self.tools.retain(|&t| t != id);
            self.picking_target = false;
        } else if let Some(i) = self.tools.iter().position(|&t| t == id) {
            self.tools.remove(i);
        } else {
            self.tools.push(id);
        }
    }

    fn fields(&mut self, ui: &mut egui::Ui) {
        use crate::language::{text, tr};
        let lang = ferritecad_ui::Language::from_ui(ui);
        self.lang = lang;
        let target_ink = ui.visuals().hyperlink_color;
        let tool_ink = ui.visuals().warn_fg_color;
        let label = format!(
            "{} · {}",
            tr!(lang, "Target"),
            self.body
                .map_or(tr!(lang, "Select a body"), |id| self.names.get(id))
        );
        let text = RichText::new(label).color(target_ink).strong();
        let target = if self.saved.is_some() {
            ui.label(text)
        } else {
            ui.selectable_label(self.picking_target, text)
        };
        if target.hovered() {
            self.hot = self.body;
        }
        if target.clicked() {
            self.picking_target = true;
            self.problem = None;
        }
        if ui
            .selectable_label(
                !self.picking_target,
                RichText::new(format!("{} ({})", tr!(lang, "Tools"), self.tools.len()))
                    .color(tool_ink)
                    .strong(),
            )
            .clicked()
            && self.body.is_some()
        {
            self.picking_target = false;
            self.problem = None;
        }
        let mut clicked = None;
        for (index, &id) in self.tools.iter().enumerate() {
            let row = ui.button(
                RichText::new(format!("{} · {}  ×", index + 1, self.names.get(id))).color(tool_ink),
            );
            if row.hovered() {
                self.hot = Some(id);
            }
            if row.clicked() {
                self.picking_target = false;
                clicked = Some(id);
            }
        }
        ui.separator();
        let old = (self.operation, self.keep_tools);
        ui.horizontal_wrapped(|ui| {
            for (op, label) in [
                (SolidOperation::Add, text!("Add")),
                (SolidOperation::Cut, text!("Cut")),
                (SolidOperation::Intersect, text!("Intersect")),
            ] {
                ui.selectable_value(&mut self.operation, op, label.get(lang));
            }
        });
        ui.checkbox(&mut self.keep_tools, tr!(lang, "Keep tools"));
        if old != (self.operation, self.keep_tools) {
            self.problem = None;
        }
        ui.separator();
        ui.small(if self.picking_target {
            tr!(lang, "Pick a target in the view, tree or list.")
        } else {
            tr!(
                lang,
                "Click a tool in the view, tree or list to add or remove it."
            )
        });
        for choice in &self.choices {
            let id = choice.id;
            let label = RichText::new(self.names.get(id));
            let tool = self.tools.contains(&id);
            let label = if Some(id) == self.body {
                label.color(target_ink)
            } else if tool {
                label.color(tool_ink)
            } else {
                label
            };
            let refusal = self.refusal(choice);
            let row = ui.add_enabled(
                refusal.is_none(),
                egui::Button::selectable(
                    if self.picking_target {
                        Some(id) == self.body
                    } else {
                        tool
                    },
                    label,
                ),
            );
            if row.contains_pointer() {
                self.hot = Some(id);
            }
            if row.clicked() {
                clicked = Some(id);
            }
            if let Some(reason) = refusal {
                if row.contains_pointer() && ui.input(|i| i.pointer.primary_clicked()) {
                    self.problem = Some(reason.clone());
                }
                row.on_disabled_hover_text(reason);
            }
        }
        if let Some(id) = clicked {
            self.choose(id);
        }
    }

    fn changes(&self) -> Result<Vec<EditChange>> {
        let body = self.body.ok_or_else(|| {
            CadError::input(crate::language::tr!(self.lang, "Select a target Body."))
        })?;
        if self.tools.is_empty() {
            let name = self.names.get(body);
            return Err(CadError::input(match self.lang {
                ferritecad_ui::Language::English => {
                    format!("Combine on ‘{name}’ needs at least one tool Body")
                }
                ferritecad_ui::Language::Russian => {
                    format!("Для булевой операции на «{name}» нужно хотя бы одно тело-инструмент")
                }
            }));
        }
        let object = self.object;
        let operation = self.operation;
        let keep_tools = self.keep_tools;
        let mut changes = vec![];
        if let Some((_, saved)) = &self.saved {
            if saved.tools != self.tools {
                changes.push(EditChange::SetCombineTools {
                    object,
                    tools: self.tools.clone(),
                });
            }
            if saved.operation != operation {
                changes.push(EditChange::SetOperation { object, operation });
            }
            if saved.keep_tools != keep_tools {
                changes.push(EditChange::SetKeepTools { object, keep_tools });
            }
        } else {
            changes.push(EditChange::AddFeature {
                object,
                body,
                name: Some(self.name.clone()),
                feature: FeatureAddition::Combine {
                    tools: self.tools.clone(),
                    operation,
                    keep_tools,
                },
            });
        }
        Ok(changes)
    }
}
