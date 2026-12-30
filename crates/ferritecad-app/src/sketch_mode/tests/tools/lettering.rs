// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_scene::Selection;
use ferritecad_viewport::{EdgePickId, VertexPickId};
use std::sync::Arc;

fn canvas(w: &mut Window, ui: &Ui, events: Vec<egui::Event>) -> egui::FullOutput {
    let mut output = ui.ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, ui.size)),
            events,
            ..Default::default()
        },
        |u| {
            w.creates
                .sketch
                .viewport
                .paint(u.ctx(), w.input.camera(), w.input.region());
        },
    );
    output.textures_delta.clear();
    output
}

fn type_on_sketch(w: &mut Window, ui: &Ui, s: &str) {
    for _ in 0..3 {
        canvas(w, ui, vec![]);
    }
    canvas(w, ui, vec![egui::Event::Text(s.into())]);
    assert!(
        text(&canvas(w, ui, vec![]))
            .iter()
            .any(|label| label.contains(s))
    );
}

#[test]
fn lettering_place_rotate_and_double_click_preserve_the_curve() {
    if !native() {
        return;
    }
    let dir = tempfile::tempdir().expect("directory");
    let (mut w, mut ui) = new_sketch(&dir);
    ui.size = egui::vec2(1600., 900.);
    w.input.resize(1600, 900);
    ui.press(&mut w, "Text", false);
    click(&mut w, point(0., 0.), false);
    type_on_sketch(&mut w, &ui, "Кухня");
    let [x, y] = geometry::screen(
        w.input.camera(),
        draft(&w).frame().expect("sketch plane"),
        point(0., 0.),
    )
    .expect("project anchor");
    let (x, y) = w.input.region().window((x as f32, y as f32));
    let origin = egui::pos2(x, y);
    let from = origin + egui::vec2(58., 0.);
    let to = origin - egui::vec2(0., 58.);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    canvas(
        &mut w,
        &ui,
        vec![egui::Event::PointerMoved(from), button(from, true)],
    );
    canvas(&mut w, &ui, vec![egui::Event::PointerMoved(to)]);
    canvas(&mut w, &ui, vec![button(to, false)]);
    ui.press(&mut w, "Place text", true);
    let d = draft(&w);
    assert_eq!(d.state.curves.len(), 1, "{}", d.message);
    let id = d.state.curves[0].id;
    let G::Text { at, text } = &d.state.curves[0].geometry else {
        panic!("text")
    };
    assert_eq!(*at, point(0., 0.));
    assert_eq!(text.string(), "Кухня");
    assert!(
        (text.angle.value() - FRAC_PI_2).abs() < 0.001,
        "{}",
        text.angle.value()
    );
    let request = finish(&mut w, &mut ui);
    let sketch = draft(&w).sketch;
    assert!(apply(&mut w, request), "{}", w.sessions.status);
    enter(&mut w, sketch, ferritecad_ui::ModelEdit::Sketch);
    let [x, y] = geometry::screen(
        w.input.camera(),
        draft(&w).frame().expect("reopened plane"),
        point(0., 0.),
    )
    .expect("project anchor");
    let (x, y) = w.input.region().window((x as f32, y as f32));
    for _ in 0..2 {
        canvas(&mut w, &ui, super::super::widgets::clicks(egui::pos2(x, y)));
    }
    assert!(w.creates.sketch.viewport.lettering.is_some());
    type_on_sketch(&mut w, &ui, "8");
    ui.press(&mut w, "Apply text", true);
    let c = &draft(&w).state.curves[0];
    assert_eq!(c.id, id);
    let G::Text { text, .. } = &c.geometry else {
        panic!("edited")
    };
    assert!(text.string().contains('8'));
    let edit = finish(&mut w, &mut ui);
    assert!(apply(&mut w, edit), "{}", w.sessions.status);
}

#[test]
fn lettering_on_both_caps_in_one_undo_step() {
    if !native() {
        return;
    }
    for engrave in [false, true] {
        let dir = tempfile::tempdir().expect("directory");
        let path = dir.path().join("plate.fcad");
        ferritecad_fixtures::write_plate(&path).expect("plate fixture");
        let mut w = open(&path, Drawn::Native);
        let mut ui = Ui::new(&mut w);
        ui.size = egui::vec2(1600., 900.);
        w.input.resize(1600, 900);
        let picture = w.picture(&path).expect("plate picture");
        let snapshot = Arc::new(picture.snapshot);
        let pick = snapshot.pick_of(0).expect("plate");
        w.scene.selection = (0..snapshot.face_count())
            .find_map(|i| {
                let face = snapshot.face_of(0, i)?;
                let selection = Selection::at(
                    pick,
                    face,
                    EdgePickId::NOTHING,
                    VertexPickId::NOTHING,
                    &snapshot,
                    &picture.faces,
                    &picture.edges,
                    &picture.vertices,
                );
                let Selection::Face(f) = &selection else {
                    return None;
                };
                let z = f.sketch_plane()?.normal().z;
                (if engrave { z < -0.999 } else { z > 0.999 }).then_some(selection)
            })
            .expect("cap");
        w.tabs.model_navigation(w.sessions.tab()).picture = true;
        let bounds = w.scene.selection.bounds(&snapshot);
        ui.picture = Some(snapshot);
        assert_eq!(ui.press(&mut w, "Text…", false).tool_refusal, None);
        let editor = &mut w.creates.sketch.viewport;
        assert!(editor.needs_face_extent());
        editor.face_extent(bounds);
        editor.look(&mut w.input);
        type_on_sketch(&mut w, &ui, "Кухня");
        if engrave {
            ui.press(&mut w, "Engrave", true);
        }
        ui.press(&mut w, "Apply text", true);
        let request = w
            .creates
            .sketch
            .viewport
            .take_request()
            .expect("single transaction");
        let mut found = false;
        for change in &request.changes {
            if let ferritecad_document::EditChange::AddSketch { sketch, .. } = change {
                let G::Text { at, text } = &sketch.curves[0].geometry else {
                    panic!("lettering")
                };
                let plane = draft(&w).frame().expect("face plane");
                let mut lo = [f64::INFINITY; 2];
                let mut hi = [f64::NEG_INFINITY; 2];
                for p in text
                    .strokes(sketch.curves[0].id, *at)
                    .expect("letter outlines")
                    .into_iter()
                    .flatten()
                {
                    let o = plane.origin();
                    let a = plane.x_axis();
                    let b = plane.y_axis();
                    let world = [o.x + p.x * a.x + p.y * b.x, o.y + p.x * a.y + p.y * b.y];
                    for i in 0..2 {
                        lo[i] = lo[i].min(world[i]);
                        hi[i] = hi[i].max(world[i]);
                    }
                }
                assert!((lo[0] + hi[0] - 60.).abs() < 1e-5 && (lo[1] + hi[1] - 40.).abs() < 1e-5);
                found = true;
            }
        }
        assert!(found);
        super::super::window::publish(&mut w, request);
        let file = w.sessions.export_path().expect("accepted file");
        let doc = Document::open_read_only(&file).expect("open accepted file");
        let mut kernel = ferritecad_occt::OcctKernel::new().expect("native kernel");
        let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &OperationContext::default())
            .expect("rebuild plate");
        let body = doc
            .objects()
            .expect("objects")
            .into_iter()
            .find(|o| matches!(o.payload, ObjectPayload::Body(_)))
            .expect("plate body");
        let v = kernel
            .shape_stats(built.shape(body.id).expect("solid"))
            .expect("volume")
            .1;
        built.release_all(&mut kernel);
        assert!(if engrave { v < 24000. } else { v > 24000. }, "{v}");
    }
}
