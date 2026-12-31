// SPDX-License-Identifier: MIT
use super::*;
use crate::sketch_mode::tests::window::{enter, version};
use ferritecad_document::ObjectPayload;
use ferritecad_fixtures::joint::*;
use ferritecad_ui::ModelEdit;
use ferritecad_viewport::{Camera, Hovered, Marked, StandardView};

#[test]
fn fingers_and_sockets_share_one_apply_and_one_undo() {
    let Some(mut l) = Lesson::new() else { return };
    let path = l.files.path().join("housing.fcad");
    let mut document = ferritecad_document::Document::create(&path).expect("create");
    stock(&mut document, 3., 40.).expect("stock");
    let ctx = OperationContext::default();
    document.close().expect("close");
    let w = &mut l.frame.window;
    let (scene, tab) = sessions::open_for_view(w.private.path(), &path, &ctx).expect("open");
    let path = tab.current().path().to_owned();
    l.frame.snapshot = install(w, &path, scene, sessions::Bind::Open(Box::new(tab)));
    let start = version(w);
    enter(w, id(2), ModelEdit::Joint);
    let mut scene =
        crate::sessions::tests::add_fillet::form_picking::live_scene(&mut l.renderer, &path);
    crate::edge_selection::update(
        &mut w.creates.sketch,
        &scene,
        &w.sessions,
        true,
        false,
        [true; 2],
        [false; 2],
    );
    let snapshot = scene.prepared.snapshot();
    let mut camera = Camera::new();
    camera.resize(800, 800);
    // The assembled faces touch. Expose each in turn and pick a point in its material.
    for (hidden, view, point) in [
        (6, StandardView::Right, [0., 0., 1.5]),
        (2, StandardView::Left, [0., 0., 1.5]),
    ] {
        let i = scene
            .catalogue
            .iter()
            .position(
                |e| matches!(e.item,ferritecad_scene::SceneItem::Body(body) if body==id(hidden)),
            )
            .expect("other body");
        scene.visibility.show_all();
        assert!(scene.visibility.hide(
            Marked::Face(snapshot.face_of(i, 0).expect("other face")),
            snapshot
        ));
        camera.look_from(view);
        camera
            .frame(snapshot.bounds().expect("bounds"))
            .expect("frame");
        let [x, y] = camera.project_point(point).expect("in view");
        let face = l
            .renderer
            .pointer_hit(
                &scene.prepared,
                &camera,
                &scene.visibility,
                x.round() as u32,
                y.round() as u32,
                1.,
            )
            .expect("hit")
            .face();
        let picker = w.creates.sketch.shells.picker().expect("picker");
        assert!(picker.owns(Hovered::Face(face), &scene));
        picker.click(&scene, Some(start), Marked::Face(face));
    }
    l.settle();
    l.capture("finger-joint");
    l.click(l.rect("Apply"));
    l.settle();
    let w = &mut l.frame.window;
    let objects = &w.scene.edit_source.as_ref().expect("edited").objects;
    let fingers = objects
        .iter()
        .find(|o| matches!(o.payload, ObjectPayload::Fingers(_)))
        .expect("fingers")
        .id;
    assert!(
        objects
            .iter()
            .any(|o| matches!(&o.payload,ObjectPayload::Sockets(g) if g.fingers==fingers))
    );
    let applied = version(w);
    assert_ne!(start, applied);
    for (hidden, view, name) in [
        (6, StandardView::Isometric, "fingers"),
        (2, StandardView::Isometric, "sockets"),
    ] {
        let w = &mut l.frame.window;
        let snapshot = &l.frame.snapshot;
        let i = w
            .scene
            .catalogue
            .iter()
            .position(
                |e| matches!(e.item,ferritecad_scene::SceneItem::Body(body) if body==id(hidden)),
            )
            .expect("body");
        w.scene.visibility.show_all();
        assert!(w.scene.visibility.hide(
            Marked::Face(snapshot.face_of(i, 0).expect("face")),
            snapshot
        ));
        w.input.handle(ViewportEvent::Look(view), false);
        frame_scene(&w.scene.visibility, snapshot, &mut w.input).expect("fit");
        l.settle();
        l.capture(name);
    }
    l.click(l.rect("Undo"));
    l.settle();
    assert_eq!(start, version(&l.frame.window));
    l.click(l.rect("Redo"));
    l.settle();
    assert_eq!(applied, version(&l.frame.window));
}
