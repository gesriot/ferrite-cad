// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-occt/tests/support/direct.rs"]
pub mod direct;
use direct::{stock::*, *};
use ferritecad_document::*;
use ferritecad_fixtures::{datum_planes::circle, result_sets::extrusion};
use ferritecad_kernel::{GeometryKernel, OperationContext, SubShapeKind, TessellationParams};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, Transform, Unit};
use std::{f64::consts::PI, path::Path, time::Instant};

fn shaft(path: &Path, size: f64, height: f64, placement: Transform) -> Result<Document> {
    let mut doc = Document::create_with(path, Unit::Millimeter, Unit::Degree)?;
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(1),
            name: None,
            plane: DatumPlane::Fixed { placement },
        },
        EditChange::AddSketch {
            object: id(4),
            name: None,
            sketch: circle(id(1), [30., 20.], size / 2.)?,
        },
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(3),
            feature_name: None,
            feature: extrusion(id(4), SolidOperation::NewBody, height)?,
        },
    ])?;
    Ok(doc)
}

fn spec(size: f64) -> ThreadSpec {
    ThreadSpec {
        size,
        pitch: MetricSize::get(size).expect("catalogue").taps[0].0,
        length_mm: None,
        clearance_mm: 0.,
        left_handed: false,
        reversed: false,
        chamfer: false,
        cosmetic: false,
    }
}
fn change(doc: &Document, k: &mut OcctKernel, at: usize, spec: ThreadSpec) -> Result<EditChange> {
    let b = build(doc, k)?;
    let handle = b.topology().features[&id(at)]
        .topology
        .entities(SubShapeKind::Face)
        .find(|f| k.thread_cylinder(*f).is_ok())
        .expect("cylindrical wall");
    let face = reference(&b, id(at), handle);
    b.release_all(k);
    Ok(append(
        20,
        FeatureAddition::Thread {
            faces: vec![face],
            spec,
        },
    ))
}
fn area(inner: f64, outer: f64, pitch: f64) -> f64 {
    let slope = (outer - inner) / (pitch * 3_f64.sqrt());
    PI * (outer * outer / 8.
        + inner * inner * (0.875 - 2. * slope)
        + 2. * slope * (inner * inner + inner * outer + outer * outer) / 3.)
}

#[test]
fn a_threaded_shaft_is_drawn_without_the_seam_of_its_wall() -> Result<()> {
    if !native() {
        return Ok(());
    }
    use ferritecad_jobs::drawing::{LineKind, Options, View, prepare};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("shaft.fcad");
    let mut doc = shaft(&path, 20., 30., Transform::IDENTITY)?;
    let mut kernel = OcctKernel::new()?;
    let half = ThreadSpec {
        length_mm: Some(15.),
        reversed: true,
        ..spec(20.)
    };
    doc.write_changes(&[change(&doc, &mut kernel, 3, half)?])?;
    doc.close()?;
    let sheet = prepare(
        &path,
        &Options::default(),
        OcctKernel::new,
        &OperationContext::default(),
    )?;
    // The seam faces the viewer in the middle of the right view.
    let view = (sheet.views.iter())
        .find(|v| v.view == View::Right)
        .expect("right view");
    let middle = view.caption[0];
    let seam = (view.strokes.iter())
        .filter(|s| s.kind == LineKind::Visible)
        .flat_map(|s| s.points.windows(2))
        .filter(|p| p.iter().all(|p| (p[0] - middle).abs() < 0.01))
        .map(|p| (p[0][1] - p[1][1]).abs())
        .sum::<f64>();
    assert!(seam < 0.01, "{seam} mm of a seam");
    Ok(())
}

#[test]
fn external_thread_volume_and_limits() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    for size in [3., 10., 24.] {
        let path = dir.path().join(format!("shaft{size}.fcad"));
        let mut doc = shaft(&path, size, 30., Transform::IDENTITY)?;
        let mut kernel = OcctKernel::new()?;
        let spec = spec(size);
        doc.write_changes(&[change(&doc, &mut kernel, 3, spec)?])?;
        let now = Instant::now();
        let b = build(&doc, &mut kernel)?;
        let part = b.shape(id(2)).expect("screw");
        let (faces, v) = kernel.shape_stats(part)?;
        let expected = area(spec.minor_radius(), size / 2., spec.pitch) * 30.;
        eprintln!(
            "M{size} {:?} {faces} faces {v} vs {expected}",
            now.elapsed()
        );
        assert!((v - expected).abs() < expected * 1e-7);
        let mesh = kernel.tessellate(
            part,
            &TessellationParams::default(),
            &OperationContext::default(),
        )?;
        eprintln!(
            "mesh {:?}, {} triangles",
            now.elapsed(),
            mesh.indices.len() / 3
        );
        assert!(
            mesh.positions
                .as_chunks::<3>()
                .0
                .iter()
                .all(|p| p[2] >= -1e-6 && p[2] <= 30.00001)
        );
        b.release_all(&mut kernel);
        doc.close()?;
    }
    Ok(())
}

#[test]
fn internal_thread_volume() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    for case in ["through", "flat", "drill"] {
        let path = dir.path().join(format!("{case}.fcad"));
        let mut doc = plate(&path, Unit::Millimeter, 10., vec![centre(0, 30., 20.)?])?;
        let mut kernel = OcctKernel::new()?;
        let mut feature = hole(case);
        if let FeatureAddition::Hole { diameter, .. } = &mut feature {
            *diameter = number(8.5);
        }
        doc.write_changes(&[add(feature)])?;
        let spec = spec(10.);
        doc.write_changes(&[change(&doc, &mut kernel, 7, spec)?])?;
        let b = build(&doc, &mut kernel)?;
        let part = b.shape(id(2)).expect("nut");
        let (faces, v) = kernel.shape_stats(part)?;
        let expected = 24000. - area(4.25, 5., 1.5) * if case == "through" { 10. } else { 8. };
        eprintln!("{case} {faces} faces {v} vs {expected}");
        if case != "drill" {
            assert!((v - expected).abs() < expected * 1e-7);
        }
        b.release_all(&mut kernel);
        doc.close()?;
    }
    Ok(())
}

#[path = "support/document_edit.rs"]
mod document_edit;
use ferritecad_kernel::{BooleanKind, BooleanRequest, CancelToken, ThreadRequest};
use std::process::Command;

fn pilot(path: &Path, count: usize) -> Result<Document> {
    let mut doc = plate(
        path,
        Unit::Millimeter,
        10.,
        (0..count)
            .map(|i| centre(i, 30. + i as f64 * 15., 20.))
            .collect::<Result<_>>()?,
    )?;
    doc.write_changes(&[add(FeatureAddition::ScrewHole {
        sketch: id(6),
        reversed: false,
        extent: HoleExtent::ThroughAll,
        screw: Screw::Tapped {
            size: 10.,
            pitch: 1.5,
        },
        recess: Recess::Simple,
    })])?;
    Ok(doc)
}

#[test]
fn coaxial_screw_and_nut_have_no_common_solid() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    for gap in [0.1, 0.] {
        let mut k = OcctKernel::new()?;
        let mut screw = shaft(
            &dir.path().join(format!("shaft{gap}.fcad")),
            10.,
            10.,
            Transform::IDENTITY,
        )?;
        let mut nut = pilot(&dir.path().join(format!("nut{gap}.fcad")), 1)?;
        let mut s = spec(10.);
        s.clearance_mm = gap;
        screw.write_changes(&[change(&screw, &mut k, 3, s)?])?;
        nut.write_changes(&[change(&nut, &mut k, 7, s)?])?;
        let a = build(&screw, &mut k)?;
        let b = build(&nut, &mut k)?;
        let first = a.shape(id(2)).expect("screw");
        let second = b.shape(id(2)).expect("nut");
        let now = Instant::now();
        let common = k.boolean(
            &BooleanRequest::new(BooleanKind::Common, first, second)?,
            &OperationContext::default(),
        );
        eprintln!(
            "Common at {gap} mm {:?} {:?}",
            now.elapsed(),
            common.as_ref().err()
        );
        assert!(common.is_err_and(|e| e.to_string().contains("empty and contains no solid")));
        a.release_all(&mut k);
        b.release_all(&mut k);
        screw.close()?;
        nut.close()?;
    }
    Ok(())
}

#[test]
fn partial_left_hand_lead_and_runout() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    for reverse in [false, true] {
        let mut doc = shaft(
            &dir.path().join(format!("left{reverse}.fcad")),
            10.,
            20.,
            Transform::IDENTITY,
        )?;
        let mut s = spec(10.);
        s.left_handed = true;
        s.length_mm = Some(9.25);
        s.reversed = reverse;
        s.chamfer = true;
        doc.write_changes(&[change(&doc, &mut k, 3, s)?])?;
        let b = build(&doc, &mut k)?;
        let part = b.shape(id(2)).expect("shaft");
        let mesh = k.tessellate(
            part,
            &TessellationParams::default(),
            &OperationContext::default(),
        )?;
        let mut phase = [0., 0.];
        let mut count = 0;
        let mut far: f64 = 0.;
        let mut entry = 0;
        for v in mesh.positions.as_chunks::<3>().0 {
            let x = f64::from(v[0]) - 30.;
            let y = f64::from(v[1]) - 20.;
            let z = f64::from(v[2]);
            let depth = if reverse { z } else { 20. - z };
            let r = x.hypot(y);
            if depth.abs() < 1e-5 {
                entry += 1;
                assert!((r - s.minor_radius()).abs() < 1e-5, "entry {r}");
            }
            if r < 4.9 {
                far = far.max(depth);
            }
            if depth > 1. && r < s.minor_radius() + 1e-5 {
                // At a left-hand root, angle + 2π z / pitch is constant
                // to within the quarter-turn flat of the basic profile.
                let a = y.atan2(x) + 2. * PI * z / s.pitch;
                phase[0] += a.cos();
                phase[1] += a.sin();
                count += 1;
            }
        }
        assert!(entry > 4 && count > 10);
        assert!(
            phase[0].hypot(phase[1]) > 0.65 * f64::from(count),
            "wrong hand"
        );
        assert!((far - 9.25).abs() < 1e-5, "last cut at {far}");
        b.release_all(&mut k);
        doc.close()?;
    }
    Ok(())
}

#[test]
fn tilted_axis_shoulder_and_one_bore_in_an_array() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let tilt = Transform::from_rows([[1., 0., 0., 0.], [0., 0.8, -0.6, 0.], [0., 0.6, 0.8, 0.]])?;
    let tilted = shaft(&dir.path().join("tilted.fcad"), 10., 10., tilt)?;
    let mut boss = plate(
        &dir.path().join("boss.fcad"),
        Unit::Millimeter,
        10.,
        vec![centre(0, 30., 20.)?],
    )?;
    boss.write_changes(&[
        EditChange::AddSketch {
            object: id(9),
            name: None,
            sketch: circle(id(5), [30., 20.], 5.)?,
        },
        add(extrusion(id(9), SolidOperation::Add, 10.)?),
    ])?;
    let array = pilot(&dir.path().join("array.fcad"), 2)?;
    let s = spec(10.);
    let volume = 10. * area(s.minor_radius(), 5., s.pitch);
    for (mut doc, at, expected) in [
        (tilted, 3, volume),
        (boss, 7, volume + 24000.),
        (
            array,
            7,
            24000. - 10. * (area(4.25, 5., s.pitch) + PI * 4.25 * 4.25),
        ),
    ] {
        doc.write_changes(&[change(&doc, &mut k, at, s)?])?;
        let b = build(&doc, &mut k)?;
        let (_, v) = k.shape_stats(b.shape(id(2)).expect("solid"))?;
        assert!((v - expected).abs() < expected * 1e-7, "{v} vs {expected}");
        b.release_all(&mut k);
        doc.close()?;
    }
    Ok(())
}

#[test]
fn cancel_during_construction_leaves_the_input_live() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let doc = shaft(
        &dir.path().join("cancel.fcad"),
        3.,
        30.,
        Transform::IDENTITY,
    )?;
    let b = build(&doc, &mut k)?;
    let face = b.topology().features[&id(3)]
        .topology
        .entities(SubShapeKind::Face)
        .find(|f| k.thread_cylinder(*f).is_ok())
        .expect("shaft");
    let request = ThreadRequest {
        face,
        size: 3.,
        pitch: 0.5,
        length: 30.,
        gap: 0.,
        left: false,
        reverse: false,
        cosmetic: false,
        chamfer: false,
    };
    let cancel = CancelToken::new();
    let ctx = OperationContext::default().with_cancel(cancel.clone());
    let live = k.live_shape_count();
    let now = Instant::now();
    let worker = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(10));
        cancel.cancel();
    });
    let outcome = k.thread(&request, &ctx);
    worker.join().expect("cancel");
    eprintln!("cancel after 10ms, returned at {:?}", now.elapsed());
    assert!(matches!(
        outcome,
        Err(ferritecad_types::CadError::Cancelled)
    ));
    assert_eq!(live, k.live_shape_count());
    assert_eq!(k.thread_cylinder(face)?.diameter, 3.);
    b.release_all(&mut k);
    doc.close()?;
    Ok(())
}

#[test]
fn designation_round_trip_drawing_and_diameter_change() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("source.fcad");
    let saved = dir.path().join("saved.fcad");
    let mut k = OcctKernel::new()?;
    let doc = pilot(&source, 1)?;
    let mut s = spec(10.);
    s.cosmetic = true;
    let edit = change(&doc, &mut k, 7, s)?;
    doc.close()?;
    assert!(document_edit::inspect(&source).get("threads").is_none());
    document_edit::edit(&source, &saved, &[edit], 0);
    let inspect = document_edit::inspect(&saved);
    assert_eq!(
        inspect["threads"][0]["designation"],
        "M10 × 1.5 · designation only"
    );
    for view in ["top", "front"] {
        let svg = dir.path().join(format!("{view}.svg"));
        let out = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .arg("export-drawing")
            .arg(&saved)
            .arg("-o")
            .arg(&svg)
            .args(["--view", view])
            .output()?;
        assert!(out.status.success(), "{out:?}");
        assert!(std::fs::read_to_string(svg)?.contains("thread smooth"));
    }
    let mut doc = Document::open(&saved)?;
    let b = build(&doc, &mut k)?;
    let (_, v) = k.shape_stats(b.shape(id(2)).expect("plate"))?;
    assert!((v - (24000. - 10. * PI * 4.25 * 4.25)).abs() < 1e-7);
    b.release_all(&mut k);
    doc.write_changes(&[EditChange::SetHoleScrew {
        object: id(7),
        screw: Some(Screw::Tapped {
            size: 6.,
            pitch: 1.,
        }),
        recess: Recess::Simple,
    }])?;
    let b = ferritecad_eval::rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(!b.all_built());
    let report = format!("{:?}", b.report());
    assert!(
        report.contains("8.5 mm pilot hole") && report.contains("selected diameter is 5 mm"),
        "{report}"
    );
    b.release_all(&mut k);
    doc.close()?;
    Ok(())
}

#[path = "support/thread_mesh.rs"]
mod thread_mesh;

#[test]
fn stl_sections_and_closed_boundaries() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    for (name, at) in [("screw", 3), ("nut", 7)] {
        let path = dir.path().join(format!("{name}.fcad"));
        let stl = path.with_extension("stl");
        let mut doc = if at == 3 {
            shaft(&path, 10., 10., Transform::IDENTITY)?
        } else {
            pilot(&path, 1)?
        };
        let mut s = spec(10.);
        s.clearance_mm = 0.1;
        doc.write_changes(&[change(&doc, &mut k, at, s)?])?;
        let names = |doc: &Document, k: &mut OcctKernel| -> Result<Vec<_>> {
            let b = build(doc, k)?;
            let mut list: Vec<_> = b.topology().features[&id(20)]
                .entities
                .values()
                .filter(|n| n.kind == SubShapeKind::Face)
                .map(|n| n.digest)
                .collect();
            list.sort_unstable();
            b.release_all(k);
            Ok(list)
        };
        let before = names(&doc, &mut k)?;
        assert!(before.len() > 20);
        doc.close()?;
        let doc = Document::open_read_only(&path)?;
        assert_eq!(names(&doc, &mut k)?, before);
        doc.close()?;
        let out = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .arg("export-stl")
            .arg(&path)
            .arg("-o")
            .arg(&stl)
            .output()?;
        assert!(out.status.success(), "{out:?}");
        thread_mesh::check(&std::fs::read(&stl)?, at == 7, s);
    }
    Ok(())
}
