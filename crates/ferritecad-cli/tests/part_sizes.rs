// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
use ferritecad_document::{Document, EditChange, ExpressionSlot};
use ferritecad_types::{Dimension, ObjectId, Result};
use std::process::Command;

#[test]
fn size_commands_share_the_json_envelope_and_keep_the_source() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("block.fcad");
    let mut doc = Document::create(&path)?;
    let p = ferritecad_fixtures::result_sets::plate(&mut doc)?;
    let depth = ObjectId::new();
    doc.write_changes(&[
        EditChange::AddParameter {
            object: depth,
            name: "depth".into(),
            dimension: Dimension::Length,
            expression: "7 mm".into(),
        },
        EditChange::SetExpressionText {
            object: p.base,
            slot: ExpressionSlot::ExtrudeDistance,
            source: "depth".into(),
        },
    ])?;
    doc.close()?;
    let before = std::fs::read(&path)?;
    let run = |args: &[&str], code: i32| {
        let out = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .current_dir(dir.path())
            .arg("sizes")
            .args(args)
            .arg("--json")
            .output()
            .expect("CLI");
        assert_eq!(
            out.status.code(),
            Some(code),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
        assert_eq!(v["operation"], "sizes");
        assert_eq!(v["schema_version"], 1);
        assert_eq!(v["ok"], code != 2);
        v
    };
    run(&["block.fcad", "create", "A", "-o", "first.fcad"], 0);
    std::fs::write(dir.path().join("in.csv"), "Size;depth\nA;2,5 mm\nB;\nC;-1")?;
    run(&["first.fcad", "import", "in.csv", "-o", "rows.fcad"], 0);
    assert_eq!(
        run(&["rows.fcad", "list"], 0)["result"]["table"]["active"],
        "A"
    );
    run(&["rows.fcad", "csv", "--semicolon", "-o", "out.csv"], 0);
    assert!(std::fs::read_to_string(dir.path().join("out.csv"))?.contains("A;2,5 mm"));
    let edited = document_edit::edit(
        &dir.path().join("rows.fcad"),
        &dir.path().join("changed.fcad"),
        &[EditChange::SetParameter {
            object: depth,
            expression: "12 mm".into(),
        }],
        0,
    );
    assert_eq!(edited["result"]["edited_size"], "A");
    let changed = run(&["changed.fcad", "list"], 0);
    assert_eq!(changed["result"]["table"]["rows"][0]["cells"][0], "12 mm");
    assert_eq!(changed["result"]["table"]["rows"][1]["cells"][0], "");
    let checks = run(&["rows.fcad", "check"], 1);
    assert_eq!(checks["result"]["rows"][2]["built"], false);
    run(&["rows.fcad", "select", "B", "-o", "B.fcad"], 0);
    run(&["rows.fcad", "select", "C", "-o", "C.fcad"], 2);
    assert!(!dir.path().join("C.fcad").exists());
    run(&["rows.fcad", "export", "stl", "--size", "B", "-o", "."], 0);
    assert!(dir.path().join("rows-B.stl").exists());
    let exported = run(
        &[
            "rows.fcad",
            "export",
            "stl",
            "--size",
            "C",
            "--size",
            "A",
            "-o",
            ".",
        ],
        1,
    );
    assert_eq!(exported["result"]["failures"][0]["name"], "C");
    assert!(
        exported["result"]["failures"][0]["reason"]
            .as_str()
            .expect("reason")
            .to_lowercase()
            .contains("extrud")
    );
    assert!(dir.path().join("rows-A.stl").exists());
    assert!(!dir.path().join("rows-C.stl").exists());
    let removed = run(&["rows.fcad", "remove", "-o", "plain.fcad"], 0);
    assert!(removed["result"]["table"].is_null());
    let plain = Document::open_read_only(dir.path().join("plain.fcad"))?;
    assert!(plain.sizes()?.is_none());
    let ferritecad_document::ObjectPayload::Parameter(p) =
        plain.object(depth)?.expect("depth").payload
    else {
        unreachable!()
    };
    assert_eq!(p.expression.value(), 2.5);
    assert_eq!(before, std::fs::read(path)?);
    Ok(())
}
