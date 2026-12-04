// SPDX-License-Identifier: MIT
//! Navigation is separate from viewport selection and changes no model.

use crate::scroll_rows::ScrollRows;
use ferritecad_types::ObjectId;
use std::collections::HashSet;

const INDENT: f32 = 12.0;
const DISCLOSURE_WIDTH: f32 = 18.0;

pub type ModelKey = (ObjectId, Option<ObjectId>, Option<ObjectId>);

#[derive(Debug, Default)]
pub struct ModelNavigation {
    pub selected: Option<ModelKey>,
    pub collapsed: HashSet<ModelKey>,
    pub epoch: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelEdit {
    /// Edit any built sketch drawing in the viewport.
    Sketch,
    /// Create an extrusion from the accepted sketch profile.
    Extrude,
    /// Create a revolution from the accepted sketch profile.
    Revolve,
    /// Start a drawing on the selected datum plane.
    NewSketch,
    Height,
    Cut,
    Fillet,
    Chamfer,
    RevolveAngle,
    /// Edit parameter names and expression text in the document's Parameters form.
    Parameters,
}

impl ModelEdit {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sketch => "Edit sketch…",
            Self::Extrude => "Extrude…",
            Self::Revolve => "Revolve…",
            Self::NewSketch => "New sketch…",
            Self::Height => "Edit height…",
            Self::Cut => "Edit Cut…",
            Self::Fillet => "Edit Fillet radius…",
            Self::Chamfer => "Edit Chamfer distance…",
            Self::RevolveAngle => "Edit Revolve angle…",
            Self::Parameters => "Edit…",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelAction<C = ModelEdit> {
    pub tab: u64,
    pub epoch: u64,
    pub row: ModelKey,
    pub edit: C,
}

#[derive(Debug)]
pub struct ModelRow<'a> {
    pub key: ModelKey,
    pub parent: Option<ModelKey>,
    pub depth: usize,
    pub name: &'a str,
    pub kind: &'a str,
    pub note: &'a str,
    pub solid_count: Option<u32>,
}

impl ModelRow<'_> {
    fn label(&self) -> String {
        let prefix = if self.key.1.is_some() { "Ref: " } else { "" };
        format!("{prefix}{} · {}", self.name, self.kind)
    }
}

/// Pure navigation plus an explicitly addressed request. `commands_for` supplies the
/// accepted catalogue's supported actions for the currently selected UUID.
pub fn model_panel<C: Copy>(
    ui: &mut egui::Ui,
    tab: u64,
    rows: &[ModelRow<'_>],
    navigation: &mut ModelNavigation,
    commands_for: impl Fn(ModelKey) -> Vec<ModelCommand<C>>,
) -> Option<ModelAction<C>> {
    ui.heading("Model");
    if rows.is_empty() {
        ui.label("No stored model objects");
        return None;
    }
    let mut asked = None;
    let parents: HashSet<_> = rows.iter().filter_map(|row| row.parent).collect();
    let mut hidden = HashSet::new();
    egui::ScrollArea::vertical()
        .id_salt(("model-rows", tab))
        .max_height((ui.available_height() * 0.60).clamp(80., 360.))
        .show_viewport(ui, |ui, viewport| {
            let mut layout = ScrollRows::new(ui, viewport);
            let mut objects = false;
            for row in rows {
                if row.parent.is_none() && row.kind != "body" && !objects {
                    // The separator spans the available width, including earlier clipped rows.
                    layout.apply_width(ui);
                    let heading = "Objects and references";
                    let galley = egui::WidgetText::from(heading).into_galley(
                        ui,
                        None,
                        ui.available_width(),
                        egui::TextStyle::Body,
                    );
                    let separator = ui
                        .style()
                        .separator_style(&Default::default(), Default::default());
                    let height = separator.spacing + ui.spacing().item_spacing.y + galley.size().y;
                    let width = if ui.is_sizing_pass() {
                        galley.size().x
                    } else {
                        galley.size().x.max(ui.available_width())
                    };
                    if layout.place(ui, egui::vec2(width, height), false, 2) {
                        #[cfg(test)]
                        crate::scroll_rows::tests::heading(ui, height);
                        ui.separator();
                        ui.label(heading);
                    }
                    objects = true;
                }
                if row
                    .parent
                    .is_some_and(|p| hidden.contains(&p) || navigation.collapsed.contains(&p))
                {
                    hidden.insert(row.key);
                    continue;
                }
                let label = row.label();
                let mut size = layout.button_size(ui, &label);
                let indent = row.depth as f32 * INDENT;
                let has_children = parents.contains(&row.key);
                size.x += indent;
                if has_children {
                    size.x += DISCLOSURE_WIDTH + ui.spacing().item_spacing.x;
                }
                let solids = row.solid_count.map(|count| {
                    let noun = if count == 1 { "solid" } else { "solids" };
                    format!("{count} {noun}")
                });
                if let Some(solids) = &solids {
                    let galley = egui::WidgetText::from(egui::RichText::new(solids).small())
                        .into_galley(
                            ui,
                            Some(egui::TextWrapMode::Extend),
                            f32::INFINITY,
                            egui::TextStyle::Body,
                        );
                    size.x += ui.spacing().item_spacing.x + galley.size().x;
                    size.y = size.y.max(galley.size().y);
                }
                if !layout.place(ui, size, navigation.selected == Some(row.key), 1) {
                    continue;
                }
                ui.push_id((tab, row.key), |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(indent);
                        if has_children {
                            let collapsed = navigation.collapsed.contains(&row.key);
                            // Paint the disclosure arrow: these Unicode glyphs are
                            // not present in every bundled font.
                            let (_, toggle) = ui.allocate_exact_size(
                                egui::vec2(DISCLOSURE_WIDTH, ui.spacing().interact_size.y),
                                egui::Sense::click(),
                            );
                            toggle.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    ui.is_enabled(),
                                    if collapsed { "Expand" } else { "Collapse" },
                                )
                            });
                            egui::collapsing_header::paint_default_icon(
                                ui,
                                if collapsed { 0. } else { 1. },
                                &toggle,
                            );
                            if toggle.clicked() {
                                if collapsed {
                                    navigation.collapsed.remove(&row.key);
                                } else {
                                    navigation.collapsed.insert(row.key);
                                }
                            }
                        }
                        let response = ui
                            .selectable_label(navigation.selected == Some(row.key), label)
                            .on_hover_text(format!("{}\n{}", row.note, row.key.0));
                        if response.clicked() {
                            navigation.selected = Some(row.key);
                        }
                        if response.secondary_clicked() {
                            navigation.selected = Some(row.key);
                        }
                        response.context_menu(|ui| {
                            if let Some(edit) = model_commands(ui, &commands_for(row.key)) {
                                asked = Some(ModelAction {
                                    tab,
                                    epoch: navigation.epoch,
                                    row: row.key,
                                    edit,
                                });
                                ui.close();
                            }
                        });
                        if let Some(solids) = solids {
                            ui.small(solids);
                        }
                        #[cfg(test)]
                        crate::scroll_rows::tests::widget(
                            ui,
                            size,
                            &response,
                            row.label(),
                            navigation.selected == Some(row.key),
                        );
                    });
                });
            }
            layout.finish(ui);
        });
    let row = rows.iter().find(|r| Some(r.key) == navigation.selected)?;
    ui.separator();
    ui.label(format!("{} · {}", row.name, row.kind));
    ui.label(row.note);
    egui::CollapsingHeader::new("UUID")
        .id_salt((tab, row.key, "uuid"))
        .show(ui, |ui| {
            ui.monospace(row.key.0.to_string());
        });
    let commands = commands_for(row.key);
    if let Some(edit) = model_commands(ui, &commands) {
        asked = Some(ModelAction {
            tab,
            epoch: navigation.epoch,
            row: row.key,
            edit,
        });
    }
    if ui.is_enabled() && !ui.ctx().egui_wants_keyboard_input() {
        for command in &commands {
            if command.available.is_ok()
                && command
                    .shortcuts
                    .iter()
                    .any(|shortcut| ui.input_mut(|input| input.consume_shortcut(shortcut)))
            {
                asked = Some(ModelAction {
                    tab,
                    epoch: navigation.epoch,
                    row: row.key,
                    edit: command.command,
                });
            }
        }
    }
    asked
}

/// Presentation supplied by the command owner, shared by buttons and menus.
#[derive(Debug)]
pub struct ModelCommand<C> {
    pub command: C,
    pub label: &'static str,
    /// Equivalent keys defined by the command owner, in display order.
    pub shortcuts: &'static [egui::KeyboardShortcut],
    pub available: Result<(), String>,
}

pub fn model_commands<C: Copy>(ui: &mut egui::Ui, commands: &[ModelCommand<C>]) -> Option<C> {
    let mut asked = None;
    for command in commands {
        let mut button = egui::Button::new(command.label);
        if !command.shortcuts.is_empty() {
            button = button.shortcut_text(
                command
                    .shortcuts
                    .iter()
                    .map(|key| ui.ctx().format_shortcut(key))
                    .collect::<Vec<_>>()
                    .join(" / "),
            );
        }
        let response = ui.add_enabled(command.available.is_ok(), button);
        if response.clicked() {
            asked = Some(command.command);
        }
        if let Err(reason) = &command.available {
            response.on_disabled_hover_text(reason);
        }
    }
    asked
}
