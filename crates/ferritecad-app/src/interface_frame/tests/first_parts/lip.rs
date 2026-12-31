// SPDX-License-Identifier: MIT
use super::*;
use crate::{shells::lip_model::*, sketch_mode::tests::window::version};
use ferritecad_document::ObjectPayload;
use ferritecad_viewport::{Marked, StandardView};

#[test]
fn lip_and_groove_share_one_apply_and_one_undo() {
    let Some(mut l) = Lesson::new() else { return };
    let path = l.files.path().join("housing.fcad");
    let document = stock(&path, profile(2, 3., 6.).expect("rim")).expect("two bodies");
    let ctx = OperationContext::default();
    document.close().expect("close");
    let w = &mut l.frame.window;
    let (scene, tab) = sessions::open_for_view(w.private.path(), &path, &ctx).expect("open");
    let path = tab.current().path().to_owned();
    l.frame.snapshot = install(w, &path, scene, sessions::Bind::Open(Box::new(tab)));
    let start = version(w);
    l.hide_part(id(6));
    l.start_detail("Lip…", StandardView::Top, [0., -18.5, 0.]);
    l.capture("lip-and-groove");
    l.click(l.rect("Apply"));
    l.settle();
    assert_eq!((l.clicks, l.keys), (3, 0));
    let w = &mut l.frame.window;
    let objects = &w.scene.edit_source.as_ref().expect("edited").objects;
    let lip = objects
        .iter()
        .find(|o| matches!(o.payload, ObjectPayload::Lip(_)))
        .expect("lip")
        .id;
    assert!(
        objects
            .iter()
            .any(|o| matches!(&o.payload,ObjectPayload::Groove(g) if g.lip==lip))
    );
    let applied = version(w);
    assert_ne!(start, applied);
    for (hidden, view, name) in [
        (6, StandardView::Isometric, "lip"),
        (3, StandardView::Bottom, "groove"),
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
    l.frame.change_height(id(4), 12.);
    l.write_halves("lip");
}
