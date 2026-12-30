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
        ("round", 0, 60., 2.),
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
