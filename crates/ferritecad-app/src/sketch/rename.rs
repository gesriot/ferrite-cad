// SPDX-License-Identifier: MIT
use super::{Editor, ExtrudeEditSource};
use crate::sessions::Outcome;
use ferritecad_document::{DocumentVersion, EditChange, ObjectPayload};
use ferritecad_jobs::EditRequest;
use ferritecad_types::ObjectId;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub(super) struct Form {
    source: PathBuf,
    expected: DocumentVersion,
    object: ObjectId,
    original: String,
    name: String,
    focus: bool,
    pub(super) enabled: bool,
    pub(super) pending: Option<EditRequest>,
}

impl Editor {
    pub(crate) fn begin_rename(
        &mut self,
        path: &Path,
        source: &ExtrudeEditSource,
        id: ObjectId,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        let Some(object) = source.objects.iter().find(|o| o.id == id) else {
            return false;
        };
        let name = match &object.payload {
            ObjectPayload::Parameter(p) => p.name.clone(),
            _ => object.name.clone().unwrap_or_default(),
        };
        self.rename = Some(Form {
            source: path.to_owned(),
            expected: source.version,
            object: id,
            original: name.clone(),
            name,
            focus: true,
            enabled: false,
            pending: None,
        });
        true
    }
}

impl Form {
    pub(super) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        outcome: Outcome<&str>,
    ) -> bool {
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.heading(crate::language::tr!(lang, "Rename"));
        let mut cancel = false;
        ui.add_enabled_ui(!running, |ui| {
            let input = egui::TextEdit::singleline(&mut self.name)
                .hint_text(crate::language::tr!(lang, "Name"))
                .show(ui);
            if self.focus {
                self.focus = false;
                input.response.request_focus();
                let mut state = input.state;
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(self.name.chars().count()),
                    )));
                state.store(ui.ctx(), input.response.id);
            }
            let changed = !self.name.trim().is_empty() && self.name != self.original;
            let submit =
                input.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                let ready = changed && self.enabled && ui.is_enabled();
                let apply = ui.add_enabled(
                    ready,
                    egui::Button::new(crate::language::tr!(lang, "Apply")),
                );
                cancel = ui.button(crate::language::tr!(lang, "Cancel")).clicked()
                    || (ui.is_enabled()
                        && ui.input_mut(|i| {
                            i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                        }));
                if ready && (apply.clicked() || submit) && !cancel {
                    self.pending = Some(EditRequest {
                        source: self.source.clone(),
                        destination: PathBuf::new(),
                        expected: self.expected,
                        changes: vec![EditChange::RenameObject {
                            object: self.object,
                            name: self.name.clone(),
                        }],
                    });
                }
            });
        });
        if !outcome.text.is_empty() {
            outcome.draw(ui, "");
        }
        cancel
    }
}
