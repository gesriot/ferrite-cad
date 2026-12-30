// SPDX-License-Identifier: MIT
use ferritecad_document::Document;
use ferritecad_fixtures::result_sets::plate;
use ferritecad_types::{ObjectId, Result};
use std::process::Command;

#[test]
fn svg_is_scaled_repeatable_and_never_replaces_the_source() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("source.fcad");
    let output = dir.path().join("plate.svg");
    let mut doc = Document::create(&path)?;
    let id = plate(&mut doc)?.body;
    doc.close()?;
    let before = std::fs::read(&path)?;
    let run = |id: ObjectId, out: &std::path::Path, other: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .arg("export-drawing")
            .arg(&path)
            .arg("-o")
            .arg(out)
            .args([
                "--view",
                "top",
                "--body",
                &id.to_string(),
                "--sheet",
                "A4",
                "--json",
            ])
            .args(other)
            .output()
            .expect("drawing command")
    };
    let written = run(id, &output, &["--scale", "1:2"]);
    assert!(written.status.success(), "{written:?}");
    let response: serde_json::Value =
        serde_json::from_slice(&written.stdout).expect("drawing command");
    assert_eq!(response["operation"], "export-drawing");
    assert_eq!(response["schema_version"], 1);
    let svg = std::fs::read_to_string(&output)?;
    assert!(svg.contains("width=\"297mm\" height=\"210mm\""));
    assert_eq!(svg.matches("<g id=").count(), 1);
    let path_data = svg
        .split(" d=\"")
        .nth(1)
        .expect("drawing command")
        .split('"')
        .next()
        .expect("drawing command");
    let points: Vec<_> = path_data[1..]
        .split('L')
        .map(|pair| {
            pair.split_whitespace()
                .map(|n| n.parse::<f64>().expect("drawing command"))
                .collect::<Vec<_>>()
        })
        .collect();
    for (axis, want) in [30., 20.].into_iter().enumerate() {
        let values = || points.iter().map(|p| p[axis]);
        assert_eq!(
            values().fold(f64::NEG_INFINITY, f64::max) - values().fold(f64::INFINITY, f64::min),
            want
        );
    }
    assert!(
        run(id, &output, &["--scale", "0.5", "--force"])
            .status
            .success()
    );
    assert!(!run(id, &output, &[]).status.success());
    assert!(!run(id, &path, &["--force"]).status.success());
    assert!(!run(ObjectId::new(), &output, &["--force"]).status.success());
    for invalid in ["100:1", "1:0", "NaN", "-2", "0"] {
        assert!(
            !run(id, &output, &["--scale", invalid, "--force"])
                .status
                .success()
        );
    }
    assert_eq!(std::fs::read_to_string(&output)?, svg);
    assert_eq!(std::fs::read(&path)?, before);
    Ok(())
}
