// SPDX-License-Identifier: MIT
use super::*;
use crate::{
    curve_fixtures::point,
    sketch_mode::tests::{
        tools::{parity, volume},
        window::enter,
    },
};
use ferritecad_document::{DatumPlane, ObjectPayload, ReferenceMeaning};
use ferritecad_kernel::{GeometryKernel, OperationContext};
use ferritecad_types::Vec3;

fn on_top() -> Result<Option<(Window, Ui, Renderer, ReferenceMeaning)>> {
    let Some(mut renderer) = super::super::native::renderer()? else {
        return Ok(None);
    };
    let mut w = Window::new(Drawn::Native, None);
    new_tab(&mut w)?;
    let mut ui = Ui::new(&mut w);
    extrude_rectangle(&mut w, &mut ui);
    volume(&w, 24_000.);
    let top = pick(&mut w, &mut ui, &mut renderer, true)?;
    Ok(Some((w, ui, renderer, top)))
}

fn rectangle(w: &mut Window, ui: &mut Ui) {
    ui.press(w, "Rectangle", false);
    click(w, point(-10., -5.), false);
    ui.settle(w);
    ui.frame(w, vec![egui::Event::Text("20".into())]);
    ui.key(w, egui::Key::Tab);
    ui.settle(w);
    ui.frame(w, vec![egui::Event::Text("10".into())]);
    ui.key(w, egui::Key::Enter);
}

fn supported(w: &mut Window, ui: &mut Ui, top: ReferenceMeaning, offset: f64) -> ObjectId {
    let request = finish(w, ui);
    let [
        EditChange::AddDatumPlane {
            object,
            plane:
                DatumPlane::Face {
                    result,
                    face,
                    offset_mm,
                },
            ..
        },
        EditChange::AddSketch { sketch, .. },
    ] = request.changes.as_slice()
    else {
        panic!("one plane and its sketch")
    };
    assert_eq!(face.meaning, top);
    assert_eq!(*result, top.producer);
    assert_eq!(offset_mm.value(), offset);
    assert_eq!(sketch.plane, *object);
    let plane = *object;
    parity(w, request);
    assert_eq!(height(w, plane), 20. + offset);
    plane
}

fn height(w: &Window, plane: ObjectId) -> f64 {
    let source = w.scene.edit_source.as_ref().expect("accepted");
    let (_, frame) = source
        .datum_planes
        .iter()
        .find(|(id, _)| *id == plane)
        .expect("support");
    assert_eq!(frame.normal(), Vec3::Z);
    assert_eq!(frame.x_axis(), Vec3::X);
    frame.origin().z
}

fn sweep(w: &mut Window, ui: &mut Ui, cut: bool) {
    assert_eq!(ui.press(w, "Extrude…", false).tool_refusal, None);
    if cut {
        ui.press(w, "Cut", true);
    }
    ui.type_value(w, "10", "5");
    ui.press(w, "Apply", true);
    let request = w.creates.sketch.sweeps.take_request().expect("extrusion");
    parity(w, request);
}

#[test]
fn native_gpu_top_pocket_without_tree_clicks_follows_the_edited_height() -> Result<()> {
    let Some((mut w, mut ui, _, top)) = on_top()? else {
        return Ok(());
    };
    let before = version(&w);
    let bytes = std::fs::read(w.sessions.export_path().expect("box"))?;
    start_new(&mut w, &mut ui);
    rectangle(&mut w, &mut ui);
    ui.press(&mut w, "Cancel", true);
    assert!(!w.creates.sketch.viewport.active());
    assert!(w.creates.sketch.viewport.take_request().is_none());
    assert_eq!(version(&w), before);
    assert_eq!(
        std::fs::read(w.sessions.export_path().expect("unchanged"))?,
        bytes
    );
    start_new(&mut w, &mut ui);
    rectangle(&mut w, &mut ui);
    let plane = supported(&mut w, &mut ui, top, 0.);
    sweep(&mut w, &mut ui, true);
    volume(&w, 23_000.);
    enter(&mut w, top.producer, ModelEdit::EditExtrude);
    ui.type_value(&mut w, "20", "25");
    ui.press(&mut w, "Apply", true);
    let taller = w.creates.sketch.sweeps.take_request().expect("height");
    parity(&mut w, taller);
    assert_eq!(height(&w, plane), 25.);
    volume(&w, 29_000.);
    Ok(())
}

#[test]
fn native_gpu_empty_side_of_a_through_cut_can_be_flipped_back() -> Result<()> {
    if !crate::feature_parity::native() {
        return Ok(());
    }
    let Some((mut w, mut ui, _, top)) = on_top()? else {
        return Ok(());
    };
    start_new(&mut w, &mut ui);
    rectangle(&mut w, &mut ui);
    supported(&mut w, &mut ui, top, 0.);
    let before = version(&w);
    ui.press(&mut w, "Extrude…", false);
    ui.press(&mut w, "Cut", true);
    assert!(text(&ui.settle(&mut w)).iter().any(|s| s == "Into part"));
    ui.press(&mut w, "Blind", true);
    ui.press(&mut w, "Through all", true);
    ui.press(&mut w, "Flip direction", true);
    ui.press(&mut w, "Apply", true);
    let request = w.creates.sketch.sweeps.take_request().expect("cut");
    assert!(!apply(&mut w, request));
    assert_eq!(version(&w), before);
    let labels = text(&ui.settle(&mut w));
    assert!(
        labels
            .iter()
            .any(|s| s.contains("No material on this side. Flip direction")),
        "{labels:?}"
    );
    ui.press(&mut w, "Flip direction", true);
    ui.press(&mut w, "Apply", true);
    let request = w.creates.sketch.sweeps.take_request().expect("cut");
    parity(&mut w, request);
    volume(&w, 20_000.);
    Ok(())
}

#[test]
fn native_gpu_menu_offsets_the_named_face_reuses_it_and_extrudes_above_the_box() -> Result<()> {
    let Some((mut w, mut ui, mut renderer, top)) = on_top()? else {
        return Ok(());
    };
    let before = version(&w);
    let selected = w.tabs.model_navigation(w.sessions.tab()).selected;
    ui.menu = Some(Menu::new(
        &w.sessions,
        &mut w.tabs,
        selected,
        egui::pos2(395., 245.),
    ));
    assert_eq!(ui.press(&mut w, "New sketch…", true).tool_refusal, None);
    w.creates.sketch.viewport.look(&mut w.input);
    ui.type_value(&mut w, "0", "10");
    rectangle(&mut w, &mut ui);
    let plane = supported(&mut w, &mut ui, top, 10.);
    let after = version(&w);
    w.step(true);
    assert_eq!(version(&w), before);
    assert!(
        !w.scene
            .edit_source
            .as_ref()
            .expect("box")
            .objects
            .iter()
            .any(|o| o.id == plane)
    );
    w.step(false);
    assert_eq!(version(&w), after);
    assert_eq!(pick(&mut w, &mut ui, &mut renderer, true)?, top);
    start_new(&mut w, &mut ui);
    ui.type_value(&mut w, "0", "10");
    rectangle(&mut w, &mut ui);
    let request = finish(&mut w, &mut ui);
    assert!(matches!(request.changes.as_slice(),
        [EditChange::AddSketch{sketch,..}] if sketch.plane==plane));
    parity(&mut w, request);
    sweep(&mut w, &mut ui, false);
    let doc = Document::open_read_only(w.sessions.export_path().expect("two bodies"))?;
    let mut kernel = ferritecad_occt::OcctKernel::new()?;
    let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &OperationContext::default())?;
    let mut heights = Vec::new();
    for obj in doc.objects()? {
        if matches!(obj.payload, ObjectPayload::Body(_)) {
            heights.push(kernel.projected_bounds(built.shape(obj.id).expect("body"), Vec3::Z)?);
        }
    }
    built.release_all(&mut kernel);
    heights.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(heights.len(), 2);
    for (actual, expected) in heights.into_iter().flatten().zip([0., 20., 30., 35.]) {
        assert!((actual - expected).abs() <= 1e-7, "{actual} vs {expected}");
    }
    Ok(())
}

#[test]
fn native_signed_offsets_start_from_standard_and_saved_planes() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut w = Window::new(Drawn::Native, None);
    new_tab(&mut w)?;
    let mut ui = Ui::new(&mut w);
    start_new(&mut w, &mut ui);
    ui.type_value(&mut w, "0", "NaN");
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|s| s.contains("must be finite") && s.contains("NaN"))
    );
    ui.press(&mut w, "Finish", true);
    assert!(w.creates.sketch.viewport.take_request().is_none());
    ui.type_value(&mut w, "NaN", "-7");
    let first = finish(&mut w, &mut ui);
    let [
        EditChange::AddDatumPlane {
            object: xy,
            plane: DatumPlane::Fixed { .. },
            ..
        },
        EditChange::AddDatumPlane {
            object: saved,
            plane: DatumPlane::Offset { from, distance_mm },
            ..
        },
        EditChange::AddSketch { sketch, .. },
    ] = first.changes.as_slice()
    else {
        panic!("XY, offset plane and drawing")
    };
    assert_eq!(from, xy);
    assert_eq!(distance_mm.value(), -7.);
    assert_eq!(sketch.plane, *saved);
    let base = *saved;
    parity(&mut w, first);
    assert_eq!(height(&w, base), -7.);
    enter(&mut w, base, ModelEdit::NewSketch);
    ui.type_value(&mut w, "0", "3.5");
    let second = finish(&mut w, &mut ui);
    let [
        EditChange::AddDatumPlane {
            object,
            plane: DatumPlane::Offset { from, distance_mm },
            ..
        },
        EditChange::AddSketch { sketch, .. },
    ] = second.changes.as_slice()
    else {
        panic!("offset plane and drawing")
    };
    assert_eq!(*from, base);
    assert_eq!(distance_mm.value(), 3.5);
    assert_eq!(sketch.plane, *object);
    let plane = *object;
    parity(&mut w, second);
    assert_eq!(height(&w, plane), -3.5);
    Ok(())
}

#[test]
fn native_cylinder_side_asks_for_a_flat_face_without_opening_a_standard_plane() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut w = Window::new(Drawn::Native, None);
    new_tab(&mut w)?;
    let mut ui = Ui::new(&mut w);
    start_new(&mut w, &mut ui);
    ui.press(&mut w, "Circle", false);
    click(&mut w, point(0., 0.), false);
    click(&mut w, point(10., 0.), false);
    let drawing = finish(&mut w, &mut ui);
    assert!(apply(&mut w, drawing));
    sweep(&mut w, &mut ui, false);
    let before = version(&w);
    let current = w.sessions.export_source().expect("document");
    let picture = w.picture(current.path())?;
    let snapshot = Arc::new(picture.snapshot);
    let side = (0..snapshot.face_count())
        .filter_map(|i| snapshot.face_of(0, i))
        .find(|face| {
            snapshot
                .bounds_of_face(*face)
                .is_some_and(|(a, b)| b[2] - a[2] > 4.9)
        })
        .expect("side spanning the extrusion");
    let selection = Selection::at(
        snapshot.pick_of(0).expect("cylinder"),
        side,
        ferritecad_viewport::EdgePickId::NOTHING,
        ferritecad_viewport::VertexPickId::NOTHING,
        &snapshot,
        &picture.faces,
        &picture.edges,
        &picture.vertices,
    );
    assert!(matches!(&selection,Selection::Face(f) if f.meanings().len()==1));
    w.tabs.model_navigation(w.sessions.tab()).picture = true;
    w.scene.selection = selection;
    ui.picture = Some(snapshot);
    assert_eq!(ui.press(&mut w, "New sketch…", false).tool_refusal, None);
    assert!(text(&ui.settle(&mut w)).contains(&"Click a base plane or a planar face.".to_owned()));
    assert!(w.creates.sketch.target.is_some() && !w.creates.sketch.viewport.active());
    assert_eq!(version(&w), before);
    Ok(())
}

#[test]
fn section_follows_the_top_after_apply_and_freezes_on_undoing_the_extrude() -> Result<()> {
    let Some((mut w, _, _, _)) = on_top()? else {
        return Ok(());
    };
    let Selection::Face(top) = &w.scene.selection else {
        panic!("top")
    };
    let name = &top.meanings()[0];
    let body = w
        .scene
        .edit_source
        .as_ref()
        .expect("facts")
        .body_of(name.producer)
        .expect("body");
    w.input.section = Some(ferritecad_ui::SectionView {
        base: ferritecad_viewport::SectionPlane {
            normal: [0., 0., 1.],
            offset: 20.,
        },
        source: ferritecad_ui::SectionSource::Face {
            body,
            producer: name.producer,
            digest: name.digest,
        },
        offset_mm: -2.,
        flipped: false,
        missing: false,
    });
    w.apply(25.);
    let view = w.input.section.expect("same tab");
    assert!(!view.missing);
    assert_eq!(view.plane().offset, 23.);
    w.step(true);
    assert_eq!(w.input.section.expect("undo height").plane().offset, 18.);
    w.step(true);
    let frozen = w.input.section.expect("lost face");
    assert!(frozen.missing);
    assert_eq!(frozen.plane().offset, 18.);
    w.step(false);
    assert!(!w.input.section.expect("rebound").missing);
    Ok(())
}

#[test]
fn measurement_tracks_the_accepted_height_and_clears_when_a_face_disappears() -> Result<()> {
    let Some((mut w, ui, _, _)) = on_top()? else {
        return Ok(());
    };
    let picture = ui.picture.expect("plate");
    let mut picks = Vec::new();
    for i in 0..picture.face_count() {
        let Some(face) = picture.face_of(0, i) else {
            continue;
        };
        let (lo, hi) = picture.bounds_of_face(face).expect("bounds");
        if (hi[2] - lo[2]).abs() > 1e-6 {
            continue;
        }
        let name = &w.scene.faces.of(face, &picture)[0];
        let body = w
            .scene
            .edit_source
            .as_ref()
            .expect("facts")
            .body_of(name.producer)
            .expect("body");
        picks.push(ferritecad_scene::ElementRef::Native(
            ferritecad_eval::MeasureTarget {
                body,
                entity: Some((name.feature, name.kind, name.digest)),
            },
        ));
    }
    assert_eq!(picks.len(), 2);
    let tab = w.sessions.tab();
    let before = version(&w);
    let nav = w.tabs.model_navigation(tab);
    nav.picture = true;
    assert!(!w.sessions.measure_pick(Some(picks[0]), false, nav));
    assert!(w.sessions.measure_pick(Some(picks[1]), true, nav));
    let ctx = egui::Context::default();
    let read = |w: &mut Window| {
        let nav = w.tabs.model_navigation(tab);
        for _ in 0..2000 {
            w.sessions.measure_selection(&w.scene, &picture, nav, &ctx);
            if let Some(m) = &nav.dimension {
                return m.minimum.clone();
            }
            if let Some(text) = &nav.measurement_status
                && &**text != "Measuring…"
            {
                return text.to_string();
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("missing owner reply")
    };
    assert_eq!(read(&mut w), "20 mm");
    assert_eq!(version(&w), before);
    w.apply(25.);
    assert_eq!(read(&mut w), "25 mm");
    w.step(true);
    assert_eq!(read(&mut w), "20 mm");
    w.step(true);
    assert!(read(&mut w).contains("Measurement cleared"));
    w.step(false);
    assert!(w.tabs.model_navigation(tab).dimension.is_none());
    Ok(())
}
