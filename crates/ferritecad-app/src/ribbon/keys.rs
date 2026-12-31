// SPDX-License-Identifier: MIT
//! Hold only a keystroke or query between frames. Resolve against the visible
//! document on each pass so a stale search result can never open a form.
use super::Command;
use crate::language::{Language, tr};
use egui::{Context, Id, Key, Modal, TextEdit, Ui};

#[derive(Clone)]
enum Popup {
    Help,
    Search(String),
    Choice(Id),
}

/// Only the command travels between invocations. The context resolves
/// every input again on the current accepted version of this tab.
pub(crate) fn remember(ctx: &Context, tab: u64, tool: crate::commands::bar::Tool) {
    ctx.data_mut(|d| d.insert_temp(Id::new(("last model command", tab)), tool));
}

pub(super) fn last(ctx: &Context, tab: u64) -> Option<crate::commands::bar::Tool> {
    ctx.data(|d| d.get_temp(Id::new(("last model command", tab))))
}

fn popup() -> Id {
    Id::new("command lookup")
}

pub(crate) fn open(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<Popup>(popup()).is_some())
}

pub(crate) fn send(ctx: &Context, c: char) {
    ctx.data_mut(|d| match c {
        '?' => d.insert_temp(popup(), Popup::Help),
        's' => d.insert_temp(popup(), Popup::Search(String::new())),
        _ => d.insert_temp(popup().with("letter"), c),
    });
    ctx.request_repaint();
}

pub(crate) fn pending(ctx: &Context) -> Option<char> {
    ctx.data(|d| d.get_temp::<char>(popup().with("letter")))
}

pub(crate) fn take(ctx: &Context) -> Option<char> {
    ctx.data_mut(|d| d.remove_temp::<char>(popup().with("letter")))
}

pub(crate) fn searching(ctx: &Context) -> bool {
    ctx.data(|d| matches!(d.get_temp::<Popup>(popup()), Some(Popup::Search(_))))
}

pub(crate) fn dismiss(ctx: &Context) {
    ctx.data_mut(|d| {
        d.remove::<Popup>(popup());
        d.remove::<char>(popup().with("letter"));
    });
}

fn chord(key: &str) -> String {
    key.replace("Primary", ferritecad_ui::SHORTCUT_PRIMARY)
}

pub(super) fn help(ctx: &Context, groups: &[(&str, Vec<(&str, &str)>)]) {
    if !ctx.data(|d| matches!(d.get_temp::<Popup>(popup()), Some(Popup::Help))) {
        return;
    }
    let lang = Language::of(ctx);
    let modal = Modal::new(popup()).show(ctx, |ui| {
        ui.set_width(380.);
        ui.heading(tr!(lang, "Keyboard shortcuts"));
        egui::ScrollArea::vertical()
            // The heading, the button and the frame stay inside the window.
            .max_height((ctx.content_rect().height() - 90.).clamp(0., 430.))
            .show(ui, |ui| {
                for &(title, ref commands) in groups {
                    ui.separator();
                    ui.strong(title);
                    egui::Grid::new(title).min_col_width(132.).show(ui, |ui| {
                        for &(key, name) in commands {
                            if !key.is_empty() {
                                ui.monospace(chord(key));
                                ui.label(name.trim_end_matches('…'));
                                ui.end_row();
                            }
                        }
                    });
                }
            });
        ui.button(tr!(lang, "Close")).clicked()
    });
    if modal.inner || modal.should_close() {
        dismiss(ctx);
    }
}

pub(crate) fn search<T: Copy>(
    ui: &Ui,
    entries: impl Iterator<Item = (T, Command, Option<String>)>,
) -> Option<T> {
    let ctx = ui.ctx();
    let Some(Popup::Search(mut query)) = ctx.data(|d| d.get_temp(popup())) else {
        return None;
    };
    let lang = Language::of(ctx);
    let mut selected = None;
    let modal = Modal::new(popup()).show(ctx, |ui| {
        ui.set_width(400.);
        ui.heading(tr!(lang, "Find a command"));
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        let input = ui.add(
            TextEdit::singleline(&mut query)
                .hint_text(tr!(lang, "Type a command name"))
                .desired_width(f32::INFINITY),
        );
        let needle = query.trim().to_lowercase();
        let mut rows: Vec<_> = entries
            .filter(|(_, c, _)| {
                c.name.en.to_lowercase().contains(&needle)
                    || c.name.ru.to_lowercase().contains(&needle)
            })
            .collect();
        rows.sort_by_key(|(_, c, _)| {
            !(c.name.get(lang).to_lowercase().starts_with(&needle)
                || c.name.en.to_lowercase().starts_with(&needle)
                || c.name.ru.to_lowercase().starts_with(&needle))
        });
        if rows.is_empty() {
            ui.label(tr!(lang, "No matching commands."));
        }
        egui::ScrollArea::vertical()
            .max_height(320.)
            .show(ui, |ui| {
                for (index, (id, command, reason)) in rows.into_iter().enumerate() {
                    let first = index == 0;
                    let button =
                        command.button(ui, super::Tile::Menu, reason.as_deref(), first, None);
                    if reason.is_none() && (button.clicked() || (first && enter)) {
                        selected = Some(id);
                    }
                    if let Some(why) = reason {
                        ui.indent(command.name.en, |ui| ui.weak(why));
                    }
                    if first && input.changed() {
                        button.scroll_to_me(Some(egui::Align::TOP));
                    }
                }
            });
        if selected.is_none() {
            input.request_focus();
        }
        ui.button(tr!(lang, "Cancel")).clicked()
    });
    if selected.is_some() || modal.inner || modal.should_close() {
        dismiss(ctx);
    } else {
        ctx.data_mut(|d| d.insert_temp(popup(), Popup::Search(query)));
    }
    selected
}

pub(super) fn letter_pending(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<char>(popup().with("letter")).is_some())
}

/// Recompute the choices from the active document, including after search.
pub(crate) fn choose(ctx: &Context, id: Id) {
    ctx.data_mut(|d| d.insert_temp(popup(), Popup::Choice(id)));
    ctx.request_repaint();
}

pub(crate) fn choices<T>(
    ctx: &Context,
    id: Id,
    title: &str,
    enabled: bool,
    rows: impl FnOnce(&mut Ui) -> Option<T>,
) -> Option<T> {
    let Some(Popup::Choice(owner)) = ctx.data(|d| d.get_temp(popup())) else {
        return None;
    };
    if owner != id {
        return None;
    }
    if !enabled {
        dismiss(ctx);
        return None;
    }
    let lang = Language::of(ctx);
    let modal = Modal::new(id).show(ctx, |ui| {
        ui.set_width(300.);
        ui.heading(title);
        let selected = rows(ui);
        (selected, ui.button(tr!(lang, "Cancel")).clicked())
    });
    if modal.inner.0.is_some() || modal.inner.1 || modal.should_close() {
        dismiss(ctx);
    }
    modal.inner.0
}
