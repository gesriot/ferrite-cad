// SPDX-License-Identifier: MIT
#[path = "support/direct.rs"]
pub mod direct;
#[path = "support/measurement.rs"]
mod measurement;
use direct::{
    stock::{id, number},
    *,
};
use ferritecad_document::*;
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_kernel::{OperationContext, SubShapeKind as Kind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Result, StableEntityId};
use std::{collections::BTreeSet, f64::consts::PI, fmt::Write, path::Path};

fn names(b: &RebuildResult, at: ObjectId) -> BTreeSet<ferritecad_types::ContentHash> {
    let f = &b.topology().features[&at];
    f.topology
        .entities(Kind::Face)
        .map(|h| f.entities[&h].digest)
        .collect()
}

fn plane(
    b: &RebuildResult,
    k: &mut OcctKernel,
    at: ObjectId,
    axis: usize,
    value: f64,
) -> EntityReference {
    let h = b.topology().features[&at]
        .topology
        .entities(Kind::Face)
        .find(|f| {
            k.face_plane(*f)
                .is_ok_and(|(p, n, _)| n[axis].abs() > 0.99999 && (p[axis] - value).abs() < 1e-7)
        })
        .expect("fixture plane");
    reference(b, at, h)
}

fn offset(faces: Vec<EntityReference>, d: f64) -> EditChange {
    append(
        20,
        FeatureAddition::MoveFaces {
            faces,
            distance_mm: number(d),
        },
    )
}

#[test]
fn signed_offsets_preserve_face_identity_and_extend_only_to_the_intersection() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut table = measurement::header();
    for (case, source, d, expected) in [
        ("up", "plate", 2., 28800.),
        ("down", "plate", -2., 19200.),
        ("both", "plate", 2., 62. * 40. * 12.),
        ("far", "plate", 2., 28800.),
        ("rotated", "plate", 2., 28800.),
        (
            "slope",
            "plate",
            2.,
            40. * 10. * (59. + 2. * 1.04_f64.sqrt()),
        ),
        ("deepen", "pocket", -2., 23000.),
        ("perforated", "through", 2., (2400. - 9. * PI) * 12.),
        ("shrink", "through", 1., 24000. - 4. * PI * 10.),
        ("widen", "through", -1., 24000. - 16. * PI * 10.),
        ("transverse", "round", 2., (2400. - 4. + PI) * 12.),
    ] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("part.fcad");
        let mut k = OcctKernel::new()?;
        let (mut doc, mut at) = part(&path, &mut k, source)?;
        let b = build(&doc, &mut k)?;
        let top = plane(&b, &mut k, at, 2, 10.);
        let side = plane(&b, &mut k, at, 0, 60.);
        let mut faces = match case {
            "deepen" => vec![plane(&b, &mut k, at, 2, 7.)],
            "shrink" | "widen" => detail(&b, at),
            "both" => vec![side, top],
            "slope" => vec![side],
            _ => vec![top],
        };
        b.release_all(&mut k);
        let prefix = match case {
            "far" => Some(FeatureAddition::MoveBody {
                motion: Motion::Translate {
                    x: number(0.),
                    y: number(0.),
                    z: number(900.),
                },
            }),
            "rotated" => Some(FeatureAddition::MoveBody {
                motion: Motion::Rotate {
                    axis: DatumReference::Curve {
                        sketch: id(4),
                        curve: StableEntityId::from_bytes(id(50).to_bytes())?,
                    },
                    angle: number(0.7),
                },
            }),
            "slope" => Some(FeatureAddition::Draft {
                plane: id(1),
                reversed: false,
                faces: vec![side],
                angle: number(0.2_f64.atan()),
            }),
            _ => None,
        };
        if let Some(feature) = prefix {
            doc.write_changes(&[append(12, feature)])?;
            at = id(12);
            let b = build(&doc, &mut k)?;
            let h = b.topology().features[&at]
                .topology
                .entities(Kind::Face)
                .find(|f| {
                    k.face_plane(*f).is_ok_and(|(_, n, _)| {
                        if case == "slope" {
                            n[0] > 0.95
                        } else {
                            n[2] > 0.75
                        }
                    })
                })
                .expect("transformed wall");
            faces = vec![reference(&b, at, h)];
            b.release_all(&mut k);
        }
        doc.write_changes(&[offset(faces, d)])?;
        doc.close()?;
        let doc = Document::open_read_only(&path)?;
        let b = build(&doc, &mut k)?;
        let shape = b.shape(id(20)).expect("moved");
        assert!(k.is_valid(shape)?);
        let v = k.shape_stats(shape)?.1;
        assert!(
            (v - expected).abs() < 1e-7,
            "{case} {v} expected {expected}"
        );
        assert_eq!(names(&b, id(20)), names(&b, at), "{case}");
        assert_eq!(b.topology().features[&id(20)].ambiguous().count(), 0);
        writeln!(table, "{}", measurement::row(case, &b, &mut k, id(20))?).expect("table");
        b.release_all(&mut k);
    }
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(Path::new(&dir).join("move-faces.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}

#[test]
fn touching_or_crossing_the_opposite_wall_is_never_an_offset() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for (source, axis, x, d) in [
        ("plate", 2, 10., -10.),
        ("plate", 2, 10., -11.),
        ("pocket", 2, 7., -7.),
        ("pocket", 2, 7., -8.),
        ("round", 0, 60., -58.),
        ("round", 0, 60., -59.),
    ] {
        let dir = tempfile::tempdir()?;
        let mut k = OcctKernel::new()?;
        let (mut doc, at) = part(&dir.path().join("refusal.fcad"), &mut k, source)?;
        let b = build(&doc, &mut k)?;
        let face = plane(&b, &mut k, at, axis, x);
        b.release_all(&mut k);
        doc.write_changes(&[offset(vec![face], d)])?;
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        assert!(b.shape(id(20)).is_none(), "{source} {d}");
        assert_eq!(b.report().failed[0].kind, "kernel");
        assert_eq!(b.report().failed[0].id, id(20));
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn a_spline_intersection_is_refused_before_rebuilding_its_3d_curve() -> Result<()> {
    use ferritecad_kernel::{GeometryKernel, MoveFacesRequest};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let (mut doc, at) = part(&dir.path().join("spline.fcad"), &mut k, "plate")?;
    let curve = StableEntityId::from_bytes(id(50).to_bytes())?;
    let points = [(0., 0.), (20., -3.), (40., -4.), (60., 0.)].map(|(x, y)| SplinePoint {
        id: StableEntityId::new(),
        at: Point2 { x, y },
    });
    doc.write_changes(&[
        EditChange::RemoveCurve {
            sketch: id(4),
            curve,
        },
        EditChange::AddCurve {
            sketch: id(4),
            curve: SketchCurve {
                id: curve,
                projection: None,
                construction: false,
                geometry: SketchGeometry::Spline {
                    points: points.to_vec(),
                    closed: false,
                },
            },
        },
    ])?;
    let b = build(&doc, &mut k)?;
    let cap = b.topology().features[&at]
        .topology
        .entities(Kind::Face)
        .find(|f| k.face_plane(*f).is_ok_and(|(_, n, _)| n[2] > 0.99))
        .expect("top");
    let target = b.shape(at).expect("plate");
    let request = MoveFacesRequest {
        target,
        faces: &[cap],
        distance_mm: 1.,
        face_name: &|_| Some("Spline".into()),
    };
    let error = k
        .move_faces(&request, &OperationContext::default())
        .expect_err("unsafe trim");
    assert_eq!(
        error.to_string(),
        concat!(
            "geometry kernel failure: cannot move past Spline: ",
            "cannot safely rebuild a spline intersection"
        )
    );
    assert!(k.is_valid(target)?);
    b.release_all(&mut k);
    Ok(())
}

fn round_edges(
    doc: &mut Document,
    k: &mut OcctKernel,
    at: ObjectId,
    n: usize,
    positions: &[([usize; 2], [f64; 2])],
    r: f64,
) -> Result<ObjectId> {
    let b = build(doc, k)?;
    let edges = positions
        .iter()
        .map(|(axes, p)| edge_at(&b, k, at, *axes, *p))
        .collect();
    b.release_all(k);
    doc.write_changes(&[append(
        n,
        FeatureAddition::Fillet {
            edges,
            radius_mm: number(r),
            variable: None,
        },
    )])?;
    Ok(id(n))
}

fn blended(path: &Path, k: &mut OcctKernel, case: &str) -> Result<(Document, ObjectId)> {
    if case == "rim" {
        return part(path, k, "chain");
    }
    if case == "round" {
        return part(path, k, "round");
    }
    let (mut doc, at) = part(path, k, if case == "pocket" { "pocket" } else { "plate" })?;
    let corner = ([0, 1], [60., 0.]);
    let other = ([0, 1], [60., 40.]);
    let end = match case {
        "three" => round_edges(
            &mut doc,
            k,
            at,
            11,
            &[corner, ([0, 2], [60., 10.]), ([1, 2], [0., 10.])],
            2.,
        )?,
        "mixed" => {
            let one = round_edges(&mut doc, k, at, 11, &[corner], 1.)?;
            round_edges(&mut doc, k, one, 12, &[other], 3.)?
        }
        "pocket" => round_edges(&mut doc, k, at, 11, &[([0, 2], [40., 7.])], 2.)?,
        "inclined" => {
            // The stationary support has y = 30 + x/6. Its angle, and
            // hence the section removed by the round, stay constant.
            let p = Point2::new(0., 30.)?;
            doc.write_changes(&[
                EditChange::SetCurveGeometry {
                    sketch: id(4),
                    curve: StableEntityId::from_bytes(id(52).to_bytes())?,
                    geometry: SketchGeometry::Line {
                        start: Point2::new(60., 40.)?,
                        end: p,
                    },
                },
                EditChange::SetCurveGeometry {
                    sketch: id(4),
                    curve: StableEntityId::from_bytes(id(53).to_bytes())?,
                    geometry: SketchGeometry::Line {
                        start: p,
                        end: Point2::new(0., 0.)?,
                    },
                },
            ])?;
            round_edges(&mut doc, k, at, 11, &[other], 2.)?
        }
        _ => unreachable!(),
    };
    Ok((doc, end))
}

fn radii(b: &RebuildResult, k: &mut OcctKernel, at: ObjectId) -> Vec<f64> {
    let mut rr: Vec<_> = b.topology().features[&at]
        .topology
        .entities(Kind::Face)
        .filter_map(|f| match k.face_surface(f).expect("support") {
            ferritecad_kernel::FaceSurface::Cylinder { radius } => Some(radius),
            _ => None,
        })
        .collect();
    rr.sort_by(f64::total_cmp);
    rr
}

#[test]
fn a_round_follows_the_moved_plane_at_the_same_radius_on_the_same_supports() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut table = measurement::header();
    for case in ["round", "rim", "three", "mixed", "pocket", "inclined"] {
        for d in [2., -2.] {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("blend.fcad");
            let mut k = OcctKernel::new()?;
            let (mut doc, at) = blended(&path, &mut k, case)?;
            let b = build(&doc, &mut k)?;
            let (axis, x, delta) = match case {
                "rim" => (2, 10., 2400. * d),
                "three" => (0, 60., (400. - 4. + PI) * d),
                "pocket" => (0, 40., 30. * d),
                "inclined" => (0, 60., (40. * d + d * d / 12.) * 10.),
                _ => (0, 60., 400. * d),
            };
            let wall = plane(&b, &mut k, at, axis, x);
            let old = k.shape_stats(b.shape(at).expect("rounded"))?.1;
            let before = radii(&b, &mut k, at);
            let fixed = plane(&b, &mut k, at, 1, 0.);
            b.release_all(&mut k);
            doc.write_changes(&[offset(vec![wall], d)])?;
            doc.close()?;
            let doc = Document::open_read_only(&path)?;
            let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
            assert!(b.all_built(), "{case} {d} {:?}", b.report());
            let shape = b.shape(id(20)).expect("moved");
            assert!(k.is_valid(shape)?);
            let v = k.shape_stats(shape)?.1;
            assert!(
                (v - old - delta).abs() <= 1e-7 * delta.abs(),
                "{case} {d} delta {} expected {delta}",
                v - old
            );
            if case == "round" {
                assert!((v - old - 400. * d).abs() < 1e-7);
                assert_eq!(before, vec![2.]);
            }
            assert_eq!(names(&b, id(20)), names(&b, at), "{case}");
            assert_eq!(plane(&b, &mut k, id(20), 1, 0.).meaning, fixed.meaning);
            let after = radii(&b, &mut k, id(20));
            assert_eq!(before.len(), after.len());
            assert!(!before.is_empty());
            for (p, q) in before.into_iter().zip(after) {
                assert!((p - q).abs() <= 1e-7)
            }
            assert_eq!(b.topology().features[&id(20)].ambiguous().count(), 0);
            let label = format!("{case}-{d}");
            writeln!(table, "{}", measurement::row(&label, &b, &mut k, id(20))?).expect("table");
            b.release_all(&mut k);
        }
    }
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(Path::new(&dir).join("move-blended-faces.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}

#[test]
fn a_variable_round_cannot_be_replaced_by_a_constant_one() -> Result<()> {
    use ferritecad_kernel::GeometryKernel;
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("variable.fcad");
    let mut k = OcctKernel::new()?;
    let (mut doc, at) = part(&path, &mut k, "plate")?;
    let b = build(&doc, &mut k)?;
    let edge = edge_at(&b, &mut k, at, [0, 1], [60., 0.]);
    let f = &b.topology().features[&at];
    let h = f
        .topology
        .entities(Kind::Vertex)
        .find(|v| {
            k.vertex_point(*v)
                .is_ok_and(|p| (p.x - 60.).abs() < 1e-7 && p.y.abs() < 1e-7 && p.z.abs() < 1e-7)
        })
        .expect("base vertex");
    let start = EntityReference::new(ReferenceMeaning {
        producer: at,
        digest: f.entities[&h].digest,
        kind: EntityKind::Vertex,
        selection: Selection::One,
    });
    b.release_all(&mut k);
    doc.write_changes(&[append(
        10,
        FeatureAddition::Fillet {
            edges: vec![edge],
            radius_mm: number(1.),
            variable: Some(VariableFillet {
                start,
                end_radius_mm: number(2.),
            }),
        },
    )])?;
    let b = build(&doc, &mut k)?;
    let wall = plane(&b, &mut k, id(10), 0, 60.);
    b.release_all(&mut k);
    doc.write_changes(&[offset(vec![wall], 2.)])?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(b.shape(id(20)).is_none());
    let failure = &b.report().failed[0];
    assert_eq!(failure.id, id(20));
    assert_eq!(
        failure.message,
        concat!(
            "geometry kernel failure: cannot move past Face of Fillet from Edge of ",
            "Extrude · Line 1 and Line 2: cannot safely rebuild a spline intersection"
        )
    );
    b.release_all(&mut k);
    Ok(())
}
