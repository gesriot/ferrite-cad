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

#[test]
fn along_curve_edit_keeps_the_omitted_station_in_inspect() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let source = root.path().join("plate.fcad");
    let dest = root.path().join("pattern.fcad");
    let mut doc = plate(&source, 60.)?;
    let mut circle = ferritecad_fixtures::datum_planes::circle(id(1), [25., 20.], 15.)?;
    circle.curves[0].construction = true;
    doc.write_changes(&[model::sketch(7, circle)?])?;
    doc.close()?;
    let pattern = CurvePattern {
        path: DatumReference::Curve {
            sketch: id(7),
            curve: ferritecad_types::StableEntityId::from_bytes(id(700).to_bytes())?,
        },
        count: None,
        spacing_mm: Some(Expression::constant(12.)?),
        offset_mm: Expression::constant(2.)?,
        reversed: true,
        tangent: true,
        skipped: vec![3],
    };
    let change = model::pattern(
        PatternTransform::AlongCurve(Box::new(pattern)),
        PatternSource::Features {
            features: vec![id(6)],
        },
    );
    document_edit::edit(&source, &dest, &[change], 0);
    let report = document_edit::inspect(&dest);
    let row = &report["patterns"][0];
    assert_eq!(row["instances"], 7, "{row}");
    let stations = row["stations"].as_array().expect("stations");
    assert_eq!(stations.len(), 8);
    assert_eq!(stations[3]["skipped"], true);
    assert_eq!(stations[4]["index"], 4);
    assert_eq!(stations[4]["distance_mm"], 50.);
    Ok(())
}
