// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[path = "support/step_roundtrip.rs"]
mod step_roundtrip;
use ferritecad_document::*;
use ferritecad_types::{ObjectId, Result, StableEntityId};
use std::{f64::consts::PI, process::Command};
#[test]
fn pipe_lengths_and_exchange() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let base = tmp.path().join("base.fcad");
    let file = tmp.path().join("pipe.fcad");
    Document::create(&base)?.close()?;
    let mm = |x| Expression::constant(x).expect("length");
    let points = [[0.; 3], [40., 0., 0.], [40., 40., 0.], [40., 40., 40.]].map(|p| PathPoint {
        id: StableEntityId::new(),
        xyz: p.map(mm),
        radius: None,
        anchor: None,
    });
    let feature_object = ObjectId::new();
    let change = EditChange::AddBody {
        object: ObjectId::new(),
        name: None,
        feature_object,
        feature_name: None,
        feature: FeatureAddition::Pipe {
            path: SpacePath::Points {
                points: points.to_vec(),
                radius: mm(10.),
                closed: false,
            },
            section: PipeSection::Round {
                diameter: mm(4.),
                thickness: mm(0.5),
            },
            operation: SolidOperation::NewBody,
        },
    };
    document_edit::edit(&base, &file, &[change], 0);
    assert_eq!(
        document_edit::inspect(&file)["pipes"][0]["feature_id"],
        feature_object.to_string()
    );
    let result = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .args(["rebuild", "--cold", "--json"])
        .arg(&file)
        .output()?;
    assert!(result.status.success());
    let json: serde_json::Value = serde_json::from_slice(&result.stdout).expect("rebuild");
    let length = 80. + 10. * PI;
    for key in ["axis_length_mm", "developed_length_mm"] {
        assert!((json["result"]["pipes"][0][key].as_f64().expect("length") - length).abs() < 1e-8);
    }
    let step = step_roundtrip::check(&file, PI * 1.75 * length)?;
    assert!(step.contains("TOROIDAL_SURFACE") && step.contains("CYLINDRICAL_SURFACE"));
    let out = file.with_extension("stl");
    let status = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("export-stl")
        .arg(&file)
        .arg("-o")
        .arg(&out)
        .output()?;
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    assert!(std::fs::metadata(out)?.len() > 84);
    Ok(())
}
