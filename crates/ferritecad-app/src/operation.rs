// SPDX-License-Identifier: MIT
//! All operation forms share the active tab's Actions panel.

use crate::{sessions::Outcome, sketch::Preview};
use egui::{Key, Modifiers, Ui};
use ferritecad_document::{DocumentVersion, EditChange};
use ferritecad_types::Result;

#[derive(Default, PartialEq)]
pub(crate) enum Action {
    #[default]
    None,
    Apply,
    Cancel,
}

pub(crate) struct Panel {
    shortcut: Action,
    running: bool,
}

impl Panel {
    pub(crate) fn fields(
        ui: &mut Ui,
        title: &str,
        running: bool,
        draw: impl FnOnce(&mut Ui),
    ) -> Self {
        ui.heading(title);
        ui.separator();
        // Read the key before a single-line editor consumes Enter. A popup
        // owns its keys until the user has finished choosing a value.
        let shortcut = if !running && ui.is_enabled() && !egui::Popup::is_any_open(ui.ctx()) {
            // Focused controls handle Enter themselves, including the toolbar.
            let submit = !ui.ctx().egui_wants_keyboard_input() || ui.ctx().text_edit_focused();
            ui.input_mut(|i| {
                if i.consume_key(Modifiers::NONE, Key::Escape) {
                    Action::Cancel
                } else if submit && i.consume_key(Modifiers::NONE, Key::Enter) {
                    Action::Apply
                } else {
                    Action::None
                }
            })
        } else {
            Action::None
        };
        let size = ui.available_size();
        egui::ScrollArea::vertical()
            .id_salt(("operation fields", title))
            .max_height((size.y - 172.).max(48.))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_max_width((size.x - 16.).max(32.));
                ui.spacing_mut().text_edit_width = (ui.available_width() - 110.).clamp(56., 140.);
                ui.add_enabled_ui(!running, draw);
            });
        Self { shortcut, running }
    }

    pub(crate) fn finish(
        self,
        ui: &mut Ui,
        preview: &mut Preview,
        expected: DocumentVersion,
        changes: &Result<Vec<EditChange>>,
        enabled: bool,
        message: impl FnOnce(&mut Ui),
    ) -> Action {
        ui.separator();
        preview.checkbox(ui);
        egui::ScrollArea::vertical()
            .id_salt("operation status")
            .max_height((ui.available_height() - 38.).clamp(38., 96.))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if self.running {
                    ui.label("Working…");
                } else {
                    preview.show(ui, expected, changes);
                    message(ui);
                }
            });
        let mut action = self.shortcut;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.running && enabled, egui::Button::new("Apply"))
                .clicked()
            {
                action = Action::Apply;
            }
            if ui
                .add_enabled(!self.running, egui::Button::new("Cancel"))
                .clicked()
            {
                action = Action::Cancel;
            }
        });
        if action == Action::Apply && !enabled {
            Action::None
        } else {
            action
        }
    }
}

pub(crate) fn message(
    ui: &mut Ui,
    refusal: Option<&str>,
    outcome: Option<&Outcome<impl AsRef<str>>>,
) {
    if let Some(reason) = refusal {
        ui.colored_label(ui.visuals().error_fg_color, reason);
    }
    if let Some(outcome) = outcome
        && !outcome.text.as_ref().is_empty()
    {
        outcome.draw(ui, "");
    }
}
