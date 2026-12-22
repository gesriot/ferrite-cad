// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;

use document_edit::edit;
use ferritecad_document::{Document, EditChange, EndCondition, Expression};
use ferritecad_fixtures::{feature_changes, result_sets};
use ferritecad_types::Unit;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
use std::process::Command;

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

#[test]
fn one_cause_three_dependent_operations_and_two_plates() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let source = root.path().join("two.fcad");
    let out = root.path().join("refused.fcad");
    let mut doc = Document::create_with(&source, Unit::Inch, Unit::Degree)?;
    result_sets::plate(&mut doc)?;
    let plate = result_sets::plate(&mut doc)?;
    let mut changes = Vec::new();
    for (i, name) in ["Corners", "Rim", "Foot", "Lip"].into_iter().enumerate() {
        let radius = if i == 0 { 50.8 } else { 1. };
        let mut add = feature_changes::edge_addition(&doc, plate.body, i, radius, false)?;
        if let EditChange::AddFeature { name: label, .. } = &mut add {
            *label = Some(name.to_owned());
        }
        changes.push(add);
    }
    let version = doc.content_version()?.to_string();
    doc.close()?;
    let reply = edit(&source, &out, &changes, 2);
    let error = &reply["error"];
    let expected = "Fillet ‘Corners’ (radius 2 in): the selected edges could not be rounded \
                  – try a smaller radius.\nAlso not built: Rim, Foot, Lip, Plate #2.";
    assert_eq!(error["message"], expected);
    assert_eq!(error["kind"], "kernel");
    let first = changes[0].object();
    let reason = "geometry kernel failure: rounding the selected edges: Open CASCADE could not \
                round the selected edges at radius 50.800000";
    let details = format!(
        "{first}: {reason}\n{}: depends on {first}\n{}: depends on {first}\n\
                         {}: depends on {first}\n{}: depends on {first}",
        changes[1].object(),
        changes[2].object(),
        changes[3].object(),
        plate.body
    );
    assert_eq!(error["details"], details);
    assert_eq!(error["rebuild"]["failed"][0]["message"], reason);
    assert_eq!(
        error["rebuild"]["skipped"]
            .as_array()
            .expect("skipped")
            .len(),
        4
    );
    assert_eq!(error["causes"][2], reason);
    let text = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("edit")
        .arg(&source)
        .arg("--expect-version")
        .arg(version)
        .arg("--request")
        .arg(out.with_extension("json"))
        .arg("--output")
        .arg(&out)
        .output()?;
    assert_eq!(text.status.code(), Some(2));
    assert_eq!(
        String::from_utf8(text.stderr).expect("text"),
        format!("error [kernel]: {expected}\nDetails:\n{details}\n")
    );
    assert!(!out.exists());
    Ok(())
}

#[test]
fn an_empty_cut_explains_what_would_be_lost() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let source = root.path().join("blank.fcad");
    let mut doc = Document::create(&source)?;
    let plate = result_sets::plate(&mut doc)?;
    let cut = feature_changes::circular_tool(
        &doc,
        plate.body,
        [30., 20.],
        50.,
        EndCondition::Blind {
            distance: Expression::constant(20.)?,
        },
    )?;
    doc.close()?;
    let reply = edit(&source, &root.path().join("empty.fcad"), &cut.changes, 2);
    assert_eq!(
        reply["error"]["message"],
        "Cut (20 mm): the result would contain no solid.\nAlso not built: Plate."
    );
    Ok(())
}
