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

pub(crate) fn leave_field(ctx: &egui::Context) {
    if ctx.text_edit_focused() {
        ctx.memory_mut(|m| m.stop_text_input());
        ctx.request_repaint();
    }
}

fn focus_id(ui: &Ui) -> egui::Id {
    egui::Id::new(("first operation number", ui.layer_id()))
}

pub(crate) fn focus_first(ui: &Ui, focus: bool) {
    let key = focus_id(ui);
    ui.data_mut(|d| d.insert_temp(key, focus));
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
        let shortcuts = !running
            && ui.is_enabled()
            && !egui::Popup::is_any_open(ui.ctx())
            && !crate::ribbon::keys::open(ui.ctx());
        let cancel = shortcuts && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        // Read the event before TextEdit consumes it. Validate the *new* text
        // below, including characters delivered alongside Enter.
        let enter = shortcuts
            && ui.input(|i| {
                i.events.iter().any(|event| {
                    matches!(event, egui::Event::Key {
                        key: Key::Enter, pressed: true, repeat: false, modifiers, ..
                    } if modifiers.is_none())
                })
            });
        let mut submitted = false;
        let size = ui.available_size();
        egui::ScrollArea::vertical()
            .id_salt(("operation fields", title))
            .max_height((size.y - 172.).max(48.))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_max_width((size.x - 16.).max(32.));
                ui.spacing_mut().text_edit_width = (ui.available_width() - 110.).clamp(60., 140.);
                let key = focus_id(ui);
                let focus = ui.data_mut(|d| d.remove_temp::<bool>(key)).unwrap_or(false);
                ui.add_enabled_ui(!running, |ui| {
                    submitted = ferritecad_ui::number_group(ui, focus && !cancel, draw);
                });
                if ui.ctx().text_edit_focused()
                    && let Some(id) = ui.memory(|m| m.focused())
                    && let Some(field) = ui.ctx().read_response(id)
                    && field.layer_id == ui.layer_id()
                    && ui.clip_rect().intersects(field.rect)
                {
                    ui.painter().rect_stroke(
                        field.rect.expand(1.),
                        3.,
                        egui::Stroke::new(3., egui::Color32::from_rgb(255, 185, 52)),
                        egui::StrokeKind::Outside,
                    );
                }
            });
        let shortcut = if cancel {
            Action::Cancel
        } else if enter && submitted {
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            Action::Apply
        } else {
            Action::None
        };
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
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.separator();
        preview.checkbox(ui);
        egui::ScrollArea::vertical()
            .id_salt("operation status")
            .max_height((ui.available_height() - 38.).clamp(38., 96.))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if self.running {
                    ui.label(crate::language::tr!(lang, "Working…"));
                } else {
                    preview.show(ui, expected, changes);
                    message(ui);
                }
            });
        let enabled = enabled && !preview.dragging;
        let mut action = self.shortcut;
        if action == Action::Apply && changes.is_err() {
            action = Action::None;
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.running && enabled,
                    egui::Button::new(crate::language::tr!(lang, "Apply")),
                )
                .on_hover_text(crate::language::tr!(
                    lang,
                    "Enter applies the current values. Escape cancels."
                ))
                .clicked()
            {
                action = Action::Apply;
            }
            if ui
                .add_enabled(
                    !self.running,
                    egui::Button::new(crate::language::tr!(lang, "Cancel")),
                )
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
        ui.colored_label(
            ui.visuals().error_fg_color,
            crate::language::messages::diagnostic(ferritecad_ui::Language::from_ui(ui), reason)
                .as_ref(),
        );
    }
    if let Some(outcome) = outcome
        && !outcome.text.as_ref().is_empty()
    {
        outcome.draw(ui, "");
    }
}

/// The support normal points out of a face. Holes use the opposite
/// convention to bosses and extrusions in the document.
pub(crate) fn direction(ui: &mut Ui, reversed: &mut bool, on_face: bool, drill: bool) -> bool {
    let lang = ferritecad_ui::Language::from_ui(ui);
    ui.horizontal_wrapped(|ui| {
        let flip = ui
            .button(crate::language::tr!(lang, "Flip direction"))
            .clicked();
        if flip {
            *reversed = !*reversed;
        }
        let inward = *reversed != drill;
        ui.label(match (on_face, inward) {
            (true, true) => crate::language::tr!(lang, "Into part"),
            (true, false) => crate::language::tr!(lang, "Out of part"),
            (false, true) => crate::language::tr!(lang, "Against normal"),
            (false, false) => crate::language::tr!(lang, "Along normal"),
        });
        flip
    })
    .inner
}

/// Keep the engine's full explanation in Identifiers. Only an editor with
/// a direction button can offer this recovery.
pub(crate) fn direction_refusal(lang: ferritecad_ui::Language, text: &str) -> Option<&'static str> {
    if text.contains("a drill point produced no hole face") {
        Some(crate::language::tr!(
            lang,
            "No material on this side. Flip direction to drill into the part."
        ))
    } else if text.contains("the cut removes no material")
        || text.contains("nothing ahead of the sketch plane")
        || text.contains("nothing next ahead of the sketch plane")
    {
        Some(crate::language::tr!(
            lang,
            "No material on this side. Flip direction or check the cut depth."
        ))
    } else if text.contains("needs a supporting face under its centre")
        || text.contains("needs a supporting face under each post")
        || text.contains("a boss is detached")
        || text.contains("lost its outer wall")
        || text.contains("no room above the root")
    {
        Some(crate::language::tr!(
            lang,
            "The boss cannot join the part on this side. Flip direction or check its position."
        ))
    } else {
        None
    }
}
