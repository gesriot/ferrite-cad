// SPDX-License-Identifier: MIT
use super::*;
use crate::sketch_mode::tests::window::version;
use ferritecad_document::ObjectPayload;
use ferritecad_fixtures::snap::*;
use ferritecad_viewport::{Marked, StandardView};

#[test]
fn snap_fit_hooks_and_catches_share_one_apply_and_one_undo() {
    let Some(mut l) = Lesson::new() else { return };
    let path = l.files.path().join("housing.fcad");
    let mut document = ferritecad_document::Document::create(&path).expect("create");
    stock(&mut document, 3., 20.).expect("stock");
    let ctx = OperationContext::default();
    document.close().expect("close");
    let w = &mut l.frame.window;
    let (scene, tab) = sessions::open_for_view(w.private.path(), &path, &ctx).expect("open");
    let path = tab.current().path().to_owned();
    l.frame.snapshot = install(w, &path, scene, sessions::Bind::Open(Box::new(tab)));
    let start = version(w);
    l.start_detail("Snap…", StandardView::Top, [-6., 0., 0.]);
    l.look_at(StandardView::Left);
    l.pick([0., 7., 10.]);
    l.settle();
    let row = |l: &Lesson| {
        l.frame
            .window
            .creates
            .sketch
            .shells
            .row()
            .expect("hook row")
    };
    assert!((row(&l).start[1] - 7.).abs() < 0.15);
    l.pick([0., -9., 8.]);
    l.settle();
    assert!((row(&l).start[1] + 9.).abs() < 0.15);
    crate::size_handles::tests::drag_size(&mut l.frame.window, 1, 2.);
    l.settle();
    assert!((row(&l).start[1] + 7.).abs() < 0.3);
    l.step("snap", "Set **Count** from `1` to `2`");
    l.settle();
    assert_eq!(row(&l).count, 2);
    crate::size_handles::tests::drag_size(&mut l.frame.window, 2, 2.);
    l.settle();
    assert!((row(&l).pitch - 12.).abs() < 0.3);
    l.capture("snap-fit");
    l.click(l.rect("Apply"));
    l.settle();
    let w = &mut l.frame.window;
    let objects = &w.scene.edit_source.as_ref().expect("edited").objects;
    let hook = objects
        .iter()
        .find(|o| matches!(o.payload, ObjectPayload::Hook(_)))
        .expect("hook")
        .id;
    assert!(
        objects
            .iter()
            .any(|o| matches!(&o.payload,ObjectPayload::Catch(g) if g.hook==hook))
    );
    let applied = version(w);
    assert_ne!(start, applied);
    for (hidden, view, name) in [
        (6, StandardView::Isometric, "hook"),
        (2, StandardView::Left, "window"),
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
    l.frame.change_height(id(7), 24.);
    l.write_halves("snap");
}
