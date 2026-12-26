// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/combine_model.rs"]
pub mod combine_model;
#[path = "support/document_edit.rs"]
mod document_edit;
use combine_model::*;
use document_edit::{edit, inspect};
use ferritecad_document::*;
use ferritecad_types::{Result, Transform, Vec3};
use std::process::Command;

#[test]
fn change_the_plane_and_side_without_changing_the_source() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = |name: &str| tmp.path().join(format!("{name}.fcad"));
    let mut d = base(&path("source"))?;
    d.write_changes(&block(10, 0., 10., 10.)?)?;
    for (n, z) in [(30, 3.), (31, 8.), (32, 12.)] {
        let placement = Transform::from_translation(Vec3::new(0., 0., z)?)?;
        d.write_changes(&[EditChange::AddDatumPlane {
            object: id(n),
            name: None,
            plane: DatumPlane::Fixed { placement },
        }])?;
    }
    d.close()?;
    let datum = |n| DatumReference::Plane { object: id(n) };
    edit(
        &path("source"),
        &path("base"),
        &[EditChange::AddFeature {
            object: id(13),
            body: id(10),
            name: Some("Parting".into()),
            feature: FeatureAddition::SplitBody {
                plane: datum(30),
                side: SplitSide::Negative,
            },
        }],
        0,
    );
    let revise = |n| EditChange::SetSplit {
        object: id(13),
        plane: datum(n),
        side: SplitSide::Positive,
    };
    edit(&path("base"), &path("lid"), &[revise(31)], 0);
    for (file, n, side, volume) in [
        ("base", 30, "negative", 300.),
        ("lid", 31, "positive", 200.),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .args(["rebuild", "--cold", "--json"])
            .arg(path(file))
            .output()?;
        assert!(output.status.success());
        let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("rebuild");
        let result = &json["result"];
        let rows = &inspect(&path(file))["splits"];
        assert_eq!(&result["splits"], rows);
        assert_eq!(
            rows,
            &serde_json::json!([{
                "feature_id":id(13),"name":"Parting","previous_feature_id":id(12),
                "plane":{"kind":"plane","object":id(n)},"side":side
            }])
        );
        let actual = result["measurements"]["bodies"][0]["properties"]["volume"]
            .as_f64()
            .expect("volume");
        assert!((actual - volume).abs() < 1e-7);
    }
    let failure = edit(&path("base"), &path("miss"), &[revise(32)], 2);
    assert_eq!(
        failure["error"]["message"],
        "Split ‘Parting’: the plane does not cut through the body."
    );
    assert!(!path("miss").exists());
    Ok(())
}
