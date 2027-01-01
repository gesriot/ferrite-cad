// SPDX-License-Identifier: MIT
use super::*;
use crate::{
    creates::tests::{ferritecad, read_semantics},
    sessions::tests::tabs::{Drawn, Window},
    sketch_mode::tests::{
        tools::volume,
        widgets::{Ui, text},
        window::{apply, open, version},
    },
};
use ferritecad_document::{DatumPlane, Document, Expression, ObjectPayload};
use ferritecad_scene::Selection;
use ferritecad_types::{Point3, Transform, Unit, Vec3};
use ferritecad_viewport::{EdgePickId, VertexPickId};
use std::{f64::consts::PI, process::Command, sync::Arc};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[
        (ferritecad_occt::is_available(), "OCCT"),
        (ferritecad_eval::solver_available(), "PLANEGCS"),
    ])
}

fn empty(root: &Path, unit: Unit) -> Window {
    let path = root.join("empty.fcad");
    Document::create_with(&path, unit, Unit::Degree)
        .expect("document")
        .close()
        .expect("close");
    open(&path, Drawn::Native)
}

fn submit(w: &mut Window, ui: &mut Ui) {
    ui.settle(w);
    let preview = ui.preview.clone().expect("preview");
    ui.press(w, "Apply", true);
    let request = w.creates.sketch.take_model_request().expect("edit");
    assert_eq!(request.changes, preview.changes);
    assert!(apply(w, request), "{}", w.sessions.outcome().text);
}

/// A window with the shapes in the row. A narrower one keeps them in a menu.
fn wide(w: &mut Window) -> Ui {
    let mut ui = Ui::new(w);
    ui.size.x = 1280.;
    ui
}

#[test]
fn five_shapes_match_the_cli_analytic_volumes_and_one_undo() {
    if !native() {
        return;
    }
    for (name, expected) in [
        ("Box", 24000.),
        ("Cylinder", 2000. * PI),
        ("Sphere", 4000. * PI / 3.),
        ("Cone", 2000. * PI / 3.),
        ("Torus", 750. * PI * PI),
    ] {
        let root = tempfile::tempdir().expect("dir");
        let mut w = empty(root.path(), Unit::Millimeter);
        let mut ui = wide(&mut w);
        let before = version(&w);
        let button = format!("{name}…");
        assert_eq!(ui.press(&mut w, &button, false).tool_refusal, None);
        crate::sessions::preview::tests::cancel_changed(&mut w, &mut ui);
        assert!(!w.creates.sketch.shapes.active());
        assert_eq!(version(&w), before);
        ui.press(&mut w, &button, false);
        let shape = w
            .creates
            .sketch
            .shapes
            .form
            .as_ref()
            .expect("form")
            .plan
            .shape;
        submit(&mut w, &mut ui);
        volume(&w, expected);
        let path = w.sessions.export_path().expect("solid");
        let peer = root.path().join("cli.fcad");
        let out = Command::new(ferritecad())
            .arg("create-shape")
            .arg(name.to_lowercase())
            .args(shape.dimensions().iter().map(|(_, x)| x.to_string()))
            .arg("-o")
            .arg(&peer)
            .output()
            .expect("CLI");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(read_semantics(&path).0, read_semantics(&peer).0);
        let saved = version(&w);
        w.step(true);
        assert_eq!(version(&w), before);
        w.step(false);
        assert_eq!(version(&w), saved);
    }
}

#[test]
fn inch_fields_keep_formulas_and_snap_the_clicked_corner() {
    if !native() {
        return;
    }
    let root = tempfile::tempdir().expect("dir");
    let mut w = empty(root.path(), Unit::Inch);
    let mut ui = wide(&mut w);
    ui.press(&mut w, "Box…", false);
    w.creates
        .sketch
        .shapes
        .initial_view(&mut w.input)
        .expect("frame");
    let form = w.creates.sketch.shapes.form.as_mut().expect("box");
    form.fields = ["1", "2 * 1 in", "0.5"].map(String::from).to_vec();
    let pixel = crate::sketch_mode::screen(w.input.camera(), form.frame, Point2 { x: 24., y: 24. })
        .expect("pixel");
    w.creates.sketch.shapes.place(w.input.camera(), pixel);
    assert_eq!(
        w.creates.sketch.shapes.form.as_ref().expect("box").position,
        ["1", "1"]
    );
    submit(&mut w, &mut ui);
    volume(&w, 25.4f64.powi(3));
    let source = w.scene.edit_source.as_ref().expect("accepted");
    assert!(
        source
            .expression_slots
            .iter()
            .any(|slot| slot.expression.source == "2 * 1 in")
    );
}

#[test]
fn selected_datum_stays_linked_to_the_profile() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut w = empty(root.path(), Unit::Millimeter);
    let id = ferritecad_types::ObjectId::new();
    let request = EditRequest {
        source: w.sessions.export_path().expect("empty"),
        expected: version(&w),
        changes: vec![EditChange::AddDatumPlane {
            object: id,
            name: Some("Tilt".into()),
            plane: DatumPlane::Fixed {
                placement: Transform::from_rotation(Vec3::X, 0.5)?,
            },
        }],
        destination: PathBuf::new(),
    };
    assert!(apply(&mut w, request));
    let source = w.scene.edit_source.as_ref().expect("plane");
    let row = source
        .model_tree
        .rows
        .iter()
        .find(|r| r.id.0 == id)
        .expect("row");
    crate::commands::select_row(source, w.tabs.model_navigation(w.sessions.tab()), row.id);
    let mut ui = wide(&mut w);
    ui.press(&mut w, "Cylinder…", false);
    submit(&mut w, &mut ui);
    volume(&w, 2000. * PI);
    let source = w.scene.edit_source.as_ref().expect("solid");
    assert!(
        source
            .objects
            .iter()
            .any(|o| matches!(&o.payload, ObjectPayload::Sketch(profile) if profile.plane == id))
    );
    Ok(())
}

#[test]
fn cylinder_and_cone_add_and_cut_on_the_inclined_cap() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut w = empty(root.path(), Unit::Millimeter);
    let rotation = Transform::from_rotation(Vec3::X, 0.5)?;
    let mut changes = Plan::new(Shape::Box, Support::XY).changes(
        Point2::ORIGIN,
        &[
            Expression::constant(40.)?,
            Expression::constant(30.)?,
            Expression::constant(20.)?,
        ],
        SolidOperation::NewBody,
    )?;
    if let EditChange::AddDatumPlane { plane, .. } = &mut changes[0] {
        *plane = DatumPlane::Fixed {
            placement: rotation,
        };
    }
    let source = w.sessions.export_path().expect("source");
    let expected = version(&w);
    assert!(apply(
        &mut w,
        EditRequest {
            source,
            expected,
            changes,
            destination: PathBuf::new()
        }
    ));
    let base = w.sessions.export_path().expect("box");
    let world = rotation.apply_to_point(Point3::new(20., 15., 20.)?)?;
    let n = rotation.apply_to_vector(Vec3::Z)?;
    for (label, factor) in [("Cylinder…", 1.), ("Cone…", 1. / 3.)] {
        for (button, sign) in [("Add", 1.), ("Cut", -1.)] {
            let mut w = open(&base, Drawn::Native);
            let mut ui = wide(&mut w);
            let picture = w.picture(&base)?;
            let snapshot = Arc::new(picture.snapshot);
            let pick = snapshot.pick_of(0).expect("box");
            let (selection, frame) = (0..snapshot.face_count())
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
                    let frame = f.sketch_plane()?;
                    (frame.normal().dot(n) > 0.99999).then_some((selection, frame))
                })
                .expect("inclined cap");
            w.scene.selection = selection;
            w.tabs.model_navigation(w.sessions.tab()).picture = true;
            ui.picture = Some(snapshot);
            assert_eq!(ui.press(&mut w, label, false).tool_refusal, None);
            ui.press(&mut w, button, true);
            let origin = frame.origin();
            let delta = Vec3::new(world.x - origin.x, world.y - origin.y, world.z - origin.z)?;
            let form = w.creates.sketch.shapes.form.as_mut().expect("shape");
            assert!(
                (form.position[0].parse::<f64>().expect("coordinate") - delta.dot(frame.x_axis()))
                    .abs()
                    < 1e-5
            );
            assert!(
                (form.position[1].parse::<f64>().expect("coordinate") - delta.dot(frame.y_axis()))
                    .abs()
                    < 1e-5
            );
            form.fields[1] = "5".into();
            let Support::Face { body, result, face } = form.plan.support else {
                return Err(ferritecad_types::CadError::input("Missing face support."));
            };
            let peer = root.path().join(format!("{label}-{button}.fcad"));
            let out = Command::new(ferritecad())
                .arg("create-shape")
                .arg(label.trim_end_matches('…').to_lowercase())
                .args(["10", "5", "--source"])
                .arg(&base)
                .arg("--expect-version")
                .arg(form.version.content.to_string())
                .arg("--face")
                .arg(format!("face:{body}:{result}:{}", face.meaning.digest))
                .arg("--operation")
                .arg(button.to_lowercase())
                .arg("--x")
                .arg(&form.position[0])
                .arg("--y")
                .arg(&form.position[1])
                .arg("--json")
                .arg("-o")
                .arg(&peer)
                .output()?;
            assert!(out.status.success(), "{out:?}");
            submit(&mut w, &mut ui);
            let expected = 24000. + sign * factor * PI * 500.;
            volume(&w, expected);
            volume(&open(&peer, Drawn::Native), expected);
            let source = w.scene.edit_source.as_ref().expect("accepted");
            assert!(source.objects.iter().any(|o| matches!(
                o.payload,
                ObjectPayload::DatumPlane(DatumPlane::Face { .. })
            )));
        }
    }
    Ok(())
}

#[test]
fn the_row_fits_and_shapes_are_the_first_to_lose_their_captions() {
    let root = tempfile::tempdir().expect("dir");
    let path = root.path().join("empty.fcad");
    Document::create(&path)
        .expect("document")
        .close()
        .expect("close");
    let mut w = open(&path, Drawn::Mock);
    for width in [988., 1280., 1792., 1920.] {
        for scale in [1., 2.] {
            let mut ui = Ui::new(&mut w);
            ui.size.x = width;
            ui.ctx.set_pixels_per_point(scale);
            let labels = text(&ui.settle(&mut w));
            let named = |name: &str| labels.iter().any(|t| t == name);
            for name in [
                "Sketch", "Extrude", "Rib", "Boss", "Hole", "Fillet", "Chamfer", "Cut",
            ] {
                assert!(named(name), "{width} {name}: {labels:?}");
            }
            for name in ["Pattern", "Move", "Split"] {
                assert!(width < 1280. || named(name), "{width} {name}: {labels:?}");
            }
            let mut end = ui.command_rect("Parameters…").right();
            if width < 1280. {
                // The last group is a menu under its own name.
                assert!(named("Shapes") && end <= width - 8., "{labels:?}");
                continue;
            }
            // Axes and points show once no other command loses its name.
            assert_eq!(named("Axis"), width == 1920., "{width}: {labels:?}");
            for label in [
                "Lip",
                "Grid",
                "Snap",
                "Joint",
                "Thread",
                "Move faces",
                "Delete faces",
                "Parameters",
            ] {
                assert!(width < 1792. || named(label), "{width} {label}: {labels:?}");
            }
            for label in ["Box", "Cylinder", "Sphere", "Cone", "Torus"] {
                let rect = ui.command_rect(&format!("{label}…"));
                assert!(rect.left() >= end && rect.right() < width && rect.width() >= 20.);
                end = rect.right();
                assert!(width < 1792. || named(label), "{labels:?}");
            }
            assert!(end <= width - 8.);
        }
    }
}

#[test]
fn the_new_box_is_selected_for_a_four_edge_fillet() -> Result<()> {
    use crate::edge_selection::Kind;
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut w = empty(root.path(), Unit::Millimeter);
    let mut ui = wide(&mut w);
    ui.press(&mut w, "Box…", false);
    submit(&mut w, &mut ui);
    assert_eq!(ui.press(&mut w, "Fillet…", false).tool_refusal, None);
    let picture = w.picture(&w.sessions.export_path().expect("box"))?;
    let snapshot = &picture.snapshot;
    let mut count = 0;
    for i in 0..snapshot.edge_count() {
        let id = snapshot.edge_of(0, i).expect("edge");
        let (lo, hi) = snapshot.bounds_of_edge(id).expect("bounds");
        if (lo[2] - 20.).abs() < 1e-5 && (hi[2] - 20.).abs() < 1e-5 {
            let edge = Kind::Edge
                .unique(picture.edges.of(id, snapshot))
                .expect("one name");
            w.creates
                .sketch
                .fillets
                .picker()
                .expect("active")
                .receive(Kind::Edge, Ok(Kind::Edge.reference(edge)));
            ui.frame(&mut w, vec![]);
            count += 1;
        }
    }
    assert_eq!(count, 4);
    ui.type_beside(&mut w, "Radius (mm):", "2");
    ui.press(&mut w, "Apply", true);
    let request = w.creates.sketch.fillets.take_add_request().expect("fillet");
    assert!(apply(&mut w, request), "{}", w.sessions.outcome().text);
    let source = w.scene.edit_source.as_ref().expect("accepted");
    assert!(source.objects.iter().any(|o|matches!(&o.payload,ObjectPayload::Fillet(f) if f.edges.len()==4 && f.radius_mm.value()==2.)));
    Ok(())
}

#[test]
fn first_click_replaces_second_places_the_caret_and_tab_selects_width() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut w = empty(root.path(), Unit::Millimeter);
    let mut ui = wide(&mut w);
    ui.press(&mut w, "Box…", false);
    ui.press(&mut w, "40", true);
    ui.frame(&mut w, vec![egui::Event::Text("12".into())]);
    assert_eq!(
        w.creates.sketch.shapes.form.as_ref().expect("box").fields[0],
        "12"
    );
    ui.press(&mut w, "12", true);
    ui.frame(&mut w, vec![egui::Event::Text("3".into())]);
    ui.key(&mut w, egui::Key::Tab);
    ui.settle(&mut w);
    ui.frame(&mut w, vec![egui::Event::Text("7".into())]);
    assert_eq!(
        w.creates.sketch.shapes.form.as_ref().expect("box").fields,
        ["132", "7", "20"]
    );
    Ok(())
}

#[test]
fn coordinates_accept_signed_formulas_in_display_units() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for tool in ["Cylinder…", "Box…", "Sphere…", "Cone…", "Torus…"] {
        let root = tempfile::tempdir()?;
        let mut w = empty(root.path(), Unit::Inch);
        let mut ui = wide(&mut w);
        ui.press(&mut w, tool, false);
        ui.press(&mut w, "0", false);
        ui.frame(&mut w, vec![egui::Event::Text("-2 * 1 in".into())]);
        ui.key(&mut w, egui::Key::Tab);
        ui.settle(&mut w);
        ui.frame(&mut w, vec![egui::Event::Text("1 in + 3 mm".into())]);
        submit(&mut w, &mut ui);
        let source = w.scene.edit_source.as_ref().expect("accepted");
        for formula in ["-2 * 1 in", "1 in + 3 mm"] {
            assert!(
                source
                    .expression_slots
                    .iter()
                    .any(|slot| slot.expression.source == formula)
            );
        }
    }
    Ok(())
}

#[test]
fn round_part_keeps_small_mesh_and_reads_exact_extents_across_edits() -> Result<()> {
    use ferritecad_kernel::TessellationParams;
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut w = empty(root.path(), Unit::Millimeter);
    let mut ui = wide(&mut w);
    for (center, radius, expected) in [
        (0., 10., "20 × 20 × 20 mm"),
        (1000., 300., "1310 × 600 × 600 mm"),
    ] {
        let plan = Plan::new(Shape::Sphere, Support::XY);
        let request = EditRequest {
            source: w.sessions.export_path().expect("open"),
            expected: version(&w),
            changes: plan.changes(
                Point2::new(center, 0.)?,
                &[Expression::constant(radius)?],
                SolidOperation::NewBody,
            )?,
            destination: root.path().join("candidate.fcad"),
        };
        assert!(apply(&mut w, request));
        let picture = w.picture(&w.sessions.export_path().expect("part"))?;
        let default = TessellationParams::default();
        assert_eq!(picture.catalogue[0].view_params, default);
        if radius > 10. {
            let view = picture.catalogue[1].view_params;
            assert!((view.linear_deflection() - 600. * 3f64.sqrt() * 5e-5).abs() < 1e-10);
            assert!(view.angular_deflection() <= 0.2);
        }
        // Even the first frame must not present mesh extents as a measurement.
        let before = text(&ui.settle(&mut w));
        assert!(
            !before
                .iter()
                .any(|s| s.contains(" × ") && s.ends_with(" mm")),
            "{before:?}"
        );
        let start = std::time::Instant::now();
        loop {
            let nav = w.tabs.model_navigation(w.sessions.tab());
            w.sessions
                .measure_selection(&w.scene, &picture.snapshot, nav, &ui.ctx);
            if nav.readout.as_deref().is_some_and(|s| s.contains(expected)) {
                break;
            }
            assert!(start.elapsed().as_secs() < 5, "{:?}", nav.readout);
            std::thread::yield_now();
        }
        let shown = text(&ui.settle(&mut w));
        assert!(
            shown.iter().any(|line| line.contains(expected)),
            "{shown:?}"
        );
    }
    Ok(())
}
