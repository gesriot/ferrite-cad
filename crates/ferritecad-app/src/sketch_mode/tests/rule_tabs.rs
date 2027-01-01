// SPDX-License-Identifier: MIT
//! Saved dimensions and markers follow their tab through switches, Close and Quit.
use super::constraint_widgets::click_label;
use super::curve_edits::stored;
use super::widgets::{Ui, text};
use super::window::{enter, open, version};
use super::*;
use crate::sessions::tests::tabs::{Drawn, Window, plate};
use ferritecad_document::{
    Document, Expression, ExpressionSlot, SketchConstraintRule as Rule, SketchSegmentRef,
};
use ferritecad_ui::ModelEdit;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rules {
    Length,
    Angle,
    Marker,
}

struct Saved {
    sketch: ObjectId,
    rules: Vec<SketchConstraint>,
}

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[
        (ferritecad_eval::solver_available(), "PLANEGCS"),
        (ferritecad_occt::is_available(), "OCCT"),
    ])
}

fn fixture(path: &Path, height: f64, kind: Rules) -> Saved {
    plate(path, height);
    let (sketch, saved) = stored(path);
    let point = |i: usize, at| SketchPointRef::new(saved.curves[i].id, at);
    let start = SketchPointSelector::Start;
    let end = SketchPointSelector::End;
    let segment = |i, from, to| SketchSegmentRef::new(point(i, from), point(i, to));
    let number = |v| Expression::constant(v).expect("number");
    let rules = match kind {
        Rules::Length => vec![
            Rule::Distance {
                a: point(0, start),
                b: point(0, end),
                distance: number(60.),
            },
            Rule::Distance {
                a: point(1, start),
                b: point(1, end),
                distance: number(30.),
            },
        ],
        Rules::Angle => vec![
            Rule::DirectedAngle {
                a: segment(0, start, end),
                b: segment(1, start, end),
                angle: number((-70_f64).to_radians()),
            },
            Rule::DirectedAngle {
                a: segment(1, end, start),
                b: segment(2, start, end),
                angle: number(110_f64.to_radians()),
            },
        ],
        Rules::Marker => vec![
            Rule::Fixed {
                point: point(0, end),
                x: number(1.),
                y: number(2.),
            },
            Rule::Horizontal {
                a: point(0, end),
                b: point(0, start),
            },
            Rule::Parallel {
                a: segment(2, start, end),
                b: segment(0, end, start),
            },
        ],
    };
    let make = |rule| SketchConstraint {
        id: StableEntityId::new(),
        rule,
    };
    let rules: Vec<_> = rules.into_iter().map(make).collect();
    let changes: Vec<_> = rules
        .iter()
        .cloned()
        .map(|constraint| EditChange::AddConstraint { sketch, constraint })
        .collect();
    let mut doc = Document::open(path).expect("plate");
    doc.write_changes(&changes).expect("saved rules");
    doc.close().expect("close");
    Saved { sketch, rules }
}

impl Saved {
    fn show(&self, w: &mut Window, ui: &Ui) {
        enter(w, self.sketch, ModelEdit::Sketch);
        w.input
            .frame(([-80.; 3], [100.; 3]))
            .expect("plate in view");
        let draft = w.creates.sketch.viewport.draft.as_ref().expect("open");
        assert!(draft.state.selected.is_empty());
        assert_eq!(draft.state.constraints, self.rules);
        let e = &mut w.creates.sketch.viewport;
        ui.paint(e, w.input.camera(), w.input.region());
        for rule in &self.rules {
            assert!(e.labels.iter().any(|(key, _)| *key == rule.id));
        }
    }

    fn select(&self, w: &mut Window, ui: &mut Ui, kind: Rules, index: usize, value: &str) {
        click_label(w, ui, self.rules[index].id);
        if kind != Rules::Marker {
            ui.replace_dimension_text(w, value);
        }
    }

    fn apply(&self, w: &mut Window, ui: &mut Ui, kind: Rules, index: usize, value: &str) {
        let rule = &self.rules[index];
        let old_version = version(w);
        if kind == Rules::Marker {
            ui.press(w, "Delete", true);
        } else {
            ui.press(w, "Set", false);
        }
        ui.settle(w);
        let e = &mut w.creates.sketch.viewport;
        let words = text(&ui.paint(e, w.input.camera(), w.input.region()));
        let draft = e.draft.as_ref().expect("retained draft");
        assert!(draft.message.is_empty(), "{}", draft.message);
        let pending = draft.changes().expect("pending edit");
        let mut expected = self.rules.clone();
        match kind {
            Rules::Marker => {
                expected.remove(index);
                assert!(draft.state.selected.is_empty());
                assert!(e.labels.iter().all(|(key, _)| *key != rule.id));
                assert!(pending.contains(&EditChange::RemoveConstraint {
                    sketch: self.sketch,
                    constraint: rule.id,
                }));
            }
            Rules::Length | Rules::Angle => {
                let n: f64 = value.parse().expect("value");
                let (slot, stored, label) = match &mut expected[index].rule {
                    Rule::Distance { distance, .. } => {
                        *distance = Expression::constant(n).expect("length");
                        (
                            ExpressionSlot::Distance {
                                constraint: rule.id,
                            },
                            n,
                            format!("{value} mm"),
                        )
                    }
                    Rule::DirectedAngle { angle, .. } => {
                        *angle = Expression::constant(n.to_radians()).expect("angle");
                        (
                            ExpressionSlot::DirectedAngle {
                                constraint: rule.id,
                            },
                            n.to_radians(),
                            format!("A>B {value}°"),
                        )
                    }
                    _ => panic!("dimension required"),
                };
                assert!(words.contains(&label), "{words:?}");
                assert_eq!(draft.state.selected, [Selection::Constraint(rule.id)]);
                assert_eq!(e.value_field.as_ref().expect("field").2, value);
                assert!(
                    pending
                        .contains(&EditChange::constant(self.sketch, slot, stored).expect("edit"))
                );
            }
        }
        assert_eq!(draft.state.constraints, expected);
        assert_eq!((draft.undo.len(), draft.redo.len()), (1, 0));
        assert_eq!(version(w), old_version);
    }
}

#[derive(Debug, PartialEq)]
struct Snapshot {
    drawing: draft::State,
    undo: Vec<draft::State>,
    redo: Vec<draft::State>,
    field: Option<(StableEntityId, f64, String)>,
    pending: Vec<EditChange>,
}

fn snapshot(w: &Window) -> Snapshot {
    let e = &w.creates.sketch.viewport;
    let d = e.draft.as_ref().expect("drawing");
    Snapshot {
        drawing: d.state.clone(),
        undo: d.undo.clone(),
        redo: d.redo.clone(),
        field: e.value_field.clone(),
        pending: d.changes().expect("changes"),
    }
}

fn switch_tabs(kind: Rules) {
    if !native() {
        return;
    }
    let dir = tempfile::tempdir().expect("tabs");
    let a_file = dir.path().join("a.fcad");
    let b_file = dir.path().join("b.fcad");
    let c_file = dir.path().join("copy.fcad");
    let first = fixture(&a_file, 12., kind);
    let second = fixture(&b_file, 15., kind);
    std::fs::copy(&a_file, &c_file).expect("copy A");
    let mut w = open(&a_file, Drawn::Native);
    let a = w.sessions.tab();
    let mut ui = Ui::new(&mut w);
    first.show(&mut w, &ui);
    let (a_rule, a_value, b_rule, b_value) = match kind {
        Rules::Length => (0, "70", 1, "33"),
        Rules::Angle => (0, "110", 1, "70"),
        Rules::Marker => (1, "", 2, ""),
    };
    first.select(&mut w, &mut ui, kind, a_rule, a_value);
    first.apply(&mut w, &mut ui, kind, a_rule, a_value);
    let first_state = snapshot(&w);
    w.open(&b_file);
    let b = w.sessions.tab();
    assert!(w.tabs.has_draft(a));
    assert!(!w.creates.sketch.viewport.active());
    second.show(&mut w, &ui);
    let b_base = snapshot(&w);
    assert!(
        first_state.drawing.curves.iter().all(|x| b_base
            .drawing
            .curves
            .iter()
            .all(|y| x.id != y.id))
    );
    assert!(
        first
            .rules
            .iter()
            .all(|x| second.rules.iter().all(|y| x.id != y.id))
    );
    second.select(&mut w, &mut ui, kind, b_rule, b_value);
    second.apply(&mut w, &mut ui, kind, b_rule, b_value);
    let second_state = snapshot(&w);
    w.round(a);
    assert_eq!(snapshot(&w), first_state);
    assert!(!w.sessions.dirty());
    if kind == Rules::Marker {
        w.open(&c_file);
        first.show(&mut w, &ui);
        assert!(snapshot(&w).pending.is_empty());
        first.select(&mut w, &mut ui, kind, 0, "");
        first.apply(&mut w, &mut ui, kind, 0, "");
        w.round(a);
        assert_eq!(snapshot(&w), first_state);
    }
    w.round(b);
    assert_eq!(snapshot(&w), second_state);
    assert!(!w.sessions.dirty());
}

#[test]
fn native_saved_distance_rules_and_edits_follow_their_plate_tabs() {
    switch_tabs(Rules::Length);
}
#[test]
fn native_saved_angle_rules_and_edits_follow_their_plate_tabs() {
    switch_tabs(Rules::Angle);
}
#[test]
fn native_saved_marker_removals_follow_their_plate_tabs_including_an_exact_copy() {
    switch_tabs(Rules::Marker);
}

fn held(kind: Rules) {
    if !native() {
        return;
    }
    let root = tempfile::tempdir().expect("tabs");
    let a_path = root.path().join("a.fcad");
    let b_path = root.path().join("b.fcad");
    let first = fixture(&a_path, 12., kind);
    plate(&b_path, 15.);
    let mut w = open(&a_path, Drawn::Native);
    let a = w.sessions.tab();
    let base = version(&w);
    let feature = ferritecad_fixtures::expression_slot(
        w.scene.edit_source.as_ref().expect("version"),
        ExpressionSlot::ExtrudeDistance,
    )
    .object;
    let mut ui = Ui::new(&mut w);
    first.show(&mut w, &ui);
    let index = if kind == Rules::Marker { 2 } else { 1 };
    first.select(&mut w, &mut ui, kind, index, "33");
    let pending = snapshot(&w);
    assert_eq!(
        pending.drawing.selected,
        [Selection::Constraint(first.rules[index].id)]
    );
    assert!(pending.undo.is_empty() && pending.redo.is_empty() && pending.pending.is_empty());
    w.open(&b_path);
    w.advance_parked(
        a,
        vec![EditChange::constant(feature, ExpressionSlot::ExtrudeDistance, 20.).expect("height")],
    );
    w.round(a);
    assert!(w.sessions.stale_draft());
    let actual = version(&w);
    assert_ne!(actual, base);
    ui.settle(&mut w);
    let e = &mut w.creates.sketch.viewport;
    ui.paint(e, w.input.camera(), w.input.region());
    for rule in &first.rules {
        assert!(e.labels.iter().any(|(key, _)| *key == rule.id));
    }
    assert_eq!(snapshot(&w), pending);
    first.apply(&mut w, &mut ui, kind, index, "33");
    let changed = snapshot(&w);
    assert!(!changed.pending.is_empty());
    ui.press(&mut w, "Finish", false);
    assert!(w.creates.sketch.viewport.take_request().is_none());
    assert_eq!(snapshot(&w), changed);
    assert_eq!(version(&w), actual);
    assert!(w.sessions.stale_draft());
}

fn cancelled(kind: Rules) {
    if !native() {
        return;
    }
    let root = tempfile::tempdir().expect("tab");
    let path = root.path().join("a.fcad");
    let first = fixture(&path, 12., kind);
    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    first.show(&mut w, &ui);
    let (index, value) = match kind {
        Rules::Length => (0, "70"),
        Rules::Angle => (0, "110"),
        Rules::Marker => (1, ""),
    };
    first.select(&mut w, &mut ui, kind, index, value);
    first.apply(&mut w, &mut ui, kind, index, value);
    let picture = |w: &mut Window, ui: &Ui| {
        text(&ui.paint(
            &mut w.creates.sketch.viewport,
            w.input.camera(),
            w.input.region(),
        ))
    };
    let before = (snapshot(&w), picture(&mut w, &ui));
    let id = w.ask_form_close();
    assert!(w.tabs.confirm_form_close(&w.sessions, id));
    assert!(!w.creates.sketch.viewport.active());
    assert!(w.back_from_form_close(id));
    ui.settle(&mut w);
    assert_eq!((snapshot(&w), picture(&mut w, &ui)), before);
    assert!(w.begin_quit());
    assert!(w.creates.sketch.viewport.active());
    assert!(matches!(w.plan(), crate::close_window::Plan::Review { .. }));
    w.stop_quit();
    ui.settle(&mut w);
    assert_eq!((snapshot(&w), picture(&mut w, &ui)), before);
    assert!(!w.sessions.stale_draft() && !w.sessions.dirty());
}

#[test]
fn native_held_distance_keeps_its_selected_rule_and_text_for_local_set() {
    held(Rules::Length);
}
#[test]
fn native_held_angle_keeps_its_selected_rule_and_text_for_local_set() {
    held(Rules::Angle);
}
#[test]
fn native_held_parallel_remains_selected_and_can_be_removed_locally() {
    held(Rules::Marker);
}
#[test]
fn native_cancelled_close_and_quit_restore_the_saved_distance_edit_and_picture() {
    cancelled(Rules::Length);
}
#[test]
fn native_cancelled_close_and_quit_restore_the_saved_angle_edit_and_picture() {
    cancelled(Rules::Angle);
}
#[test]
fn native_cancelled_close_and_quit_restore_the_horizontal_removal_and_picture() {
    cancelled(Rules::Marker);
}
