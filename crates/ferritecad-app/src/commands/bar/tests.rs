// SPDX-License-Identifier: MIT
#![allow(clippy::panic, reason = "a missing editor must fail the test")]
use super::*;
use crate::commands::Access;
use std::path::Path;

fn scene<'a>(path: &'a Path, source: &'a Source) -> Scene<'a> {
    Scene {
        document: Some(path),
        edit_source: Some(source),
        sketches: None,
        pick: Pick::None,
        definitions: &[],
        chosen_row: None,
        offers: &[],
        selection_names: &[],
        described: None,
        solves: &[],
    }
}

/// Exercise the shared toolbar in the dirty-session tests. These fixtures read
/// the file without a renderer, so supply the projection of their known solid.
pub(crate) fn add_entry(
    ui: &mut egui::Ui,
    editor: &mut Editor,
    path: &Path,
    source: &Source,
    body: ObjectId,
    idle: bool,
) {
    let mut source = source.clone();
    let key = (body, None, None);
    source
        .model_tree
        .rows
        .iter_mut()
        .find(|r| r.id == key)
        .expect("body")
        .solid_count = Some(1);
    let scene = scene(path, &source);
    let nav = ModelNavigation {
        selected: Some(key),
        ..Default::default()
    };
    let available = if idle { Ok(Access::Idle) } else { Err("Busy") };
    if let Some(command) = Context::new(&scene, Some(&nav), available).bar(ui) {
        assert_eq!(
            command.open(&scene, editor),
            if idle { Ok(()) } else { Err("Busy".into()) }
        );
    }
}

pub(crate) fn sweep(
    window: &crate::sessions::tests::tabs::Window,
    row: ModelKey,
    idle: Availability,
    edit: ModelEdit,
) -> Result<(), String> {
    let mut scene = scene(
        window.scene.document.as_deref().expect("document"),
        window.scene.edit_source.as_ref().expect("source"),
    );
    scene.sketches = Some(&window.scene.sketches);
    let nav = ModelNavigation {
        selected: Some(row),
        ..Default::default()
    };
    let tool = match edit {
        ModelEdit::Extrude => Extrude,
        ModelEdit::Revolve => Revolve,
        ModelEdit::Loft => Loft,
        ModelEdit::Sweep => Sweep,
        ModelEdit::Helix => Helix,
        _ => unreachable!("sweep"),
    };
    Context::new(&scene, Some(&nav), idle)
        .resolve_input(tool)
        .map(drop)
}

// Each entry is the full refusal, or the empty string for a supported route.
const DRAWING: &str = "Select a sketch in the model tree.";
const SOLID: &str = "Select a body, a feature or geometry on the body.";
const EDITING: &str = "Apply or Cancel the open form before opening another editor.";
const BUSY: &str = "Finish the current operation, New, dialog or gesture before editing.";
const NOTHING: [&str; 27] = [
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "Select a sketch with a non-construction point.",
    "Select a sketch with a non-construction point.",
    SOLID,
    SOLID,
    SOLID,
    SOLID,
    SOLID,
    SOLID,
    SOLID,
    "",
    SOLID,
    SOLID,
    SOLID,
    "",
    SOLID,
    SOLID,
    "",
    SOLID,
];
const BODY: [&str; 27] = [
    "", DRAWING, "", DRAWING, DRAWING, DRAWING, DRAWING, DRAWING, DRAWING, DRAWING, DRAWING, "",
    "", "", "", "", "", "", "", "", "", "", "", "", "", "", "",
];
const EMPTY: [&str; 27] = [
    "", DRAWING, "", DRAWING, DRAWING, DRAWING, DRAWING, DRAWING, DRAWING, DRAWING, DRAWING, SOLID,
    SOLID, SOLID, SOLID, SOLID, SOLID, SOLID, "", SOLID, SOLID, SOLID, "", SOLID, SOLID, "", SOLID,
];
const LABELS: [&str; 41] = [
    "New sketch…",
    "Edit sketch…",
    "Plane…",
    "Extrude…",
    "Revolve…",
    "Loft…",
    "Sweep…",
    "Helix…",
    "Rib…",
    "Boss…",
    "Hole…",
    "Fillet…",
    "Chamfer…",
    "Shell…",
    "Draft…",
    "Delete faces…",
    "Move faces…",
    "Cut…",
    "Combine…",
    "Move…",
    "Copy…",
    "Split…",
    "Keep solid pieces",
    "Pattern…",
    "Mirror…",
    "Parameters…",
    "Thread…",
    "Box…",
    "Cylinder…",
    "Sphere…",
    "Cone…",
    "Torus…",
    "Text…",
    "Pipe…",
    "Axis…",
    "Point…",
    "Scale…",
    "Lip…",
    "Snap…",
    "Joint…",
    "Grid…",
];

use crate::commands::Menu;
use crate::cuts::tests::session_apply::fixture;
use crate::sessions::tests::tabs::{Drawn, Window};
use crate::sketch_mode::tests::{
    widgets::{Ui, text},
    window::open,
};

fn meaning(id: ObjectId, kind: ferritecad_kernel::SubShapeKind) -> EntityMeaning {
    EntityMeaning {
        feature: id,
        producer: id,
        kind,
        digest: ferritecad_types::ContentHash::of_bytes(b"original"),
        description: "Original".into(),
    }
}

#[test]
fn every_button_has_the_exact_answer_for_each_selection_and_owner() {
    use ferritecad_kernel::SubShapeKind;
    let (_root, path, _) = fixture(0);
    let w = open(&path, Drawn::Mock);
    let source = w.scene.edit_source.as_ref().expect("source");
    let body = source.fillet_bodies[0].body;
    let feature = source.fillet_bodies[0]
        .target
        .as_ref()
        .expect("shown")
        .previous_feature;
    let faces = [meaning(feature, SubShapeKind::Face)];
    let edges = [meaning(feature, SubShapeKind::Edge)];
    let mut shown = scene(&path, source);
    shown.sketches = Some(&w.scene.sketches);
    let body_row = Some((body, None, None));
    let history = Some((feature, Some(body), None));
    let ready = Ok(Access::Idle);
    for (name, row, pick, idle, expected) in [
        ("nothing", None, Pick::None, ready, NOTHING),
        ("body", body_row, Pick::None, ready, BODY),
        ("feature", history, Pick::None, ready, BODY),
        (
            "face",
            history,
            Pick::Face(body, &faces, Some(SketchPlane::world_xy()), None),
            ready,
            BODY,
        ),
        ("edge", history, Pick::Edge(body, &edges), ready, BODY),
        ("vertex", history, Pick::Body(body), ready, BODY),
        (
            "sketch mode",
            body_row,
            Pick::None,
            Err(EDITING),
            [EDITING; 27],
        ),
        ("form", body_row, Pick::None, Err(EDITING), [EDITING; 27]),
        ("task", history, Pick::None, Err(BUSY), [BUSY; 27]),
    ] {
        shown.pick = pick;
        let nav = ModelNavigation {
            selected: row,
            picture: !matches!(pick, Pick::None),
            ..Default::default()
        };
        check(name, &Context::new(&shown, Some(&nav), idle), expected);
    }
    let empty = path.with_file_name("empty.fcad");
    ferritecad_document::Document::create(&empty)
        .expect("empty")
        .close()
        .expect("close");
    let empty_window = open(&empty, Drawn::Mock);
    let empty_scene = scene(
        &empty,
        empty_window.scene.edit_source.as_ref().expect("source"),
    );
    let mut empty = EMPTY;
    empty[22] = "Create a solid body first.";
    check("no bodies", &Context::new(&empty_scene, None, ready), empty);

    let (_second, other, _) = fixture(0);
    let second = open(&other, Drawn::Mock);
    let other = second.scene.edit_source.as_ref().expect("second");
    let other_id = other.fillet_bodies[0].body;
    assert_ne!(body, other_id);
    let both = paired(source, other);
    let mut view = scene(&path, &both);
    check("two bodies", &Context::new(&view, None, ready), EMPTY);
    let mut nav = ModelNavigation {
        selected: body_row,
        picture: true,
        ..Default::default()
    };
    view.pick = Pick::Body(other_id);
    let selected = Context::new(&view, Some(&nav), ready);
    check("second body", &selected, BODY);
    assert_eq!(
        selected.resolve(Shell),
        Ok(Start::Faces(other_id, None, ModelEdit::Shell))
    );
    nav.picture = false;
    assert_eq!(
        Context::new(&view, Some(&nav), ready).resolve(Shell),
        Ok(Start::Faces(body, None, ModelEdit::Shell))
    );
}

fn paired(source: &Source, other: &Source) -> Source {
    let mut both = source.clone();
    both.objects.extend_from_slice(&other.objects);
    both.model_tree
        .rows
        .extend_from_slice(&other.model_tree.rows);
    both.cut_bodies.extend_from_slice(&other.cut_bodies);
    both.fillet_bodies.extend_from_slice(&other.fillet_bodies);
    both.chamfer_bodies.extend_from_slice(&other.chamfer_bodies);
    both
}

#[test]
fn hover_and_form_name_the_selected_body_even_when_names_match() {
    let (_root, path, _) = fixture(0);
    let (_second, other, _) = fixture(0);
    let a = open(&path, Drawn::Mock);
    let b = open(&other, Drawn::Mock);
    let mut both = paired(
        a.scene.edit_source.as_ref().expect("first"),
        b.scene.edit_source.as_ref().expect("second"),
    );
    let bodies = [both.fillet_bodies[0].body, both.fillet_bodies[1].body];
    for names in [["Plate", "Bracket"], ["Plate", "Plate"]] {
        for (id, name) in bodies.into_iter().zip(names) {
            both.objects
                .iter_mut()
                .find(|o| o.id == id)
                .expect("body")
                .name = Some(name.into());
            both.model_tree
                .rows
                .iter_mut()
                .find(|r| r.id == (id, None, None))
                .expect("row")
                .name = name.into();
        }
        both.model_tree.labels = ferritecad_document::ObjectLabels::new(&both.objects);
        assert_ne!(both.object_name(bodies[0]), both.object_name(bodies[1]));
        for (id, name) in bodies.into_iter().zip(names) {
            let expected = if names[0] == names[1] {
                format!("Body {name} #{}", if id == bodies[0] { 1 } else { 2 })
            } else {
                format!("Body {name}")
            };
            for tool in [Fillet, Chamfer, Cut] {
                let mut w = open(&path, Drawn::Mock);
                w.scene.edit_source = Some(both.clone());
                w.tabs.model_navigation(w.sessions.tab()).selected = Some((id, None, None));
                let mut ui = Ui::new(&mut w);
                ui.ctx.global_style_mut(|s| {
                    s.interaction.tooltip_delay = 0.;
                    s.interaction.tooltip_grace_time = 0.;
                });
                ui.settle(&mut w);
                let at = ui.command_rect(tool.label()).center();
                ui.frame(&mut w, vec![egui::Event::PointerMoved(at)]);
                let hover = text(&ui.settle(&mut w));
                assert!(hover.contains(&expected), "{tool:?} {expected}: {hover:?}");
                assert_eq!(ui.press(&mut w, tool.label(), false).tool_refusal, None);
                let form = text(&ui.settle(&mut w));
                assert!(form.contains(&expected), "{tool:?} {expected}: {form:?}");
            }
        }
    }
}

#[test]
fn equal_names_use_document_order_even_with_equal_uuid_suffixes() {
    let (_root, path, _) = fixture(0);
    let mut w = open(&path, Drawn::Mock);
    let source = w.scene.edit_source.as_mut().expect("first");
    let id = source.fillet_bodies[0].body;
    let body = source
        .objects
        .iter_mut()
        .find(|o| o.id == id)
        .expect("body");
    body.name = Some("Plate".into());
    let mut other = body.clone();
    let mut bytes = id.to_bytes();
    bytes[0] ^= 1;
    let second = ObjectId::from_bytes(bytes).expect("different timestamp");
    other.id = second;
    source.objects.push(other);
    source.model_tree.labels = ferritecad_document::ObjectLabels::new(&source.objects);
    assert_eq!(source.object_name(id), "Plate #1");
    assert_eq!(source.object_name(second), "Plate #2");
}

fn check(name: &str, context: &Context<'_, '_>, expected: [&str; 27]) {
    let tools = [
        NewSketch,
        Sketch,
        Plane,
        Extrude,
        Revolve,
        Loft,
        Sweep,
        Helix,
        Rib,
        Boss,
        Hole,
        Fillet,
        Chamfer,
        Shell,
        Draft,
        DeleteFaces,
        MoveFaces,
        Cut,
        Combine,
        Move,
        Copy,
        Split,
        Keep,
        Pattern,
        Mirror,
        Parameters,
        Thread,
        Block,
        Cylinder,
        Sphere,
        Cone,
        Torus,
        Text,
        Pipe,
    ];
    assert_eq!(
        tools.iter().map(|t| t.label()).collect::<Vec<_>>(),
        LABELS[..tools.len()]
    );
    assert_eq!(context.reason(Axis), context.reason(Plane));
    assert_eq!(context.reason(Point), context.reason(Plane));
    assert_eq!(context.reason(Scale), context.reason(Move));
    assert_eq!(context.reason(Snap), context.reason(Lip));
    assert_eq!(context.reason(Joint), context.reason(Lip));
    assert_eq!(context.reason(Grid), context.reason(Lip));
    let shape = match context.idle {
        Err(reason) => reason,
        Ok(_) if !ferritecad_eval::solver_available() => "Driving dimensions need a sketch solver.",
        Ok(_) => "",
    };
    let lettering = match context.idle {
        Err(reason) => reason,
        Ok(_) if matches!(context.pick, Pick::Face(_, _, Some(_), _)) => "",
        Ok(_) => "Select a planar face for text.",
    };
    for (tool, reason) in tools.into_iter().zip(
        expected
            .into_iter()
            .chain([shape; 5])
            .chain([lettering, context.idle.err().unwrap_or("")]),
    ) {
        let answer = context.resolve(tool).map(drop);
        let want = if reason.is_empty() {
            Ok(())
        } else {
            Err(reason.to_owned())
        };
        assert_eq!(
            context.resolve_input(tool).map(drop),
            want,
            "{name} {}",
            tool.label()
        );
        if reason == SOLID
            || context.scene.sketches.is_some()
                && matches!(
                    reason,
                    DRAWING | "Select a sketch with a non-construction point."
                )
        {
            assert_eq!(
                context.resolve(tool),
                Ok(Start::Choose(tool, None)),
                "{name} {}",
                tool.label()
            );
        } else {
            assert_eq!(answer, want, "{name} {}", tool.label());
        }
    }
}

fn rectangles(w: &mut Window, ui: &mut Ui) -> Vec<egui::Rect> {
    let labels = text(&ui.settle(w));
    for old in ["Fillet edge of ", "Chamfer edge of ", "Cut circle into "] {
        assert!(!labels.iter().any(|l| l.starts_with(old)));
    }
    let shown = |t: &Tool| {
        ui.ctx
            .data(|d| d.get_temp(egui::Id::new(("top button", t.label()))))
    };
    // The plane form starts these two when the row is this narrow.
    assert_eq!(shown(&Axis).or(shown(&Point)), None);
    GROUPS
        .iter()
        .flat_map(|g| g.1)
        .filter(|t| !matches!(t, Axis | Point))
        .map(|t| shown(t).expect("command is present"))
        .collect()
}

#[test]
fn every_model_command_has_a_group_a_name_an_icon_and_help() {
    let mut names = Vec::new();
    let mut icons = Vec::new();
    let context = egui::Context::default();
    for Group(title, items) in GROUPS {
        assert!(!title.en.is_empty() && !title.ru.is_empty() && !items.is_empty());
        for item in *items {
            let cmd = item.command();
            assert!(
                !cmd.help.en.is_empty()
                    && !cmd.help.ru.is_empty()
                    && !cmd.name.en.is_empty()
                    && !cmd.name.ru.is_empty()
            );
            assert!(
                !icons.contains(&cmd.icon),
                "duplicate icon for {}",
                cmd.name.en
            );
            let mut out = context.run_ui(egui::RawInput::default(), |ui| {
                cmd.icon.paint(
                    ui.painter(),
                    egui::pos2(12., 12.),
                    20.,
                    egui::Color32::WHITE,
                    egui::Color32::BLUE,
                );
            });
            out.textures_delta.clear();
            assert!(
                out.shapes
                    .iter()
                    .any(|s| !matches!(s.shape, egui::Shape::Noop)),
                "missing icon for {}",
                cmd.name.en
            );
            icons.push(cmd.icon);
            names.push(cmd.name.en);
        }
    }
    names.sort();
    let mut old = LABELS;
    old.sort();
    assert_eq!(names, old);
}

#[test]
fn exactly_one_button_per_tool_and_no_motion_after_five_history_entries() {
    let mut before = None;
    for count in [0, 5] {
        let (_root, path, _) = fixture(count);
        let mut w = open(&path, Drawn::Mock);
        let source = w.scene.edit_source.as_ref().expect("source");
        assert_eq!(
            source
                .cut_features
                .iter()
                .filter(|c| c.saved.is_some())
                .count(),
            count
        );
        let body = source.fillet_bodies[0].body;
        w.tabs.model_navigation(w.sessions.tab()).selected = Some((body, None, None));
        let mut ui = Ui::new(&mut w);
        ui.size.x = 1280.;
        let buttons = rectangles(&mut w, &mut ui);
        assert!(
            buttons
                .windows(2)
                .all(|p| p[0].top() == p[1].top() && p[0].right() <= p[1].left())
        );
        // The panel keeps 8 points on the right. Past them a scroll bar appears.
        assert!(
            buttons.last().expect("parameters").right() <= 1272.,
            "{buttons:?}"
        );
        let at = buttons[5].center();
        ui.frame(&mut w, vec![egui::Event::PointerMoved(at)]);
        assert_eq!(rectangles(&mut w, &mut ui), buttons);
        w.tabs.model_navigation(w.sessions.tab()).selected = None;
        assert_eq!(rectangles(&mut w, &mut ui), buttons);
        if let Some(old) = before {
            assert_eq!(old, buttons);
        }
        before = Some(buttons);
    }
}

#[test]
fn shell_starts_with_a_prompt_then_accepts_a_body_row() {
    let (_root, path, _) = fixture(0);
    let mut w = open(&path, Drawn::Mock);
    let body = w.scene.edit_source.as_ref().expect("source").fillet_bodies[0].body;
    let mut ui = Ui::new(&mut w);
    assert_eq!(ui.press(&mut w, "Shell…", false).tool_refusal, None);
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|s| s == "Click faces on one body.")
    );
    w.creates
        .sketch
        .target
        .as_mut()
        .expect("pick")
        .row((body, None, None));
    ui.settle(&mut w);
    assert!(w.creates.sketch.shells.active());
    assert!(w.creates.sketch.target.is_none());
}

#[test]
fn hidden_body_cannot_seed_a_command_from_either_surface() {
    let (_root, path, _) = fixture(0);
    let w = open(&path, Drawn::Mock);
    let source = w.scene.edit_source.as_ref().expect("source");
    let body = source.fillet_bodies[0].body;
    let id = body.to_string();
    let mut shown = scene(&path, source);
    let items = [ferritecad_ui::Selected::Body {
        name: None,
        object: &id,
    }];
    shown.definitions = &items;
    shown.offers = &[ferritecad_ui::RowVisibility::Show(crate::PickId::NOTHING)];
    shown.pick = Pick::Body(body);
    for picture in [false, true] {
        let nav = ModelNavigation {
            selected: Some((body, None, None)),
            picture,
            ..Default::default()
        };
        let context = Context::new(&shown, Some(&nav), Ok(Access::Idle));
        assert_eq!(context.resolve(Fillet), Ok(Start::Choose(Fillet, None)));
        assert_eq!(context.resolve(Move), Ok(Start::Choose(Move, None)));
    }
}

#[test]
fn choose_a_profile_after_starting_or_cancel_without_changing_the_document() {
    let (_root, path, _) = fixture(1);
    let mut w = open(&path, Drawn::Mock);
    let source = w.scene.edit_source.as_ref().expect("source");
    let id = source.built_sketches[0];
    let version = source.version;
    let mut ui = Ui::new(&mut w);
    for cancel in [true, false] {
        assert_eq!(ui.press(&mut w, "Extrude…", false).tool_refusal, None);
        assert!(
            text(&ui.settle(&mut w))
                .iter()
                .any(|s| s == "Click a sketch.")
        );
        if cancel {
            ui.press(&mut w, "Cancel", false);
            assert!(!w.creates.sketch.active());
        } else {
            w.creates
                .sketch
                .target
                .as_mut()
                .expect("pick")
                .drawing(Some(id), ferritecad_ui::Language::English);
            ui.settle(&mut w);
            assert!(w.creates.sketch.sweeps.active());
        }
        assert_eq!(
            w.scene.edit_source.as_ref().expect("source").version,
            version
        );
    }
}

// A menu over a real egui Area. Click a button at its painted location and
// compare both its denial and the complete resolved input to the existing editor.
fn press<'a>(context: &Context<'_, 'a>, tool: Tool, popup: bool) -> Press<'a> {
    let ctx = egui::Context::default();
    let menu = Menu {
        tab: 0,
        epoch: 0,
        row: context.row,
        position: egui::pos2(20., 100.),
    };
    let frame = |events| {
        let mut asked = None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280., 800.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                if popup {
                    menu.draw(
                        ui.ctx(),
                        context.scene.edit_source.expect("source"),
                        context.idle,
                        |ui| {
                            asked = context.menu(ui);
                        },
                    );
                } else {
                    asked = context.bar(ui);
                }
            },
        );
        out.textures_delta.clear();
        (out, asked)
    };
    for _ in 0..3 {
        frame(vec![]);
    }
    let at = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("top button", tool.label()))))
        .expect("visible command")
        .center();
    let mut events = vec![egui::Event::PointerMoved(at)];
    for pressed in [true, false] {
        events.push(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
    }
    frame(events).1.expect("answered press")
}

#[test]
fn menu_and_bar_open_identical_seeded_forms_and_report_the_same_refusal() {
    use ferritecad_kernel::SubShapeKind;
    let (_root, path, _) = fixture(1);
    let w = open(&path, Drawn::Mock);
    let source = w.scene.edit_source.as_ref().expect("source");
    let feature = crate::cuts::tests::session_apply::selected(source, 0);
    let body = feature.body;
    let producer = feature.base_feature;
    assert_ne!(
        source.fillet_bodies[0]
            .target
            .as_ref()
            .expect("body")
            .previous_feature,
        producer
    );
    let nav = ModelNavigation {
        selected: Some((producer, Some(body), None)),
        picture: true,
        ..Default::default()
    };
    let mut shown = scene(&path, source);
    let face = [meaning(producer, SubShapeKind::Face)];
    let edge = [meaning(producer, SubShapeKind::Edge)];
    for tool in [Shell, Draft, DeleteFaces, MoveFaces, Fillet, Chamfer] {
        shown.pick = if matches!(tool, Shell | Draft | DeleteFaces | MoveFaces) {
            Pick::Face(body, &face, None, None)
        } else {
            Pick::Edge(body, &edge)
        };
        for idle in [Ok(Access::Idle), Err(BUSY)] {
            let context = Context::new(&shown, Some(&nav), idle);
            let first = press(&context, tool, false);
            let second = press(&context, tool, true);
            assert_eq!(first.0, second.0);
            if idle.is_err() {
                assert_eq!(first.0, Err(BUSY.into()));
                continue;
            }
            match first.0.as_ref().expect("resolved") {
                Start::Faces(id, Some(item), _)
                | Start::Fillet(id, Some(item))
                | Start::Chamfer(id, Some(item)) => {
                    assert_eq!(*id, body);
                    assert_eq!(item.producer, producer);
                }
                other => panic!("lost selection: {other:?}"),
            }
            let mut a = Editor::default();
            let mut b = Editor::default();
            first.open(&shown, &mut a).expect("bar");
            second.open(&shown, &mut b).expect("menu");
            assert!(a.saved_object_open() && b.saved_object_open());
            for editor in [&a, &b] {
                assert_eq!(
                    editor.shells.active(),
                    matches!(tool, Shell | Draft | DeleteFaces | MoveFaces)
                );
                assert_eq!(editor.chamfers.adding(), tool == Chamfer);
                assert_eq!(editor.fillets.adding(), tool == Fillet);
            }
        }
    }
}

#[test]
fn command_keys_use_the_visible_selection_and_never_accept_a_disabled_search_result() {
    use crate::ribbon::keys;
    let (_root, path, _) = fixture(0);
    for (query, first, selected) in [
        ("und", "Undo", false),
        ("fil", "Fillet…", false),
        ("fil", "Fillet…", true),
    ] {
        let mut w = open(&path, Drawn::Mock);
        if selected {
            let id = w.scene.edit_source.as_ref().expect("source").fillet_bodies[0].body;
            w.tabs.model_navigation(w.sessions.tab()).selected = Some((id, None, None));
        }
        let mut ui = Ui::new(&mut w);
        keys::send(&ui.ctx, 's');
        ui.settle(&mut w);
        ui.frame(&mut w, vec![egui::Event::Text(query.into())]);
        let out = ui.settle(&mut w);
        let words = text(&out);
        assert!(words.iter().any(|t| t == first), "{words:?}");
        let refused = first == "Undo";
        assert_eq!(
            words
                .iter()
                .any(|t| t == "Finish editing and make a change to undo."),
            refused,
            "{words:?}"
        );
        assert!(!w.creates.sketch.fillets.active());
        ui.key(&mut w, egui::Key::Enter);
        assert_eq!(keys::open(&ui.ctx), refused);
        assert_eq!(w.creates.sketch.fillets.adding(), selected);
        // Without a selection the command waits for a click on the model.
        assert_eq!(w.creates.sketch.target.is_some(), !refused && !selected);
        if refused {
            ui.key(&mut w, egui::Key::Escape);
            assert!(!keys::open(&ui.ctx));
        }
    }
}

#[test]
fn command_keys_use_the_button_routes_and_help() {
    use crate::ribbon::keys;
    let (_root, path, _) = fixture(0);
    let mut w = open(&path, Drawn::Mock);
    let id = w.scene.edit_source.as_ref().expect("source").fillet_bodies[0].body;
    w.tabs.model_navigation(w.sessions.tab()).selected = Some((id, None, None));
    let mut ui = Ui::new(&mut w);
    keys::send(&ui.ctx, '?');
    let words = text(&ui.settle(&mut w));
    for label in ["Keyboard shortcuts", "Fillet", "F", "S", "Rectangle"] {
        assert!(words.iter().any(|w| w == label), "{label} in {words:?}");
    }
    ui.key(&mut w, egui::Key::Escape);
    assert!(!keys::open(&ui.ctx));
    let before = ui.command_rect("Fillet…");
    keys::send(&ui.ctx, 'f');
    ui.frame(&mut w, vec![]);
    assert_eq!(ui.command_rect("Fillet…"), before);
    assert!(w.creates.sketch.fillets.adding());
}

#[test]
fn command_keys_find_inspection_tools_from_the_model_tab() {
    use crate::ribbon::keys;
    let (_root, path, _) = fixture(0);
    let mut w = open(&path, Drawn::Mock);
    let mut ui = Ui::new(&mut w);
    keys::send(&ui.ctx, 's');
    ui.settle(&mut w);
    ui.frame(&mut w, vec![egui::Event::Text("measure".into())]);
    ui.key(&mut w, egui::Key::Enter);
    let words = text(&ui.settle(&mut w));
    assert!(!keys::open(&ui.ctx));
    assert!(
        words.iter().any(|t| t.contains("second item to measure")),
        "{words:?}"
    );
}

#[test]
fn selected_sketch_explains_missing_centres_before_another_click() {
    let (_root, path, _) = fixture(0);
    let w = open(&path, Drawn::Mock);
    let source = w.scene.edit_source.as_ref().expect("source");
    let mut shown = scene(&path, source);
    shown.sketches = Some(&w.scene.sketches);
    let id = source
        .objects
        .iter()
        .find(|o| matches!(o.payload, ObjectPayload::Sketch(_)))
        .expect("sketch")
        .id;
    let mut context = Context::new(&shown, None, Ok(Access::Idle));
    context.row = Some((id, None, None));
    for tool in [Hole, Boss] {
        let mut editor = Editor::default();
        Press(context.resolve(tool), tool, Language::English)
            .open(&shown, &mut editor)
            .expect("chooser");
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            Target::form(ui, &shown, &mut editor, false)
        });
        out.textures_delta.clear();
        assert!(text(&out).iter().any(|s| s.contains(source.object_name(id)) && s.contains("non-construction point")));
    }
}

#[test]
fn quiet_panels_leave_consumed_sketches_under_their_features_and_keep_in_bodies() {
    let (_root, path, _) = fixture(0);
    let mut w = open(&path, Drawn::Mock);
    let source = w.scene.edit_source.as_ref().expect("loaded");
    let rows = crate::workspace::model_rows(Some(source));
    assert!(!source.profiles.is_empty());
    for id in &source.built_sketches {
        let placed: Vec<_> = rows.iter().filter(|row| row.key.0 == *id).collect();
        assert!(!placed.is_empty());
        assert_eq!(
            placed.iter().any(|r| r.parent.is_none()),
            !source.profiles.contains_key(id)
        );
    }
    let mut ui = Ui::new(&mut w);
    let quiet = text(&ui.settle(&mut w));
    assert!(quiet.iter().any(|t| t == "Part"), "{quiet:?}");
    assert!(!quiet.iter().any(|t| matches!(
        t.as_str(),
        "Actions" | "Commands" | "Sketch solves" | "No solved constrained sketches"
    )));
    let keep = ui.command_rect("Keep solid pieces").center();
    let clicks = crate::sketch_mode::tests::widgets::clicks(keep);
    assert_eq!(ui.frame(&mut w, clicks).1.tool_refusal, None);
    assert!(w.creates.sketch.keep_solids.editing());
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|t| t == "Keep selected piece")
    );
}
