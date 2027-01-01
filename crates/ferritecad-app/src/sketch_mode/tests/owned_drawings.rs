// SPDX-License-Identifier: MIT
//! Park real sketch drafts in the tab and window owners, including their picks and tool.
use super::curve_edits::stored;
use super::widgets::Ui;
use super::window::{click, enter, open};
use super::*;
use crate::sessions::tests::tabs::{Drawn, Window, plate};
use ferritecad_ui::{ModelEdit, PointerButton, ViewportEvent};

fn draft(w: &Window) -> &Draft {
    w.creates.sketch.viewport.draft.as_ref().expect("drawing")
}

fn open_plate(w: &mut Window) -> Sketch {
    let (id, saved) = stored(&w.sessions.export_path().expect("path"));
    enter(w, id, ModelEdit::Sketch);
    w.input
        .frame(([-50.; 3], [100.; 3]))
        .expect("plate in view");
    assert_eq!(draft(w).state.curves, saved.curves);
    assert!(draft(w).state.selected.is_empty());
    saved
}

#[test]
fn drawings_tools_and_selections_follow_their_tabs_and_a_pan_holds_the_window() {
    let dir = tempfile::tempdir().expect("documents");
    let (a_path, b_path) = (dir.path().join("a.fcad"), dir.path().join("b.fcad"));
    plate(&a_path, 12.);
    plate(&b_path, 15.);
    let mut w = open(&a_path, Drawn::Mock);
    let a = w.sessions.tab();
    let mut ui = Ui::new(&mut w);
    let first = open_plate(&mut w);
    ui.press(&mut w, "Line", false);
    assert_eq!(draft(&w).tool, Tool::Line);
    let a_state = draft(&w).state.clone();
    w.open(&b_path);
    let b = w.sessions.tab();
    assert!(w.tabs.has_draft(a));
    assert!(!w.creates.sketch.viewport.active());
    let second = open_plate(&mut w);
    assert_eq!(second.curves.len(), 4);
    assert!(
        second
            .curves
            .iter()
            .all(|c| first.curves.iter().all(|s| s.id != c.id))
    );
    assert_eq!(draft(&w).tool, Tool::Select);
    click(&mut w, point(40., 0.), false);
    assert_eq!(
        draft(&w).state.selected,
        [Selection::Curve(second.curves[0].id)]
    );
    let b_state = draft(&w).state.clone();
    w.round(a);
    assert_eq!(draft(&w).tool, Tool::Line);
    assert_eq!(draft(&w).state, a_state);
    assert!(!w.sessions.stale_draft());
    assert!(w.can_leave());
    w.input
        .handle(ViewportEvent::PointerMoved { x: 400., y: 300. }, false);
    w.input
        .handle(ViewportEvent::PointerPressed(PointerButton::Middle), false);
    w.input
        .handle(ViewportEvent::PointerMoved { x: 409., y: 304. }, false);
    assert!(!w.can_leave());
    w.input
        .handle(ViewportEvent::PointerReleased(PointerButton::Middle), false);
    assert!(w.can_leave());
    assert_eq!(draft(&w).state, a_state);
    assert!(!w.sessions.dirty());
    w.round(b);
    assert_eq!(draft(&w).tool, Tool::Select);
    assert_eq!(draft(&w).state, b_state);
    assert!(!w.sessions.dirty());
}

#[test]
fn cancelling_close_or_quit_returns_the_same_drawing_and_picked_plate_side() {
    let dir = tempfile::tempdir().expect("document");
    let path = dir.path().join("a.fcad");
    plate(&path, 12.);
    let mut w = open(&path, Drawn::Mock);
    let saved = open_plate(&mut w);
    click(&mut w, point(40., 40.), false);
    assert_eq!(
        draft(&w).state.selected,
        [Selection::Curve(saved.curves[2].id)]
    );
    let before = draft(&w).state.clone();
    let id = w.ask_form_close();
    assert!(w.tabs.confirm_form_close(&w.sessions, id));
    assert!(!w.creates.sketch.viewport.active());
    assert!(w.back_from_form_close(id));
    assert_eq!(draft(&w).state, before);
    assert_eq!(draft(&w).tool, Tool::Select);
    // Selecting a side alone leaves no user input to lose.
    assert!(w.begin_quit());
    assert!(matches!(w.plan(), crate::close_window::Plan::Exit(_)));
    w.stop_quit();
    w.creates.sketch.sheet.create(Default::default());
    w.creates.sketch.sheet.set_title_for_test("Side");
    assert!(w.begin_quit());
    assert!(w.creates.sketch.viewport.active());
    assert!(matches!(w.plan(), crate::close_window::Plan::Review { .. }));
    w.stop_quit();
    assert_eq!(draft(&w).state, before);
    assert_eq!(draft(&w).tool, Tool::Select);
    assert!(!w.sessions.stale_draft() && !w.sessions.dirty());
}
