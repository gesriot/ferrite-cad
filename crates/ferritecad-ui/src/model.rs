// SPDX-License-Identifier: MIT
//! Navigation is separate from viewport selection and changes no model.

use crate::i18n::{self, Language, Text, ui_text, ui_tr};
use crate::scroll_rows::ScrollRows;
use ferritecad_types::ObjectId;
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

const INDENT: f32 = 12.0;
const DISCLOSURE_WIDTH: f32 = 18.0;

pub type ModelKey = (ObjectId, Option<ObjectId>, Option<ObjectId>);

/// Formatted for Details, with world coordinates for the viewport overlay.
#[derive(Debug)]
pub struct Dimension {
    pub primary: Option<(&'static str, String)>,
    pub minimum: String,
    pub delta: String,
    pub points: [[f64; 3]; 2],
    pub angle: Option<([[f64; 3]; 2], f64)>,
}

#[derive(Debug, Default)]
pub struct ModelNavigation {
    pub measurement_status: Option<Arc<str>>,
    pub dimension: Option<Dimension>,
    pub step_plane: Option<ferritecad_viewport::SectionPlane>,
    pub clear_measurement: bool,
    /// A picture pick takes precedence over its producer highlight until a tree click.
    pub picture: bool,
    /// Display lines for the current selection, filled by the document owner.
    pub readout: Option<Arc<str>>,
    pub selected: Option<ModelKey>,
    pub hovered: Option<ModelKey>,
    pub collapsed: HashSet<ModelKey>,
    pub shown_planes: HashSet<ObjectId>,
    pub epoch: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelEdit {
    /// Edit any built sketch drawing in the viewport.
    Sketch,
    /// Build a solid through ordered sketches.
    Loft,
    /// Carry a section along a sketch path.
    Sweep,
    /// Edit a saved Loft, including one that failed to build.
    EditLoft,
    /// Sweep a profile along a helix.
    Helix,
    /// Edit a saved Helix, including one that failed to build.
    EditHelix,
    /// Show why a saved Combine is read-only.
    EditCombine,
    EditMove,
    EditScale,
    EditCopy,
    EditSplit,
    EditPlane,
    /// Edit a saved Sweep, including one that failed to build.
    EditSweep,
    EditPipe,
    /// Create an extrusion from the accepted sketch profile.
    Extrude,
    /// Create a revolution from the accepted sketch profile.
    Revolve,
    /// Edit the fields of a saved extrusion, including a cut.
    EditExtrude,
    /// Edit the fields of a saved revolution.
    EditRevolve,
    /// Hollow the solid shown by a Body.
    Shell,
    /// Edit the openings and thickness of a stored Shell.
    EditShell,
    /// Taper selected faces about a datum.
    Draft,
    /// Change the faces, neutral plane or pull of a saved Draft.
    EditDraft,
    /// Remove selected faces and extend their neighbours.
    DeleteFaces,
    /// Revise a saved Delete faces operation.
    EditDeleteFaces,
    /// Move selected faces along their outward normals.
    Thread,
    EditThread,
    Lip,
    Snap,
    Joint,
    Grid,
    EditLip,
    EditHook,
    EditFingers,
    EditGrid,
    EditGroove,
    EditCatch,
    EditSockets,
    MoveFaces,
    /// Revise a saved Move faces operation.
    EditMoveFaces,
    EditHole,
    EditRib,
    EditBoss,
    /// Replace the saved choice of solid pieces.
    EditKeepSolids,
    /// Repeat features or the entire Body along a line or about an axis.
    Pattern,
    /// Reflect features or the entire Body across a datum plane.
    Mirror,
    /// Edit a stored linear or circular pattern.
    EditPattern,
    /// Edit a stored mirror.
    EditMirror,
    /// Start a drawing on the selected datum plane.
    NewSketch,
    Cut,
    Fillet,
    Chamfer,
    /// Edit parameter names and expression text in the document's Parameters form.
    Parameters,
}

impl ModelEdit {
    pub const fn text(self) -> Text {
        match self {
            Self::Sketch => ui_text!("Edit sketch…"),
            Self::Sweep => ui_text!("Sweep…"),
            Self::Loft => ui_text!("Loft…"),
            Self::EditLoft => ui_text!("Edit Loft…"),
            Self::Helix => ui_text!("Helix…"),
            Self::EditMove => ui_text!("Edit Move…"),
            Self::EditScale => ui_text!("Edit Scale…"),
            Self::EditCopy => ui_text!("Edit Copy…"),
            Self::EditSplit => ui_text!("Edit Split…"),
            Self::EditCombine => ui_text!("Edit Combine…"),
            Self::EditPlane => ui_text!("Edit plane…"),
            Self::EditSweep => ui_text!("Edit Sweep…"),
            Self::EditPipe => ui_text!("Edit Pipe…"),
            Self::EditHelix => ui_text!("Edit Helix…"),
            Self::Extrude => ui_text!("Extrude…"),
            Self::Revolve => ui_text!("Revolve…"),
            Self::EditExtrude => ui_text!("Edit Extrude…"),
            Self::EditRevolve => ui_text!("Edit Revolve…"),
            Self::Shell => ui_text!("Shell…"),
            Self::EditKeepSolids => ui_text!("Edit kept solids…"),
            Self::EditRib => ui_text!("Edit Rib…"),
            Self::EditBoss => ui_text!("Edit Boss…"),
            Self::EditHole => ui_text!("Edit Hole…"),
            Self::EditShell => ui_text!("Edit Shell…"),
            Self::Draft => ui_text!("Draft…"),
            Self::EditDraft => ui_text!("Edit Draft…"),
            Self::DeleteFaces => ui_text!("Delete faces…"),
            Self::EditDeleteFaces => ui_text!("Edit delete faces…"),
            Self::Thread => ui_text!("Thread…"),
            Self::EditThread => ui_text!("Edit Thread…"),
            Self::Lip => ui_text!("Lip…"),
            Self::Snap => ui_text!("Snap…"),
            Self::Joint => ui_text!("Joint…"),
            Self::Grid => ui_text!("Grid…"),
            Self::EditLip => ui_text!("Edit Lip…"),
            Self::EditHook => ui_text!("Edit Hook…"),
            Self::EditFingers => ui_text!("Edit Fingers…"),
            Self::EditGrid => ui_text!("Edit Grid…"),
            Self::EditGroove => ui_text!("Edit Groove…"),
            Self::EditCatch => ui_text!("Edit Catch…"),
            Self::EditSockets => ui_text!("Edit Sockets…"),
            Self::MoveFaces => ui_text!("Move faces…"),
            Self::EditMoveFaces => ui_text!("Edit move faces…"),
            Self::Pattern => ui_text!("Pattern…"),
            Self::Mirror => ui_text!("Mirror…"),
            Self::EditPattern => ui_text!("Edit Pattern…"),
            Self::EditMirror => ui_text!("Edit Mirror…"),
            Self::NewSketch => ui_text!("New sketch…"),
            Self::Cut => ui_text!("Edit Cut…"),
            Self::Fillet => ui_text!("Edit Fillet radius…"),
            Self::Chamfer => ui_text!("Edit Chamfer distance…"),
            Self::Parameters => ui_text!("Edit…"),
        }
    }

    pub fn label(self) -> &'static str {
        self.text().en
    }

    pub fn label_in(self, lang: Language) -> &'static str {
        self.text().get(lang)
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
    pub fn label(&self) -> String {
        self.label_in(Language::English)
    }

    pub fn label_in(&self, lang: Language) -> String {
        let name = self.name.trim_start_matches("⚠ ");
        let shown_kind = i18n::model_kind(self.kind, lang);
        if name == self.kind
            || name == shown_kind
            || (self.kind == "datum plane"
                && (name.starts_with("Plane ") || name.starts_with("Плоскость ")))
            || (self.kind == "sketch"
                && (name.starts_with("Sketch ") || name.starts_with("Эскиз ")))
            || (self.kind == "Scale"
                && (name.starts_with("Scale ") || name.starts_with("Масштаб ")))
        {
            self.name.to_owned()
        } else {
            format!("{} · {shown_kind}", self.name)
        }
    }

    fn solids_label(&self, lang: Language) -> Option<String> {
        self.solid_count
            .map(|count| i18n::solids_count(lang, count))
    }

    fn size(
        &self,
        ui: &egui::Ui,
        layout: &ScrollRows,
        has_children: bool,
        lang: Language,
    ) -> egui::Vec2 {
        let mut size = layout.button_size(ui, &self.label_in(lang));
        size.x += self.depth as f32 * INDENT;
        if has_children {
            size.x += DISCLOSURE_WIDTH + ui.spacing().item_spacing.x;
        }
        if let Some(solids) = self.solids_label(lang) {
            let galley = egui::WidgetText::from(egui::RichText::new(solids).small()).into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                egui::TextStyle::Body,
            );
            size.x += ui.spacing().item_spacing.x + galley.size().x;
            size.y = size.y.max(galley.size().y);
        }
        size
    }
}

struct RowSizes {
    fingerprint: u64,
    // Holding the font data keeps its addresses from being reused by different fonts.
    fonts: egui::FontDefinitions,
    sizes: Vec<egui::Vec2>,
}

// Compare font data by address: comparing the bytes of the default fonts took about 40 µs
// in every frame.
fn same_fonts(current: &egui::FontDefinitions, saved: &egui::FontDefinitions) -> bool {
    current.families == saved.families
        && current.font_data.len() == saved.font_data.len()
        && current.font_data.iter().zip(&saved.font_data).all(
            |((name, data), (saved_name, saved_data))| {
                name == saved_name && Arc::ptr_eq(data, saved_data)
            },
        )
}

fn row_fingerprint(
    ui: &egui::Ui,
    layout: &ScrollRows,
    rows: &[ModelRow<'_>],
    parents: &HashSet<ModelKey>,
    lang: Language,
) -> u64 {
    let mut key = DefaultHasher::new();
    lang.hash(&mut key);
    layout.hash_button_metrics(&mut key);
    egui::FontSelection::Default
        .resolve(ui.style())
        .hash(&mut key);
    egui::TextStyle::Small.resolve(ui.style()).hash(&mut key);
    ui.fonts(|fonts| {
        fonts.options().font_hinting.hash(&mut key);
        fonts.options().subpixel_binning.hash(&mut key);
    });
    for metric in [
        ui.pixels_per_point(),
        ui.spacing().interact_size.x,
        ui.spacing().interact_size.y,
        ui.spacing().item_spacing.x,
        ui.spacing().item_spacing.y,
        ui.spacing().extra_text_line_spacing,
    ] {
        metric.to_bits().hash(&mut key);
    }
    for row in rows {
        (
            row.name,
            row.kind,
            row.depth,
            parents.contains(&row.key),
            row.solid_count,
        )
            .hash(&mut key);
    }
    key.finish()
}

fn row_sizes(
    ui: &egui::Ui,
    tab: u64,
    layout: &ScrollRows,
    rows: &[ModelRow<'_>],
    parents: &HashSet<ModelKey>,
    lang: Language,
) -> Arc<RowSizes> {
    let id = ui.id().with(("model row sizes", tab));
    let fingerprint = row_fingerprint(ui, layout, rows, parents, lang);
    if let Some(saved) = ui.data(|data| data.get_temp::<Arc<RowSizes>>(id))
        && saved.fingerprint == fingerprint
        && ui.fonts(|fonts| same_fonts(fonts.definitions(), &saved.fonts))
    {
        return saved;
    }
    // Measure collapsed descendants too. Opening or closing a branch changes only which
    // of these dimensions participate in the scroll extent.
    let sizes = rows
        .iter()
        .map(|row| row.size(ui, layout, parents.contains(&row.key), lang))
        .collect();
    let saved = Arc::new(RowSizes {
        fingerprint,
        fonts: ui.fonts(|fonts| fonts.definitions().clone()),
        sizes,
    });
    ui.data_mut(|data| data.insert_temp(id, Arc::clone(&saved)));
    #[cfg(test)]
    crate::scroll_rows::tests::measured_tree(rows.len());
    saved
}

/// Pure navigation plus an explicitly addressed request. `commands_for` supplies the
/// accepted catalogue's supported actions for the currently selected UUID.
/// Only a primary click picks a row for an open form, even if already selected.
pub fn model_panel<C: Copy>(
    ui: &mut egui::Ui,
    tab: u64,
    rows: &[ModelRow<'_>],
    navigation: &mut ModelNavigation,
    mut pick: impl FnMut(ModelKey),
    commands_for: impl Fn(ModelKey) -> Vec<ModelCommand<C>>,
) -> Option<ModelAction<C>> {
    const OPEN: egui::KeyboardShortcut =
        egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::Enter);
    let lang = Language::from_ui(ui);
    navigation.hovered = None;
    if rows.is_empty() {
        ui.label(ui_tr!(lang, "No stored model objects"));
        return None;
    }
    let mut asked = None;
    let menu_key = ui.is_enabled()
        && !ui.ctx().text_edit_focused()
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10));
    let parents: HashSet<_> = rows.iter().filter_map(|row| row.parent).collect();
    let mut hidden = HashSet::new();
    egui::ScrollArea::vertical()
        .id_salt(("model-rows", tab))
        .max_height(ui.available_height().max(80.))
        .show_viewport(ui, |ui, viewport| {
            let mut layout = ScrollRows::new(ui, viewport);
            let dimensions = row_sizes(ui, tab, &layout, rows, &parents, lang);
            let mut objects = false;
            for (row, &size) in rows.iter().zip(&dimensions.sizes) {
                if row.parent.is_none() && row.kind != "body" && !objects {
                    // The separator spans the available width, including earlier clipped rows.
                    layout.apply_width(ui);
                    let heading = ui_tr!(lang, "Other objects");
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
                let indent = row.depth as f32 * INDENT;
                if !layout.place(ui, size, navigation.selected == Some(row.key), 1) {
                    continue;
                }
                let has_children = parents.contains(&row.key);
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
                                    if collapsed {
                                        ui_tr!(lang, "Expand")
                                    } else {
                                        ui_tr!(lang, "Collapse")
                                    },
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
                        let label = row.label_in(lang);
                        let response = ui
                            .selectable_label(navigation.selected == Some(row.key), &label)
                            .on_hover_ui(|ui| {
                                ui.label(&label);
                                ui.weak(row.note);
                            });
                        if response.hovered() {
                            navigation.hovered = Some(row.key);
                        }
                        if response.double_clicked() && navigation.selected == Some(row.key) {
                            let commands = commands_for(row.key);
                            if let Some(edit) = commands
                                .iter()
                                .find(|c| c.available.is_ok() && c.shortcuts.contains(&OPEN))
                            {
                                asked = Some(ModelAction {
                                    tab,
                                    epoch: navigation.epoch,
                                    row: row.key,
                                    edit: edit.command,
                                });
                            }
                        }
                        let open_menu = menu_key
                            && (response.has_focus()
                                || (navigation.selected == Some(row.key)
                                    && !ui.ctx().egui_wants_keyboard_input()));
                        if response.clicked() || response.secondary_clicked() || open_menu {
                            if navigation.picture || navigation.selected != Some(row.key) {
                                navigation.readout = None;
                                ui.ctx().request_repaint();
                            }
                            navigation.selected = Some(row.key);
                            navigation.picture = false;
                            navigation.clear_measurement = true;
                            navigation.measurement_status = None;
                            navigation.dimension = None;
                            navigation.step_plane = None;
                        }
                        if response.clicked() {
                            pick(row.key);
                        }
                        // Keyboard and pointer share the same menu and row identity.
                        let menu_id = egui::Popup::default_response_id(&response);
                        let popup = egui::Popup::context_menu(&response);
                        let popup = if open_menu {
                            egui::Popup::open_id(ui.ctx(), menu_id);
                            popup.anchor(&response)
                        } else if egui::Popup::is_id_open(ui.ctx(), menu_id)
                            && egui::Popup::position_of_id(ui.ctx(), menu_id).is_none()
                        {
                            popup.anchor(&response)
                        } else {
                            popup
                        };
                        popup.show(|ui| {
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
                        if let Some(solids) = row.solids_label(lang) {
                            ui.small(solids);
                        }
                        #[cfg(test)]
                        crate::scroll_rows::tests::widget(
                            ui,
                            size,
                            &response,
                            label,
                            navigation.selected == Some(row.key),
                        );
                    });
                });
            }
            layout.finish(ui);
        });
    let row = rows.iter().find(|r| Some(r.key) == navigation.selected)?;
    let keyboard = ui.is_enabled()
        && !ui.ctx().egui_wants_keyboard_input()
        && !egui::Popup::is_any_open(ui.ctx());
    if keyboard {
        for command in commands_for(row.key) {
            if command.available.is_ok()
                && command
                    .shortcuts
                    .iter()
                    .any(|key| ui.input_mut(|i| i.consume_shortcut(key)))
            {
                asked = Some(ModelAction {
                    tab,
                    epoch: navigation.epoch,
                    row: row.key,
                    edit: command.command,
                });
                break;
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

/// One unwrapped row with a draggable scrollbar when the groups exceed the window.
pub fn modelling_bar(ui: &mut egui::Ui, buttons: impl FnOnce(&mut egui::Ui)) {
    let mut style = ui.style().spacing.scroll;
    style.floating = false;
    ui.scope(|ui| {
        ui.spacing_mut().scroll = style;
        // All commands fit a 988-point window. A scroll bar would take height from the panels.
        ui.spacing_mut().item_spacing.x = 2.;
        ui.spacing_mut().button_padding.x = 1.;
        egui::ScrollArea::horizontal()
            .id_salt("modelling commands")
            .auto_shrink([false, true])
            .show(ui, |ui| ui.horizontal(buttons));
    });
}
