// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/combine_model.rs"]
pub mod combine_model;
#[path = "support/document_edit.rs"]
mod document_edit;
use combine_model::*;
use document_edit::{edit, inspect};
use ferritecad_document::*;
use ferritecad_types::{Dimension, Result};
use std::process::Command;

fn shift(source: &str) -> Result<Motion> {
    Ok(Motion::Translate {
        x: Expression::new(source, 0.)?,
        y: Expression::constant(0.)?,
        z: Expression::constant(0.)?,
    })
}
fn available() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

#[test]
fn a_move_exposes_original_producers_and_copy_source_is_editable() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = |s: &str| tmp.path().join(format!("{s}.fcad"));
    let mut d = base(&path("before"))?;
    d.write_changes(&block(10, 0., 10., 10.)?)?;
    d.write_changes(&block(30, 50., 10., 10.)?)?;
    d.close()?;
    edit(
        &path("before"),
        &path("after"),
        &[
            EditChange::AddParameter {
                object: id(2),
                name: "travel".into(),
                dimension: Dimension::Length,
                expression: "25 mm".into(),
            },
            EditChange::AddFeature {
                object: id(13),
                body: id(10),
                name: Some("Lift".into()),
                feature: FeatureAddition::MoveBody {
                    motion: shift("travel")?,
                },
            },
            EditChange::AddBody {
                object: id(20),
                name: Some("Second".into()),
                feature_object: id(22),
                feature_name: Some("Twin".into()),
                feature: FeatureAddition::CopyBody {
                    source: CopySource::Body(id(10)),
                    motion: shift("0 mm")?,
                },
            },
        ],
        0,
    );
    let data = inspect(&path("after"));
    assert_eq!(data["motions"][0]["motion"]["x"]["value"], 25.);
    let output = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .args(["rebuild", "--cold", "--json"])
        .arg(path("after"))
        .output()?;
    assert!(output.status.success());
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    let result = &json["result"];
    assert_eq!(result["motions"], data["motions"]);
    let bodies = result["measurements"]["bodies"].as_array().expect("bodies");
    for (body, feature, producer) in [(10, 13, 12), (20, 22, 22)] {
        let shown = bodies
            .iter()
            .find(|b| b["body_id"] == id(body).to_string())
            .expect("visible");
        let entities = shown["entities"].as_array().expect("named");
        assert_eq!(entities.len(), 26);
        for entity in entities {
            assert_eq!(entity["feature_id"], id(feature).to_string());
            assert_eq!(entity["producer"], id(producer).to_string());
        }
    }
    edit(
        &path("after"),
        &path("revised"),
        &[
            EditChange::SetCopySource {
                object: id(22),
                source: CopySource::Body(id(30)),
            },
            EditChange::SetMotion {
                object: id(22),
                motion: shift("travel * 2")?,
            },
            EditChange::SetParameter {
                object: id(2),
                expression: "30 mm".into(),
            },
        ],
        0,
    );
    let edited = inspect(&path("revised"));
    assert_eq!(edited["motions"][0]["motion"]["x"]["value"], 30.);
    assert_eq!(edited["motions"][1]["motion"]["x"]["value"], 60.);
    assert_eq!(edited["motions"][1]["source"]["body"], id(30).to_string());
    let error = edit(
        &path("revised"),
        &path("cycle"),
        &[EditChange::SetCopySource {
            object: id(22),
            source: CopySource::Body(id(20)),
        }],
        2,
    );
    assert_eq!(
        error["error"]["message"],
        "invalid input: Copy would create a dependency cycle through ‘Second’"
    );
    let sketch = ferritecad_fixtures::datum_planes::circle(id(1), [0., 0.], 2.)?;
    let axis = DatumReference::Curve {
        sketch: id(5),
        curve: sketch.curves[0].id,
    };
    let refused = edit(
        &path("before"),
        &path("axis"),
        &[
            EditChange::AddSketch {
                object: id(5),
                name: None,
                sketch,
            },
            EditChange::AddFeature {
                object: id(6),
                body: id(10),
                name: Some("Turn".into()),
                feature: FeatureAddition::MoveBody {
                    motion: Motion::Rotate {
                        axis,
                        angle: Expression::new("17 deg", 0.)?,
                    },
                },
            },
        ],
        2,
    );
    assert_eq!(
        refused["error"]["message"],
        "Move ‘Turn’: the rotation axis needs a straight line."
    );
    let export = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("export-step")
        .arg(path("revised"))
        .arg("-o")
        .arg(tmp.path().join("parts.step"))
        .output()?;
    assert!(
        export.status.success(),
        "{}",
        String::from_utf8_lossy(&export.stderr)
    );
    Ok(())
}

#[test]
fn imported_scenes_have_no_native_history_to_move_copy_or_split() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("import.fcad");
    let output = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("import-step")
        .arg(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/step/canonical/01-single-part.step"),
        )
        .arg("-o")
        .arg(&file)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let object = Document::open_read_only(&file)?.objects()?[0].id;
    let motion = shift("5 mm")?;
    let mut edits = vec![
        EditChange::AddFeature {
            object: id(13),
            body: object,
            name: None,
            feature: FeatureAddition::SplitBody {
                plane: DatumReference::Plane { object: id(50) },
                side: SplitSide::Both,
            },
        },
        EditChange::SetSplit {
            object,
            plane: DatumReference::Plane { object: id(50) },
            side: SplitSide::Both,
        },
        EditChange::AddFeature {
            object: id(13),
            body: object,
            name: None,
            feature: FeatureAddition::MoveBody {
                motion: motion.clone(),
            },
        },
        EditChange::SetMotion {
            object,
            motion: motion.clone(),
        },
    ];
    for source in [CopySource::Body(object), CopySource::Feature(object)] {
        edits.push(EditChange::AddBody {
            object: id(10),
            name: None,
            feature_object: id(12),
            feature_name: None,
            feature: FeatureAddition::CopyBody {
                source,
                motion: motion.clone(),
            },
        });
    }
    for change in edits {
        let refused = edit(&file, &tmp.path().join("out.fcad"), &[change], 2);
        assert_eq!(
            refused["error"]["message"],
            "invalid input: ‘01-single-part’ is an imported STEP scene without a Body history"
        );
    }
    Ok(())
}
