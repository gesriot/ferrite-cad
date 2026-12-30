// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[allow(dead_code)]
#[path = "../../ferritecad-fixtures/tests/support/hole_model.rs"]
mod hole_model;
use document_edit::edit;
use ferritecad_document::*;
use ferritecad_kernel::{OperationContext, SubShapeKind};
use ferritecad_types::{ContentHash, Result};
use hole_model::*;
use std::{collections::BTreeSet, path::Path};
fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn measure(path: &Path, expected: f64) -> Result<BTreeSet<ContentHash>> {
    let d = Document::open_read_only(path)?;
    let mut k = ferritecad_occt::OcctKernel::new()?;
    let b = ferritecad_eval::rebuild_cold(&d, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let previous = b.shape(id(3)).expect("stock");
    let result = b.shape(id(2)).expect("plate");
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

use ferritecad_fixtures::{
    datum_planes::sweep_face,
    result_sets::{extrusion, rectangle},
};
use ferritecad_kernel::NamingInput;
use ferritecad_types::{Transform, Unit};
use std::f64::consts::PI;

fn four() -> Result<Vec<SketchCurve>> {
    Ok(vec![
        centre(1, 10., 10.)?,
        centre(2, 50., 10.)?,
        centre(3, 10., 30.)?,
        centre(4, 50., 30.)?,
    ])
}
fn post(draft: f64, fillet: f64) -> EditChange {
    add(FeatureAddition::Boss {
        sketch: id(6),
        reversed: false,
        extent: BossExtent::Height { height: number(6.) },
        bore: number(4.),
        diameter: number(8.),
        draft: number(draft),
        fillet: number(fillet),
    })
}
#[test]
fn one_feature_keeps_every_post_and_the_names_of_earlier_points() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let p = |i| tmp.path().join(format!("{i}.fcad"));
    plate(&p(0), Unit::Millimeter, 10., four()?)?;
    edit(&p(0), &p(1), &[post(0., 0.)], 0);
    let per = PI * 12. * 6.;
    let names = measure(&p(1), 4. * per)?;
    assert_eq!(names.len(), 6 + 4 * 3 + 4);
    edit(
        &p(1),
        &p(2),
        &[EditChange::AddCurve {
            sketch: id(6),
            curve: centre(5, 30., 20.)?,
        }],
        0,
    );
    let more = measure(&p(2), 5. * per)?;
    assert!(names.is_subset(&more), "{:?}", names.difference(&more));
    edit(
        &p(2),
        &p(3),
        &[EditChange::constant(id(7), ExpressionSlot::BossHeight, 8.)?],
        0,
    );
    assert_eq!(more, measure(&p(3), 5. * PI * 12. * 8.)?);
    Ok(())
}
#[test]
fn unsupported_point_rejects_the_whole_set() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let p = |i| tmp.path().join(format!("{i}.fcad"));
    let mut points = four()?;
    points[2] = centre(3, 70., 30.)?;
    plate(&p(0), Unit::Millimeter, 10., points)?;
    let refusal = edit(&p(0), &p(1), &[post(0., 0.)], 2);
    assert!(
        refusal.to_string().contains("Boss point 3 of 4"),
        "{refusal}"
    );
    Ok(())
}
#[test]
fn draft_and_tangent_root_match_the_integrated_meridian() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let p = |i| tmp.path().join(format!("{i}.fcad"));
    plate(&p(0), Unit::Millimeter, 10., four()?)?;
    let a = 3f64.to_radians();
    let f = 0.8;
    edit(&p(0), &p(1), &[post(a, f)], 0);
    // Integrate circular sections independently with the midpoint rule.
    let dz = 6. / 100_000.;
    let v = (0..100_000)
        .map(|i| {
            let z = dz * (f64::from(i) + 0.5);
            let r = if z < f * (1. - a.sin()) {
                4. + f * (1. / a.cos() - a.tan()) - (f * f - (z - f).powi(2)).sqrt()
            } else {
                4. - z * a.tan()
            };
            PI * (r * r - 4.) * dz
        })
        .sum::<f64>();
    measure(&p(1), 4. * v)?;
    Ok(())
}
#[test]
fn edit_to_named_upper_face_trims_each_rim_in_its_plane() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for slope in [0., 0.1_f64] {
        let tmp = tempfile::tempdir()?;
        let p = |i| tmp.path().join(format!("{i}.fcad"));
        let mut d = plate(&p(0), Unit::Millimeter, 10., four()?)?;
        let (s, c) = slope.atan().sin_cos();
        let placement = Transform::from_rows([[c, 0., -s, 0.], [0., 1., 0., 0.], [s, 0., c, 17.]])?;
        d.write_changes(&[
            EditChange::AddDatumPlane {
                object: id(20),
                name: None,
                plane: DatumPlane::Fixed { placement },
            },
            EditChange::AddSketch {
                object: id(21),
                name: None,
                sketch: rectangle(id(20), [0., 0.], [65., 40.])?,
            },
            EditChange::AddBody {
                object: id(22),
                name: None,
                feature_object: id(23),
                feature_name: None,
                feature: extrusion(id(21), SolidOperation::NewBody, 2.)?,
            },
        ])?;
        let mut k = ferritecad_occt::OcctKernel::new()?;
        let b = ferritecad_eval::rebuild_cold(&d, &mut k, &OperationContext::default())?;
        let face = sweep_face(&b, &mut k, id(23), NamingInput::Cap { end: false })?;
        b.release_all(&mut k);
        drop(d);
        edit(&p(0), &p(1), &[post(0., 0.)], 0);
        edit(
            &p(1),
            &p(2),
            &[EditChange::SetBoss {
                object: id(7),
                reversed: false,
                extent: BossExtent::UpToFace {
                    result: id(23),
                    face,
                },
            }],
            0,
        );
        measure(&p(2), 4. * PI * 12. * (7. + 30. * slope))?;
        edit(
            &p(2),
            &p(3),
            &[EditChange::SetBoss {
                object: id(7),
                reversed: false,
                extent: BossExtent::Height { height: number(8.) },
            }],
            0,
        );
        measure(&p(3), 4. * PI * 12. * 8.)?;
    }
    Ok(())
}
