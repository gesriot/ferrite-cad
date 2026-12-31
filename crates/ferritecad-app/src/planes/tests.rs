// SPDX-License-Identifier: MIT
use super::*;
use crate::{
    Hovered,
    projection_model::{base, body, id},
    sessions::tests::tabs::{Drawn, Window},
    sketch_mode::tests::{
        tools::{parity, volume},
        widgets::{Ui, rect, text},
        window::{click, enter, finish, open, start_new},
    },
};
use ferritecad_document::{Document, Point2, SolidOperation};
use ferritecad_fixtures::result_sets::{extrusion, rectangle};
use ferritecad_ui::ModelEdit;
use ferritecad_viewport::{PixelRect, RenderSnapshot};
use std::time::{Duration, Instant};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn plate(path: &Path) -> Result<()> {
    let mut doc = base(path)?;
    doc.write_changes(&body(
        10,
        rectangle(id(1), [0., 0.], [60., 40.])?,
        extrusion(id(11), SolidOperation::NewBody, 10.)?,
    ))?;
    doc.close()
}

fn form(w: &Window) -> &Form {
    w.creates.sketch.planes.form.as_deref().expect("plane form")
}

fn show(w: &Window) -> RenderSnapshot {
    w.picture(&w.sessions.export_path().expect("current"))
        .expect("picture")
        .snapshot
}

fn pick(w: &mut Window, s: &RenderSnapshot, hit: Hovered, at: egui::Pos2) -> bool {
    w.creates.sketch.planes.click(
        &w.scene,
        s,
        hit,
        at,
        false,
        w.tabs.model_navigation(w.sessions.tab()),
    )
}

fn send(w: &mut Window, s: &RenderSnapshot, hit: Hovered) {
    assert_eq!(w.creates.sketch.planes.hover(&w.scene, s, hit), hit);
    assert!(pick(w, s, hit, egui::Pos2::ZERO));
    assert_eq!(form(w).problem, None);
}

fn face(s: &RenderSnapshot, z: f32) -> Hovered {
    let id = (0..s.face_count())
        .filter_map(|i| s.face_of(0, i))
        .find(|&f| {
            let (a, b) = s.bounds_of_face(f).expect("bounds");
            a[2] == z && b[2] == z
        })
        .expect("cap");
    Hovered::Face(id)
}

fn rim(s: &RenderSnapshot) -> Hovered {
    let id = (0..s.edge_count())
        .filter_map(|i| s.edge_of(0, i))
        .find(|&e| {
            let (a, b) = s.bounds_of_edge(e).expect("bounds");
            a == [0., 0., 10.] && b == [60., 0., 10.]
        })
        .expect("front");
    Hovered::Edge(id)
}

fn inspect(w: &mut Window, ui: &Ui) -> std::result::Result<SketchPlane, String> {
    w.creates.sketch.planes.inspect(&w.sessions, &ui.ctx);
    let f = form(w);
    let plane = f.definition().expect("complete definition");
    let start = Instant::now();
    loop {
        if let Some(result) = f.frame(&plane) {
            return result.clone();
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "owner did not reply"
        );
        std::thread::yield_now();
    }
}

fn apply(w: &mut Window, ui: &mut Ui) -> ObjectId {
    let object = form(w).object;
    let preview = inspect(w, ui).expect("preview");
    ui.press(w, "Apply", true);
    let asked = w.creates.sketch.planes.pending.take().expect("apply");
    assert_eq!(asked.changes.len(), 1);
    if native() {
        parity(w, asked);
    } else {
        // The stub CLI refuses edit even for a document with drawings only.
        assert!(crate::sketch_mode::tests::window::apply(w, asked));
    }
    assert_eq!(saved(w, object), preview);
    object
}

fn saved(w: &Window, object: ObjectId) -> SketchPlane {
    w.scene
        .edit_source
        .as_ref()
        .expect("facts")
        .datum_planes
        .iter()
        .find(|(id, _)| *id == object)
        .expect("built")
        .1
}

fn paint(w: &mut Window, ui: &Ui, s: &RenderSnapshot) {
    let camera = w.input.camera();
    let region = PixelRect::sized(camera.width(), camera.height());
    let nav = w.tabs.model_navigation(w.sessions.tab());
    let mut output = ui.ctx.run_ui(Default::default(), |ui| {
        crate::interface_frame::prepare(&w.scene, s, |scene| {
            w.creates
                .sketch
                .paint_planes(ui.ctx(), camera, region, s.bounds(), &scene, nav);
        });
    });
    output.textures_delta.clear();
}

#[test]
fn inclined_pocket_updates_and_uses_the_plate_before_the_cut() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    plate(&path)?;
    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    let s = show(&w);
    ui.press(&mut w, "Plane…", false);
    send(&mut w, &s, face(&s, 10.));
    send(&mut w, &s, rim(&s));
    let preview = inspect(&mut w, &ui).expect("frame");
    let sign = preview.x_axis().x;
    assert_eq!(sign.abs(), 1.);
    assert!((preview.normal().y + sign * 0.5).abs() < 1e-12);
    let tilt = apply(&mut w, &mut ui);
    assert_eq!(
        w.tabs.model_navigation(w.sessions.tab()).selected,
        Some((tilt, None, None))
    );

    ui.press(&mut w, "Plane…", false);
    ui.press(&mut w, "Offset", true);
    w.creates.sketch.planes.row(tilt);
    ui.type_value(&mut w, "0", "4");
    let support = apply(&mut w, &mut ui);
    start_new(&mut w, &mut ui);
    w.input.frame(([24., -2., 8.], [36., 10., 20.]))?;
    ui.press(&mut w, "Auto", false);
    ui.press(&mut w, "1 mm", false);
    ui.press(&mut w, "Circle", false);
    let y = 4. * sign;
    click(&mut w, Point2::new(30., y)?, false);
    click(&mut w, Point2::new(31., y)?, false);
    let request = finish(&mut w, &mut ui);
    let [EditChange::AddSketch { object, sketch, .. }] = request.changes.as_slice() else {
        return Err(CadError::input("Expected a sketch on the existing plane."));
    };
    assert_eq!(sketch.plane, support);
    assert_eq!(sketch.curves.len(), 1);
    let profile = *object;
    parity(&mut w, request);

    enter(&mut w, profile, ModelEdit::Extrude);
    ui.press(&mut w, "Cut", true);
    ui.type_value(&mut w, "10", "8");
    ui.press(&mut w, "Flip direction", true);
    ui.press(&mut w, "Apply", true);
    let cut = w.creates.sketch.sweeps.take_request().expect("cut");
    parity(&mut w, cut);
    let expected = |deg: f64| 24000. - std::f64::consts::PI * (4. - y * deg.to_radians().tan());
    volume(&w, expected(30.));

    let s = show(&w);
    enter(&mut w, tilt, ModelEdit::EditPlane);
    assert_eq!(inspect(&mut w, &ui).expect("restored"), preview);
    let wall = (0..s.face_count())
        .filter_map(|i| s.face_of(0, i))
        .find(|&f| w.scene.faces.of(f, &s).iter().any(|n| n.producer != id(12)))
        .expect("pocket face");
    let hit = Hovered::Face(wall);
    assert_eq!(
        w.creates.sketch.planes.hover(&w.scene, &s, hit),
        Hovered::Nothing
    );
    assert!(pick(&mut w, &s, hit, egui::Pos2::ZERO));
    assert!(
        form(&w)
            .problem
            .as_ref()
            .expect("refusal")
            .contains("depends on this plane")
    );
    ui.press(&mut w, "Clear", false);
    send(&mut w, &s, face(&s, 10.));
    assert!(matches!(form(&w).inputs[0],Some(Ref::Model{result,..}) if result==id(12)));
    ui.type_value(&mut w, "30", "15");
    assert_eq!(apply(&mut w, &mut ui), tilt);
    volume(&w, expected(15.));
    w.step(true);
    volume(&w, expected(30.));
    w.step(false);
    volume(&w, expected(15.));
    Ok(())
}

#[test]
fn model_vertices_normal_midplane_and_face_offset() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    plate(&path)?;
    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    let s = show(&w);
    ui.press(&mut w, "Plane…", false);
    ui.press(&mut w, "Three points", false);
    for at in [[0., 0., 10.], [60., 0., 10.], [0., 40., 10.]] {
        let v = (0..s.vertex_count())
            .filter_map(|i| s.vertex_of(0, i))
            .find(|&v| s.bounds_of_vertex(v).expect("bounds").0 == at)
            .expect("vertex");
        send(&mut w, &s, Hovered::Vertex(v));
    }
    assert_eq!(inspect(&mut w, &ui).expect("three points").normal().z, 1.);
    apply(&mut w, &mut ui);
    ui.press(&mut w, "Plane…", false);
    ui.press(&mut w, "Normal", false);
    send(&mut w, &s, rim(&s));
    let start = inspect(&mut w, &ui).expect("start");
    ui.press(&mut w, "End", true);
    let end = inspect(&mut w, &ui).expect("end");
    assert_eq!((start.origin().x - end.origin().x).abs(), 60.);
    apply(&mut w, &mut ui);
    ui.press(&mut w, "Plane…", false);
    ui.press(&mut w, "Midplane", false);
    send(&mut w, &s, face(&s, 10.));
    send(&mut w, &s, face(&s, 0.));
    assert_eq!(inspect(&mut w, &ui).expect("mid").origin().z, 5.);
    apply(&mut w, &mut ui);
    ui.press(&mut w, "Plane…", false);
    ui.press(&mut w, "Offset", false);
    send(&mut w, &s, face(&s, 10.));
    ui.type_value(&mut w, "0", "-2");
    assert_eq!(inspect(&mut w, &ui).expect("offset").origin().z, 8.);
    apply(&mut w, &mut ui);
    Ok(())
}
fn drawing(path: &Path) -> Result<()> {
    let mut doc = Document::create_with(path, Unit::Inch, Unit::Radian)?;
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(1),
            name: Some("Support".into()),
            plane: Plane::Fixed {
                placement: ferritecad_types::Transform::IDENTITY,
            },
        },
        EditChange::AddSketch {
            object: id(2),
            name: Some("Square".into()),
            sketch: rectangle(id(1), [0., 0.], [12., 12.])?,
        },
        EditChange::AddParameter {
            object: id(3),
            name: "tilt".into(),
            dimension: Dimension::Angle,
            expression: "30 deg".into(),
        },
    ])?;
    doc.close()
}

fn sketch_pick(w: &mut Window, ui: &Ui, s: &RenderSnapshot, x: f64, y: f64) {
    paint(w, ui, s);
    let [u, v] = w.input.camera().project_point([x, y, 0.]).expect("visible");
    assert!(pick(w, s, Hovered::Nothing, egui::pos2(u as f32, v as f32)));
    assert_eq!(form(w).problem, None);
}

#[test]
fn sketch_inputs_signed_limits_parameters_and_document_units() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("sketch.fcad");
    drawing(&path)?;
    let mut w = open(&path, Drawn::Mock);
    let mut ui = Ui::new(&mut w);
    let s = show(&w);
    ui.press(&mut w, "Plane…", false);
    ui.press(&mut w, "Support · datum plane", false);
    sketch_pick(&mut w, &ui, &s, 6., 0.);
    for (old, new) in [
        ("0.5235987755982988", "-180 deg"),
        ("-180 deg", "180 deg"),
        ("180 deg", "0.25"),
        ("0.25", "-0.5 rad"),
        ("-0.5 rad", "181"),
        ("181", "tilt"),
    ] {
        ui.type_value(&mut w, old, new);
        if new == "181" {
            assert!(form(&w).definition().is_err());
            continue;
        }
        let frame = inspect(&mut w, &ui).expect("angle");
        let expected: f64 = match new {
            "tilt" => std::f64::consts::FRAC_PI_6,
            "-0.5 rad" => -0.5,
            "0.25" => 0.25,
            _ => new
                .trim_end_matches(" deg")
                .parse::<f64>()
                .expect("degrees")
                .to_radians(),
        };
        assert!((frame.normal().y + frame.x_axis().x * expected.sin()).abs() < 1e-12);
        assert!((frame.normal().z - expected.cos()).abs() < 1e-12);
    }
    let words = text(&ui.settle(&mut w));
    assert!(
        words
            .iter()
            .any(|l| l.contains("0.5236") && l.ends_with(" rad")),
        "{words:?}"
    );
    let angle = apply(&mut w, &mut ui);
    enter(&mut w, angle, ModelEdit::EditPlane);
    assert_eq!(form(&w).number, "tilt");
    ui.press(&mut w, "Cancel", true);
    ui.press(&mut w, "Plane…", false);
    ui.press(&mut w, "Three points", false);
    for (x, y) in [(0., 0.), (12., 0.), (12., 12.)] {
        sketch_pick(&mut w, &ui, &s, x, y);
    }
    assert_eq!(
        inspect(&mut w, &ui).expect("points"),
        SketchPlane::world_xy()
    );
    let points = apply(&mut w, &mut ui);
    ui.press(&mut w, "Plane…", false);
    ui.press(&mut w, "Normal", true);
    sketch_pick(&mut w, &ui, &s, 6., 0.);
    assert_eq!(inspect(&mut w, &ui).expect("normal").normal().x.abs(), 1.);
    apply(&mut w, &mut ui);
    ui.press(&mut w, "Plane…", false);
    ui.press(&mut w, "Offset", true);
    w.creates.sketch.planes.row(points);
    assert!(text(&ui.settle(&mut w)).iter().any(|l| l == "Offset (in)"));
    ui.type_value(&mut w, "0", "1");
    assert_eq!(inspect(&mut w, &ui).expect("inches").origin().z, 25.4);
    let offset = apply(&mut w, &mut ui);
    ui.press(&mut w, "Plane…", false);
    ui.press(&mut w, "Midplane", true);
    for id in [points, offset] {
        w.creates.sketch.planes.row(id);
    }
    assert_eq!(inspect(&mut w, &ui).expect("datum pair").origin().z, 12.7);
    apply(&mut w, &mut ui);
    Ok(())
}

#[test]
fn visibility_and_cancel_are_local_to_the_tab() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("first.fcad");
    let other = dir.path().join("other.fcad");
    drawing(&path)?;
    drawing(&other)?;
    let mut w = open(&path, Drawn::Mock);
    let mut ui = Ui::new(&mut w);
    let s = show(&w);
    let tab = w.sessions.tab();
    let before = rect(&ui.settle(&mut w), "Support · datum plane", false);
    ui.press(&mut w, "Support · datum plane", false);
    assert_eq!(
        before,
        rect(&ui.settle(&mut w), "Support · datum plane", false)
    );
    ui.press(&mut w, "Show plane", false);
    paint(&mut w, &ui, &s);
    let at = w.creates.sketch.planes.overlay.corner();
    ui.press(&mut w, "Hide plane", false);
    // An input event can arrive before the next paint.
    assert!(!pick(&mut w, &s, Hovered::Nothing, at));
    ui.press(&mut w, "Show plane", false);
    ui.press(&mut w, "Square · sketch", false);
    paint(&mut w, &ui, &s);
    assert!(pick(&mut w, &s, Hovered::Nothing, at));
    assert_eq!(
        w.tabs.model_navigation(tab).selected,
        Some((id(1), None, None))
    );
    start_new(&mut w, &mut ui);
    let req = finish(&mut w, &mut ui);
    assert!(
        matches!(req.changes.as_slice(),[EditChange::AddSketch{sketch,..}] if sketch.plane==id(1))
    );
    w.creates.sketch.dismiss();
    ui.press(&mut w, "Plane…", false);
    ui.press(&mut w, "Three points", true);
    sketch_pick(&mut w, &ui, &s, 0., 0.);
    w.open(&other);
    let second = w.sessions.tab();
    assert!(w.tabs.model_navigation(second).shown_planes.is_empty());
    assert!(!w.creates.sketch.planes.active());
    w.switch(tab);
    assert_eq!(form(&w).active, 1);
    ui.press(&mut w, "Cancel", true);
    assert!(!w.sessions.can_undo());
    ui.press(&mut w, "Plane…", false);
    w.creates.sketch.planes.row(id(1));
    sketch_pick(&mut w, &ui, &s, 6., 0.);
    let (port, snapshot) = w.sessions.switch_picture().expect("owner");
    let (release, wait) = std::sync::mpsc::channel();
    port.inspect(
        snapshot.version(),
        move |_, _| {
            wait.recv_timeout(Duration::from_secs(10)).expect("release");
            Ok(())
        },
        |_| {},
    );
    w.creates.sketch.planes.inspect(&w.sessions, &ui.ctx);
    let frame = Arc::downgrade(&form(&w).read.as_ref().expect("pending").frame);
    ui.press(&mut w, "Cancel", true);
    assert!(frame.upgrade().is_none());
    release.send(()).expect("owner");
    assert!(ui.preview.is_none());
    Ok(())
}

#[test]
fn lost_edge_identifies_its_field_and_accepts_a_replacement() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("lost.fcad");
    plate(&path)?;
    let mut doc = Document::open(&path)?;
    let entity = ferritecad_document::EntityReference::new(ferritecad_document::ReferenceMeaning {
        producer: id(12),
        kind: ferritecad_document::EntityKind::Edge,
        digest: ferritecad_types::ContentHash::from_bytes([0; 32]),
        selection: ferritecad_document::Selection::One,
    });
    doc.write_changes(&[EditChange::AddDatumPlane {
        object: id(21),
        name: Some("End".into()),
        plane: Plane::Normal {
            curve: Ref::Model {
                result: id(12),
                entity,
            },
            end: DatumEnd::Start,
        },
    }])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let s = show(&w);
    let mut ui = Ui::new(&mut w);
    enter(&mut w, id(21), ModelEdit::EditPlane);
    let reason = inspect(&mut w, &ui).expect_err("lost");
    assert!(
        reason.contains("Curve") && reason.contains("Edge of Extrude – missing"),
        "{reason}"
    );
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|t| t.contains("Pick a replacement"))
    );
    ui.press(&mut w, "Clear", false);
    send(&mut w, &s, rim(&s));
    assert_eq!(apply(&mut w, &mut ui), id(21));
    Ok(())
}

#[path = "../../../ferritecad-fixtures/tests/support/shaft.rs"]
mod shaft;

#[test]
fn tangent_preview_tracks_the_selected_side_and_edits_in_place() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("shaft.fcad");
    shaft::shaft(
        &path,
        ferritecad_types::Transform::IDENTITY,
        Unit::Millimeter,
        15.,
    )?
    .close()?;
    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    let s = show(&w);
    ui.press(&mut w, "Plane…", false);
    ui.press(&mut w, "Tangent", true);
    let wall = (0..s.face_count())
        .filter_map(|i| s.face_of(0, i))
        .find(|&f| {
            let (a, b) = s.bounds_of_face(f).expect("bounds");
            b[1] - a[1] > 39.
        })
        .expect("shaft");
    send(&mut w, &s, Hovered::Face(wall));
    w.creates.sketch.planes.row(id(1));
    let frame = inspect(&mut w, &ui).expect("tangent frame");
    assert!((frame.origin().z - 15.).abs() < 1e-7);
    paint(&mut w, &ui, &s);
    let plane = apply(&mut w, &mut ui);
    enter(&mut w, plane, ModelEdit::EditPlane);
    assert_eq!(inspect(&mut w, &ui).expect("restored"), frame);
    ui.type_value(&mut w, "0", "180");
    let other = inspect(&mut w, &ui).expect("opposite");
    assert!((other.origin().z + 15.).abs() < 1e-7);
    assert_eq!(apply(&mut w, &mut ui), plane);
    Ok(())
}

#[test]
fn tangent_alternative_fixed_plane_shows_closure_in_tree_and_cut_form() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("fixed.fcad");
    let mut d = shaft::shaft(
        &path,
        ferritecad_types::Transform::IDENTITY,
        Unit::Millimeter,
        15.,
    )?;
    d.write_changes(&shaft::slot(Plane::Offset {
        from: id(1),
        distance_mm: Expression::constant(15.)?,
    })?)?;
    d.close()?;
    let mut w = open(&path, Drawn::Native);
    let request = EditRequest {
        source: path.clone(),
        destination: dir.path().join("changed.fcad"),
        expected: crate::sketch_mode::tests::window::version(&w),
        changes: shaft::resize(16.)?,
    };
    assert!(crate::sketch_mode::tests::window::apply_checking_scene(
        &mut w,
        request,
        Ok(()),
        |scene, cold| {
            assert_eq!(scene.rebuild, cold.rebuild);
            assert!(
                scene
                    .rebuild_facts
                    .as_ref()
                    .expect("facts")
                    .closed_cuts
                    .contains(&id(7))
            );
        }
    ));
    w.step(true);
    assert!(
        w.scene
            .edit_source
            .as_ref()
            .expect("undo")
            .closed_cuts
            .is_empty()
    );
    w.step(false);
    let source = w.scene.edit_source.as_ref().expect("redo");
    let row = source
        .model_tree
        .rows
        .iter()
        .find(|row| row.id.0 == id(7))
        .expect("cut");
    assert!(row.name.starts_with("⚠ "));
    assert!(
        row.input_hint
            .as_deref()
            .expect("warning")
            .contains("closed cavity")
    );
    let mut ui = Ui::new(&mut w);
    enter(&mut w, id(7), ModelEdit::EditExtrude);
    let lines = text(&ui.settle(&mut w));
    assert!(
        lines
            .iter()
            .any(|s| s.contains("Keyway") && s.contains("closed cavity")),
        "{lines:?}"
    );
    Ok(())
}

#[test]
fn construction_commands_use_earlier_points_and_reopen() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let file = root.path().join("datums.fcad");
    plate(&file)?;
    let mut w = open(&file, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    let mut points = vec![];
    for z in ["0", "20"] {
        // This window has no room for Axis and Point in the ribbon.
        ui.press(&mut w, "Plane…", false);
        ui.press(&mut w, "Point", false);
        assert!(form(&w).name.starts_with("Point"));
        w.creates.sketch.planes.form.as_mut().expect("point").xyz[2] = z.into();
        points.push(form(&w).object);
        ui.press(&mut w, "Apply", true);
        let req = w.creates.sketch.planes.pending.take().expect("apply");
        parity(&mut w, req);
    }
    ui.press(&mut w, "Plane…", false);
    ui.press(&mut w, "Axis", false);
    assert!(form(&w).name.starts_with("Axis"));
    for p in points {
        w.creates.sketch.planes.row(p);
    }
    let axis = form(&w).object;
    ui.press(&mut w, "Apply", true);
    let req = w.creates.sketch.planes.pending.take().expect("apply");
    parity(&mut w, req);
    assert!(
        w.scene
            .edit_source
            .as_ref()
            .expect("source")
            .axes
            .contains_key(&axis)
    );
    w.open_from_tree(axis, ModelEdit::EditPlane);
    assert!(form(&w).construction_changes()?.is_empty());
    Ok(())
}
