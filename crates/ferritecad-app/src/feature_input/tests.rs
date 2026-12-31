// SPDX-License-Identifier: MIT
use super::*;
use crate::sessions::tests::add_fillet::form_picking::live_scene;
use crate::sessions::tests::tabs::{Drawn, Window};
use std::{sync::mpsc, time::Duration};

pub(crate) fn renderer() -> Option<Renderer> {
    match Renderer::new() {
        Ok(renderer) => Some(renderer),
        Err(e) if e.kind() == ferritecad_types::ErrorKind::Unsupported => {
            ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
            None
        }
        Err(e) => panic!("{e}"),
    }
}

pub(crate) fn start(
    input: &mut Input,
    w: &mut Window,
    scene: &Scene,
) -> mpsc::Receiver<(Address, Result<LoadedScene>)> {
    let (tx, rx) = mpsc::channel();
    input.sync(
        &mut w.creates.sketch,
        &mut w.sessions,
        scene,
        ferritecad_ui::Language::English,
        move |id, reply| {
            tx.send((id, reply)).expect("receiver");
        },
    );
    assert!(blocked(w).is_some_and(|s| s.contains("Preparing")));
    rx
}

fn blocked(w: &mut Window) -> Option<&str> {
    let editor = &mut w.creates.sketch;
    if editor.placement.active() {
        editor.placement.blocked.as_deref()
    } else if editor.split.active() {
        editor.split.blocked.as_deref()
    } else if editor.combine.active() {
        editor.combine.blocked.as_deref()
    } else {
        editor.input_picker().expect("form").blocked.as_deref()
    }
}

pub(crate) fn ready(renderer: &mut Renderer, w: &mut Window, scene: &Scene) -> Input {
    let mut input = Input::default();
    let before = w.sessions.export_source().expect("source").version();
    let (id, reply) = start(&mut input, w, scene)
        .recv_timeout(Duration::from_secs(60))
        .expect("answer");
    input.finish(id, reply, renderer, scene, ferritecad_ui::Language::English);
    input.sync(
        &mut w.creates.sketch,
        &mut w.sessions,
        scene,
        ferritecad_ui::Language::English,
        |_, _| panic!("second job"),
    );
    assert_eq!(blocked(w), None);
    let model = input.scene(scene);
    assert_eq!(
        w.sessions
            .export_source()
            .expect("still accepted")
            .version(),
        before
    );
    crate::edge_selection::update(
        &mut w.creates.sketch,
        model,
        &w.sessions,
        true,
        false,
        [true; 2],
        [true; 2],
    );
    input
}

#[test]
fn middle_fillet_cancellation_drops_the_input_and_rejects_a_late_upload() {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return;
    }
    let Some(mut renderer) = renderer() else {
        return;
    };
    let (_dir, path, source) = crate::fillets::tests::session_apply::fixture(3);
    let feature = source
        .objects
        .iter()
        .find_map(|o| {
            let ObjectPayload::Fillet(f) = &o.payload else {
                return None;
            };
            source
                .objects
                .iter()
                .any(|x| x.id == f.previous && matches!(x.payload, ObjectPayload::Extrude(_)))
                .then_some(o.id)
        })
        .expect("first fillet");
    let old = std::fs::read(&path).expect("bytes");
    let mut w = Window::new(Drawn::Native, None);
    w.open(&path);
    let scene = live_scene(&mut renderer, &path);
    assert!(
        w.creates
            .sketch
            .fillets
            .begin_radius(&path, &source, feature)
    );
    let mut input = ready(&mut renderer, &mut w, &scene);
    let target = w
        .creates
        .sketch
        .input_picker()
        .expect("draft")
        .target
        .expect("target");
    assert!(
        matches!(target.limit(),Some(EditChange::SetRollback{feature:Some(id),..}) if id==feature)
    );
    assert_eq!(input.scene(&scene).prepared.snapshot().face_count(), 6);
    assert!(scene.prepared.snapshot().face_count() > 6);
    w.creates.sketch.dismiss();
    input.sync(
        &mut w.creates.sketch,
        &mut w.sessions,
        &scene,
        ferritecad_ui::Language::English,
        |_, _| panic!("closed"),
    );
    assert!(
        std::ptr::eq(input.scene(&scene), &scene),
        "cancel left the input visible"
    );

    assert!(
        w.creates
            .sketch
            .fillets
            .begin_radius(&path, &source, feature)
    );
    let pending = start(&mut input, &mut w, &scene);
    w.creates.sketch.dismiss();
    input.sync(
        &mut w.creates.sketch,
        &mut w.sessions,
        &scene,
        ferritecad_ui::Language::English,
        |_, _| panic!("closed"),
    );
    let (id, late) = pending
        .recv_timeout(Duration::from_secs(60))
        .expect("late answer");
    input.finish(
        id,
        late,
        &mut renderer,
        &scene,
        ferritecad_ui::Language::English,
    );
    assert!(!input.active());
    assert!(!w.sessions.dirty() && !w.sessions.can_undo());
    assert_eq!(old, std::fs::read(&path).expect("unchanged"));
}

#[test]
fn another_tab_and_a_different_version_cannot_receive_the_input() {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return;
    }
    let Some(mut renderer) = renderer() else {
        return;
    };
    let (dir, path, source) = crate::fillets::tests::session_apply::fixture(1);
    let feature = source
        .objects
        .iter()
        .find(|o| matches!(&o.payload, ObjectPayload::Fillet(_)))
        .expect("fillet")
        .id;
    let copy = dir.path().join("other.fcad");
    std::fs::copy(&path, &copy).expect("copy");
    let mut w = Window::new(Drawn::Native, None);
    w.open(&path);
    let first = w.sessions.tab();
    let mut scene = live_scene(&mut renderer, &path);
    let mut input = Input::default();
    assert!(
        w.creates
            .sketch
            .fillets
            .begin_radius(&path, &source, feature)
    );
    let old = start(&mut input, &mut w, &scene);
    w.open(&copy);
    assert_ne!(first, w.sessions.tab());
    assert!(
        w.creates
            .sketch
            .fillets
            .begin_radius(&copy, &source, feature)
    );
    let next = start(&mut input, &mut w, &scene);
    let (id, reply) = old.recv_timeout(Duration::from_secs(60)).expect("first");
    input.finish(
        id,
        reply,
        &mut renderer,
        &scene,
        ferritecad_ui::Language::English,
    );
    assert!(std::ptr::eq(input.scene(&scene), &scene));
    let (id, reply) = next.recv_timeout(Duration::from_secs(60)).expect("second");
    input.finish(
        id,
        reply,
        &mut renderer,
        &scene,
        ferritecad_ui::Language::English,
    );
    assert!(!std::ptr::eq(input.scene(&scene), &scene));
    scene.edit_source.as_mut().expect("source").version.content =
        ferritecad_types::ContentHash::of_bytes(b"new version");
    input.sync(
        &mut w.creates.sketch,
        &mut w.sessions,
        &scene,
        ferritecad_ui::Language::English,
        |_, _| panic!("stale input"),
    );
    assert!(std::ptr::eq(input.scene(&scene), &scene));
    assert!(
        w.creates
            .sketch
            .picker()
            .expect("picker")
            .blocked
            .as_deref()
            .expect("changed")
            .contains("document changed")
    );
}
