// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[path = "../../ferritecad-fixtures/tests/support/shaft.rs"]
mod shaft;
use document_edit::{edit, inspect};
use ferritecad_document::*;
use ferritecad_kernel::{NamingInput, OperationContext, SubShapeKind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Point3, Result, Transform, Unit};
use shaft::*;
use std::f64::consts::PI;

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn tangent(d: &Document) -> Result<DatumPlane> {
    let mut k = OcctKernel::new()?;
    let b = ferritecad_eval::rebuild_cold(d, &mut k, &OperationContext::default())?;
    let face = ferritecad_fixtures::datum_planes::sweep_face(
        &b,
        &mut k,
        id(4),
        NamingInput::Curve(side(1)),
    )?;
    b.release_all(&mut k);
    Ok(DatumPlane::Tangent {
        surface: DatumReference::Model {
            result: id(4),
            entity: face,
        },
        base: DatumReference::Plane { object: id(1) },
        angle: Expression::constant(0.)?,
    })
}
#[test]
fn tangent_slot_tracks_revolved_shaft_in_both_units() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for (unit, placement) in [
        (Unit::Millimeter, Transform::IDENTITY),
        (
            Unit::Inch,
            Transform::from_rows([[0., 0., 1., 45.], [1., 0., 0., -27.], [0., 1., 0., 8.]])?,
        ),
    ] {
        let dir = tempfile::tempdir()?;
        let path = |n| dir.path().join(format!("{n}.fcad"));
        let doc = shaft(&path(0), placement, unit, 15.)?;
        let cuts = slot(tangent(&doc)?)?;
        doc.close()?;
        for (i, r) in [15., 16., 12.].into_iter().enumerate() {
            let changes = if i == 0 { cuts.clone() } else { resize(r)? };
            let p = path(i + 1);
            let report = edit(&path(i), &p, &changes, 0);
            assert!(report["result"]["closed_cuts"].is_null(), "{report}");
            let d = Document::open_read_only(&p)?;
            let mut k = OcctKernel::new()?;
            let b = ferritecad_eval::rebuild_cold(&d, &mut k, &OperationContext::default())?;
            assert!(b.all_built(), "{:?}", b.report());
            assert_eq!(
                ferritecad_eval::RebuildFacts::of(&d, &b)?
                    .cut_exterior
                    .get(&id(7)),
                Some(&true)
            );
            let frame = b.plane(id(5)).expect("plane");
            let origin = placement.apply_to_point(Point3::new(0., 0., r)?)?;
            let q = frame.origin();
            assert!(
                (q.x - origin.x).hypot(q.y - origin.y).hypot(q.z - origin.z) < 1e-7,
                "{frame:?}"
            );
            let n = frame.normal();
            let floor = b.topology().features[&id(7)]
                .entities
                .keys()
                .filter(|h| h.kind() == SubShapeKind::Face)
                .filter_map(|&h| k.face_plane(h).ok())
                .any(|(p, _, _)| {
                    ((q.x - p[0]) * n.x + (q.y - p[1]) * n.y + (q.z - p[2]) * n.z - 4.).abs() < 1e-7
                });
            assert!(floor);
            let volume = k.shape_stats(b.shape(id(3)).expect("shaft"))?.1;
            let removed =
                20. * (3. * (r * r - 9.).sqrt() + r * r * (3. / r).asin() - 6. * (r - 4.));
            let expected = PI * r * r * 40. - removed;
            assert!(
                (volume - expected).abs() < expected * 1e-7,
                "{volume} vs {expected}"
            );
            b.release_all(&mut k);
        }
    }
    Ok(())
}
#[test]
fn fixed_offset_warns_only_on_closure() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let p = |i| dir.path().join(format!("{i}.fcad"));
    shaft(&p(0), Transform::IDENTITY, Unit::Millimeter, 15.)?.close()?;
    let offset = |d| {
        slot(DatumPlane::Offset {
            from: id(1),
            distance_mm: Expression::constant(d)?,
        })
    };
    edit(&p(0), &p(1), &offset(15.)?, 0);
    let sealed = edit(&p(1), &p(2), &resize(16.)?, 0);
    assert_eq!(
        sealed["result"]["closed_cuts"],
        serde_json::json!([id(7)]),
        "{sealed}"
    );
    let internal = edit(&p(0), &p(3), &offset(12.)?, 0);
    assert!(internal["result"]["closed_cuts"].is_null());
    let still_internal = edit(&p(3), &p(4), &resize(16.)?, 0);
    assert!(still_internal["result"]["closed_cuts"].is_null());
    Ok(())
}
#[test]
fn tangent_cone_normal_follows_slope_and_angle() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let p = |i| dir.path().join(format!("{i}.fcad"));
    let d = shaft(&p(0), Transform::IDENTITY, Unit::Millimeter, 5.)?;
    let plane = tangent(&d)?;
    d.close()?;
    edit(
        &p(0),
        &p(1),
        &[EditChange::AddDatumPlane {
            object: id(5),
            name: None,
            plane,
        }],
        0,
    );
    edit(
        &p(1),
        &p(2),
        &[EditChange::constant(
            id(5),
            ExpressionSlot::DatumAngle,
            PI / 2.,
        )?],
        0,
    );
    for (i, axis) in [(1, "z"), (2, "x")] {
        let facts = inspect(&p(i));
        let f = &facts["datum_planes"]
            .as_array()
            .expect("planes")
            .iter()
            .find(|p| p["object"] == id(5).to_string())
            .expect("cone")["computed"];
        assert!(
            (f["origin"][axis].as_f64().expect("radius") - 10.).abs() < 1e-7,
            "{f}"
        );
        let y = f["normal"]["y"].as_f64().expect("slope");
        assert!((y - 1. / 17f64.sqrt()).abs() < 1e-7, "{f}");
    }
    Ok(())
}
