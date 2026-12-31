// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[allow(dead_code)]
#[path = "../../ferritecad-fixtures/tests/support/pattern_model.rs"]
mod model;
use ferritecad_document::*;
use ferritecad_types::Result;
use model::{id, plate};

#[test]
fn measure_a_point_to_an_axis_after_reopen() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let source = root.path().join("plate.fcad");
    let dest = root.path().join("point.fcad");
    plate(&source, 60.)?.close()?;
    let point = |i, xyz: [f64; 3]| EditChange::AddDatumPoint {
        object: id(i),
        name: None,
        point: DatumPoint::Coordinates {
            xyz: xyz.map(|v| Expression::constant(v).expect("coordinate")),
        },
    };
    let axis = EditChange::AddDatumAxis {
        object: id(10),
        name: None,
        axis: DatumAxis::Normal {
            point: DatumReference::DatumPoint { object: id(8) },
            plane: DatumReference::Plane { object: id(1) },
        },
    };
    document_edit::edit(
        &source,
        &dest,
        &[point(8, [1., 2., 3.]), point(9, [4., 6., -90.]), axis],
        0,
    );
    let report = document_edit::inspect(&dest);
    assert_eq!(report["datum_axes"][0]["definition"]["kind"], "normal");
    assert_eq!(report["datum_points"].as_array().expect("points").len(), 2);
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("measure")
        .arg(&dest)
        .args([format!("point:{}", id(9)), format!("axis:{}", id(10))])
        .arg("--json")
        .output()?;
    assert!(out.status.success(), "{out:?}");
    let result: serde_json::Value = serde_json::from_slice(&out.stdout).expect("measure");
    assert!(
        (result["result"]["minimum"].as_f64().expect("distance") - 5.).abs() < 1e-7,
        "{result}"
    );
    Ok(())
}
