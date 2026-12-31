// SPDX-License-Identifier: MIT
use super::*;
use crate::sketch_mode::tests::window::version;
use ferritecad_document::ObjectPayload;
use ferritecad_fixtures::joint::*;
use ferritecad_viewport::{Marked, StandardView};

#[test]
fn width_mode_keeps_the_count_for_switching_back() {
    let Some(mut l) = Lesson::new() else { return };
    let path = l.files.path().join("plates.fcad");
    let mut doc = ferritecad_document::Document::create(&path).expect("create");
    stock(&mut doc, 3., 30.).expect("stock");
    doc.close().expect("close");
    l.frame = WindowFrame::open(&path);
    l.frame.window.input.resize(SIZE.0, SIZE.1);
    l.hide_part(id(6));
    l.start_detail("Joint…", StandardView::Right, [0., 0., 1.5]);
    l.rect("3");
    l.click(l.rect("By width"));
    l.settle();
    l.step("joint", "Set **Width (mm)** from `5` to `4`");
    l.click(l.rect("By count"));
    l.settle();
    l.rect("3");
    l.click(l.rect("By width"));
    l.settle();
    l.click(l.rect("Apply"));
    l.settle();
    let source = l.frame.window.scene.edit_source.as_ref().expect("part");
    assert!(source.objects.iter().any(|o| matches!(
        &o.payload, ObjectPayload::Fingers(f)
            if f.dimensions.count.value() == 0. && f.dimensions.width.value() == 4.
    )));
}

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
    l.hide_part(id(6));
    l.start_detail("Joint…", StandardView::Right, [0., 0., 1.5]);
    l.capture("finger-joint");
    l.click(l.rect("Apply"));
    l.settle();
    assert_eq!((l.clicks, l.keys), (3, 0));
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
    l.frame.window.scene.visibility.show_all();
    l.frame.publish(
        applied,
        [id(3), id(7)]
            .map(|f| {
                EditChange::constant(f, ExpressionSlot::ExtrudeDistance, 4.).expect("new thickness")
            })
            .to_vec(),
    );
    l.write_halves("joint");
}
