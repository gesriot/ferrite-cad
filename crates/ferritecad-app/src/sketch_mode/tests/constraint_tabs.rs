// SPDX-License-Identifier: MIT
//! Two tabs with the same saved object IDs own independent selections, text and history.
use super::collinear::pick_plate_sides;
use super::constraint_widgets::press_rule;
use super::widgets::Ui;
use super::window::{click, enter, open, version};
use super::*;
use crate::sessions::tests::tabs::{Drawn, Window, plate};
use ferritecad_ui::ModelEdit;

/// A horizontal and a vertical dimension keep this Parallel from solving. Also construct the
/// independent worker input, since the refused viewport edit never sends a transaction.
pub(crate) fn incompatible_parallel(
    path: &std::path::Path,
    sketch: ObjectId,
    sides: [usize; 2],
) -> (crate::sketch::Editor, EditRequest) {
    let (_, saved) = super::curve_edits::stored(path);
    let mut w = open(path, Drawn::Native);
    enter(&mut w, sketch, ModelEdit::Sketch);
    let mut ui = Ui::new(&mut w);
    w.input
        .frame(([-12., 1., -1.], [38., 20., 1.]))
        .expect("frame chamfer plate");
    for (i, side) in sides.into_iter().enumerate() {
        let draft = w.creates.sketch.viewport.draft.as_ref().expect("draft");
        let SketchGeometry::Line { start, end } = draft.state.curves[side].geometry else {
            panic!("plate side");
        };
        click(
            &mut w,
            point((start.x + end.x) / 2., (start.y + end.y) / 2.),
            i == 1,
        );
    }
    let draft = w.creates.sketch.viewport.draft.as_ref().expect("open");
    assert_eq!(
        draft.state.selected,
        sides.map(|i| Selection::Curve(saved.curves[i].id))
    );
    let before = draft.state.clone();
    ui.press(&mut w, "Parallel", false);
    let draft = w
        .creates
        .sketch
        .viewport
        .draft
        .as_ref()
        .expect("refused draft");
    assert!(!draft.message.is_empty());
    assert_eq!(draft.state, before);
    assert!(draft.undo.is_empty() && draft.redo.is_empty());
    assert!(pending(&w).is_empty());
    assert!(w.creates.sketch.viewport.take_request().is_none());
    let [a, b] = sides.map(|i| {
        let line = saved.curves[i].id;
        ferritecad_document::SketchSegmentRef::new(
            SketchPointRef::new(line, SketchPointSelector::Start),
            SketchPointRef::new(line, SketchPointSelector::End),
        )
    });
    let request = EditRequest {
        source: path.to_path_buf(),
        expected: version(&w),
        destination: Default::default(),
        changes: vec![EditChange::AddConstraint {
            sketch,
            constraint: SketchConstraint {
                id: StableEntityId::new(),
                rule: SketchConstraintRule::Parallel { a, b },
            },
        }],
    };
    (w.creates.sketch, request)
}

pub(crate) fn narrow_chamfer_plate(
    path: &std::path::Path,
    sketch: ObjectId,
) -> (crate::sketch::Editor, EditRequest) {
    let saved = super::curve_edits::stored(path).1;
    let id = super::saved_polygons::dimension_id(&saved, 41.125);
    let mut w = open(path, Drawn::Native);
    enter(&mut w, sketch, ModelEdit::Sketch);
    w.input
        .frame(([-80.; 3], [80.; 3]))
        .expect("show dimensions");
    let mut ui = Ui::new(&mut w);
    super::constraint_widgets::click_label(&mut w, &mut ui, id);
    ui.replace_dimension_text(&mut w, "1");
    ui.press(&mut w, "Set", false);
    let request = super::window::finish(&mut w, &mut ui);
    let set = EditChange::constant(
        sketch,
        ferritecad_document::ExpressionSlot::Distance { constraint: id },
        1.,
    )
    .expect("width");
    assert!(request.changes.contains(&set));
    (w.creates.sketch, request)
}

/// Prepare one reversible edit on the shown plate for the window-transition tests.
pub(crate) fn edit_plate(w: &mut Window) -> Vec<EditChange> {
    let (sketch, saved) = super::curve_edits::stored(&w.sessions.export_path().expect("plate"));
    let mut ui = Ui::new(w);
    w.input.frame(([-80.; 3], [80.; 3])).expect("frame");
    enter(w, sketch, ModelEdit::Sketch);
    if ferritecad_eval::solver_available() {
        pick_plate_sides(w, &saved, [0, 2]);
        press_rule(&mut ui, w, "Parallel");
    } else {
        ui.press(w, "Point", false);
        click(w, point(3., 4.), false);
    }
    // The next click is in the side panel, outside the sketch picture.
    w.creates.sketch.viewport.clear_pointer();
    let changes = pending(w);
    assert_eq!(changes.len(), 1);
    changes
}

pub(crate) fn pending(w: &Window) -> Vec<EditChange> {
    let draft = w
        .creates
        .sketch
        .viewport
        .draft
        .as_ref()
        .expect("plate draft");
    draft.changes().expect("pending changes")
}

#[derive(Clone, Copy)]
enum Dimension {
    Angle,
    Diameter,
}

fn typed_value_follows_its_tab(kind: Dimension) {
    if !ferritecad_fixtures::native_dependencies(&[
        (ferritecad_eval::solver_available(), "PLANEGCS"),
        (ferritecad_occt::is_available(), "OCCT"),
    ]) {
        return;
    }
    let dir = tempfile::tempdir().expect("two tabs");
    let source = dir.path().join("source.fcad");
    let copy = dir.path().join("copy.fcad");
    let (button, good, bad) = match kind {
        Dimension::Angle => {
            plate(&source, 12.);
            ("Angle", "30", "270")
        }
        Dimension::Diameter => {
            crate::feature_tests::write_round(&source, [12., -7.], &[10.], 15., false);
            ("Diameter", "13.5", "abc")
        }
    };
    std::fs::copy(&source, &copy).expect("copy");
    let bytes = std::fs::read(&source).expect("original");
    let (id, saved) = super::curve_edits::stored(&source);
    let mut w = open(&source, Drawn::Native);
    let a = w.sessions.tab();
    let accepted = version(&w);
    let mut ui = Ui::new(&mut w);
    let start = |w: &mut Window, ui: &mut Ui, value| {
        assert!(!w.creates.sketch.viewport.active());
        enter(w, id, ModelEdit::Sketch);
        match kind {
            Dimension::Angle => pick_plate_sides(w, &saved, [0, 1]),
            Dimension::Diameter => {
                click(w, point(22., -7.), false);
                let d = w.creates.sketch.viewport.draft.as_ref().expect("circle");
                assert_eq!(d.state.selected, [Selection::Curve(saved.curves[0].id)]);
            }
        }
        press_rule(ui, w, button);
        ui.replace_dimension_text(w, value);
    };
    let facts = |w: &Window| {
        let e = &w.creates.sketch.viewport;
        let d = e.draft.as_ref().expect("open draft");
        let field = e.value_field.as_ref().expect("visible Value").clone();
        assert_eq!(d.state.selected, [Selection::Constraint(field.0)]);
        assert_eq!(version(w), accepted);
        assert!(!w.sessions.dirty());
        (d.state.clone(), d.undo.clone(), d.redo.clone(), field)
    };
    start(&mut w, &mut ui, good);
    let first = facts(&w);
    assert_eq!(first.3.2, good);
    assert_eq!((first.1.len(), first.2.len()), (1, 0));
    w.open(&copy);
    let b = w.sessions.tab();
    assert!(w.tabs.has_draft(a));
    start(&mut w, &mut ui, bad);
    let second = facts(&w);
    ui.press(&mut w, "Set", false);
    assert_eq!(
        facts(&w),
        second,
        "refused Set keeps text, rule and history"
    );
    assert_eq!(second.3.2, bad);
    assert_ne!(first.3.0, second.3.0);
    for _ in 0..20 {
        w.round(a);
        ui.settle(&mut w);
        assert_eq!(facts(&w), first);
        w.round(b);
        ui.settle(&mut w);
        assert_eq!(facts(&w), second);
    }
    w.round(a);
    ui.press(&mut w, "Set", false);
    ui.settle(&mut w);
    let changed = facts(&w);
    assert_eq!(changed.3.0, first.3.0);
    assert_eq!(changed.3.2, good);
    assert_eq!(changed.1.last(), Some(&first.0));
    assert_eq!((changed.1.len(), changed.2.len()), (2, 0));
    let rule = changed.0.constraints.last().expect("dimension");
    assert_eq!(rule.id, first.3.0);
    match (&kind, &rule.rule) {
        (Dimension::Angle, SketchConstraintRule::DirectedAngle { a, b, angle }) => {
            assert_eq!(
                a.from,
                SketchPointRef::new(saved.curves[0].id, SketchPointSelector::Start)
            );
            assert_eq!(
                b.from,
                SketchPointRef::new(saved.curves[1].id, SketchPointSelector::Start)
            );
            assert_eq!(angle.value(), 30_f64.to_radians());
        }
        (Dimension::Diameter, SketchConstraintRule::Radius { curve, radius }) => {
            assert_eq!(*curve, saved.curves[0].id);
            assert_eq!(radius.value(), 6.75);
        }
        _ => panic!("wrong dimension"),
    }
    w.round(b);
    ui.settle(&mut w);
    assert_eq!(facts(&w), second);
    w.round(a);
    ui.settle(&mut w);
    assert_eq!(facts(&w), changed);
    assert_eq!(std::fs::read(&source).expect("source"), bytes);
    assert_eq!(std::fs::read(&copy).expect("copy"), bytes);
}

#[test]
fn native_typed_and_refused_angle_values_follow_their_plate_tabs() {
    typed_value_follows_its_tab(Dimension::Angle);
}

#[test]
fn native_typed_and_refused_diameter_values_follow_their_cylinder_tabs() {
    typed_value_follows_its_tab(Dimension::Diameter);
}

#[test]
fn native_parallel_drafts_keep_both_histories_and_version_leases_across_a_hundred_switches() {
    if !ferritecad_fixtures::native_dependencies(&[
        (ferritecad_eval::solver_available(), "PLANEGCS"),
        (ferritecad_occt::is_available(), "OCCT"),
    ]) {
        return;
    }
    let dir = tempfile::tempdir().expect("two tabs");
    let source = dir.path().join("plate.fcad");
    let copy = dir.path().join("copy.fcad");
    plate(&source, 12.);
    std::fs::copy(&source, &copy).expect("copy");
    let bytes = std::fs::read(&source).expect("original");
    let (id, saved) = super::curve_edits::stored(&source);
    let mut w = open(&source, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    let accepted = version(&w);
    let a = w.sessions.tab();
    let add = |w: &mut Window, ui: &mut Ui, sides| {
        assert!(!w.creates.sketch.viewport.active());
        enter(w, id, ModelEdit::Sketch);
        pick_plate_sides(w, &saved, sides);
        press_rule(ui, w, "Parallel");
    };
    let state = |w: &Window| {
        let d = w.creates.sketch.viewport.draft.as_ref().expect("draft");
        assert_eq!(version(w), accepted);
        assert!(!w.sessions.dirty());
        (d.state.clone(), d.undo.clone(), d.redo.clone())
    };
    add(&mut w, &mut ui, [0, 2]);
    let first = state(&w);
    assert_eq!(first.0.constraints.len(), saved.constraints.len() + 1);
    assert_eq!(
        first.0.selected,
        [Selection::Constraint(
            first.0.constraints.last().expect("new Parallel").id
        )]
    );
    w.open(&copy);
    let b = w.sessions.tab();
    assert!(w.tabs.has_draft(a));
    add(&mut w, &mut ui, [1, 3]);
    let second = state(&w);
    assert_ne!(
        first.0.constraints.last().expect("new Parallel").rule,
        second.0.constraints.last().expect("new Parallel").rule
    );
    w.round(a);
    assert_eq!(state(&w), first);
    ui.press(&mut w, "Undo", true);
    let undone = state(&w);
    assert_eq!((undone.1.len(), undone.2.len()), (0, 1));
    assert_eq!(undone.0.constraints, saved.constraints);
    w.round(b);
    assert_eq!(state(&w), second);
    w.round(a);
    assert_eq!(state(&w), undone);
    ui.press(&mut w, "Redo", true);
    assert_eq!(state(&w), first);
    let files = |s: &crate::sessions::Sessions| {
        std::fs::read_dir(s.private_directory().expect("session directory"))
            .expect("files")
            .count()
    };
    let counts = (
        files(&w.sessions),
        files(w.tabs.hidden_sessions(b).expect("B")),
    );
    w.round(b);
    let leases = |w: &Window| {
        std::sync::Arc::strong_count(
            &w.tabs
                .hidden_sessions(a)
                .expect("A")
                .export_source()
                .expect("lease"),
        )
    };
    let before = leases(&w);
    for _ in 0..50 {
        w.round(a);
        assert_eq!(state(&w), first);
        w.round(b);
        assert_eq!(state(&w), second);
    }
    assert_eq!(leases(&w), before);
    w.round(a);
    assert_eq!(state(&w), first);
    assert_eq!(
        (
            files(&w.sessions),
            files(w.tabs.hidden_sessions(b).expect("B"))
        ),
        counts
    );
    assert_eq!(std::fs::read(&source).expect("source"), bytes);
    assert_eq!(std::fs::read(&copy).expect("copy"), bytes);
}
