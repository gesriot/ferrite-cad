// SPDX-License-Identifier: MIT
//! Key presses through the same tab, dialog and picture owners as button clicks.
use super::*;
use crate::{
    DocumentCommand, Requested,
    dialogs::{Action, Dialogs, Outcome},
    restores::Restores,
    shortcuts::{Shortcut, Stroke},
    sketch::navigation_tests::{hold_camera, release_camera},
};
use ferritecad_scene::Selection;
use ferritecad_ui::ViewportEvent;
use ferritecad_viewport::RenderSnapshot;
use winit::keyboard::{Key, KeyCode, ModifiersState as Mods};

fn primary() -> Mods {
    if cfg!(target_os = "macos") {
        Mods::SUPER
    } else {
        Mods::CONTROL
    }
}

fn press(
    w: &Window,
    text: &str,
    code: KeyCode,
    modifiers: Mods,
    claimed: bool,
    confirming: bool,
) -> Option<Shortcut> {
    let stroke = Stroke {
        logical: &Key::Character(text.into()),
        physical: code.into(),
        text: Some(text),
        modifiers,
        claimed,
    };
    stroke.resolve(
        &w.tabs,
        confirming,
        w.creates.sketch.viewport.active(),
        crate::can_open(&w.creates, &w.sessions, &w.input, &Restores::default()),
        w.can_leave(),
        &w.sessions,
    )
}

fn chord(w: &Window, text: &str, code: KeyCode) -> Option<Shortcut> {
    let result = press(w, text, code, primary(), false, false);
    assert_eq!(
        result,
        press(w, text, code, primary(), true, false),
        "text focus"
    );
    assert_eq!(
        press(w, text, code, primary() | Mods::SHIFT, false, false),
        None
    );
    result
}

fn shown() -> Window {
    let mut w = Window::new(Drawn::Mock, None);
    let path = w.private.path().join("plate.fcad");
    plate(&path, 12.);
    w.open(&path);
    w
}

fn selected(w: &mut Window) -> RenderSnapshot {
    let snapshot = w
        .picture(&w.sessions.export_path().expect("document"))
        .expect("scene")
        .snapshot;
    w.scene.selection = Selection::Definition(snapshot.pick_of(0).expect("plate"));
    w.input
        .frame(([-200.; 3], [200.; 3]))
        .expect("distant framing");
    snapshot
}

fn view(w: &mut Window, snapshot: &RenderSnapshot, text: &str, code: KeyCode, modifiers: Mods) {
    match press(w, text, code, modifiers, false, false) {
        Some(Shortcut::View(Requested::FrameSelection)) => {
            assert!(crate::frame_selection(&w.scene, snapshot, &mut w.input).expect("frame"));
        }
        Some(Shortcut::Look(direction)) => w.input.handle(ViewportEvent::Look(direction), false),
        Some(Shortcut::View(Requested::Hide)) => {
            assert!(crate::hide_selected(
                &mut w.scene.visibility,
                &mut w.scene.selection,
                &mut w.scene.hovered,
                snapshot,
                &mut w.input
            ));
        }
        other => assert_eq!(other, None),
    }
}

#[test]
fn close_question_holds_the_camera_and_visibility_until_back() {
    let mut w = shown();
    w.open_extrude_form();
    let snapshot = selected(&mut w);
    w.input
        .handle(ViewportEvent::Look(StandardView::Isometric), false);
    let id = w.ask_form_close();
    assert!(w.tabs.form_close_question(&w.sessions).is_some());
    let before = *w.input.camera();
    for (text, code) in [
        ("f", KeyCode::KeyF),
        ("h", KeyCode::KeyH),
        ("s", KeyCode::KeyS),
        ("v", KeyCode::KeyV),
        ("1", KeyCode::Digit1),
    ] {
        view(&mut w, &snapshot, text, code, Mods::empty());
        assert_eq!(*w.input.camera(), before);
        assert!(w.scene.visibility.shows(0, &snapshot));
    }
    assert_eq!(chord(&w, "n", KeyCode::KeyN), None);
    assert!(w.back_from_form_close(id));
    view(&mut w, &snapshot, "f", KeyCode::KeyF, Mods::SHIFT);
    let framed = *w.input.camera();
    assert_ne!(framed, before);
    view(&mut w, &snapshot, "1", KeyCode::Digit1, Mods::empty());
    let mut front = framed;
    front.look_from(StandardView::Front);
    assert_ne!(framed, front);
    assert_eq!(*w.input.camera(), front);
    view(&mut w, &snapshot, "v", KeyCode::KeyV, Mods::empty());
    assert!(!w.scene.visibility.shows(0, &snapshot));
}

#[test]
fn quit_and_delete_questions_block_document_and_view_commands_together() {
    let mut w = shown();
    for confirming in [true, false] {
        if !confirming {
            w.tabs.begin_quit();
            assert!(w.tabs.quitting());
        }
        for (text, code, mods) in [
            ("h", KeyCode::KeyH, Mods::empty()),
            ("1", KeyCode::Digit1, Mods::empty()),
            ("o", KeyCode::KeyO, primary()),
        ] {
            assert_eq!(press(&w, text, code, mods, false, confirming), None);
        }
    }
    w.tabs.abort_quit();
    assert_eq!(
        chord(&w, "o", KeyCode::KeyO),
        Some(Shortcut::Document(DocumentCommand::Open))
    );
}

#[test]
fn primary_h_leaves_the_chosen_definition_visible() {
    let mut w = shown();
    let snapshot = selected(&mut w);
    view(&mut w, &snapshot, "h", KeyCode::KeyH, primary());
    assert!(w.scene.visibility.shows(0, &snapshot));
    assert!(matches!(w.scene.selection, Selection::Definition(_)));
}

#[test]
fn new_uses_the_button_gate_and_opens_its_form_once() {
    let mut w = shown();
    assert_eq!(
        chord(&w, "n", KeyCode::KeyN),
        Some(Shortcut::Document(DocumentCommand::New))
    );
    assert!(w.begin_new());
    assert!(w.creates.making_new());
    assert_eq!(chord(&w, "n", KeyCode::KeyN), None);
    assert_eq!(chord(&w, "w", KeyCode::KeyW), None);
    assert_eq!(w.tabs.count(), 1);
}

#[test]
fn open_uses_the_file_dialog_even_over_idle_new_but_not_during_a_drag() {
    let mut w = shown();
    hold_camera(&mut w.input);
    assert_eq!(chord(&w, "o", KeyCode::KeyO), None);
    release_camera(&mut w.input);
    assert!(w.begin_new());
    let path = w.private.path().join("other.fcad");
    plate(&path, 15.);
    let mut dialogs = Dialogs::default();
    for outcome in [Outcome::Cancelled, Outcome::Selected(path.clone())] {
        assert_eq!(
            chord(&w, "o", KeyCode::KeyO),
            Some(Shortcut::Document(DocumentCommand::Open))
        );
        let cancelled = outcome == Outcome::Cancelled;
        let file = dialogs.receive(Action::Open, outcome, &mut w.input, None);
        assert_eq!(file.is_none(), cancelled);
        if let Some(file) = file {
            assert_eq!(file, path);
            assert!(
                crate::choose_open(
                    &mut w.creates,
                    &w.tabs,
                    &mut w.sessions,
                    &mut w.input,
                    &Restores::default(),
                    file
                )
                .is_none()
            );
            assert_eq!(
                w.creates
                    .asking(ferritecad_ui::Language::English)
                    .expect("discard New?")
                    .0,
                path
            );
        } else {
            assert!(w.creates.asking(ferritecad_ui::Language::English).is_none());
        }
        assert!(w.creates.making_new());
        assert_eq!(w.tabs.count(), 1);
    }
}

#[test]
fn close_uses_the_active_tab_button_and_keeps_form_and_unsaved_questions() {
    let mut w = shown();
    let tab = w.sessions.tab();
    hold_camera(&mut w.input);
    assert_eq!(chord(&w, "w", KeyCode::KeyW), None);
    release_camera(&mut w.input);
    let close = |w: &Window| {
        assert_eq!(
            chord(w, "w", KeyCode::KeyW),
            Some(Shortcut::Document(DocumentCommand::Close))
        );
        w.tabs.close_step(
            &w.sessions,
            w.sessions.tab(),
            crate::form_open(&w.creates.sketch),
        )
    };
    assert_eq!(close(&w), Some(CloseStep::Now));
    w.apply(17.);
    assert_eq!(close(&w), Some(CloseStep::Ask));
    w.open_extrude_form();
    assert_eq!(close(&w), Some(CloseStep::Form));
    let id = w.ask_form_close();
    assert!(w.back_from_form_close(id));
    assert_eq!(w.sessions.tab(), tab);
    assert!(w.sessions.dirty());
    assert_eq!(
        chord(&Window::new(Drawn::Mock, None), "w", KeyCode::KeyW),
        None
    );
}

#[test]
fn primary_digits_change_the_view_inside_the_distance_field() {
    use crate::sketch_mode::tests::widgets::Ui;
    let mut w = shown();
    w.open_extrude_form();
    let mut ui = Ui::new(&mut w);
    ui.type_value(&mut w, "12", "4");
    ui.settle(&mut w);
    assert!(ui.ctx.text_edit_focused());
    for (text, code, view) in [
        ("1", KeyCode::Digit1, StandardView::Front),
        ("7", KeyCode::Digit7, StandardView::Isometric),
    ] {
        assert_eq!(press(&w, text, code, Mods::empty(), true, false), None);
        assert_eq!(press(&w, text, code, primary(), true, true), None);
        let key = press(
            &w,
            text,
            code,
            primary(),
            ui.ctx.egui_wants_keyboard_input(),
            false,
        );
        assert_eq!(key, Some(Shortcut::Look(view)));
        let mut expected = *w.input.camera();
        expected.look_from(view);
        w.creates.sketch.viewport.route(
            &mut w.input,
            ViewportEvent::Look(view),
            false,
            true,
            false,
        );
        ui.settle(&mut w);
        assert_eq!(*w.input.camera(), expected);
        assert_eq!(w.distance_draft().expect("distance").1, "4");
        assert!(ui.ctx.text_edit_focused());
    }
    ui.frame(&mut w, vec![egui::Event::Text("7".into())]);
    assert_eq!(w.distance_draft().expect("distance").1, "47");
}
