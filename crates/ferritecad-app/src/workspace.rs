// SPDX-License-Identifier: MIT
//! §31B: where each thing is in the window.
//!
//! The model owns the middle of the window and the controls own panels around
//! it. The layout is one function, [`compose`], that the window draws every
//! frame and that the tests run with real widgets, so that "where the picture
//! is" is not a number two layouts could disagree about.
//!
//! * **Top**: file actions and documents, then the active command tab.
//! * **Left**: the Model tree, scrolling.
//! * **Right**: active forms, questions and the part or selection inspector.
//! * **Bottom**: one line at rest. Progress, questions and messages can use
//!   several lines, with scrolling for longer explanations.
//!
//! What is left in the middle, when all of those are laid out, is the
//! viewport. [`compose`] returns that rectangle in logical points, and the one
//! conversion to physical pixels is `PixelRect::from_points`: the rectangle is
//! not a panel egui draws, because egui treats whatever no panel covers as not
//! its own, which is what lets a press there reach the camera. The start
//! page alone fills that rectangle with clickable rows instead.
//!
//! A question that has to be answered first (Close with an unfinished form,
//! Quit) takes the right panel, and everything else is drawn but disabled, so
//! the layout - and with it the picture's rectangle - does not jump while it
//! is open and nothing else can be pressed.

use std::path::Path;

use crate::sketch_facts::Source as ExtrudeEditSource;
use ferritecad_ui::{
    Activity, ModelRow, NewChoice, ReplaceChoice, RowVisibility, Selected, SolvedSketch,
};
use ferritecad_viewport::PixelRect;

use crate::language::{Language, phrases, tr};
use crate::{Sections, commands, in_tab_scope};

/// Cap long explanations so a refusal still leaves room for the model.
const STATUS_HEIGHT: f32 = 96.0;

/// What the Model panel's width may be - least, first and most, in points - before
/// the window's own width limits it.
const MODEL_WIDTH: (f32, f32, f32) = (160.0, 230.0, 340.0);

/// And the Actions and Details panel's.
const ACTIONS_WIDTH: (f32, f32, f32) = (220.0, 300.0, 480.0);

/// The share of the window's width the two side panels may take at most, each:
/// a window dragged narrow keeps a picture instead of two panels and no room.
const MODEL_SHARE: f32 = 0.28;
const ACTIONS_SHARE: f32 = 0.34;

/// Where the last central rectangle is remembered, for windows that open later.
fn central_id() -> egui::Id {
    egui::Id::new("ferritecad workspace central")
}

/// Where the viewport was in the last frame, in points, for the place a new
/// floating form first appears. `None` before the first frame has been laid out.
pub(crate) fn central_of(ctx: &egui::Context) -> Option<egui::Rect> {
    ctx.data(|data| data.get_temp::<egui::Rect>(central_id()))
}

/// What the picture and the document say this frame, in the words the panels
/// show. Borrowed from the scene; nothing here is worked out again per frame.
pub(crate) struct Scene<'a> {
    pub(crate) sketches: Option<&'a crate::sketch::accepted::Accepted>,
    pub(crate) pick: commands::bar::Pick<'a>,
    pub(crate) document: Option<&'a Path>,
    pub(crate) edit_source: Option<&'a ExtrudeEditSource>,
    pub(crate) definitions: &'a [Selected<'a>],
    pub(crate) chosen_row: Option<usize>,
    pub(crate) offers: &'a [RowVisibility],
    pub(crate) selection_names: &'a [ferritecad_scene::EntityMeaning],
    pub(crate) described: Option<Selected<'a>>,
    pub(crate) solves: &'a [SolvedSketch<'a>],
}

/// Everything one frame of the interface is drawn from.
pub(crate) struct View<'a> {
    pub(crate) activity: Activity<'a>,
    pub(crate) sections: Sections<'a>,
    pub(crate) scene: Scene<'a>,
}

impl View<'_> {
    pub(crate) fn start_page(&self) -> bool {
        self.scene.document.is_none()
            && !self.sections.sketch.active()
            && self.sections.form.is_none()
            && !self.sections.creating
            && !self.sections.closing_form
    }
}

/// What the person asked for in this frame, and where the picture is.
#[derive(Debug)]
pub(crate) struct Answers {
    pub(crate) translation: Option<(usize, [f32; 3])>,
    pub(crate) ghost: Option<(usize, ferritecad_viewport::SectionPlane)>,
    pub(crate) editing_input: bool,
    pub(crate) preview: Option<crate::sessions::preview::Request>,
    pub(crate) chosen: commands::Chosen,
    pub(crate) replace: ReplaceChoice,
    pub(crate) asked: NewChoice,
    pub(crate) pointed_row: Option<usize>,
    /// What no panel covers, in logical points: the viewport.
    pub(crate) central: egui::Rect,
}

impl Default for Answers {
    fn default() -> Self {
        Self {
            chosen: commands::Chosen::default(),
            replace: ReplaceChoice::default(),
            asked: NewChoice::default(),
            translation: None,
            ghost: None,
            editing_input: false,
            preview: None,
            pointed_row: None,
            // No viewport until something has been laid out.
            central: egui::Rect::NOTHING,
        }
    }
}

/// The pixels of the window that the viewport covers.
///
/// The one place a layout, in logical points, becomes the rectangle that the
/// camera is sized by, the renderer draws through and the pointer is
/// translated into. `surface` is the window texture's size in physical pixels.
pub(crate) fn region_of(
    central: egui::Rect,
    pixels_per_point: f32,
    surface: (u32, u32),
) -> PixelRect {
    PixelRect::from_points(
        [central.min.x, central.min.y],
        [central.max.x, central.max.y],
        pixels_per_point,
        surface,
    )
}

/// Complete initial framing after the first usable layout. A load may already
/// have framed its model while the camera still had zero size (square aspect).
/// Only the first layout does this: resizing, minimising and switching tabs must
/// keep the user's camera, not repeatedly invoke Frame all.
pub(crate) fn place_view(
    input: &mut ferritecad_ui::ViewportInput,
    region: PixelRect,
    bounds: Option<([f32; 3], [f32; 3])>,
    ready: &mut bool,
) -> ferritecad_types::Result<()> {
    input.set_region(region);
    if !*ready && !region.is_empty() {
        input.frame_extent(bounds)?;
        *ready = true;
    }
    Ok(())
}

/// A side panel's contents, scrolling both ways in the panel's own width.
///
/// Scrolling one way only is not a bound: a vertical scroll area grows to the
/// width of its widest content, and a panel grows with it, so one long name in
/// the Model tree would take the viewport's room. Here the contents are as wide
/// as the panel - labels wrap at that width - and whatever cannot wrap, a row of
/// a tree or a line of a path, scrolls sideways inside it.
fn scrolled(ui: &mut egui::Ui, id: &'static str, add: impl FnOnce(&mut egui::Ui)) {
    let width = ui.available_width();
    egui::ScrollArea::both()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_max_width(width);
            add(ui);
        });
}

/// A group of the right panel under an id of its own, so that a group above it
/// appearing or going away does not renumber the fields below it.
fn group<R>(ui: &mut egui::Ui, id: &'static str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.push_id(("ferritecad workspace group", id), add).inner
}

const MODEL_ID: &str = "model-panel";
const ACTIONS_ID: &str = "actions-panel";

pub(crate) fn panel_widths(ctx: &egui::Context) -> Option<[f32; 2]> {
    let width =
        |id: &str| egui::PanelState::load(ctx, egui::Id::new(id)).map(|state| state.size().x);
    Some([width(MODEL_ID)?, width(ACTIONS_ID)?])
}

pub(crate) fn restore_widths(ctx: &egui::Context, widths: [f32; 2]) {
    // Apply the same size ranges as a drag when laying out the first frame.
    ctx.data_mut(|data| {
        for (name, width) in [MODEL_ID, ACTIONS_ID].into_iter().zip(widths) {
            let outer_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 1.));
            data.insert_persisted(egui::Id::new(name), egui::PanelState { outer_rect });
        }
    });
}

/// How wide a side panel may be in a window this wide.
fn width_range(
    window: f32,
    (least, _, most): (f32, f32, f32),
    share: f32,
) -> std::ops::RangeInclusive<f32> {
    let limit = (window * share).clamp(least, most);
    least..=limit
}

/// Lays the whole interface out and draws it, and returns what was asked for.
#[cfg(test)]
pub(crate) fn compose(ui: &mut egui::Ui, view: &mut View<'_>) -> Answers {
    compose_view(ui, view, &mut None, None, None)
}

pub(crate) fn compose_view(
    ui: &mut egui::Ui,
    view: &mut View<'_>,
    section: &mut Option<ferritecad_ui::SectionView>,
    display: Option<crate::section::Display<'_>>,
    drawing: Option<&mut crate::exports::drawing::Form>,
) -> Answers {
    let lang = Language::from_ui(ui);
    let mut answers = Answers::default();
    let modal = drawing.is_some()
        || view.sections.closing_form
        || view.sections.model_confirmation.is_some()
        || view
            .sections
            .path_entry
            .as_deref()
            .is_some_and(crate::dialogs::Entry::active);
    let mut activity = view.activity;
    // The form already shows the actionable refusal and clears it on a flip.
    if view.sections.sketch.directional()
        && crate::operation::direction_refusal(lang, activity.document_line).is_some()
    {
        activity.document_line = "";
    }
    let start = view.start_page();
    let window = ui.available_width();
    let mut pressed = None;
    let mut sketch_strip = None;

    // The order panels are added in is the order they are nested in: the first
    // is outermost. The strips span the window; the sides share what is left.
    egui::Panel::top("ferritecad top panel")
        .resizable(false)
        .show(ui, |ui| {
            ui.add_enabled_ui(!modal, |ui| {
                pressed = crate::ribbon::top(
                    ui,
                    view,
                    &mut answers.chosen,
                    section.is_some(),
                    &mut sketch_strip,
                );
                let tab = view.sections.model.as_ref().map(|(tab, _)| *tab);
                crate::section::controls(
                    ui,
                    tab,
                    section,
                    &view.scene,
                    display,
                    answers.chosen.window.section,
                    view.sections.model.as_ref().and_then(|(_, n)| n.step_plane),
                );
            });
        });

    egui::Panel::bottom("ferritecad status panel")
        .resizable(false)
        .show(ui, |ui| {
            ui.add_enabled_ui(!modal, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("ferritecad status lines")
                    .min_scrolled_height(STATUS_HEIGHT)
                    .max_height(STATUS_HEIGHT)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if let Some(entry) = view.sections.path_entry.as_deref_mut() {
                            entry.status(ui);
                        }
                        if let Some(source) = view.scene.edit_source
                            && source.model_tree.unbuilt_features > 0
                        {
                            ui.label(phrases::unbuilt_features(
                                lang,
                                source.model_tree.unbuilt_features,
                            ));
                        }
                        if view.sections.closing_form
                            || view.sections.model_confirmation.is_some()
                            || view.sections.open_over_new.is_some()
                            || view.sections.replacing.is_some()
                        {
                            ui.label(tr!(lang, "Answer the question in the right panel."));
                        }
                        let lines = ferritecad_ui::activity_lines(ui, activity);
                        answers.chosen.cancel = lines.cancel;
                        answers.chosen.cancel_create = lines.cancel_create;
                        answers.chosen.cancel_document = lines.cancel_document;
                        answers.chosen.cancel_export = lines.cancel_export;
                    });
            });
        });

    if view.sections.sketch.sheet.active
        && view.sections.form.is_none()
        && !modal
        && view.sections.replacing.is_none()
        && view.sections.open_over_new.is_none()
        && let Some(source) = view.scene.edit_source
    {
        egui::CentralPanel::default().show(ui, |ui| {
            view.sections.sketch.sheet.show(
                ui,
                source,
                activity.can_export,
                view.sections.creating,
            );
        });
        return answers;
    }

    egui::Panel::left(MODEL_ID)
        .default_size(MODEL_WIDTH.1)
        .size_range(width_range(window, MODEL_WIDTH, MODEL_SHARE))
        .show(ui, |ui| {
            ui.add_enabled_ui(!modal, |ui| {
                scrolled(ui, "ferritecad model scroll", |ui| {
                    if start {
                        crate::start_page::welcome(ui, activity, &mut answers.chosen);
                        ui.scope(|ui| {
                            ui.spacing_mut().interact_size = egui::vec2(ui.available_width(), 32.);
                            view.sections
                                .sketch
                                .step
                                .model(ui, None, activity.can_create_document);
                        });
                        ui.add_space(10.);
                        crate::language::menu(ui);
                        if let Some(message) = view.sections.dialog_failure {
                            ui.colored_label(ui.visuals().error_fg_color, message);
                        }
                        ferritecad_ui::create_panel(ui, view.sections.created);
                    } else {
                        model(ui, view, &mut answers);
                    }
                });
            });
        });

    egui::Panel::right(ACTIONS_ID)
        .default_size(ACTIONS_WIDTH.1)
        .size_range(width_range(window, ACTIONS_WIDTH, ACTIONS_SHARE))
        .show(ui, |ui| {
            let sections = &mut view.sections;
            if !sections.closing_form
                && sections.model_confirmation.is_none()
                && sections.sketch.operation_open()
            {
                let measuring = !sections.sketch.step.active()
                    && sections.model.as_ref().is_some_and(|(_, nav)| {
                        nav.dimension.is_some() || nav.measurement_status.is_some()
                    });
                ui.add_enabled_ui(!modal, |ui| {
                    // Reserve space below the form. Its fields already scroll.
                    if measuring {
                        ui.set_max_height((ui.available_height() - 125.).max(265.));
                    }
                    editors(ui, view, &mut answers, None);
                });
                if measuring && let Some((_, nav)) = &mut view.sections.model {
                    scrolled(ui, "measurement", |ui| {
                        ui.heading(tr!(lang, "Details"));
                        crate::dimension::details(ui, nav);
                    });
                }
            } else {
                scrolled(ui, "ferritecad actions scroll", |ui| {
                    if start {
                        ui.add_enabled_ui(!modal, |ui| {
                            crate::start_page::examples(
                                ui,
                                activity.can_create_document,
                                &mut answers.chosen,
                            );
                            recovery(ui, &mut view.sections, &mut answers);
                        });
                    } else {
                        actions(ui, view, &mut answers, sketch_strip.as_mut());
                    }
                });
            }
        });

    if !modal {
        view.sections.sketch.form_groups(ui.ctx());
    }
    if !modal
        && let Some(menu) = view.sections.model_menu.as_ref()
        && let Some(source) = view.scene.edit_source
    {
        let mut other = false;
        let idle = view.sections.model_available;
        let mut grouped = false;
        let (asked, close) = menu.draw(ui.ctx(), source, idle, |ui| {
            if let Some((tab, nav)) = &view.sections.model
                && menu.current(*tab, nav)
                && nav.picture
            {
                grouped = view.sections.sketch.group_menu(ui);
            }
            if let Some((tab, nav)) = &view.sections.model
                && menu.current(*tab, nav)
                && let Some(command) = commands::bar::Context::new(&view.scene, Some(nav), idle)
                    .with_language(lang)
                    .menu(ui)
            {
                pressed = Some(command);
            }
            if let Some((tab, nav)) = &view.sections.model
                && nav.picture
                && menu.current(*tab, nav)
            {
                other = view.sections.sketch.other.menu(ui);
            }
        });
        let close = close || other;
        if let Some(action) = asked {
            answers.chosen.model = Some(action);
        }
        if close || grouped || asked.is_some() || pressed.is_some() {
            *view.sections.model_menu = None;
        }
    }

    if let Some(command) = pressed {
        answers.chosen.tool_refusal = command.open(&view.scene, view.sections.sketch).err();
        if answers.chosen.tool_refusal.is_none() {
            view.sections.sketch.adopt_group(&view.scene);
        }
        ui.ctx().request_repaint();
    }

    // What no panel covers. Deliberately not a panel of its own: see the module
    // documentation.
    answers.central = ui.available_rect_before_wrap();
    if start {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_enabled_ui(!modal, |ui| {
                crate::start_page::recent_files(
                    ui,
                    view.sections.recent,
                    activity.can_open,
                    &mut answers.chosen,
                );
            });
        });
    }
    ui.ctx()
        .data_mut(|data| data.insert_temp(central_id(), answers.central));
    if let Some(form) = drawing {
        form.show(ui.ctx());
    }
    if let Some(entry) = view.sections.path_entry.as_deref_mut() {
        entry.show(ui.ctx(), view.sections.dialog_failure);
    }
    answers
}

/// The Model panel's contents.
fn model(ui: &mut egui::Ui, view: &mut View<'_>, answers: &mut Answers) {
    let lang = Language::from_ui(ui);
    let available = view.sections.model_available;
    let can_import = !view.sections.sketch.active()
        && !view.sections.creating
        && if view.scene.document.is_none() {
            view.activity.can_create_document && view.sections.form.is_none()
        } else {
            available.is_ok() && view.scene.edit_source.is_some()
        };
    view.sections
        .sketch
        .step
        .model(ui, view.scene.edit_source, can_import);
    let Some((tab, navigation)) = &mut view.sections.model else {
        ui.heading(tr!(lang, "Model"));
        ui.label(tr!(lang, "No document is open."));
        return;
    };
    let source = view.scene.edit_source;
    ui.horizontal(|ui| {
        ui.heading(tr!(lang, "Model"));
        if let Some((id, None, None)) = navigation.selected
            && let Some(s) = source.filter(|s| {
                s.axes.contains_key(&id)
                    || s.points.contains_key(&id)
                    || s.datum_planes.iter().any(|(object, _)| *object == id)
            })
        {
            let shown = navigation.shown_planes.contains(&id);
            if ui
                .button(
                    match (s.axes.contains_key(&id), s.points.contains_key(&id), shown) {
                        (true, _, true) => tr!(lang, "Hide axis"),
                        (true, _, false) => tr!(lang, "Show axis"),
                        (_, true, true) => tr!(lang, "Hide point"),
                        (_, true, false) => tr!(lang, "Show point"),
                        (_, _, true) => tr!(lang, "Hide plane"),
                        _ => tr!(lang, "Show plane"),
                    },
                )
                .clicked()
            {
                if shown {
                    navigation.shown_planes.remove(&id);
                } else {
                    navigation.shown_planes.insert(id);
                }
            }
        }
    });
    if !view.sections.sketch.combine.active()
        && let (Some(source), Some((id, None, None))) = (source, navigation.selected)
    {
        for &(owner, feature) in source.consumers.links(id) {
            if ui
                .link(phrases::consumed_by(lang, source.object_name(feature)))
                .clicked()
            {
                commands::select_row(source, navigation, (feature, Some(owner), None));
                navigation.picture = false;
                navigation.readout = None;
                navigation.clear_measurement = true;
                navigation.measurement_status = None;
                navigation.dimension = None;
                navigation.step_plane = None;
            }
        }
    }
    let display_rows: Vec<_> = source
        .map(|source| {
            source
                .model_tree
                .rows
                .iter()
                .filter(|row| row.parent.is_some() || !source.profiles.contains_key(&row.id.0))
                .map(|row| {
                    let (name, note) = display_tree_row(source, row, lang);
                    (row, name, note)
                })
                .collect()
        })
        .unwrap_or_default();
    let rows: Vec<ModelRow<'_>> = display_rows
        .iter()
        .map(|(row, name, note)| ModelRow {
            key: row.id,
            parent: row.parent,
            depth: row.depth,
            name: name.as_ref(),
            kind: &row.kind,
            note: note.as_ref(),
            solid_count: row.solid_count,
        })
        .collect();
    answers.chosen.model = ferritecad_ui::model_panel(
        ui,
        *tab,
        &rows,
        navigation,
        |row| {
            if !view.sections.creating {
                view.sections.sketch.region = None;
                if let Some(target) = &mut view.sections.sketch.target {
                    target.row(row);
                }
                view.sections.sketch.sweeps.choose_sketch(row.0);
                view.sections.sketch.combine.choose(row.0);
                view.sections.sketch.placement.row(row.0);
                view.sections.sketch.split.row(row.0);
                view.sections.sketch.planes.row(row.0);
                view.sections.sketch.chains = Default::default();
            }
        },
        |key| {
            source
                .map(|source| commands::offers(source, key, available, lang))
                .unwrap_or_default()
        },
    );
    if let Some(row) = navigation.hovered {
        crate::references::tree(ui, row.0);
    }
    view.sections
        .sketch
        .combine
        .hover(navigation.hovered.map(|r| r.0));
    view.sections
        .sketch
        .sweeps
        .hover_sketch(navigation.hovered.map(|row| row.0));
}

fn display_tree_row<'a>(
    source: &'a ExtrudeEditSource,
    row: &'a ferritecad_document::ModelTreeRow,
    lang: Language,
) -> (std::borrow::Cow<'a, str>, std::borrow::Cow<'a, str>) {
    let links = source.consumers.links(row.id.0);
    let name = if !links.is_empty() && lang == Language::Russian {
        let names = links
            .iter()
            .map(|&(_, id)| source.model_tree.labels.get(id))
            .collect::<Vec<_>>()
            .join(", ");
        let base = row
            .name
            .strip_suffix(&format!(" · in {names}"))
            .unwrap_or(&row.name);
        phrases::consumed_in_tree_name(lang, phrases::model_tree_name(lang, base).as_ref(), &names)
            .into()
    } else if lang == Language::Russian
        && let Some(conflict) = source.conflicts.iter().find(|c| c.sketch == row.id.0)
    {
        let label = row
            .name
            .strip_prefix("⚠ ")
            .map(|s| {
                if s == "Unnamed sketch" {
                    tr!(lang, "Unnamed sketch")
                } else {
                    s
                }
            })
            .unwrap_or(&row.name);
        let _ = conflict;
        format!("⚠ {label}").into()
    } else {
        phrases::model_tree_name(lang, &row.name)
    };
    let note =
        if let Some(hint) = row.input_hint.as_deref() {
            if lang == Language::English {
                std::borrow::Cow::Borrowed(hint)
            } else {
                let mut out = Vec::new();
                let mut rest = hint;
                if let Some(en_warn) = source.cut_warning(row.id.0, Language::English)
                    && let Some(after) = rest.strip_prefix(&en_warn)
                {
                    out.push(
                        source
                            .cut_warning(row.id.0, lang)
                            .expect("closed cut warning"),
                    );
                    rest = after.strip_prefix('\n').unwrap_or(after);
                }
                if let Some(after) = rest.strip_prefix(&row.note) {
                    out.push(phrases::model_tree_note(lang, &row.note).into_owned());
                    let tail = after.strip_prefix('\n').unwrap_or(after);
                    if !tail.is_empty() {
                        out.extend(tail.lines().map(|line| {
                            crate::language::messages::geometry(lang, line).into_owned()
                        }));
                    }
                } else if !rest.is_empty() {
                    out.push(phrases::model_tree_note(lang, rest).into_owned());
                }
                std::borrow::Cow::Owned(out.join("\n"))
            }
        } else if !links.is_empty() {
            let names = links
                .iter()
                .map(|&(_, id)| source.model_tree.labels.get(id))
                .collect::<Vec<_>>()
                .join(", ");
            phrases::consumed_in_tree_note(lang, &names).into()
        } else if let Some(conflict) = source.conflicts.iter().find(|c| c.sketch == row.id.0) {
            phrases::constraint_conflict_note(lang, &conflict.summary).into()
        } else {
            phrases::model_tree_note(lang, &row.note)
        };
    (name, note)
}

#[cfg(test)]
pub(crate) fn model_rows(source: Option<&ExtrudeEditSource>) -> Vec<ModelRow<'_>> {
    source
        .map(|source| {
            source
                .model_tree
                .rows
                .iter()
                .filter(|row| row.parent.is_some() || !source.profiles.contains_key(&row.id.0))
                .map(|row| ModelRow {
                    key: row.id,
                    parent: row.parent,
                    depth: row.depth,
                    name: &row.name,
                    kind: &row.kind,
                    note: row
                        .input_hint
                        .as_deref()
                        .unwrap_or_else(|| row_note(&row.note)),
                    solid_count: row.solid_count,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The Actions and Details panel's contents.
fn editors(
    ui: &mut egui::Ui,
    view: &mut View<'_>,
    answers: &mut Answers,
    strip: Option<&mut egui::Ui>,
) {
    let sections = &mut view.sections;
    let forms_scope = sections.forms_scope;
    let scene = &view.scene;
    if sections.sketch.target.is_some() {
        commands::bar::Target::form(ui, scene, sections.sketch, sections.creating);
        return;
    }
    in_tab_scope(ui, "tab-forms", forms_scope, |ui| {
        let outcome = if sections.sketch.operation_open() {
            sections
                .sketch
                .preview
                .form_outcome(sections.document_outcome, sections.creating)
        } else {
            sections.document_outcome
        };
        if let Some(tool) = sections.sketch.opened_command.take() {
            crate::ribbon::keys::remember(ui.ctx(), forms_scope, tool);
        }
        crate::operation::focus_first(ui, std::mem::take(&mut sections.sketch.focus_number));
        if let Some(source) = scene.edit_source
            && let Some((tab, navigation)) = &mut sections.model
        {
            sections.sketch.patterns.draw(
                ui,
                &mut sections.sketch.preview,
                source,
                navigation.selected,
                sections.creating,
                outcome,
            );
            sections.sketch.parameters.draw(
                ui,
                source,
                *tab,
                navigation,
                sections.model_available,
                &mut answers.chosen,
            );
        }
        sections
            .sketch
            .draw_choices(ui, sections.can_edit, scene.document, scene.edit_source);
        let running = sections.creating;
        sections.sketch.draw_with_strip(ui, strip, running, outcome);
        answers.editing_input =
            sections.sketch.input_target().is_some() || sections.sketch.step.repair().is_some();
        answers.preview = sections
            .sketch
            .take_preview(!running && !sections.closing_form);
    });
}

fn recovery(ui: &mut egui::Ui, sections: &mut Sections<'_>, answers: &mut Answers) {
    // Getting work back: the last window's files, crash copies, checkpoints.
    group(ui, "recovery", |ui| {
        answers.chosen.reopen = ferritecad_ui::reopen_panel(ui, sections.reopen);
        answers.chosen.recovery = ferritecad_ui::recovery_panel(ui, sections.recovery);
        if let Some((panel, name)) = &mut sections.checkpoints {
            answers.chosen.checkpoint = ferritecad_ui::checkpoint_panel(ui, *panel, name);
        }
    });
}

fn actions(
    ui: &mut egui::Ui,
    view: &mut View<'_>,
    answers: &mut Answers,
    strip: Option<&mut egui::Ui>,
) {
    let lang = Language::from_ui(ui);
    let activity = view.activity;
    let sections = &mut view.sections;

    if let Some(confirmation) = sections.model_confirmation {
        answers.chosen.confirm_delete = confirmation.draw(ui);
        return;
    }
    if sections.closing_form {
        // Only the question. The rest of the window is drawn disabled, and its
        // forms are not drawn at all: they are not what is being asked.
        ui.heading(tr!(lang, "Question"));
        answers.chosen.close_form = if let Some(losing) = sections.quit_new {
            ferritecad_ui::quit_new_panel(ui, losing)
        } else {
            ferritecad_ui::close_form_panel(ui, sections.close_form)
        };
        sections.document_outcome.draw(ui, "");
        if activity.can_cancel_document && ui.button(tr!(lang, "Cancel operation")).clicked() {
            answers.chosen.cancel_document = true;
        }
        return;
    }

    // What needs an answer, then what the last operations said.
    group(ui, "questions", |ui| {
        let stl = ferritecad_ui::stl_export_form(ui, sections.stl_form.as_deref_mut());
        if stl != ferritecad_ui::StlChoice::Waiting {
            answers.chosen.stl = stl;
        }
        answers.replace = ferritecad_ui::replace_confirmation(ui, sections.replacing);
        (answers.asked, answers.chosen.open_over_new) = ferritecad_ui::new_document_section(
            ui,
            sections.form.as_deref_mut(),
            sections.open_over_new,
        );
    });
    group(ui, "outcomes", |ui| {
        if let Some(message) = sections.dialog_failure {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        ferritecad_ui::create_panel(ui, sections.created);
        ferritecad_ui::export_panel(ui, sections.export);
    });

    recovery(ui, sections, answers);

    editors(ui, view, answers, strip);
    let sections = &mut view.sections;
    // What is in the picture and what is chosen in it.
    if let Some((_, nav)) = &mut sections.model {
        crate::dimension::details(ui, nav);
    }
    sections.sketch.viewport.draw_details(ui);
    if sections.sketch.viewport.projection_panel() {
        egui::CollapsingHeader::new(tr!(lang, "Model details"))
            .id_salt("Model details")
            .show(ui, |ui| model_details(ui, view, answers));
    } else {
        model_details(ui, view, answers);
    }
}

#[cfg(test)]
fn row_note(note: &str) -> &str {
    match note {
        "Profile reference; also listed in Objects" => "Profile reference",
        "Path reference, also listed in Objects" => "Path reference",
        other => other,
    }
}

fn part(ui: &mut egui::Ui, source: &ExtrudeEditSource) {
    let lang = Language::from_ui(ui);
    ui.heading(tr!(lang, "Part"));
    let unit = source.sketch_units.length_unit();
    if let Some((low, high)) = source.bounds {
        let spans = [0, 1, 2].map(|i| {
            let length = (f64::from(high[i]) - f64::from(low[i])) / unit.per_base_unit();
            if length != 0. && length < 0.001 {
                format!("{length:.3e}")
            } else {
                format!("{length:.3}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            }
        });
        ui.label(format!("{} {unit}", spans.join(" × ")))
            .on_hover_text(tr!(
                lang,
                "Displayed mesh extents along X, Y and Z, including hidden bodies."
            ));
    }
    let count = source.mass.bodies.len();
    ui.label(phrases::bodies_count(lang, count));
    if let Some(total) = source.mass.total {
        ui.label(
            phrases::mass_properties_description(lang, total, unit)
                .lines()
                .next()
                .unwrap_or_default(),
        );
    } else if count > 0 {
        ui.label(if source.mass.bodies.iter().any(|b| b.material.is_none()) {
            tr!(
                lang,
                "Select a body and set its material to calculate mass."
            )
        } else {
            tr!(lang, "Mass unavailable for this result.")
        });
    }
}

fn model_details(ui: &mut egui::Ui, view: &mut View<'_>, answers: &mut Answers) {
    let lang = Language::from_ui(ui);
    let sections = &mut view.sections;
    let scene = &view.scene;
    let nav = sections.model.as_ref().map(|(_, n)| &**n);
    let key = nav.and_then(|n| n.selected);
    let picture = nav.is_some_and(|n| n.picture) || key.is_none();
    let selected = scene.described.filter(|_| picture);
    let sketching = sections.sketch.viewport.active();
    if !sketching
        && selected.is_none()
        && key.is_none()
        && let Some(source) = scene.edit_source
    {
        part(ui, source);
        if let [sketch] = source.built_sketches.as_slice()
            && scene.definitions.is_empty()
        {
            crate::references::repair_link(ui, scene, *sketch);
        }
    }
    if let Some(readout) = nav.and_then(|n| n.readout.as_deref()) {
        ui.label(readout);
    }
    if let Some(selection) = selected {
        if let Some(source) = scene.edit_source {
            for name in scene.selection_names {
                crate::references::selection(ui, source, name);
            }
        }
        ferritecad_ui::selection_with_row(ui, selection, key.map(|k| k.0.to_string()));
    }
    if let Some(source) = scene.edit_source {
        if let Some(key) = key
            && let Some(row) = source.model_tree.rows.iter().find(|row| row.id == key)
        {
            let (row_name, row_note) = display_tree_row(source, row, lang);
            if selected.is_none() {
                ui.heading(row_name.as_ref());
            }
            if !matches!(
                row.note.as_str(),
                "History reference" | "Stored object; references do not imply ownership"
            ) && ui.label(row_note.as_ref()).hovered()
            {
                crate::references::tree(ui, key.0);
            }
            if !sketching {
                crate::references::repair_link(ui, scene, key.0);
            }
            crate::references::inputs(ui, source, key.0);
            crate::cuts::edit_note(ui, source, key.0);
            if selected.is_none() {
                ui.push_id(("row identifiers", key), |ui| {
                    egui::CollapsingHeader::new(tr!(lang, "Identifiers"))
                        .id_salt("Identifiers")
                        .show(ui, |ui| {
                            let id = key.0.to_string();
                            if ui.button(tr!(lang, "Copy UUID")).clicked() {
                                ui.ctx().copy_text(id.clone());
                            }
                            ui.monospace(id);
                        });
                });
            }
            if !sketching && let Some((tab, nav)) = &sections.model {
                let offers = commands::offers(source, key, sections.model_available, lang);
                if !offers.is_empty() {
                    ui.menu_button(tr!(lang, "Actions"), |ui| {
                        if let Some(edit) = ferritecad_ui::model_commands(ui, &offers) {
                            answers.chosen.model = Some(ferritecad_ui::ModelAction {
                                tab: *tab,
                                epoch: nav.epoch,
                                row: key,
                                edit,
                            });
                            ui.close();
                        }
                    });
                }
            }
        }
        let material = match (picture, scene.pick) {
            (
                true,
                commands::bar::Pick::Body(body)
                | commands::bar::Pick::Face(body, ..)
                | commands::bar::Pick::Edge(body, ..),
            ) => Some(body),
            _ => key.map(|k| k.1.unwrap_or(k.0)),
        };
        if let (Some(path), Some(id)) = (scene.document, material) {
            sections.sketch.material.draw(
                ui,
                source,
                path,
                id,
                matches!(sections.model_available, Ok(commands::Access::Idle)),
            );
        }
    }
    if !scene.definitions.is_empty() {
        #[cfg(test)]
        crate::interface_frame::tests::reveal(ui, "definitions");
        egui::CollapsingHeader::new(tr!(lang, "Visibility"))
            .id_salt("Visibility")
            .show(ui, |ui| {
                #[cfg(test)]
                crate::interface_frame::tests::count_rows(scene.definitions.len());
                let rows = ferritecad_ui::definitions_panel(
                    ui,
                    scene.definitions,
                    scene.chosen_row,
                    scene.offers,
                );
                answers.chosen.definition = rows.pressed;
                answers.chosen.row_visibility = rows.visibility;
                answers.pointed_row = rows.hovered;
            });
    }
    let selected_id = key.map(|k| k.0.to_string());
    let useful: Vec<_> = scene
        .solves
        .iter()
        .filter(|s| {
            sketching || !s.redundant.is_empty() || selected_id.as_deref() == Some(s.object)
        })
        .cloned()
        .collect();
    if !useful.is_empty() || scene.edit_source.is_some_and(|s| !s.conflicts.is_empty()) {
        crate::sketch_conflicts::panel(ui, &useful, scene.edit_source);
    }
}

/// The production layout with nothing in it to say: a window with no document,
/// no tabs and no messages. For the gates elsewhere that need the viewport's
/// rectangle exactly as the window finds it, without owners to build one from.
#[cfg(test)]
pub(crate) fn quiet_layout(
    ctx: &egui::Context,
    screen: (f32, f32),
    pixels_per_point: f32,
) -> Answers {
    let mut creates = crate::creates::Creates::default();
    let (form, sketch) = creates.forms();
    let sections = Sections {
        recent: &[],
        path_entry: None,
        dialog_failure: None,
        sketch,
        creating: false,
        stl_form: None,
        can_edit: false,
        document_outcome: Default::default(),
        export: None,
        replacing: None,
        form,
        open_over_new: None,
        closing_form: false,
        close_form: None,
        quit_new: None,
        created: None,
        reopen: Default::default(),
        recovery: Default::default(),
        checkpoints: None,
        tabs: ferritecad_ui::TabStrip {
            tabs: &[],
            available: Ok(()),
        },
        forms_scope: 0,
        model: None,
        model_confirmation: None,
        model_menu: &mut None,
        model_available: Ok(commands::Access::Idle),
    };
    let mut view = View {
        activity: Activity {
            line: "Ready",
            can_open: true,
            ..Activity::default()
        },
        sections,
        scene: Scene {
            document: None,
            sketches: None,
            pick: Default::default(),
            edit_source: None,
            definitions: &[],
            chosen_row: None,
            offers: &[],
            selection_names: &[],
            described: None,
            solves: &[],
        },
    };
    ctx.set_pixels_per_point(pixels_per_point);
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(screen.0, screen.1),
        )),
        ..Default::default()
    };
    let mut answers = Answers::default();
    // A few frames, for the panels to find their sizes as they do in a window.
    for _ in 0..4 {
        let mut out = ctx.run_ui(raw.clone(), |ui| answers = compose(ui, &mut view));
        out.textures_delta.clear();
    }
    answers
}

/// Floating windows are roots in egui: `Window::new` otherwise derives its ID
/// only from the title and ignores the parent Ui's tab scope. Include that scope
/// explicitly so their fields, text undo state and focus belong to one tab too.
pub(crate) fn form_window<'a>(ui: &egui::Ui, title: &'a str) -> egui::Window<'a> {
    let window = egui::Window::new(title).id(ui.make_persistent_id(("form-window", title)));
    // §31B: a form first appears in front of the viewport, not on the panels
    // beside it. Only where it first appears: it is the person's to move.
    match central_of(ui.ctx()) {
        Some(central) => window.default_pos(central.min + egui::vec2(16.0, 16.0)),
        None => window,
    }
}
