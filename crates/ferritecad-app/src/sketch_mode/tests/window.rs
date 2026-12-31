// SPDX-License-Identifier: MIT
use super::*;
use crate::{
    commands,
    sessions::tests::tabs::{Drawn, Window},
};
use ferritecad_document::{Document, ObjectPayload};
use ferritecad_ui::{PointerButton, ViewportEvent};
use std::{path::Path, sync::mpsc, time::Duration};
use widgets::{Ui, text};

pub(crate) fn open(path: &Path, drawn: Drawn) -> Window {
    let mut w = Window::new(drawn, None);
    w.open(path);
    w.input
        .frame(([-20., -20., -20.], [20., 20., 20.]))
        .expect("frame");
    w
}

pub(crate) fn enter(w: &mut Window, id: ObjectId, edit: ferritecad_ui::ModelEdit) {
    let source = w.scene.edit_source.as_ref().expect("source");
    let navigation = w.tabs.model_navigation(w.sessions.tab());
    let row = source
        .model_tree
        .rows
        .iter()
        .find(|r| r.id.0 == id)
        .expect("row")
        .id;
    commands::select_row(source, navigation, row);
    let action = ferritecad_ui::ModelAction {
        tab: w.sessions.tab().key(),
        epoch: navigation.epoch,
        row,
        edit: commands::Command::Edit(edit),
    };
    let answer = commands::launch(
        action,
        source,
        &w.scene.sketches,
        &mut w.creates,
        &w.sessions,
        &w.tabs,
        &crate::Loads::default(),
        &crate::exports::Exports::default(),
        &w.input,
        false,
        ferritecad_ui::Language::English,
    );
    assert!(answer.is_ok(), "{}", answer.err().unwrap_or_default());
    assert!(w.creates.sketch.saved_object_open());
    w.creates.sketch.viewport.look(&mut w.input);
}

pub(crate) fn start_new(w: &mut Window, ui: &mut Ui) {
    assert_eq!(ui.press(w, "New sketch…", false).tool_refusal, None);
    if !w.creates.sketch.viewport.active() {
        assert!(w.creates.sketch.target.is_some());
        ui.press(w, "XY", false);
    }
    assert!(w.creates.sketch.viewport.active());
    w.creates.sketch.viewport.look(&mut w.input);
}

/// Ctrl held for the clicks that follow: the picked geometry and the joints of
/// its chain, without the rules a drawing cue adds.
pub(crate) fn hold_automatic_rules(w: &mut Window) {
    w.creates.sketch.viewport.inference.disabled = true;
}

pub(crate) fn click(w: &mut Window, at: Point2, shift: bool) {
    let d = w.creates.sketch.viewport.draft.as_ref().expect("draft");
    let pixel = geometry::screen(
        w.input.camera(),
        d.frame().expect("active sketch plane"),
        at,
    )
    .expect("screen");
    for event in [
        ViewportEvent::PointerMoved {
            x: pixel[0] as f32,
            y: pixel[1] as f32,
        },
        ViewportEvent::PointerPressed(PointerButton::Primary),
        ViewportEvent::PointerReleased(PointerButton::Primary),
    ] {
        w.input.handle(event, false);
    }
    let (x, y) = w
        .input
        .take_pick()
        .expect("existing reducer emitted a click");
    let editable = input_editable(&w.creates, &w.sessions);
    assert!(
        w.creates
            .sketch
            .viewport
            .take_click(&mut w.input, [x, y], shift, editable),
        "the mode consumes the click before entity picking"
    );
}

pub(crate) fn version(w: &Window) -> ferritecad_document::DocumentVersion {
    w.sessions.export_source().expect("version").version()
}
pub(super) fn draft(w: &Window) -> &Draft {
    w.creates.sketch.viewport.draft.as_ref().expect("draft")
}
pub(crate) fn finish(w: &mut Window, ui: &mut Ui) -> EditRequest {
    ui.wait_for_solve(w);
    ui.press(w, "Finish", false);
    ui.wait_for_solve(w);
    w.creates
        .sketch
        .viewport
        .take_request()
        .expect("one request")
}
pub(crate) fn apply(w: &mut Window, request: EditRequest) -> bool {
    apply_with_upload(w, request, Ok(()))
}

pub(super) fn publish(w: &mut Window, request: EditRequest) {
    let before = version(w);
    assert_eq!(before, request.expected);
    assert!(apply(w, request));
    let accepted = version(w);
    assert_ne!(accepted, before);
    w.step(true);
    assert_eq!(version(w), before, "one Undo restores the starting version");
    w.step(false);
    assert_eq!(version(w), accepted);
    assert!(!w.sessions.can_redo());
}

pub(crate) fn apply_with_upload(
    w: &mut Window,
    request: EditRequest,
    upload: ferritecad_types::Result<()>,
) -> bool {
    apply_checking_scene(w, request, upload, |scene, cold| {
        assert_eq!(
            scene, cold,
            "candidate must match a cold load before publication"
        );
    })
}

pub(crate) fn apply_checking_scene(
    w: &mut Window,
    request: EditRequest,
    upload: ferritecad_types::Result<()>,
    check: impl FnOnce(&crate::LoadedScene, &crate::LoadedScene),
) -> bool {
    assert_eq!(request.expected, version(w));
    let (tx, rx) = mpsc::channel();
    let address = w
        .sessions
        .apply(request.expected, request.changes, move |_, answer| {
            tx.send(answer).expect("answer");
        })
        .expect("owner accepts request");
    let answer = rx.recv_timeout(Duration::from_secs(60)).expect("answer");
    match w.sessions.finish_apply(address, answer) {
        crate::sessions::Edited::Show(path) => {
            let (tx, rx) = mpsc::channel();
            w.sessions
                .draw_staged(address, move |s| tx.send(s).expect("scene"));
            let scene = rx
                .recv_timeout(Duration::from_secs(60))
                .expect("scene")
                .expect("built");
            let cold = w.picture(&path).expect("independent cold scene");
            check(&scene, &cold);
            let accepted = upload.is_ok();
            let result = w.present(&path, Ok(scene), crate::sessions::Bind::Staged, upload);
            assert_eq!(result.is_ok(), accepted);
            assert!(w.sessions.finish_scene(address, result));
            accepted
        }
        crate::sessions::Edited::Failed => false,
        other => panic!("unexpected completion: {other:?}"),
    }
}

#[test]
fn each_draft_command_has_its_own_hit_area_at_both_scales() {
    let f = fixtures::Drawing::new(vec![], false);
    let mut w = open(&f.path, Drawn::Mock);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    for width in [988., 1280., 1920.] {
        for scale in [1., 2.] {
            let mut ui = Ui::new(&mut w);
            ui.size.x = width;
            ui.ctx.set_pixels_per_point(scale);
            ui.settle(&mut w);
            let mut areas = Vec::<egui::Rect>::new();
            for name in [
                "Select",
                "Project",
                "Point",
                "Line",
                "Rectangle",
                "Circle",
                "3-point arc",
                "Spline",
                "Text",
                "Slot",
                "Polygon",
                "Trim",
                "Extend",
                "Offset",
                "Fillet",
                "Chamfer",
                "Mirror",
                "Patterns",
                "Delete",
                "Construction",
                "Undo",
                "Redo",
                "Icons",
                "Look at sketch",
                "Finish",
                "Cancel",
            ]
            .into_iter()
            .chain(rules::Button::ALL.map(|b| b.label()))
            {
                let area = ui.command_rect(name);
                assert!(
                    area.left() >= 0.
                        && area.right() <= width
                        && area.bottom() < 95.
                        && area.width() >= 20.
                        && area.height() >= 20.
                        && areas
                            .iter()
                            .all(|other| !other.intersects(area.shrink(0.5))),
                    "{name} at {width} x {scale}: {area:?}"
                );
                areas.push(area);
            }
        }
    }
}

#[test]
fn opening_a_saved_sketch_and_returning_to_the_view_tab() {
    let f = fixtures::Drawing::new(vec![], false);
    let mut w = open(&f.path, Drawn::Mock);
    let mut ui = Ui::new(&mut w);
    let visible =
        |ui: &mut Ui, w: &mut Window, name: &str| text(&ui.settle(w)).iter().any(|t| t == name);
    ui.press(&mut w, "View", false);
    assert!(visible(&mut ui, &mut w, "Front"));
    for leave in ["Cancel", "Finish"] {
        enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
        assert!(visible(&mut ui, &mut w, "Finish"));
        ui.press(&mut w, "Inspect", false);
        assert!(visible(&mut ui, &mut w, "Measure"));
        ui.press(&mut w, "Sketch", false);
        ui.press(&mut w, leave, false);
        assert!(!w.creates.sketch.viewport.active());
        assert!(visible(&mut ui, &mut w, "Front"));
    }
}

#[test]
fn widgets_finish_empty_difference_and_cancel_leave_version_and_file_unchanged() {
    let f = fixtures::Drawing::new(vec![], false);
    let bytes = std::fs::read(&f.path).expect("bytes");
    let mut w = open(&f.path, Drawn::Mock);
    let before = version(&w);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    let mut ui = Ui::new(&mut w);
    let output = ui.settle(&mut w);
    for label in [
        "Select",
        "Line",
        "Circle",
        "Point",
        "Delete",
        "Construction",
        "Undo",
        "Redo",
        "Look at sketch",
    ] {
        let r = ui.command_rect(label);
        assert!(
            r.top() >= 0. && r.bottom() < 95. && r.left() >= 0. && r.right() <= 988.,
            "{label} {r:?}"
        );
    }
    for label in [
        "Finish",
        "Cancel",
        "Plane: XY",
        "0 curves: 0 added, 0 removed, 0 changed",
    ] {
        assert!(text(&output).iter().any(|t| t == label), "visible {label}");
    }
    ui.press(&mut w, "Finish", false);
    assert!(!w.creates.sketch.viewport.active());
    assert!(
        w.creates.sketch.viewport.take_request().is_none(),
        "empty difference has no request"
    );
    assert_eq!(version(&w), before);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    ui.press(&mut w, "Point", false);
    click(&mut w, point(2., 3.), false);
    ui.press(&mut w, "Cancel", false);
    assert!(!w.creates.sketch.active());
    assert_eq!(version(&w), before);
    assert_eq!(std::fs::read(&f.path).expect("bytes"), bytes);
}

#[test]
fn sketch_pattern_widgets_add_bolt_circle_and_keep_only_the_rule() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    let f = fixtures::Drawing::new(vec![], false);
    let mut w = open(&f.path, Drawn::Mock);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Patterns", false);
    ui.press(&mut w, "Add pattern", false);
    let count = |w: &Window| {
        let s = &draft(w).state;
        assert!(s.curves.is_empty());
        ferritecad_document::Sketch::pattern_copies(&s.curves, &s.constraints)
            .expect("pattern")
            .len()
    };
    assert_eq!(count(&w), 6);
    ui.press(&mut w, "Undo", true);
    assert_eq!(count(&w), 0);
    ui.press(&mut w, "Redo", true);
    assert_eq!(count(&w), 6);
    let request = finish(&mut w, &mut ui);
    publish(&mut w, request);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    assert_eq!(count(&w), 6);
    ui.press(&mut w, "Patterns", false);
    ui.press(&mut w, "Remove", false);
    assert_eq!(count(&w), 0);
}

#[test]
fn sketch_pattern_widgets_repeat_a_selected_curve_in_both_layouts() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    for (layout, total) in [("Rectangular", 12), ("Circular", 6)] {
        let f = fixtures::Drawing::new(vec![line([2., 0.], [8., 0.])], false);
        let mut w = open(&f.path, Drawn::Mock);
        enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
        let mut ui = Ui::new(&mut w);
        ui.press(&mut w, "Select", false);
        click(&mut w, point(5., 0.), false);
        ui.press(&mut w, "Patterns", false);
        ui.press(&mut w, layout, true);
        ui.press(&mut w, "Add pattern", false);
        let s = &draft(&w).state;
        assert_eq!(s.curves.len(), 1);
        assert_eq!(
            ferritecad_document::Sketch::pattern_copies(&s.curves, &s.constraints)
                .expect("pattern")
                .len(),
            total - 1
        );
        let request = finish(&mut w, &mut ui);
        publish(&mut w, request);
    }
}

#[test]
fn widgets_circle_point_construction_selection_delete_and_draft_history_own_keys() {
    let f = fixtures::Drawing::new(vec![], false);
    let mut w = open(&f.path, Drawn::Mock);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    let before = version(&w);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Construction", false);
    ui.press(&mut w, "Circle", false);
    click(&mut w, point(-10., 0.), false);
    click(&mut w, point(-5., 0.), false);
    ui.press(&mut w, "Point", false);
    click(&mut w, point(10., 5.), false);
    assert_eq!(draft(&w).state.curves.len(), 2);
    assert!(draft(&w).state.curves.iter().all(|c| c.construction));
    ui.press(&mut w, "Select", false);
    click(&mut w, point(-5., 0.), false);
    click(&mut w, point(10., 5.), true);
    assert_eq!(draft(&w).state.selected.len(), 2);
    ui.press(&mut w, "Construction", true);
    assert!(draft(&w).state.curves.iter().all(|c| !c.construction));
    for key in [egui::Key::Delete, egui::Key::Backspace] {
        ui.key(&mut w, key);
        assert!(draft(&w).state.curves.is_empty());
        assert_eq!(version(&w), before);
        ui.press(&mut w, "Undo", true);
        assert_eq!(draft(&w).state.curves.len(), 2);
        ui.press(&mut w, "Redo", true);
        assert!(draft(&w).state.curves.is_empty());
        let primary = if cfg!(target_os = "macos") {
            winit::keyboard::ModifiersState::SUPER
        } else {
            winit::keyboard::ModifiersState::CONTROL
        };
        assert_eq!(
            crate::document_command(
                &winit::keyboard::Key::Character("z".into()),
                winit::keyboard::KeyCode::KeyZ.into(),
                Some("z"),
                primary,
                false,
            ),
            Some(crate::DocumentCommand::Undo)
        );
        assert!(
            w.creates
                .sketch
                .viewport
                .take_history(&mut w.input, true, true)
        );
        assert_eq!(draft(&w).state.curves.len(), 2);
        assert_eq!(version(&w), before);
    }
    ui.press(&mut w, "Cancel", false);
    assert!(
        !w.creates
            .sketch
            .viewport
            .take_history(&mut w.input, true, true)
    );
}

#[test]
fn widgets_escape_and_edge_on_use_exact_messages_and_keep_navigation_gestures() {
    let f = fixtures::Drawing::new(vec![], false);
    let mut w = open(&f.path, Drawn::Mock);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Line", false);
    click(&mut w, point(0., 0.), false);
    ui.key(&mut w, egui::Key::Escape);
    assert!(draft(&w).pending.is_none());
    assert_eq!(draft(&w).tool, Tool::Line);
    ui.key(&mut w, egui::Key::Escape);
    assert_eq!(draft(&w).tool, Tool::Select);
    ui.press(&mut w, "Line", false);
    w.input.look_along([0., 1., 0.], [0., 0., 1.]);
    let region = w.input.region();
    assert!(w.creates.sketch.viewport.take_click(
        &mut w.input,
        [region.width() as f32 / 2., region.height() as f32 / 2.],
        false,
        true,
    ));
    assert!(draft(&w).state.curves.is_empty());
    assert_eq!(w.creates.sketch.viewport.status, geometry::EDGE_ON);
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|t| t == geometry::EDGE_ON)
    );
    for button in [
        PointerButton::Primary,
        PointerButton::Secondary,
        PointerButton::Middle,
    ] {
        let before = *w.input.camera();
        for event in [
            ViewportEvent::PointerMoved { x: 300., y: 300. },
            ViewportEvent::PointerPressed(button),
            ViewportEvent::PointerMoved { x: 340., y: 320. },
            ViewportEvent::PointerReleased(button),
        ] {
            w.input.handle(event, false);
        }
        assert!(w.input.take_pick().is_none());
        assert!(w.input.take_context_pick().is_none());
        assert_ne!(*w.input.camera(), before);
        assert!(draft(&w).state.curves.is_empty());
    }
    ui.press(&mut w, "Look at sketch", false);
    w.creates.sketch.viewport.look(&mut w.input);
    assert_eq!(w.input.camera().up(), [0., 1., 0.]);
}

#[test]
fn native_new_sketch_rectangle_widgets_commit_one_version_and_one_document_undo() {
    rectangle_widgets(false);
}
#[test]
fn native_new_sketch_rectangle_with_reverse_side_reads_the_same_closed_profile() {
    rectangle_widgets(true);
}
fn rectangle_widgets(reverse: bool) {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return;
    }
    let root = tempfile::tempdir().expect("root");
    let path = root.path().join("empty.fcad");
    Document::create(&path)
        .expect("create")
        .close()
        .expect("close");
    let mut w = open(&path, Drawn::Native);
    let before = version(&w);
    let mut ui = Ui::new(&mut w);
    start_new(&mut w, &mut ui);
    ui.press(&mut w, "Line", false);
    let points = [
        point(-10., -10.),
        point(10., -10.),
        point(10., 10.),
        point(-10., 10.),
    ];
    if reverse {
        for at in [points[0], points[1], points[2]] {
            click(&mut w, at, false);
        }
        ui.key(&mut w, egui::Key::Escape);
        for at in [points[0], points[3], points[2]] {
            click(&mut w, at, false);
        }
    } else {
        for at in points.into_iter().chain([points[0]]) {
            click(&mut w, at, false);
        }
    }
    let curves = draft(&w).state.curves.clone();
    let sketch = draft(&w).sketch;
    assert_eq!(curves.len(), 4);
    let request = finish(&mut w, &mut ui);
    assert!(matches!(
        &request.changes[..],
        [
            EditChange::AddDatumPlane { .. },
            EditChange::AddSketch { .. }
        ]
    ));
    assert!(apply(&mut w, request));
    assert_ne!(version(&w), before);
    assert!(!w.creates.sketch.active());
    let doc = Document::open(w.sessions.export_source().expect("source").path()).expect("open");
    let objects = doc.objects().expect("objects");
    assert_eq!(objects.len(), 2);
    assert_eq!(
        objects
            .iter()
            .filter_map(|o| o.name.as_deref())
            .collect::<Vec<_>>(),
        vec!["XY", "Sketch 1"]
    );
    let ObjectPayload::Sketch(saved) = objects
        .iter()
        .find(|o| o.id == sketch)
        .expect("sketch")
        .payload
        .clone()
    else {
        panic!("sketch payload");
    };
    assert_eq!(saved.curves, curves);
    let ends: Vec<_> = saved
        .curves
        .iter()
        .flat_map(|c| match c.geometry {
            SketchGeometry::Line { start, end } => vec![
                [start.x.to_bits(), start.y.to_bits()],
                [end.x.to_bits(), end.y.to_bits()],
            ],
            _ => panic!("line"),
        })
        .collect();
    for end in &ends {
        assert_eq!(ends.iter().filter(|p| *p == end).count(), 2);
    }
    drop(doc);
    w.step(true);
    assert!(
        Document::open(w.sessions.export_source().expect("source").path())
            .expect("open")
            .objects()
            .expect("objects")
            .is_empty()
    );
    w.step(false);
    let body = ObjectId::new();
    let feature = ObjectId::new();
    let request = EditRequest {
        source: w
            .sessions
            .export_source()
            .expect("source")
            .path()
            .to_owned(),
        destination: Default::default(),
        expected: version(&w),
        changes: vec![EditChange::AddBody {
            object: body,
            name: Some("Part".into()),
            feature_object: feature,
            feature_name: Some("Extrude".into()),
            feature: ferritecad_document::FeatureAddition::Extrude {
                profile: sketch,
                regions: vec![],
                reversed: false,
                operation: ferritecad_document::SolidOperation::NewBody,
                end_condition: ferritecad_document::EndCondition::Blind {
                    distance: ferritecad_document::Expression::constant(3.).expect("distance"),
                },
            },
        }],
    };
    assert!(apply(&mut w, request));
}

#[test]
fn native_refusal_keeps_draft_history_full_message_and_accepted_file() {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return;
    }
    let curves = fixtures::rectangle();
    let open_end = curves[3].id;
    let f = fixtures::Drawing::new(curves, true);
    let mut w = open(&f.path, Drawn::Native);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    let version = version(&w);
    let path = w
        .sessions
        .export_source()
        .expect("source")
        .path()
        .to_owned();
    let bytes = std::fs::read(&path).expect("bytes");
    let mut ui = Ui::new(&mut w);
    click(&mut w, point(5., 0.), false);
    ui.press(&mut w, "Delete", true);
    let state = draft(&w).state.clone();
    let history = draft(&w).undo.clone();
    let request = finish(&mut w, &mut ui);
    assert!(!apply(&mut w, request));
    let reason = format!(
        "invalid input: sketch {} gives no profile: invalid input: the profile does not \
         close: curve {open_end} has a free end at (0, 0)",
        f.sketch,
    );
    let expected = "Could not apply the change: Extrude (3 mm): \
                    Drawing: Line 3 end is free. Close the profile.\n\
                    Also not built: Part."
        .to_owned();
    assert_eq!(
        w.sessions.outcome(ferritecad_ui::Language::English).details,
        Some(
            format!(
                "{}: {reason}\n{}: depends on {}",
                f.feature, f.body, f.feature
            )
            .as_str()
        )
    );
    assert_eq!(w.sessions.status, expected);
    assert!(text(&ui.settle(&mut w)).iter().any(|t| t == &expected));
    assert_eq!(draft(&w).state, state);
    assert_eq!(draft(&w).undo, history);
    assert_eq!(self::version(&w), version);
    assert_eq!(std::fs::read(&path).expect("bytes"), bytes);
    ui.press(&mut w, "Undo", true);
    assert_eq!(draft(&w).state.curves.len(), 4);
}

#[test]
fn native_solved_seed_is_not_written_and_deleted_line_lists_its_constraint_explicitly() {
    if !ferritecad_fixtures::native_dependencies(&[
        (ferritecad_occt::is_available(), "OCCT"),
        (ferritecad_sketch_solver::is_available(), "PlaneGCS"),
    ]) {
        return;
    }
    let mut f = fixtures::Drawing::new(vec![line([-10., -2.], [10., 2.])], false);
    let curve = f.saved().curves[0].id;
    let constraint = StableEntityId::new();
    f.doc
        .write_changes(&[EditChange::AddConstraint {
            sketch: f.sketch,
            constraint: SketchConstraint {
                id: constraint,
                rule: SketchConstraintRule::Horizontal {
                    a: SketchPointRef {
                        curve,
                        at: SketchPointSelector::Start,
                    },
                    b: SketchPointRef {
                        curve,
                        at: SketchPointSelector::End,
                    },
                },
            },
        }])
        .expect("constraint");
    let stored = f.saved();
    let mut w = open(&f.path, Drawn::Native);
    let before = version(&w);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    assert_ne!(
        draft(&w).state.curves,
        stored.curves,
        "use solved coordinates"
    );
    let source = w.scene.edit_source.as_ref().expect("source");
    let presentation = w
        .scene
        .sketches
        .presentation(source, f.sketch)
        .expect("accepted");
    assert_eq!(
        &draft(&w).state.curves[0].geometry,
        presentation.curves()[0].geometry()
    );
    assert!(
        draft(&w).changes().expect("Finish prediction").is_empty(),
        "solving does not rewrite saved geometry"
    );
    let mut ui = Ui::new(&mut w);
    let SketchGeometry::Line { start, end } = draft(&w).state.curves[0].geometry else {
        panic!("line");
    };
    click(
        &mut w,
        point((start.x + end.x) / 2., (start.y + end.y) / 2.),
        false,
    );
    ui.press(&mut w, "Delete", true);
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|t| t == "Removes 1 constraint of deleted curves.")
    );
    let request = finish(&mut w, &mut ui);
    assert_eq!(
        request.changes,
        vec![
            EditChange::RemoveConstraint {
                sketch: f.sketch,
                constraint
            },
            EditChange::RemoveCurve {
                sketch: f.sketch,
                curve
            },
        ]
    );
    assert!(apply(&mut w, request));
    assert_ne!(version(&w), before);
    assert!(!w.creates.sketch.active());
    w.step(true);
    let doc = Document::open(w.sessions.export_source().expect("source").path()).expect("doc");
    assert_eq!(
        doc.object(f.sketch)
            .expect("object")
            .expect("sketch")
            .payload,
        ObjectPayload::Sketch(stored)
    );
}

#[test]
fn mode_uses_existing_availability_tab_parking_close_and_quit_questions() {
    let a = fixtures::Drawing::new(vec![], false);
    let b = fixtures::Drawing::new(vec![], false);
    let mut w = open(&a.path, Drawn::Mock);
    let tab = w.sessions.tab();
    enter(&mut w, a.sketch, ferritecad_ui::ModelEdit::Sketch);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Point", false);
    click(&mut w, point(4., 5.), false);
    let state = draft(&w).state.clone();
    let history = draft(&w).undo.clone();
    let expected = "Apply or Cancel the open form before opening another editor.";
    let available = commands::availability(
        &w.creates,
        &w.sessions,
        &w.tabs,
        &crate::Loads::default(),
        &crate::exports::Exports::default(),
        &w.input,
        false,
        ferritecad_ui::Language::English,
    );
    assert_eq!(available, Err(expected));
    let source = w.scene.edit_source.as_ref().expect("source");
    assert_eq!(
        commands::editing_available(source, available, ferritecad_ui::Language::English),
        Err(expected.into())
    );
    w.open(&b.path);
    assert!(!w.creates.sketch.active());
    assert!(w.tabs.has_draft(tab));
    w.switch(tab);
    assert_eq!(draft(&w).state, state);
    assert_eq!(draft(&w).undo, history);
    assert_eq!(
        w.tabs
            .close_step(&w.sessions, tab, w.creates.sketch.active()),
        Some(crate::tabs::CloseStep::Form)
    );
    let id = w
        .tabs
        .ask_form_close(&w.sessions, &mut w.creates.sketch)
        .expect("question");
    assert_eq!(
        w.tabs.form_close_question(&w.sessions).expect("address").0,
        id
    );
    assert!(!w.creates.sketch.active());
    assert!(
        w.tabs
            .cancel_form_close(&mut w.sessions, id, &mut w.creates.sketch)
    );
    assert_eq!(draft(&w).state, state);
    w.tabs.begin_quit();
    let id = w
        .tabs
        .ask_quit_form(&w.sessions, &mut w.creates.sketch)
        .expect("quit question");
    assert_eq!(
        w.tabs.quit_form_question(&w.sessions).expect("question").0,
        id
    );
    assert!(w.tabs.back_quit_form(&w.sessions, id));
    crate::restore_window_quit(&mut w.tabs, &mut w.sessions, &mut w.creates);
    assert_eq!(draft(&w).state, state);
    assert_eq!(draft(&w).undo, history);
}

#[test]
fn saved_polygon_circle_and_annulus_offer_no_retired_editors_in_tree_menu_or_workspace() {
    use ferritecad_ui::ModelEdit;
    for curves in [
        vec![
            line([0., 0.], [10., 0.]),
            line([10., 0.], [10., 10.]),
            line([10., 10.], [0., 10.]),
            line([0., 10.], [0., 0.]),
        ],
        vec![curve(SketchGeometry::Circle {
            center: point(0., 0.),
            radius: 10.,
        })],
        vec![
            curve(SketchGeometry::Circle {
                center: point(0., 0.),
                radius: 10.,
            }),
            curve(SketchGeometry::Circle {
                center: point(0., 0.),
                radius: 5.,
            }),
        ],
    ] {
        let f = fixtures::Drawing::new(curves, false);
        let mut w = open(&f.path, Drawn::Mock);
        let source = w.scene.edit_source.as_ref().expect("source");
        let row = (f.sketch, None, None);
        assert_eq!(
            commands::actions(source, row),
            vec![
                ModelEdit::Sketch,
                ModelEdit::Extrude,
                ModelEdit::Revolve,
                ModelEdit::Loft,
                ModelEdit::Sweep,
                ModelEdit::Helix,
            ]
        );
        // The tree buttons and context menu use this same catalogue.
        let offers = commands::offers(
            source,
            row,
            Ok(commands::Access::Idle),
            ferritecad_ui::Language::English,
        );
        let retired = [
            "Edit vertices…",
            "Edit circle…",
            "Edit annulus…",
            "Edit constraints…",
            "Restore saved vertices",
            "Save edited copy…",
        ];
        for label in retired {
            assert!(!offers.iter().any(|offer| offer.label == label), "{label}");
        }
        commands::select_row(source, w.tabs.model_navigation(w.sessions.tab()), row);
        let mut ui = Ui::new(&mut w);
        let labels = text(&ui.settle(&mut w));
        for label in retired {
            assert!(!labels.iter().any(|word| word == label), "{label}");
        }
        assert!(
            !labels
                .iter()
                .any(|word| word.starts_with("Edit constraints ")),
            "a named sketch still offers the retired workspace editor: {labels:?}"
        );
        enter(&mut w, f.sketch, ModelEdit::Sketch);
        let labels = text(&ui.settle(&mut w));
        assert!(labels.iter().any(|word| word == "Finish"));
        for label in retired {
            assert!(!labels.iter().any(|word| word == label), "{label}");
        }
    }
}

#[test]
fn catalogue_offers_sketch_editing_on_a_built_plane_and_requires_the_accepted_version() {
    for curves in [
        vec![],
        vec![curve(SketchGeometry::Arc {
            center: point(0., 0.),
            radius: 3.,
            start_angle: 0.,
            end_angle: 1.,
        })],
    ] {
        let f = fixtures::Drawing::new(curves, false);
        let w = open(&f.path, Drawn::Mock);
        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(
            commands::actions(source, (f.sketch, None, None))
                .contains(&ferritecad_ui::ModelEdit::Sketch)
        );
        assert!(
            !commands::actions(source, (f.sketch, None, None))
                .contains(&ferritecad_ui::ModelEdit::NewSketch)
        );
        assert_eq!(
            commands::actions(source, (f.plane, None, None)),
            vec![ferritecad_ui::ModelEdit::NewSketch]
        );
        let mut unbuilt = source.clone();
        unbuilt.built_sketches.clear();
        assert!(
            commands::actions(&unbuilt, (f.sketch, None, None))
                .contains(&ferritecad_ui::ModelEdit::Sketch)
        );
        let mut editor = Editor::default();
        assert!(!editor.begin_with(
            &f.path,
            &unbuilt,
            &Accepted::default(),
            f.sketch,
            ferritecad_ui::Language::English
        ));
    }
}

#[test]
fn existing_arcs_can_be_selected_toggled_deleted_and_undone_through_widgets() {
    let arc = curve(SketchGeometry::Arc {
        center: point(0., 0.),
        radius: 10.,
        start_angle: 0.,
        end_angle: -2.,
    });
    let f = fixtures::Drawing::new(vec![arc.clone()], false);
    let mut w = open(&f.path, Drawn::Mock);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    let mut ui = Ui::new(&mut w);
    click(&mut w, point(10., 0.), false);
    assert_eq!(
        draft(&w).state.selected,
        vec![Selection::Point(SketchPointRef::new(
            arc.id,
            ferritecad_document::SketchPointSelector::Start,
        ))]
    );
    click(&mut w, geometry::polar(point(0., 0.), 10., -1.), false);
    assert_eq!(draft(&w).state.selected, vec![Selection::Curve(arc.id)]);
    ui.press(&mut w, "Construction", true);
    assert_eq!(
        draft(&w).changes().expect("Finish prediction"),
        vec![EditChange::SetConstruction {
            sketch: f.sketch,
            curve: arc.id,
            construction: true,
        }]
    );
    ui.key(&mut w, egui::Key::Backspace);
    assert_eq!(
        draft(&w).changes().expect("Finish prediction"),
        vec![EditChange::RemoveCurve {
            sketch: f.sketch,
            curve: arc.id
        }]
    );
    ui.press(&mut w, "Undo", true);
    ui.press(&mut w, "Undo", true);
    assert_eq!(draft(&w).state.curves, vec![arc]);
    assert!(draft(&w).changes().expect("Finish prediction").is_empty());
}

#[test]
fn mode_consumes_hover_and_readonly_clicks_without_entity_requests_or_draft_changes() {
    let f = fixtures::Drawing::new(vec![line([-10., 0.], [10., 0.])], false);
    let mut w = open(&f.path, Drawn::Mock);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    let state = draft(&w).state.clone();
    let pixel =
        geometry::screen(w.input.camera(), SketchPlane::world_xy(), point(5., 0.)).expect("pixel");
    w.input.handle(
        ViewportEvent::PointerMoved {
            x: pixel[0] as f32,
            y: pixel[1] as f32,
        },
        false,
    );
    assert!(w.creates.sketch.viewport.take_hover(&mut w.input));
    assert_eq!(w.input.take_hover(), ferritecad_ui::Hover::Unchanged);
    assert_eq!(
        w.creates.sketch.viewport.hovered,
        Some(Selection::Curve(state.curves[0].id))
    );
    assert!(w.creates.sketch.viewport.take_click(
        &mut w.input,
        pixel.map(|v| v as f32),
        false,
        false
    ));
    assert!(
        w.creates
            .sketch
            .viewport
            .take_history(&mut w.input, true, false)
    );
    assert_eq!(draft(&w).state, state);
    w.input.handle(ViewportEvent::PointerLeft, false);
    assert!(w.creates.sketch.viewport.take_hover(&mut w.input));
    assert_eq!(w.creates.sketch.viewport.hovered, None);
    assert_eq!(w.creates.sketch.viewport.cursor, None);
    assert_eq!(w.creates.sketch.viewport.snapped, None);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Cancel", false);
    assert!(!w.creates.sketch.viewport.take_hover(&mut w.input));
    assert!(
        !w.creates
            .sketch
            .viewport
            .take_click(&mut w.input, [0., 0.], false, true)
    );
}

#[test]
fn entry_refuses_absent_objects_planes_and_mismatched_accepted_versions() {
    let a = fixtures::Drawing::new(vec![], false);
    let b = fixtures::Drawing::new(vec![], false);
    let w = open(&a.path, Drawn::Mock);
    let foreign = open(&b.path, Drawn::Mock);
    let source = w.scene.edit_source.as_ref().expect("source");
    let mut editor = Editor::default();
    assert!(!editor.begin_with(
        &a.path,
        source,
        &foreign.scene.sketches,
        a.sketch,
        ferritecad_ui::Language::English
    ));
    // Keep the accepted sketch identity while changing only its source version.
    let mut stale = source.clone();
    stale.version = foreign
        .scene
        .edit_source
        .as_ref()
        .expect("other version")
        .version;
    assert!(!editor.begin_with(
        &a.path,
        &stale,
        &w.scene.sketches,
        a.sketch,
        ferritecad_ui::Language::English
    ));
    assert!(!editor.begin_with(
        &a.path,
        source,
        &w.scene.sketches,
        a.plane,
        ferritecad_ui::Language::English
    ));
    assert!(!editor.begin_new(
        &a.path,
        source,
        Some(ObjectId::new()),
        ferritecad_ui::Language::English
    ));
    let mut refused = source.clone();
    refused.refusal = Some("Document facts are unavailable.".into());
    assert!(!editor.begin_new(&a.path, &refused, None, ferritecad_ui::Language::English));
    assert!(!editor.begin_with(
        &a.path,
        &refused,
        &w.scene.sketches,
        a.sketch,
        ferritecad_ui::Language::English
    ));
    assert!(editor.begin_with(
        &a.path,
        source,
        &w.scene.sketches,
        a.sketch,
        ferritecad_ui::Language::English
    ));
    assert!(!editor.begin_new(&a.path, source, None, ferritecad_ui::Language::English));
    assert!(!editor.begin_with(
        &a.path,
        source,
        &w.scene.sketches,
        a.sketch,
        ferritecad_ui::Language::English
    ));
}

#[test]
fn native_finish_of_new_empty_sketch_reuses_selected_plane_without_an_extra_datum() {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return;
    }
    let f = fixtures::Drawing::new(vec![], false);
    let mut w = open(&f.path, Drawn::Native);
    enter(&mut w, f.plane, ferritecad_ui::ModelEdit::NewSketch);
    let mut ui = Ui::new(&mut w);
    let request = finish(&mut w, &mut ui);
    assert!(
        matches!(&request.changes[..],[EditChange::AddSketch {sketch,..}]
        if sketch.plane == f.plane && sketch.curves.is_empty())
    );
    assert!(apply(&mut w, request));
    assert!(!w.creates.sketch.active());
}

#[test]
fn open_ends_link_frames_both_markers_without_editing_the_sketch() {
    let f = fixtures::Drawing::new(
        vec![
            line([5., 5.], [5., 0.]),
            line([0., 0.], [5., 0.]),
            line([5., 5.], [0., 5.]),
            line([0., 0.001], [0., 5.]),
        ],
        false,
    );
    let mut w = open(&f.path, Drawn::Mock);
    let before = version(&w);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    let mut ui = Ui::new(&mut w);
    let label = "Open ends · 0.001 mm";
    assert_eq!(
        text(&ui.settle(&mut w))
            .iter()
            .filter(|s| s.as_str() == label)
            .count(),
        1
    );
    ui.press(&mut w, label, true);
    assert!(w.creates.sketch.viewport.zoom_repair.is_some());
    let editor = &mut w.creates.sketch.viewport;
    editor.look(&mut w.input);
    let camera = w.input.camera();
    let plane = editor
        .draft
        .as_ref()
        .expect("drawing")
        .frame()
        .expect("plane");
    let a = geometry::screen(camera, plane, point(0., 0.)).expect("first mark");
    let b = geometry::screen(camera, plane, point(0., 0.001)).expect("second mark");
    assert!((a[1] - b[1]).abs() > 30., "projected ends {a:?} and {b:?}");
    let output = ui.paint(
        editor,
        camera,
        ferritecad_viewport::PixelRect::sized(camera.width(), camera.height()),
    );
    for [x, y] in [a, b] {
        assert!(
            output
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Circle(c)
            if c.radius==6. && c.center.distance(egui::pos2(x as f32,y as f32))<0.5))
        );
    }
    assert!(text(&output).contains(&"Open ends · 0.001 mm".into()));
    assert_eq!(version(&w), before);
}

#[test]
fn command_keys_choose_drawing_tools_even_from_the_view_tab() {
    use crate::ribbon::keys;
    let f = fixtures::Drawing::new(vec![], false);
    let mut w = open(&f.path, Drawn::Mock);
    let mut ui = Ui::new(&mut w);
    start_new(&mut w, &mut ui);
    ui.press(&mut w, "View", false);
    for (c, tool) in [
        ('l', Tool::Line),
        ('r', Tool::Rectangle),
        ('c', Tool::Circle),
        ('a', Tool::ThreePointArc),
        ('t', Tool::Trim),
        ('o', Tool::Offset),
    ] {
        if c == 'o' && !ferritecad_eval::solver_available() {
            continue;
        }
        keys::send(&ui.ctx, c);
        ui.frame(&mut w, vec![]);
        assert_eq!(draft(&w).tool, tool);
    }
    keys::send(&ui.ctx, 's');
    ui.settle(&mut w);
    ui.frame(&mut w, vec![egui::Event::Text("rect".into())]);
    ui.key(&mut w, egui::Key::Enter);
    assert_eq!(draft(&w).tool, Tool::Rectangle);
}

#[test]
fn sketch_pattern_widgets_pick_a_center_independently_of_the_seed() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    let circle = curve(SketchGeometry::Circle {
        center: point(-8., 3.),
        radius: 2.,
    });
    let seed = line([3., 0.], [8., 0.]);
    let f = fixtures::Drawing::new(vec![circle.clone(), seed.clone()], false);
    let mut w = open(&f.path, Drawn::Mock);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    let mut ui = Ui::new(&mut w);
    click(&mut w, point(5., 0.), false);
    ui.press(&mut w, "Patterns", false);
    ui.press(&mut w, "Circular", true);
    ui.press(&mut w, "Coordinates", false);
    let pivot = SketchPointRef::new(circle.id, SketchPointSelector::Center);
    let label = draft(&w).labels().point(pivot);
    ui.press(&mut w, &label, false);
    ui.press(&mut w, "Add pattern", false);
    let request = finish(&mut w, &mut ui);
    publish(&mut w, request);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    let rule = &draft(&w).state.constraints[0].rule;
    assert_eq!(rule.points(), vec![pivot]);
    assert_eq!(rule.curves(), vec![seed.id]);
    click(&mut w, point(-8., 5.), false);
    ui.press(&mut w, "Delete", true);
    assert!(draft(&w).state.constraints.is_empty());
}

pub(crate) fn solving(w: &Window) -> bool {
    w.creates
        .sketch
        .viewport
        .draft
        .as_ref()
        .is_some_and(|d| d.busy())
}

#[test]
fn automatic_grid_and_separate_guides_remember_a_fixed_step_on_reopen() {
    let f = fixtures::Drawing::new(vec![], false);
    let mut w = open(&f.path, Drawn::Mock);
    let mut ui = Ui::new(&mut w);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    let out = ui.settle(&mut w);
    for (label, selected) in [("Grid", "Auto"), ("Guides", "Off")] {
        let heading = widgets::rect(&out, label, true);
        let value = widgets::rect(&out, selected, true);
        assert!(heading.right() < value.left());
        assert!((heading.center().y - value.center().y).abs() < 4.);
    }
    ui.press(&mut w, "Auto", false);
    ui.press(&mut w, "5 mm", true);
    ui.press(&mut w, "Cancel", true);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    assert!(text(&ui.settle(&mut w)).contains(&"5 mm".to_owned()));
}

#[test]
fn clicking_polygon_sides_replaces_the_number_in_a_sketch() {
    let f = fixtures::Drawing::new(vec![], false);
    let mut w = open(&f.path, Drawn::Mock);
    let mut ui = Ui::new(&mut w);
    start_new(&mut w, &mut ui);
    ui.press(&mut w, "Polygon", false);
    ui.press(&mut w, "6", true);
    ui.frame(&mut w, vec![egui::Event::Text("8".into())]);
    assert!(text(&ui.settle(&mut w)).contains(&"8".to_owned()));
}

#[test]
fn automatic_grid_refines_the_placement_when_zooming_in() {
    let f = fixtures::Drawing::new(vec![], false);
    let mut w = open(&f.path, Drawn::Mock);
    let mut ui = Ui::new(&mut w);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    ui.press(&mut w, "Point", false);
    let mut hover = |span: f32| {
        w.input.frame(([-span; 3], [span; 3])).expect("zoom");
        let p = point(2.37, 3.43);
        let camera = w.input.camera();
        let plane = draft(&w).frame().expect("plane");
        let at = geometry::screen(camera, plane, p).expect("on plane");
        let editor = &mut w.creates.sketch.viewport;
        editor.pointer(camera, at, false, false);
        editor.snapped.expect("snapped").x
    };
    let coarse = hover(30_f32);
    let fine = hover(5.);
    assert!(
        (fine - 2.37).abs() < (coarse - 2.37).abs(),
        "{coarse}, {fine}"
    );
}
