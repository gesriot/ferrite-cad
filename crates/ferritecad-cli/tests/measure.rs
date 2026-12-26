// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/hole_model.rs"]
mod hole_model;
use ferritecad_types::Unit;
use hole_model::*;
use serde_json::Value;
use std::{
    path::Path,
    process::{Command, Output},
};

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ferritecad"))
}
fn report(output: Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    let json: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(json["ok"], true);
    json["result"].clone()
}
fn run(path: &Path, args: &[&str]) -> Value {
    report(
        cli()
            .arg(args[0])
            .arg(path)
            .args(&args[1..])
            .arg("--json")
            .output()
            .expect("CLI"),
    )
}
fn close(value: &Value, n: f64) {
    assert!(
        (value.as_f64().expect("number") - n).abs() < 1e-7,
        "{value} vs {n}"
    );
}

#[test]
fn cylinder_spacing_and_clearance_in_inches() -> ferritecad_types::Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("holes.fcad");
    let mut doc = plate(
        &path,
        Unit::Inch,
        10.,
        vec![centre(0, 10., 20.)?, centre(1, 35.4, 20.)?],
    )?;
    doc.write_changes(&[add(hole("through"))])?;
    doc.close()?;
    let before = std::fs::read(&path)?;
    let result = run(&path, &["rebuild", "--cold"]);
    let entities = result["measurements"]["bodies"][0]["entities"]
        .as_array()
        .expect("entities");
    let cylinders: Vec<_> = entities
        .iter()
        .filter(|e| e["properties"]["surface"] == "cylinder")
        .map(|e| e["reference"].as_str().expect("reference"))
        .collect();
    assert_eq!(cylinders.len(), 2);
    let m = run(&path, &["measure", cylinders[0], cylinders[1]]);
    assert_eq!(m["primary"]["kind"], "axes");
    assert_eq!(m["primary"]["unit"], "in");
    assert_eq!(m["length_unit"], "in");
    close(&m["primary"]["value"], 1.);
    close(&m["minimum"], 19.4 / 25.4);
    // From the centre of the first hole to the walls and corner edges.
    for (kind, relation, distance) in [
        ("face", "axis_plane", 10.),
        ("edge", "axis_line", 10_f64.hypot(20.)),
    ] {
        assert!(
            entities
                .iter()
                .filter(|e| e["kind"] == kind)
                .map(|e| {
                    let part = e["reference"].as_str().expect("reference");
                    run(&path, &["measure", part, cylinders[0]])["primary"].clone()
                })
                .any(|p| {
                    p["kind"] == relation
                        && (p["value"].as_f64().expect("number") - distance / 25.4).abs() < 1e-7
                }),
            "{relation}"
        );
    }
    let output = cli().arg("measure").arg(&path).args(&cylinders).output()?;
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Delta (X, Y, Z)"));
    let bad = cli()
        .arg("measure")
        .arg(&path)
        .args(["--json", cylinders[0], "face:missing"])
        .output()?;
    assert!(!bad.status.success());
    let error: Value = serde_json::from_slice(&bad.stdout).expect("refusal");
    assert_eq!(error["operation"], "measure");
    assert_eq!(error["ok"], false);
    assert_eq!(std::fs::read(&path)?, before);
    Ok(())
}

#[test]
fn two_nested_occurrences_of_the_same_step_definition() -> ferritecad_types::Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("cubes.fcad");
    let step = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step/canonical/03-nested-assembly.step");
    report(
        cli()
            .args(["import-step", "--json"])
            .arg(step)
            .arg("-o")
            .arg(&path)
            .output()?,
    );
    let inventory = run(&path, &["rebuild", "--cold"]);
    let occurrences = inventory["measurements"]["occurrences"]
        .as_array()
        .expect("placements");
    assert_eq!(occurrences.len(), 4);
    let r = |i: usize| occurrences[i]["reference"].as_str().expect("reference");
    let m = run(&path, &["measure", r(0), r(1)]);
    close(&m["minimum"], 10.);
    close(&m["delta"][0], 10.);
    close(&m["points"][0][0], 20.);
    close(&m["points"][1][0], 30.);
    for kind in ["vertex", "face", "edge"] {
        let part = |i| format!("{}:{kind}:1", r(i));
        let m = run(&path, &["measure", &part(3), &part(0)]);
        if kind == "vertex" {
            close(&m["minimum"], 50.);
            close(&m["delta"][0], -30.);
            close(&m["delta"][1], -40.);
        } else {
            assert!(m["minimum"].as_f64().expect("distance") >= 20.);
        }
    }
    Ok(())
}
