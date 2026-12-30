// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/curve_edits.rs"]
mod support;
use ferritecad_document::{Document, ObjectPayload, SketchGeometry as G, SketchProfile};
use ferritecad_occt::OcctKernel;
use std::{f64::consts::PI, path::Path, process::Command};
use support::*;

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn import(path: &Path, target: &Path, args: &[&str]) -> serde_json::Value {
    let output = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("import-outline")
        .arg(path)
        .arg("-o")
        .arg(target)
        .args(args)
        .arg("--json")
        .output()
        .expect("import");
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice::<serde_json::Value>(&output.stdout).expect("report")["result"].clone()
}
#[test]
fn cli_preserves_the_original_and_uses_sketch_coordinates() -> TestResult {
    let dir = tempfile::tempdir()?;
    let svg = dir.path().join("arch.svg");
    let file = dir.path().join("arch.fcad");
    std::fs::write(
        &svg,
        r#"<svg width="20mm" height="10mm" viewBox="0 0 20 10"><path d="M0 0C0 10 20 10 20 0Z"/></svg>"#,
    )?;
    let result = import(
        &svg,
        &file,
        &["--scale", "2", "--rotate", "90", "--at", "-2", "3"],
    );
    assert_eq!(result["curves"], 2);
    let id = result["sketch"].as_str().expect("sketch");
    let read = |path: &Path| {
        let doc = Document::open_read_only(path).expect("saved drawing");
        let ObjectPayload::Sketch(s) = doc
            .object(id.parse().expect("id"))
            .expect("read")
            .expect("drawing")
            .payload
        else {
            unreachable!()
        };
        s.curves
    };
    let original = read(&file);
    let G::Bezier { poles } = original[0].geometry else {
        unreachable!()
    };
    assert!((poles[2].x - 18.).abs() < 1e-10 && (poles[2].y - 43.).abs() < 1e-10);
    if native() {
        let drawing = Drawing::new(original.clone(), true);
        let mut kernel = OcctKernel::new()?;
        let build = ferritecad_eval::rebuild_cold(&drawing.doc, &mut kernel, &Default::default())?;
        assert!(build.shape(drawing.feature).is_some());
        build.release_all(&mut kernel);
        std::fs::write(&svg, "<svg><circle r='6'/></svg>")?;
        let copy = dir.path().join("appended.fcad");
        let before = std::fs::read(&file)?;
        import(
            &svg,
            &copy,
            &["--document", file.to_str().expect("path"), "--sketch", id],
        );
        assert_eq!(std::fs::read(&file)?, before);
        let after = read(&copy);
        assert_eq!(after.len(), 3);
        assert_eq!(&after[..2], &original);
    }
    Ok(())
}

#[test]
fn exported_slot_round_trips_area_and_length_to_one_nanometre_per_metre() -> TestResult {
    if !native() {
        return Ok(());
    }
    let slot = Drawing::new(
        SketchProfile::slot(point(0., 0.), point(40., 0.), 20.)?.curves,
        false,
    );
    let path = slot.root.path().join("slot.dxf");
    ferritecad_jobs::export_document_as_dxf(
        &slot.path,
        &path,
        ferritecad_jobs::Existing::Keep {
            advice: "choose a new path",
        },
        ferritecad_jobs::DxfSource::Sketch(slot.sketch),
        OcctKernel::new,
        &Default::default(),
    )?;
    let target = slot.root.path().join("back.fcad");
    let report = import(&path, &target, &[]);
    let doc = Document::open_read_only(&target)?;
    let id = report["sketch"].as_str().expect("sketch").parse()?;
    let ObjectPayload::Sketch(s) = doc.object(id)?.expect("sketch").payload else {
        unreachable!()
    };
    let (mut length, mut area) = (0., 0.);
    for c in s.curves {
        match c.geometry {
            G::Line { start: a, end: b } => {
                length += (b.x - a.x).hypot(b.y - a.y);
                area += 0.5 * (a.x * b.y - a.y * b.x);
            }
            G::Arc {
                center: o,
                radius: r,
                start_angle: a,
                end_angle: b,
            } => {
                length += r * (b - a).abs();
                area +=
                    0.5 * r * (r * (b - a) + o.x * (b.sin() - a.sin()) + o.y * (a.cos() - b.cos()));
            }
            _ => unreachable!(),
        }
    }
    assert!((area.abs() - (800. + 100. * PI)).abs() < 1e-9, "{area}");
    assert!((length - (80. + 20. * PI)).abs() < 1e-9, "{length}");
    Ok(())
}

#[test]
fn gap_override_counts_only_repaired_ends_and_reports_the_original_distance() -> TestResult {
    let dir = tempfile::tempdir()?;
    let svg = dir.path().join("open.svg");
    std::fs::write(
        &svg,
        r#"<svg width="40mm" height="20mm" viewBox="0 0 40 20"><path d="M0 0H40 M40 .006V20H0V.015"/></svg>"#,
    )?;
    for (name, args, joined, open, limit, max) in [
        ("auto", &["--scale", "2"][..], 2, 2, 0.02, 0.012),
        (
            "manual",
            &["--scale", "2", "--join-mm", "0.031"][..],
            4,
            0,
            0.031,
            0.030,
        ),
        ("exact", &["--join-mm", "0"][..], 0, 4, 1e-7, 0.),
    ] {
        let report = import(&svg, &dir.path().join(format!("{name}.fcad")), args);
        assert_eq!(report["joined_ends"], joined);
        assert_eq!(report["open_ends"], open);
        assert_eq!(report["join_mm"], limit);
        assert!((report["largest_gap_mm"].as_f64().expect("gap") - max).abs() < 1e-10);
    }
    let file = dir.path().join("rejected.fcad");
    let output = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("import-outline")
        .arg(&svg)
        .args(["--join-mm", "NaN", "-o"])
        .arg(&file)
        .output()?;
    assert!(!output.status.success() && !file.exists());
    Ok(())
}
