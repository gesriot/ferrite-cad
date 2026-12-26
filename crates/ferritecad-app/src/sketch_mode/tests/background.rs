// SPDX-License-Identifier: MIT
use super::*;
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub(super) fn drain(draft: &mut Draft) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while draft.busy() {
        assert!(Instant::now() < deadline, "no reply");
        assert!(draft.poll().is_none());
        std::thread::yield_now();
    }
}

#[test]
fn replacing_a_solve_discards_even_a_completed_unread_answer() {
    let mut draft = empty();
    let (sent, receive) = mpsc::channel();
    draft.edit_later(move |copy| {
        copy.message = "stale refusal".into();
        sent.send(()).expect("owner");
    });
    receive
        .recv_timeout(Duration::from_secs(5))
        .expect("first edit");
    draft.edit_later(|copy| {
        copy.add(SketchGeometry::Point { at: point(12., 3.) });
    });
    drain(&mut draft);
    assert_eq!(draft.message, "");
    assert_eq!(draft.state.curves.len(), 1);
    assert_eq!(draft.undo.len(), 1);
    draft.history(true);
    assert!(draft.state.curves.is_empty());
}

#[test]
fn escape_and_closing_the_editor_cancel_in_flight_without_joining() {
    for close in [false, true] {
        let (entered, ready) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (observed, finished) = mpsc::channel();
        let mut editor = Editor {
            draft: Some(empty()),
            ..Default::default()
        };
        editor
            .draft
            .as_mut()
            .expect("open")
            .edit_later(move |copy| {
                entered.send(()).expect("announce");
                wait.recv_timeout(Duration::from_secs(5)).expect("release");
                observed
                    .send(copy.worker_cancel.as_ref().expect("worker").is_cancelled())
                    .expect("owner");
                copy.message = "late answer".into();
            });
        ready
            .recv_timeout(Duration::from_secs(5))
            .expect("in flight");
        if close {
            editor = Editor::default();
        } else {
            editor.draft.as_mut().expect("open").escape();
        }
        release.send(()).expect("no join on close");
        assert!(
            finished
                .recv_timeout(Duration::from_secs(5))
                .expect("worker finished")
        );
        if let Some(draft) = editor.draft.as_mut() {
            assert!(!draft.busy());
            assert!(draft.poll().is_none());
            assert!(draft.message.is_empty());
        }
    }
}

#[test]
fn consecutive_dimension_edits_publish_only_the_latest_geometry_and_report() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    let mut draft = existing(
        (0..32)
            .map(|i| {
                curve(SketchGeometry::Circle {
                    center: point(f64::from(i) * 12., 0.),
                    radius: 1.,
                })
            })
            .collect(),
    );
    draft.state.constraints = draft
        .state
        .curves
        .iter()
        .map(|c| SketchConstraint {
            id: StableEntityId::new(),
            rule: SketchConstraintRule::Radius {
                curve: c.id,
                radius: ferritecad_document::Expression::constant(1.).expect("radius"),
            },
        })
        .collect();
    let id = draft.state.constraints[0].id;
    let before = draft.state.clone();
    for text in ["2", "3", "4"] {
        draft.set_value(id, text);
        assert!(draft.busy());
        assert_eq!(draft.state, before);
    }
    drain(&mut draft);
    assert_eq!(draft.undo, vec![before]);
    let SketchGeometry::Circle { radius, .. } = draft.state.curves[0].geometry else {
        panic!("circle")
    };
    assert!((radius - 4.).abs() < 1e-7);
    assert_eq!(
        draft
            .state
            .report
            .as_ref()
            .expect("report")
            .degrees_of_freedom(),
        64
    );
}
