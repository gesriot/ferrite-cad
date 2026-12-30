// SPDX-License-Identifier: MIT
use super::{Command, Group, Icon, Tile, keys, strip};
use crate::{
    commands::{Chosen, bar},
    workspace::View,
};
use egui::Ui;
use ferritecad_ui::{self as panel, Activity, TabBlock, TabChoice, TabStrip};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    #[default]
    Model,
    Sketch,
    Inspect,
    View,
}

/// Keep the user's last ordinary tab while a sketch owns the strip.
/// A parked draft returning from a different document counts as an entry.
#[derive(Clone, Copy, Debug, Default)]
struct Tabs {
    ordinary: Tab,
    editing: Option<(u64, Tab)>,
}
impl Tabs {
    fn active(&mut self, sketch: Option<u64>) -> &mut Tab {
        if self.editing.map(|(owner, _)| owner) != sketch {
            self.editing = sketch.map(|owner| (owner, Tab::Sketch));
        }
        match &mut self.editing {
            Some((_, tab)) => tab,
            None => &mut self.ordinary,
        }
    }
}

#[derive(Clone, Copy)]
struct Action {
    command: Command,
    denied: Option<&'static str>,
    apply: fn(&mut panel::Chosen),
}

impl Action {
    fn draw(self, ui: &mut Ui, tile: Tile, chosen: &mut Chosen) {
        if self
            .command
            .button(ui, tile, self.denied, false, None)
            .clicked()
        {
            (self.apply)(&mut chosen.window);
            if matches!(tile, Tile::Menu) {
                ui.close();
            }
        }
    }
}

fn files(a: Activity<'_>) -> [Action; 12] {
    use Icon::*;
    let busy = "Finish the current operation or dialog first.";
    let export = "Open a document and finish the current operation before exporting.";
    let action = |name, icon, help, key, enabled: bool, reason, apply| Action {
        command: Command::new(name, icon, help, key),
        denied: (!enabled).then_some(reason),
        apply,
    };
    [
        action(
            panel::NEW_DOCUMENT,
            New,
            "Create a document.",
            "Primary+N",
            a.can_create_document,
            busy,
            |c| c.new_document = true,
        ),
        action(
            "Open…",
            Open,
            "Open a document in a tab.",
            "Primary+O",
            a.can_open,
            busy,
            |c| c.open = true,
        ),
        action(
            panel::SAVE,
            Save,
            "Write the accepted changes to disk.",
            "Primary+S",
            a.can_save,
            "An idle document with unsaved changes is required.",
            |c| c.save = true,
        ),
        action(
            panel::UNDO_DOCUMENT,
            Undo,
            "Take back the last accepted change.",
            "Primary+Z",
            a.can_undo_document,
            "Finish editing and make a change to undo.",
            |c| c.undo_document = true,
        ),
        action(
            panel::REDO_DOCUMENT,
            Redo,
            "Restore the last change you undid.",
            "Primary+Shift+Z",
            a.can_redo_document,
            "Finish editing and undo a change first.",
            |c| c.redo_document = true,
        ),
        action(
            panel::SAVE_AS,
            SaveAs,
            "Write the accepted model to a new file.",
            "Primary+Shift+S",
            a.can_save_as,
            "Open a document and finish the current operation.",
            |c| c.save_as = true,
        ),
        action(
            "Export STEP…",
            Step,
            "Save the accepted model as STEP.",
            "",
            a.can_export,
            export,
            |c| c.export_step = true,
        ),
        action(
            panel::EXPORT_FBX,
            Fbx,
            "Save the accepted model as FBX.",
            "",
            a.can_export,
            export,
            |c| c.export = true,
        ),
        action(
            "Export 3MF…",
            Stl,
            "Prepare selected solids and STEP components for printing.",
            "",
            a.can_export,
            export,
            |c| c.stl = panel::StlChoice::BeginThreeMf,
        ),
        action(
            "Export STL…",
            Stl,
            "Prepare a solid for STL export.",
            "",
            a.can_export_stl,
            "Open a document with a solid and finish the current operation.",
            |c| c.stl = panel::StlChoice::Begin,
        ),
        Action {
            command: Command::new(DXF, Dxf, "Save a sketch or a planar face as DXF.", ""),
            denied: match a.dxf_sources.len() {
                _ if !a.can_export => Some(export),
                0 => Some("Select a planar face or draw a sketch first."),
                _ => None,
            },
            apply: |c| c.export_dxf = Some(0),
        },
        action(
            "Drawing…",
            Drawing,
            "Preview drawing views and save the sheet as SVG.",
            "",
            a.can_export,
            export,
            |c| c.drawing = true,
        ),
    ]
}

const DXF: &str = "Export DXF…";

/// One outline is exported at once. Several are listed by name.
fn dxf_menu(ui: &mut Ui, a: Activity<'_>, chosen: &mut Chosen) {
    ui.menu_button("Export DXF", |ui| {
        if let Some(i) = dxf_choices(ui, a) {
            chosen.window.export_dxf = Some(i);
            ui.close();
        }
    });
}

fn dxf_choices(ui: &mut Ui, a: Activity<'_>) -> Option<usize> {
    egui::ScrollArea::vertical()
        .max_height(280.)
        .show(ui, |ui| {
            let mut selected = None;
            for (i, name) in a.dxf_sources.iter().enumerate() {
                if ui.button(*name).clicked() {
                    selected = Some(i);
                }
            }
            selected
        })
        .inner
}

fn choose_dxf(ctx: &egui::Context, a: Activity<'_>, chosen: &mut Chosen) {
    if let Some(index) = keys::choices(
        ctx,
        egui::Id::new(DXF),
        "Choose a DXF outline",
        a.can_export && !a.dxf_sources.is_empty(),
        |ui| dxf_choices(ui, a),
    ) {
        chosen.window.export_dxf = Some(index);
    }
}

fn searched_file(ctx: &egui::Context, action: Action, a: Activity<'_>, chosen: &mut Chosen) {
    if action.command.name == DXF && a.dxf_sources.len() > 1 {
        keys::choose(ctx, egui::Id::new(DXF));
    } else {
        (action.apply)(&mut chosen.window);
    }
}

fn documents(
    ui: &mut Ui,
    strip: TabStrip<'_>,
    has_sizes: bool,
    mut selector: impl FnMut(&mut Ui),
) -> TabChoice {
    let mut choice = TabChoice::Waiting;
    let enabled = strip.available.is_ok();
    let reason = match strip.available {
        Err(TabBlock::Operation(reason)) => reason,
        Err(TabBlock::Gesture) => "Finish the current gesture first.",
        Ok(()) => "",
    };
    let mut tab = |ui: &mut Ui, label: &panel::TabLabel<'_>, width: f32| {
        let name = panel::tab_title(label);
        let button = egui::Button::selectable(label.active, &name).truncate();
        let response = ui
            .add_enabled_ui(enabled || label.active, |ui| {
                ui.add_sized([width, 20.], button)
            })
            .inner;
        if response
            .on_hover_ui(|ui| {
                ui.label(&name);
                if !label.description.is_empty() {
                    ui.weak(label.description);
                }
            })
            .on_disabled_hover_text(reason)
            .clicked()
            && !label.active
        {
            choice = TabChoice::Show(label.key);
        }
        if label.active && has_sizes {
            selector(ui);
        }
        if ui
            .add_enabled(enabled, egui::Button::new(panel::CLOSE_TAB).small())
            .on_disabled_hover_text(reason)
            .on_hover_text(format!("Close {}", label.name))
            .clicked()
        {
            choice = TabChoice::Close(label.key);
        }
    };
    let space = ui.available_width() - if has_sizes { 100. } else { 0. };
    let slots = (space / 120.).floor().max(1.) as usize;
    let overflow = strip.tabs.len() > slots;
    let start = if overflow {
        strip
            .tabs
            .iter()
            .position(|t| t.active)
            .unwrap_or(0)
            .saturating_sub(slots - 1)
    } else {
        0
    };
    let width = ((space - if overflow { 50. } else { 0. })
        / strip.tabs.len().min(slots).max(1) as f32
        - 36.)
        .min(170.);
    for label in strip.tabs.iter().skip(start).take(slots) {
        tab(ui, label, width);
    }
    if overflow {
        ui.menu_button("All", |ui| {
            for label in strip.tabs {
                ui.horizontal(|ui| tab(ui, label, 240.));
            }
        })
        .response
        .on_hover_text("Show all document tabs");
    }
    choice
}

fn views() -> &'static [Group<Command>] {
    use Icon::*;
    const GROUPS: &[Group<Command>] = &[
        Group(
            "Frame",
            &[
                Command::new(
                    "Frame",
                    Frame,
                    "Fit the selected item in the viewport.",
                    panel::FRAME_KEY,
                ),
                Command::new(
                    "Fit all",
                    Fit,
                    "Fit all visible geometry in the viewport.",
                    panel::FRAME_ALL_KEY,
                ),
            ],
        ),
        Group(
            "Orientation",
            &[
                Command::new(
                    "Iso",
                    Iso,
                    "Look along the isometric direction.",
                    "7 / Home / Primary+7",
                ),
                Command::new(
                    "Front",
                    Front,
                    "Look at the front of the model.",
                    "1 / Primary+1",
                ),
                Command::new(
                    "Back",
                    Back,
                    "Look at the back of the model.",
                    "2 / Primary+2",
                ),
                Command::new(
                    "Left",
                    Left,
                    "Look at the model from the left.",
                    "3 / Primary+3",
                ),
                Command::new(
                    "Right",
                    Right,
                    "Look at the model from the right.",
                    "4 / Primary+4",
                ),
                Command::new("Top", Top, "Look down on the model.", "5 / Primary+5"),
                Command::new("Bottom", Bottom, "Look up at the model.", "6 / Primary+6"),
            ],
        ),
        Group(
            "Camera",
            &[Command::new(
                "Projection",
                Projection,
                "Switch between perspective and orthographic projection.",
                panel::PROJECTION_KEY,
            )],
        ),
        Group(
            "Visibility",
            &[
                Command::new("Hide", Hide, "Hide the selected item.", panel::HIDE_KEY),
                Command::new(
                    "Isolate",
                    Isolate,
                    "Hide everything except the selected item.",
                    panel::ISOLATE_KEY,
                ),
                Command::new(
                    "Show all",
                    Show,
                    "Reveal every hidden item.",
                    panel::SHOW_ALL_KEY,
                ),
                Command::new("Restore", Restore, "Undo the last visibility change.", ""),
            ],
        ),
    ];
    GROUPS
}

fn view_reason(c: Command, a: Activity<'_>) -> Option<&'static str> {
    use Icon::*;
    match c.icon {
        Frame if !a.can_frame_selection => Some("Select geometry with a visible extent."),
        Fit if !a.can_frame_scene => Some("Show geometry to frame."),
        Hide if !a.can_hide => Some("Select a visible item."),
        Isolate if !a.can_isolate => Some("Select one of two or more visible items."),
        Show if !a.can_show_all => Some("Hide an item first."),
        Restore if !a.can_undo_visibility => Some("Change visibility first."),
        _ => None,
    }
}

fn apply_view(c: Command, chosen: &mut Chosen) {
    use Icon::*;
    match c.icon {
        Frame => chosen.frame = true,
        Fit => chosen.frame_all = true,
        Hide => chosen.hide = true,
        Isolate => chosen.isolate = true,
        Show => chosen.show_all = true,
        Restore => chosen.undo_visibility = true,
        Projection => chosen.projection = true,
        _ => {
            chosen.view = panel::VIEWS
                .iter()
                .find(|(_, name, _)| *name == c.name)
                .map(|v| v.0)
        }
    }
}

fn view_commands(ui: &mut Ui, a: Activity<'_>, chosen: &mut Chosen) {
    use Icon::*;
    let (mut row, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.), egui::Sense::hover());
    row.max.x -= 90.;
    strip(
        &mut ui.new_child(egui::UiBuilder::new().max_rect(row)),
        0,
        views(),
        |mut c| {
            if c.icon == Projection {
                c.name = "Orthographic";
            }
            c
        },
        |ui, c, tile| {
            let reason = view_reason(c, a);
            let mut c = c;
            if c.icon == Projection {
                c.name = if a.orthographic {
                    "Orthographic"
                } else {
                    "Perspective"
                };
            }
            if c.button(ui, tile, reason, false, None).clicked() {
                apply_view(c, chosen);
                if matches!(tile, Tile::Menu) {
                    ui.close();
                }
            }
        },
    );
    let mut menu = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
        row.right_top() + egui::vec2(8., 10.),
        egui::vec2(80., 28.),
    )));
    crate::theme::menu(&mut menu);
}

fn inspections() -> &'static [Group<Command>] {
    use Icon::*;
    const GROUPS: &[Group<Command>] = &[
        Group(
            "Inspect",
            &[
                Command::new(
                    "Measure",
                    Measure,
                    "Read the current selection or measure between two items.",
                    "Shift+click",
                ),
                Command::new(
                    "Section",
                    Section,
                    "Toggle a section through the model.",
                    "X",
                ),
            ],
        ),
        Group(
            "Body",
            &[
                Command::new(
                    "Mass",
                    Mass,
                    "Show material and mass properties for the selected body.",
                    "",
                ),
                Command::new("Size", Size, "Show body dimensions, volume and area.", ""),
            ],
        ),
    ];
    GROUPS
}

fn inspected_body<'a>(
    view: &View<'a>,
) -> Option<(
    &'a crate::sketch_facts::Source,
    &'a ferritecad_eval::BodyMass,
)> {
    let nav = view.sections.model.as_ref().map(|(_, n)| &**n);
    let source = view.scene.edit_source;
    let id = nav.and_then(|n| {
        if n.picture {
            match view.scene.pick {
                bar::Pick::Body(id) | bar::Pick::Face(id, ..) | bar::Pick::Edge(id, _) => Some(id),
                _ => None,
            }
        } else {
            n.selected.map(|key| key.0)
        }
    });
    source
        .zip(id)
        .and_then(|(s, id)| s.mass.bodies.iter().find(|b| b.body == id).map(|b| (s, b)))
}

fn inspection_reason(icon: Icon, view: &View<'_>) -> Option<&'static str> {
    let nav = view.sections.model.as_ref().map(|(_, n)| &**n);
    match icon {
        _ if view.scene.document.is_none() => Some("Open a document first."),
        Icon::Mass if inspected_body(view).is_none() => {
            Some("Select a body in the model tree or its geometry.")
        }
        Icon::Size
            if inspected_body(view).is_none()
                || nav.is_none_or(|n| n.picture || n.dimension.is_some()) =>
        {
            Some("Select a body in the model tree.")
        }
        _ => None,
    }
}

fn inspect(
    ui: &mut Ui,
    view: &View<'_>,
    chosen: &mut Chosen,
    section: bool,
    requested: Option<Icon>,
) {
    use Icon::*;
    let nav = view.sections.model.as_ref().map(|(_, n)| &**n);
    let body = inspected_body(view);
    let name = body.map(|(s, b)| format!("Body {}", s.object_name(b.body)));
    let readout = nav.and_then(|n| n.readout.as_deref());
    strip(
        ui,
        0,
        inspections(),
        |c| c,
        |ui, c, tile| {
            let reason = inspection_reason(c.icon, view);
            let activate = requested == Some(c.icon) && reason.is_none();
            let r = c.button(
                ui,
                tile,
                reason,
                c.icon == Section && section,
                name.as_deref(),
            );
            if c.icon == Section {
                chosen.section |= activate || r.clicked();
                return;
            }
            if !r.enabled() {
                return;
            }
            let mut menu = egui::Popup::menu(&r).width(260.);
            if activate {
                menu = menu.open_memory(egui::SetOpenCommand::Bool(true));
            }
            menu.show(|ui| {
                ui.strong(c.name);
                if c.icon != Measure && let Some(name) = &name {
                    ui.label(name);
                }
                match c.icon {
                    Mass => {
                        if let Some((source, body)) = body {
                            let unit = source.sketch_units.length_unit();
                            if let Some(material) = &body.material {
                                ui.label(material.description(unit));
                                if let Some(properties) = body.properties {
                                    ui.label(properties.description(unit));
                                } else {
                                    ui.label("Mass unavailable for this result.");
                                }
                            } else {
                                ui.label("Choose a material in Details to calculate mass.");
                            }
                        }
                    }
                    Size => {
                        ui.label(readout.unwrap_or("Select a body to see its dimensions."));
                    }
                    _ => {
                        if let Some(nav) = nav {
                            if let Some(m) = &nav.dimension {
                                if let Some((label, value)) = &m.primary {
                                    ui.label(format!("{label}  {value}"));
                                }
                                ui.label(format!("Minimum  {}", m.minimum));
                                ui.label(&m.delta);
                            } else if let Some(text) = nav.measurement_status.as_deref().or(readout) {
                                ui.label(text);
                            }
                        }
                        ui.label("Select an item, then Shift+click a second item to measure between them.");
                    }
                }
            });
        },
    );
}

pub(crate) fn top<'a>(
    ui: &mut Ui,
    view: &mut View<'a>,
    chosen: &mut Chosen,
    section: bool,
    sketch_strip: &mut Option<Ui>,
) -> Option<bar::Press<'a>> {
    let a = view.activity;
    ui.spacing_mut().item_spacing = egui::vec2(3., 0.);
    ui.horizontal(|ui| {
        let actions = files(a);
        ui.menu_button("File", |ui| {
            ui.set_width(340.);
            for action in &actions[5..] {
                if action.command.name == DXF && a.can_export && a.dxf_sources.len() > 1 {
                    dxf_menu(ui, a, chosen);
                } else {
                    action.draw(ui, Tile::Menu, chosen);
                }
            }
            ui.separator();
            if ui.button("Keyboard shortcuts    ?").clicked() {
                keys::send(ui.ctx(), '?');
                ui.close();
            }
            crate::start_page::file_menu(ui, view.sections.recent, a.can_open, chosen);
        });
        for action in &actions[..5] {
            action.draw(ui, Tile::Quick, chosen);
        }
        ui.separator();
        let source = view.scene.edit_source.filter(|s| s.sizes.is_some());
        chosen.tab = documents(ui, view.sections.tabs, source.is_some(), |ui| {
            if let Some(source) = source
                && let Some(request) = view.sections.sketch.parameters.selector(
                    ui,
                    source,
                    view.sections.model_available,
                )
            {
                chosen.parameter = Some(request);
            }
        });
    });
    if !ui.is_enabled()
        || view.sections.open_over_new.is_some()
        || view.sections.replacing.is_some()
    {
        keys::dismiss(ui.ctx());
    }
    choose_dxf(ui.ctx(), a, chosen);
    let model_form = view.sections.sketch.active();
    if model_form {
        view.sections.sketch.sheet.active = false;
    }
    if view.sections.form.is_none()
        && view.sections.sketch.sheet.tabs(
            ui,
            view.scene.edit_source,
            !model_form && !view.sections.creating,
        )
    {
        keys::dismiss(ui.ctx());
        return None;
    }
    let editing = view.sections.sketch.viewport.active();
    if keys::open(ui.ctx()) && !keys::searching(ui.ctx()) {
        let binding = |c: Command| (c.key, c.name);
        let mut file: Vec<_> = files(a).iter().map(|a| binding(a.command)).collect();
        file.push(("Primary+W", "Close tab"));
        keys::help(
            ui.ctx(),
            &[
                (
                    "Commands",
                    vec![
                        ("S", "Find a command"),
                        ("?", "Keyboard shortcuts"),
                        ("Space", "Repeat model command on current selection"),
                    ],
                ),
                (
                    "Model",
                    bar::tools().map(|tool| binding(tool.command())).collect(),
                ),
                ("Sketch", crate::sketch_mode::shortcuts().collect()),
                (
                    "Operations",
                    vec![("Enter", "Apply operation"), ("Esc", "Cancel operation")],
                ),
                (
                    "View",
                    views()
                        .iter()
                        .flat_map(|g| g.1)
                        .copied()
                        .map(binding)
                        .chain([("X", "Toggle section")])
                        .collect(),
                ),
                ("File", file),
            ],
        );
    }
    let mut requested = None;
    let mut inspection = None;
    if !editing {
        let context = bar::Context::new(
            &view.scene,
            view.sections.model.as_ref().map(|(_, nav)| &**nav),
            view.sections.model_available,
        );
        if let Some(c) = keys::take(ui.ctx()) {
            if c == 'x' && inspection_reason(Icon::Section, view).is_none() {
                chosen.section = true;
            } else if let Some(tool) = bar::tools().find(|t| t.command().matches_key(c)) {
                requested = context.launch(ui, tool);
            }
        } else if !keys::open(ui.ctx())
            && ui.is_enabled()
            && !ui.ctx().egui_wants_keyboard_input()
            && !egui::Popup::is_any_open(ui.ctx())
            && matches!(
                view.sections.model_available,
                Ok(crate::commands::Access::Idle)
            )
            && let Some(tool) = keys::last(ui.ctx(), view.sections.forms_scope)
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space))
        {
            requested = context.launch(ui, tool);
        } else if keys::searching(ui.ctx()) {
            #[derive(Clone, Copy)]
            enum Target {
                Model(bar::Tool),
                File(Action),
                View(Command),
                Inspect(Icon),
            }
            let model = bar::tools().map(|t| (Target::Model(t), t.command(), context.reason(t)));
            let file = files(a)
                .into_iter()
                .map(|a| (Target::File(a), a.command, a.denied.map(str::to_owned)));
            let inspect = inspections().iter().flat_map(|g| g.1).copied().map(|c| {
                (
                    Target::Inspect(c.icon),
                    c,
                    inspection_reason(c.icon, view).map(str::to_owned),
                )
            });
            let view = views()
                .iter()
                .flat_map(|g| g.1)
                .copied()
                .map(|c| (Target::View(c), c, view_reason(c, a).map(str::to_owned)));
            match keys::search(ui, model.chain(file).chain(view).chain(inspect)) {
                Some(Target::Model(tool)) => requested = context.launch(ui, tool),
                Some(Target::File(action)) => searched_file(ui.ctx(), action, a, chosen),
                Some(Target::Inspect(icon)) => inspection = Some(icon),
                Some(Target::View(command)) => apply_view(command, chosen),
                None => {}
            }
        }
    }
    let key = egui::Id::new("command tab");
    let mut state = ui
        .ctx()
        .data(|d| d.get_temp::<Tabs>(key))
        .unwrap_or_default();
    let editing = view
        .sections
        .sketch
        .viewport
        .active()
        .then_some(view.sections.forms_scope);
    let active = state.active(editing);
    if inspection.is_some() {
        *active = Tab::Inspect;
    }
    if editing.is_some() && (keys::searching(ui.ctx()) || keys::letter_pending(ui.ctx())) {
        *active = Tab::Sketch;
    }
    // In a wide window put the tab selector beside the groups, on the second
    // line. Leave the same viewport for an empty window and its first model.
    let wide = ui.available_width() >= 1380.;
    let height = if wide { 48. } else { 66. };
    let (mut row, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );
    if view.scene.document.is_none() {
        let mut start = ui.new_child(egui::UiBuilder::new().max_rect(row));
        start.menu_button("View", crate::theme::menu);
        return requested;
    }
    let tabs = if wide {
        let start = row.left_center() - egui::vec2(0., 9.);
        row.min.x += 210.;
        egui::Rect::from_min_size(start, egui::vec2(208., 18.))
    } else {
        let start = row.min;
        row.min.y += 18.;
        egui::Rect::from_min_size(start, egui::vec2(row.width(), 18.))
    };
    let mut selector = ui.new_child(egui::UiBuilder::new().max_rect(tabs));
    selector.horizontal(|ui| {
        for (tab, label) in [
            (Tab::Model, "Model"),
            (Tab::Sketch, "Sketch"),
            (Tab::Inspect, "Inspect"),
            (Tab::View, "View"),
        ] {
            if tab == Tab::Sketch && editing.is_none() {
                continue;
            }
            if ui.selectable_label(*active == tab, label).clicked() {
                *active = tab;
            }
        }
    });
    let active = *active;
    ui.ctx().data_mut(|d| d.insert_temp(key, state));
    let mut commands = ui.new_child(egui::UiBuilder::new().max_rect(row).id_salt(active as u8));
    let ui = &mut commands;
    match active {
        Tab::Sketch => *sketch_strip = Some(commands),
        Tab::Model => {
            return bar::Context::new(
                &view.scene,
                view.sections.model.as_ref().map(|(_, nav)| &**nav),
                view.sections.model_available,
            )
            .bar(ui)
            .or(requested);
        }
        Tab::View => view_commands(ui, a, chosen),
        Tab::Inspect => inspect(ui, view, chosen, section, inspection),
    }
    requested
}

#[cfg(test)]
mod document_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sketch_mode::tests::widgets::{clicks, rect};
    use egui::{Context, Event, Key, Modifiers, RawInput, Rect};

    #[test]
    fn entering_a_sketch_selects_its_tab_and_leaving_restores_the_previous_one() {
        for previous in [Tab::View, Tab::Inspect, Tab::Model] {
            let mut tabs = Tabs::default();
            *tabs.active(None) = previous;
            assert_eq!(*tabs.active(Some(1)), Tab::Sketch);
            *tabs.active(Some(1)) = Tab::View;
            assert_eq!(*tabs.active(Some(1)), Tab::View);
            assert_eq!(*tabs.active(Some(2)), Tab::Sketch);
            assert_eq!(*tabs.active(None), previous);
        }
    }

    #[test]
    fn file_actions_keep_their_gates_and_routes() {
        let all = files(Activity {
            can_create_document: true,
            can_open: true,
            can_save: true,
            can_save_as: true,
            can_undo_document: true,
            can_redo_document: true,
            can_export: true,
            can_export_stl: true,
            dxf_sources: &["Profile"],
            ..Default::default()
        });
        let mut chosen = panel::Chosen::default();
        for (blocked, ready) in files(Activity::default()).into_iter().zip(all) {
            assert!(blocked.denied.is_some_and(|s| !s.is_empty()));
            assert!(ready.denied.is_none());
            assert!(!ready.command.help.is_empty());
            (ready.apply)(&mut chosen);
        }
        assert!(chosen.open && chosen.new_document && chosen.save && chosen.save_as);
        assert!(chosen.undo_document && chosen.redo_document);
        assert!(chosen.export_step && chosen.export && chosen.stl == panel::StlChoice::Begin);
        assert!(chosen.export_dxf == Some(0) && chosen.drawing);
    }

    #[test]
    fn several_outlines_are_chosen_by_name_in_the_file_menu() {
        let ctx = Context::default();
        let a = Activity {
            can_export: true,
            dxf_sources: &["Selected face", "Profile"],
            ..Default::default()
        };
        let action = files(a)
            .into_iter()
            .find(|f| f.command.name == DXF)
            .expect("DXF");
        assert!(action.denied.is_none());
        let mut chosen = Chosen::default();
        let mut frame = |events| {
            let mut out = ctx.run_ui(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ui| dxf_menu(ui, a, &mut chosen),
            );
            out.textures_delta.clear();
            out
        };
        for name in ["Export DXF", "Profile"] {
            frame(vec![]);
            let at = rect(&frame(vec![]), name, true).center();
            frame(clicks(at));
        }
        assert_eq!(chosen.window.export_dxf, Some(1));
    }

    #[test]
    fn search_for_dxf_waits_for_the_named_outline() {
        let ctx = Context::default();
        let a = Activity {
            can_export: true,
            dxf_sources: &["Face", "Profile"],
            ..Default::default()
        };
        let frame = |events| {
            let mut chosen = Chosen::default();
            let mut out = ctx.run_ui(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    choose_dxf(ui.ctx(), a, &mut chosen);
                    if let Some(action) = keys::search(
                        ui,
                        files(a)
                            .into_iter()
                            .map(|f| (f, f.command, f.denied.map(str::to_owned))),
                    ) {
                        searched_file(ui.ctx(), action, a, &mut chosen);
                    }
                },
            );
            out.textures_delta.clear();
            (out, chosen.window.export_dxf)
        };
        keys::send(&ctx, 's');
        frame(vec![]);
        frame(vec![Event::Text("dxf".into())]);
        assert_eq!(frame(vec![key(Key::Enter)]).1, None);
        frame(vec![]);
        let at = rect(&frame(vec![]).0, "Profile", true).center();
        assert_eq!(frame(clicks(at)).1, Some(1));
        assert!(!keys::open(&ctx));
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn icon_only_buttons_report_their_name_on_activation() {
        let ctx = Context::default();
        let command = Command::new(
            "Fit all",
            Icon::Fit,
            "Fit visible geometry.",
            panel::FRAME_ALL_KEY,
        );
        let frame = |events| {
            let mut center = egui::Pos2::ZERO;
            let mut out = ctx.run_ui(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    center = command
                        .button(ui, Tile::Strip(22., false), None, false, None)
                        .rect
                        .center();
                },
            );
            out.textures_delta.clear();
            (center, out)
        };
        let (at, _) = frame(vec![]);
        let (_, out) = frame(clicks(at));
        assert!(out.platform_output.events.iter().any(|e| {
            let info = e.widget_info();
            info.typ == egui::WidgetType::Button && info.label.as_deref() == Some(command.name)
        }));
    }

    #[test]
    fn view_keys_and_buttons_stay_together_at_both_scales() {
        for width in [988., 1280., 1920.] {
            for scale in [1., 2.] {
                let ctx = Context::default();
                ctx.set_pixels_per_point(scale);
                let frame = |events| {
                    let mut chosen = Chosen::default();
                    let raw = RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(width, 768.),
                        )),
                        events,
                        ..Default::default()
                    };
                    let mut output = ctx.run_ui(raw, |ui| {
                        view_commands(
                            ui,
                            Activity {
                                can_frame_scene: true,
                                can_frame_selection: true,
                                ..Default::default()
                            },
                            &mut chosen,
                        )
                    });
                    output.textures_delta.clear();
                    (chosen, output)
                };
                frame(vec![]);
                let (_, out) = frame(vec![]);
                for &(view, name, _) in panel::VIEWS {
                    let bounds = rect(&out, name, false);
                    assert!(bounds.right() <= width);
                    assert_eq!(frame(clicks(bounds.center())).0.view, Some(view));
                }
                let id = |name: &str| {
                    ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new(("command focus", name))))
                        .expect("command")
                };
                let first = id("Frame");
                let second = id("Fit all");
                ctx.memory_mut(|m| m.surrender_focus(m.focused().unwrap_or(egui::Id::NULL)));
                frame(vec![key(Key::Tab)]);
                frame(vec![]);
                assert!(ctx.memory(|m| m.has_focus(first)));
                frame(vec![key(Key::ArrowRight)]);
                frame(vec![]);
                assert!(ctx.memory(|m| m.has_focus(second)));
                assert!(frame(vec![key(Key::Enter)]).0.frame_all);
            }
        }
    }
}
