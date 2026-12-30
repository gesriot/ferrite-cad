// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[path = "../../ferritecad-fixtures/tests/support/rib_model.rs"]
mod rib_model;
use document_edit::edit;
use ferritecad_document::*;
use ferritecad_kernel::{OperationContext, SubShapeKind};
use ferritecad_types::{ContentHash, Result};
use rib_model::*;
use std::{collections::BTreeSet, path::Path};
fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn rib(draft: f64, side: RibSide) -> Result<EditChange> {
    Ok(EditChange::AddFeature {
        object: id(7),
        body: id(3),
        name: None,
        feature: FeatureAddition::Rib {
            sketch: id(6),
            thickness: Expression::constant(4.)?,
            side,
            draft: Expression::constant(draft)?,
        },
    })
}
fn measure(path: &Path, expected: f64) -> Result<BTreeSet<ContentHash>> {
    let d = Document::open_read_only(path)?;
    let mut k = ferritecad_occt::OcctKernel::new()?;
    let b = ferritecad_eval::rebuild_cold(&d, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let previous = b.shape(id(10)).or_else(|| b.shape(id(4))).expect("stock");
    let result = b.shape(id(3)).expect("bracket");
    assert!(k.is_valid(result)?);
    let delta = k.shape_stats(result)?.1 - k.shape_stats(previous)?.1;
    assert!(
        (delta - expected).abs() < expected * 1e-7,
        "{delta} vs {expected}"
    );
    let names = b.topology().features[&id(7)]
        .entities
        .iter()
        .filter(|(h, _)| h.kind() == SubShapeKind::Face)
        .map(|(_, n)| n.digest)
        .collect();
    b.release_all(&mut k);
    Ok(names)
}
#[test]
fn rib_stops_at_nearest_walls_and_keeps_face_names() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for slope in [0., 0.25] {
        for trace in [[[7., 13.], [13., 7.]], [[-8., 28.], [28., -8.]]] {
            let tmp = tempfile::tempdir()?;
            let p = |i| tmp.path().join(format!("{i}.fcad"));
            bracket(&p(0), slope, &trace, false)?;
            edit(&p(0), &p(1), &[rib(0., RibSide::Both)?], 0);
            let area = 200. / (1. + slope);
            let names = measure(&p(1), 4. * area)?;
            edit(
                &p(1),
                &p(2),
                &[EditChange::constant(
                    id(7),
                    ExpressionSlot::RibThickness,
                    6.,
                )?],
                0,
            );
            assert_eq!(names, measure(&p(2), 6. * area)?);
        }
    }
    Ok(())
}
#[test]
fn rib_polyline_draft_and_round_wall() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let p = |i| tmp.path().join(format!("{i}.fcad"));
    bracket(&p(0), 0., &[[6., 16.], [12., 12.], [16., 6.]], false)?;
    edit(&p(0), &p(1), &[rib(0., RibSide::Negative)?], 0);
    measure(&p(1), 4. * 240.)?;
    bracket(&p(2), 0., &[[7., 13.], [13., 7.]], false)?;
    let angle = 3f64.to_radians();
    edit(&p(2), &p(3), &[rib(angle, RibSide::Positive)?], 0);
    measure(&p(3), 200. * (4. + angle.tan() * 20. / (3. * 2f64.sqrt())))?;
    bracket(&p(4), 0., &[[5., 10.], [12., 10.]], true)?;
    edit(&p(4), &p(5), &[rib(0., RibSide::Both)?], 0);
    measure(
        &p(5),
        10. * (25. * 4. - 2. * 21f64.sqrt() - 25. * 0.4f64.asin()),
    )?;
    Ok(())
}
#[test]
fn rib_refuses_an_open_span() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let p = |i| tmp.path().join(format!("{i}.fcad"));
    bracket(&p(0), 0., &[[7., 10.], [13., 10.]], false)?;
    let refusal = edit(&p(0), &p(1), &[rib(0., RibSide::Both)?], 2);
    assert!(refusal.to_string().contains("walls"), "{refusal}");
    Ok(())
}
