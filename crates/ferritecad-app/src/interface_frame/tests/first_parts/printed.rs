// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_fixtures::snap::{id, stock};
use ferritecad_viewport::{Hovered, StandardView};

impl Lesson {
    pub(super) fn hide_part(&mut self, body: ObjectId) {
        let w = &mut self.frame.window;
        let i = w
            .scene
            .catalogue
            .iter()
            .position(
                |entry| matches!(entry.item,ferritecad_scene::SceneItem::Body(id) if id==body),
            )
            .expect("part");
        let pick = self.frame.snapshot.pick_of(i).expect("body");
        w.scene.hovered = Hovered::Definition(pick);
        assert!(crate::hide_one(
            &mut w.scene.visibility,
            &mut w.scene.selection,
            &mut w.scene.hovered,
            &self.frame.snapshot,
            pick,
            &mut w.input
        ));
        assert_eq!(w.scene.hovered, Hovered::Nothing);
        assert_eq!(
            crate::visible_hover(
                Hovered::Definition(pick),
                &self.frame.snapshot,
                &w.scene.visibility
            ),
            Hovered::Nothing
        );
    }

    pub(super) fn look_at(&mut self, view: StandardView) {
        let w = &mut self.frame.window;
        w.input.handle(ViewportEvent::Look(view), false);
        frame_scene(&w.scene.visibility, &self.frame.snapshot, &mut w.input).expect("fit");
        self.settle();
    }

    pub(super) fn start_detail(&mut self, name: &str, view: StandardView, point: [f64; 3]) {
        self.settle();
        assert_eq!(self.frame.window.scene.selection, Selection::Nothing);
        let button = self
            .frame
            .ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new(("top button", name))))
            .expect("ribbon");
        self.click(button);
        self.settle();
        assert!(
            self.frame.window.creates.sketch.target.is_some(),
            "{name}: {:?}",
            self.visible()
        );
        self.look_at(view);
        self.pick(point);
        self.settle();
        assert!(
            self.frame.window.creates.sketch.shells.active(),
            "{name}: {:?}",
            self.visible()
        );
    }

    pub(super) fn write_halves(&mut self, name: &str) {
        self.settle();
        for label in ["File", "Export STL…", "Body 1", "Body 2", "Choose folder…"] {
            self.click(self.rect(label));
            self.settle();
        }
        assert!(std::mem::take(&mut self.export));
        let intent = self
            .exports
            .stl_intent(ferritecad_ui::Language::English)
            .expect("STL options");
        assert!(intent.separate);
        assert_eq!(intent.bodies.len(), 2);
        let folder = self.files.path().join(name);
        fs::create_dir(&folder).expect("folder");
        let result = exports::run_stl_export(&intent, &folder, false, &OperationContext::default())
            .expect("export both");
        assert!(result.complete);
        let files = fs::read_dir(folder)
            .expect("STL folder")
            .map(|file| file.expect("name").path())
            .collect::<Vec<_>>();
        assert_eq!(files.len(), 2);
        for file in files {
            assert_eq!(file.extension().expect("STL"), "stl");
            assert!(geometry::closed(&file) > 0.);
        }
    }
}

fn housing(l: &mut Lesson) {
    let path = l.files.path().join("housing.fcad");
    let mut doc = ferritecad_document::Document::create(&path).expect("document");
    stock(&mut doc, 1.5, 9.).expect("wall");
    doc.close().expect("close");
    l.frame = WindowFrame::open(&path);
    l.frame.window.input.resize(SIZE.0, SIZE.1);
    l.frame.ctx.set_theme(egui::Theme::Light);
}

#[test]
fn grid_from_empty_selection_to_resized_halves() {
    let Some(mut l) = Lesson::new() else { return };
    housing(&mut l);
    l.start_detail("Grid…", StandardView::Top, [-6., 0., 0.]);
    l.capture("grid-fit");
    l.click(l.rect("Apply"));
    l.settle();
    assert_eq!((l.clicks, l.keys), (3, 0));
    assert!(
        l.frame
            .window
            .scene
            .edit_source
            .as_ref()
            .expect("model")
            .objects
            .iter()
            .any(|o| matches!(o.payload, ferritecad_document::ObjectPayload::Grid(_)))
    );
    l.frame.change_height(id(3), 4.);
    l.look_at(StandardView::Isometric);
    l.capture("grid-part");
    l.write_halves("grid");
}

#[test]
fn hidden_profiles_leave_the_independent_sketch_and_restore_on_show() {
    let Some(mut l) = Lesson::new() else { return };
    housing(&mut l);
    let circle =
        ferritecad_fixtures::datum_planes::circle(id(1), [-7., 0.], 2.).expect("free sketch");
    let version = l
        .frame
        .window
        .scene
        .edit_source
        .as_ref()
        .expect("source")
        .version;
    l.frame.publish(
        version,
        vec![EditChange::AddSketch {
            object: id(9),
            name: None,
            sketch: circle,
        }],
    );
    l.look_at(StandardView::Top);
    let count = |l: &Lesson| {
        l.frame
            .window
            .scene
            .sketches
            .drawings_except(None)
            .expect("drawings")
            .len()
    };
    assert_eq!(count(&l), 3);
    l.hide_part(id(2));
    l.settle();
    assert_eq!(count(&l), 2);
    let w = &l.frame.window;
    let camera = w.input.camera();
    let hit = |point| {
        w.scene
            .sketches
            .pick(camera, camera.project_point(point).expect("pixel"), 1.)
            .map(|p| p.0)
    };
    assert_eq!(hit([-14., 0., 0.]), None);
    assert_eq!(hit([-9., 0., 0.]), Some(id(9)));
    l.capture("hidden-base");
    l.frame.window.scene.visibility.show_all();
    l.settle();
    assert_eq!(count(&l), 3);
}

#[test]
fn two_face_clicks_place_one_hook_without_typing() {
    let Some(mut l) = Lesson::new() else { return };
    housing(&mut l);
    l.start_detail("Snap…", StandardView::Top, [-6., 0., 0.]);
    l.look_at(StandardView::Left);
    l.pick([0., -6., 4.]);
    l.settle();
    assert!(!l.visible().iter().any(|(t, _)| *t == "Direction (deg)"));
    l.capture("single-hook");
    l.click(l.rect("Apply"));
    l.settle();
    assert_eq!((l.clicks, l.keys), (4, 0));
    let source = l.frame.window.scene.edit_source.as_ref().expect("part");
    assert!(source.objects.iter().any(|o| matches!(
        &o.payload, ferritecad_document::ObjectPayload::Hook(h)
            if h.dimensions.count.value() == 1. && (h.dimensions.y.value() + 6.).abs() < 0.2
    )));
}

#[test]
fn snap_rejects_parallel_and_separated_faces_then_fits_a_thin_wall() {
    let Some(mut l) = Lesson::new() else { return };
    housing(&mut l);
    l.start_detail("Snap…", StandardView::Top, [-6., 0., 0.]);
    l.pick([0.75, 0., 9.]);
    l.settle();
    assert!(l.visible().iter().any(|(t, _)| t.contains("perpendicular")));
    l.look_at(StandardView::Bottom);
    l.pick([-6., 0., -3.]);
    l.settle();
    l.look_at(StandardView::Right);
    l.pick([1.5, 3., 4.]);
    l.settle();
    assert!(l.visible().iter().any(|(t, _)| t.contains("do not meet")));
    l.look_at(StandardView::Top);
    l.pick([-6., 0., 0.]);
    l.settle();
    let row = l
        .frame
        .window
        .creates
        .sketch
        .shells
        .row()
        .expect("new face clears refusal");
    assert!((row.start[0] - 1.5).abs() < 1e-7);
    assert!(row.along[1] < -0.999);
    l.click(l.rect("Apply"));
    l.settle();
    let h = l
        .frame
        .window
        .scene
        .edit_source
        .as_ref()
        .expect("result")
        .objects
        .iter()
        .find_map(|o| match &o.payload {
            ferritecad_document::ObjectPayload::Hook(h) => Some(&h.dimensions),
            _ => None,
        })
        .expect("small hook");
    assert!((h.thickness.value() - 0.75).abs() < 1e-7);
    assert!(h.strain() <= 0.025 && h.length.value() < 9. && h.width.value() < 5.);
}
