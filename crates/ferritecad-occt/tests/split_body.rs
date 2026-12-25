// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/loft_model.rs"]
pub mod loft;
#[path = "support/measurement.rs"]
mod measurement;
#[path = "../../ferritecad-fixtures/tests/support/combine_model.rs"]
pub mod model;
#[path = "../../ferritecad-fixtures/tests/support/path_model.rs"]
pub mod path_model;

use ferritecad_document::*;
use ferritecad_eval::{CacheOutcome, rebuild_cached, rebuild_cold};
use ferritecad_fixtures::datum_planes::{circle, sweep_face};
use ferritecad_kernel::{
    GeometryKernel, Measurement, NamingInput, OperationContext, SubShapeKind as Kind,
};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Result, Transform, Vec3};
use model::{base, block, id};
use std::{f64::consts::PI, path::Path};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn plane(placement: Transform) -> EditChange {
    EditChange::AddDatumPlane {
        object: id(50),
        name: None,
        plane: DatumPlane::Fixed { placement },
    }
}

fn split(body: ObjectId, plane: DatumReference, side: SplitSide) -> EditChange {
    EditChange::AddFeature {
        object: id(51),
        body,
        name: Some("Parting".into()),
        feature: FeatureAddition::SplitBody { plane, side },
    }
}

fn xy(z: f64) -> Result<Transform> {
    Transform::from_translation(Vec3::new(0., 0., z)?)
}

fn datum() -> DatumReference {
    DatumReference::Plane { object: id(50) }
}
fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-7 * expected.abs().max(1.),
        "{actual} vs {expected}"
    );
}

fn parts(path: &Path, case: &str) -> Result<(Document, ObjectId, ObjectId, f64, f64)> {
    if case == "tube" {
        use path_model as m;
        let mut section = circle(m::id(11), [0., 0.], 4.)?;
        section
            .curves
            .extend(circle(m::id(11), [0., 0.], 3.)?.curves);
        for (i, c) in section.curves.iter_mut().enumerate() {
            c.id = m::curve(i + 1);
        }
        let mut d = m::base(
            path,
            section,
            m::polyline(&[[0., 0.], [0., 10.]]),
            Transform::IDENTITY,
        )?;
        d.write_changes(&[m::sweep(SolidOperation::NewBody, false)])?;
        return Ok((d, m::id(2), m::id(7), 70. * PI, 7. * PI));
    }
    if case == "loft" {
        let mut d = Document::create(path)?;
        for (n, z, size) in [(30, 0., 20.), (10, 10., 10.)] {
            let mut section = loft::square(n, size)?;
            section.curves.extend(loft::square(n, size - 4.)?.curves);
            d.write_changes(&loft::section(n, z, Transform::IDENTITY, section)?)?;
        }
        d.write_changes(&[loft::loft(&[30, 10], true, SolidOperation::NewBody)])?;
        // The difference of the two squared widths is linear in Z.
        return Ok((d, loft::id(2), loft::id(7), 1040., 104.));
    }
    let mut d = base(path)?;
    d.write_changes(&block(10, 0., 10., 10.)?)?;
    let (feature, volume, area) = match case {
        "hole" => {
            let mut s = circle(id(1), [0., 0.], 1.)?;
            s.curves[0].geometry = SketchGeometry::Point {
                at: Point2::new(5., 5.)?,
            };
            s.curves[0].id = path_model::curve(10);
            d.write_changes(&[EditChange::AddSketch {
                object: id(5),
                name: None,
                sketch: s,
            }])?;
            (
                FeatureAddition::Hole {
                    sketch: id(5),
                    diameter: Expression::constant(2.)?,
                    reversed: true,
                    extent: HoleExtent::ThroughAll,
                    head: HoleHead::Simple,
                },
                1000. - 10. * PI,
                100. - PI,
            )
        }
        "shell" => (
            FeatureAddition::Shell {
                faces: vec![],
                direction: ShellDirection::Inward,
                thickness_mm: Expression::constant(1.)?,
            },
            488.,
            36.,
        ),
        _ => return Ok((d, id(10), id(12), 1000., 100.)),
    };
    d.write_changes(&[EditChange::AddFeature {
        object: id(13),
        name: None,
        body: id(10),
        feature,
    }])?;
    Ok((d, id(10), id(13), volume, area))
}

#[test]
fn cut_areas_volume_and_ancestry_agree_after_reopening_and_cache_hits() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let mut table = measurement::header();
    for case in ["box", "edge", "hole", "shell", "tube", "loft"] {
        let path = dir.path().join(format!("{case}.fcad"));
        let (mut d, body, previous, volume, area) = parts(&path, case)?;
        let (frame, area) = if case == "edge" {
            let a = std::f64::consts::FRAC_1_SQRT_2;
            (
                Transform::from_rows([[a, 0., a, 0.], [a, 0., -a, 0.], [0., 1., 0., 0.]])?,
                area * 2_f64.sqrt(),
            )
        } else {
            (xy(5.)?, area)
        };
        d.write_changes(&[plane(frame), split(body, datum(), SplitSide::Both)])?;
        d.close()?;
        let d = Document::open_read_only(&path)?;
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        assert!(b.all_built(), "{case}: {:?}", b.report());
        let h = b.shape(id(51)).expect("parts");
        assert_eq!(k.solid_count(h)?, 2, "{case}");
        assert!(k.is_valid(h)?);
        close(k.shape_stats(h)?.1, volume);
        close(k.shape_stats(b.shape(previous).expect("whole"))?.1, volume);
        let names = &b.topology().features[&id(51)];
        let history = k.naming_history(h)?;
        let mut caps = std::collections::BTreeMap::new();
        for (input, _, out) in history.relations {
            if let NamingInput::Cap { end } = input {
                let f = out.expect("cap");
                let Measurement::Face { area: actual, .. } = k.measure(h, Some(f))? else {
                    unreachable!()
                };
                close(actual, area);
                let name = names.entities[&f];
                assert_eq!(b.topology().producer(&name.digest), Some(id(51)));
                assert!(caps.insert(end, name).is_none());
            }
        }
        assert_eq!(caps.len(), 2);
        assert_ne!(caps[&true], caps[&false]);
        assert_eq!(names.ambiguous().count(), 0, "{case}");
        if case == "box" {
            let old = &b.topology().features[&previous];
            let mut inherited = 0;
            let mut divided = 0;
            for face in old.topology.entities(Kind::Face) {
                let n = old.entities[&face];
                let family = names.ancestry[&n].len();
                if family == 1 {
                    assert!(names.bindings.contains_key(&n));
                    inherited += 1;
                } else {
                    assert_eq!(family, 2);
                    assert!(!names.bindings.contains_key(&n));
                    divided += 1;
                }
            }
            assert_eq!((inherited, divided), (2, 4));
        }
        let row = measurement::row(case, &b, &mut k, id(51))?;
        table.push_str(&row);
        table.push('\n');
        b.release_all(&mut k);
        let mut cache = CacheStore::open(
            dir.path().join(format!("{case}-cache")),
            d.meta().document_id,
            k.identity().id(),
            k.identity().version(),
        )?;
        for outcome in [CacheOutcome::Miss, CacheOutcome::Hit] {
            let (b, events) = rebuild_cached(&d, &mut k, &mut cache, &ctx)?;
            assert!(b.all_built(), "{case} {:?}", b.report());
            assert!(
                events
                    .iter()
                    .any(|e| e.feature == id(51) && e.outcome == outcome),
                "{case} {events:?}"
            );
            let current = measurement::row(case, &b, &mut k, id(51))?;
            assert_eq!(
                current.split('\t').skip(8).collect::<Vec<_>>(),
                row.split('\t').skip(8).collect::<Vec<_>>()
            );
            close(k.shape_stats(b.shape(id(51)).expect("warm"))?.1, volume);
            b.release_all(&mut k);
        }
    }
    if let Some(root) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(Path::new(&root).join("split-body.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}

#[test]
fn a_face_selects_an_infinite_plane_and_each_side_keeps_the_right_part() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut d = base(&tmp.path().join("face.fcad"))?;
    d.write_changes(&block(10, 0., 10., 10.)?)?;
    d.write_changes(&block(20, 25., 2., 3.)?)?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    let face = sweep_face(&b, &mut k, id(22), NamingInput::Cap { end: true })?;
    b.release_all(&mut k);
    let plane = DatumReference::Model {
        result: id(22),
        entity: face,
    };
    d.write_changes(&[split(id(10), plane, SplitSide::Positive)])?;
    let mut cache = CacheStore::open(
        tmp.path().join("cache"),
        d.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    let mut total = 0.;
    for (side, zmin, zmax) in [
        (SplitSide::Positive, 3., 10.),
        (SplitSide::Negative, 0., 3.),
    ] {
        if side == SplitSide::Negative {
            d.write_changes(&[EditChange::SetSplit {
                object: id(51),
                plane,
                side,
            }])?;
        }
        let (b, _) = rebuild_cached(&d, &mut k, &mut cache, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        let h = b.shape(id(51)).expect("part");
        let [lo, hi] = k.projected_bounds(h, Vec3::Z)?;
        assert!((lo - zmin).abs() <= 1e-7, "{lo} vs {zmin}");
        assert!((hi - zmax).abs() <= 1e-7, "{hi} vs {zmax}");
        let v = k.shape_stats(h)?.1;
        close(v, 100. * (zmax - zmin));
        total += v;
        b.release_all(&mut k);
    }
    close(total, 1000.);
    d.write_changes(&[EditChange::SetRollback {
        object: id(10),
        feature: Some(id(12)),
    }])?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    close(k.shape_stats(b.shape(id(10)).expect("whole"))?.1, 1000.);
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn touching_a_face_or_an_edge_and_missing_do_not_create_a_cut() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let a = std::f64::consts::FRAC_1_SQRT_2;
    let edge = Transform::from_rows([[a, 0., a, 0.], [-a, 0., a, 0.], [0., -1., 0., 0.]])?;
    let mut k = OcctKernel::new()?;
    for (i, frame) in [xy(10.)?, edge, xy(25.)?].into_iter().enumerate() {
        let mut d = base(&dir.path().join(format!("touch-{i}.fcad")))?;
        d.write_changes(&block(10, 0., 10., 10.)?)?;
        d.write_changes(&[plane(frame), split(id(10), datum(), SplitSide::Both)])?;
        let b = rebuild_cold(&d, &mut k, &OperationContext::default())?;
        let r = b.report();
        assert_eq!(r.failed.len(), 1);
        assert_eq!(r.failed[0].id, id(51));
        assert_eq!(
            r.failed[0].message,
            "invalid input: splitting a body: the plane does not cut through the body"
        );
        close(
            k.shape_stats(b.shape(id(10)).expect("prior result"))?.1,
            1000.,
        );
        b.release_all(&mut k);
    }
    Ok(())
}
