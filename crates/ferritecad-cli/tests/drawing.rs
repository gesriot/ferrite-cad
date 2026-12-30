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

#[test]
fn drawing_create_add_and_print_use_the_same_model_reference() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let mut doc = Document::create(&path)?;
    plate(&mut doc)?;
    doc.close()?;
    let run = |args: &[&str]| {
        let r = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .current_dir(dir.path())
            .args(args)
            .output()
            .expect("run");
        assert!(r.status.success(), "{r:?}");
        r.stdout
    };
    let bytes = std::fs::read(&path)?;
    run(&[
        "drawing",
        "create",
        "plate.fcad",
        "-o",
        "sheet.fcad",
        "--title",
        "Плита",
        "--auto",
    ]);
    assert_eq!(std::fs::read(&path)?, bytes);
    let response: serde_json::Value =
        serde_json::from_slice(&run(&["rebuild", "sheet.fcad", "--cold", "--json"]))
            .expect("rebuild");
    let edge = response["result"]["measurements"]["bodies"][0]["entities"]
        .as_array()
        .expect("entities")
        .iter()
        .find(|e| e["properties"]["length"] == 60.)
        .expect("long edge")["reference"]
        .as_str()
        .expect("reference");
    run(&[
        "drawing",
        "add",
        "sheet.fcad",
        "--view",
        "top",
        "--kind",
        "length",
        "--at",
        "75",
        "15",
        edge,
        "-o",
        "new.fcad",
    ]);
    for out in ["sheet.pdf", "sheet.svg"] {
        run(&["drawing", "export", "new.fcad", "-o", out]);
    }
    let svg = std::fs::read_to_string(dir.path().join("sheet.svg"))?;
    assert_eq!(svg.matches("<title>60</title>").count(), 2);
    assert!(std::fs::read(dir.path().join("sheet.pdf"))?.starts_with(b"%PDF-1.4"));
    // The two clocks are 25 hours apart, so they never show the same date.
    let printed = |zone: &str, out: &str| {
        let r = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .current_dir(dir.path())
            .env("TZ", zone)
            .args(["drawing", "export", "new.fcad", "-o", out])
            .output()
            .expect("run");
        assert!(r.status.success(), "{r:?}");
        std::fs::read_to_string(dir.path().join(out))
    };
    assert_ne!(
        printed("AAA-14", "east.svg")?,
        printed("BBB11", "west.svg")?
    );
    Ok(())
}

#[test]
fn revise_adds_a_cut_view_and_prints_tolerances_without_changing_the_nominal() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let mut doc = Document::create(&path)?;
    plate(&mut doc)?;
    doc.close()?;
    let run = |args: &[&str]| {
        let r = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .current_dir(dir.path())
            .arg("drawing")
            .args(args)
            .output()
            .expect("run");
        assert!(r.status.success(), "{r:?}");
    };
    run(&[
        "create",
        "plate.fcad",
        "-o",
        "first.fcad",
        "--view",
        "front,top",
        "--auto",
    ]);
    run(&[
        "revise",
        "first.fcad",
        "-o",
        "second.fcad",
        "--projection",
        "A",
        "--sheet",
        "A3",
        "--scale",
        "1:1",
        "--add-view",
        "right",
        "--section",
        "top:v:30",
        "--dimension",
        "1",
        "--tolerance",
        "±0.05",
        "--text",
        "REF",
        "--conditions",
        "Ra 1,6",
        "--note",
        "Deburr",
        "--leader",
        "130",
        "60",
        "50",
        "34",
    ]);
    run(&["export", "second.fcad", "-o", "page.svg"]);
    let svg = std::fs::read_to_string(dir.path().join("page.svg"))?;
    for text in ["60 ±0,05 REF", "Ra 1,6", "Deburr", "Right", "A–A", "1:1"] {
        assert!(svg.contains(&format!("<title>{text}</title>")), "{text}");
    }
    Ok(())
}
