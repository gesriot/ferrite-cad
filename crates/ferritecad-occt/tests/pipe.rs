// SPDX-License-Identifier: MIT
#[allow(dead_code)]
#[path = "../../ferritecad-fixtures/tests/support/path_model.rs"]
mod path_model;
use ferritecad_document::*;
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_kernel::{GeometryKernel, OperationContext, SubShapeKind as Kind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Point3, Result, Transform, Vec3};
use path_model::{curve, id};
use std::f64::consts::PI;

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn mm(x: f64) -> Expression {
    Expression::constant(x).expect("finite length")
}
fn station(i: usize, p: [f64; 3]) -> PathPoint {
    PathPoint {
        id: curve(i + 20),
        anchor: None,
        xyz: p.map(mm),
        radius: None,
    }
}
fn path(xyz: &[[f64; 3]], radius: f64, closed: bool) -> SpacePath {
    SpacePath::Points {
        points: xyz
            .iter()
            .enumerate()
            .map(|(i, p)| station(i, *p))
            .collect(),
        radius: mm(radius),
        closed,
    }
}
fn round(wall: f64) -> PipeSection {
    PipeSection::Round {
        diameter: mm(4.),
        thickness: mm(wall),
    }
}
fn add(path: SpacePath, section: PipeSection) -> EditChange {
    EditChange::AddBody {
        object: id(2),
        name: None,
        feature_object: id(7),
        feature_name: Some("Pipe".into()),
        feature: FeatureAddition::Pipe {
            section,
            path,
            operation: SolidOperation::NewBody,
        },
    }
}
fn build(k: &mut OcctKernel, change: EditChange) -> Result<RebuildResult> {
    let tmp = tempfile::tempdir()?;
    let mut doc = Document::create(tmp.path().join("tube.fcad"))?;
    doc.write_changes(&[change])?;
    rebuild_cold(&doc, k, &OperationContext::default())
}
fn verify(k: &mut OcctKernel, b: &RebuildResult, volume: f64, faces: usize) -> Result<()> {
    assert!(b.all_built(), "{:?}", b.report());
    let shape = b.shape(id(7)).expect("Pipe");
    let (count, actual) = k.shape_stats(shape)?;
    assert_eq!(count as usize, faces);
    assert!(
        (actual - volume).abs() < 1e-6 * volume,
        "{actual} against {volume}"
    );
    let names = &b.topology().features[&id(7)];
    for face in names.topology.entities(Kind::Face) {
        assert_eq!(names.bindings[&names.entities[&face]].len(), 1);
    }
    Ok(())
}

#[test]
fn open_closed_tight_and_extreme_bends() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    for wall in [0., 0.5] {
        let area = PI * if wall == 0. { 4. } else { 1.75 };
        let sides = if wall == 0. { 1 } else { 2 };
        for angle in [0.1_f64, 90., 179.] {
            let t = angle.to_radians();
            let l = 1000.;
            let b = build(
                &mut k,
                add(
                    path(
                        &[[-l, 0., 0.], [0.; 3], [l * t.cos(), l * t.sin(), 0.]],
                        5.,
                        false,
                    ),
                    round(wall),
                ),
            )?;
            verify(
                &mut k,
                &b,
                area * (2. * l - 10. * (t / 2.).tan() + 5. * t),
                3 * sides + 2,
            )?;
            b.release_all(&mut k);
        }
        let b = build(
            &mut k,
            add(
                path(
                    &[[0.; 3], [20., 0., 0.], [20., 10., 0.], [20., 10., 20.]],
                    5.,
                    false,
                ),
                round(wall),
            ),
        )?;
        verify(&mut k, &b, area * (30. + 5. * PI), 4 * sides + 2)?;
        b.release_all(&mut k);
        let b = build(
            &mut k,
            add(
                path(
                    &[[0.; 3], [30., 0., 0.], [30., 30., 0.], [0., 30., 0.]],
                    5.,
                    true,
                ),
                round(wall),
            ),
        )?;
        verify(&mut k, &b, area * (80. + 10. * PI), 8 * sides)?;
        b.release_all(&mut k);
        // The transported normal frame returns rotated at the seam.
        let b = build(
            &mut k,
            add(
                path(
                    &[[0.; 3], [40., 0., 0.], [40., 40., 0.], [5., 50., 15.]],
                    10.,
                    true,
                ),
                round(wall),
            ),
        )?;
        verify(&mut k, &b, area * 152.0150190480945, 8 * sides)?;
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn random_space_paths() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let mut seed = 102423_u64;
    let mut rnd = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 11) as f64 / ((1u64 << 53) as f64)
    };
    for i in 0..300 {
        let n = i % 10 + 3;
        let rot = Transform::from_rotation(Vec3::new(rnd(), rnd(), rnd())?, rnd() * 2. * PI)?;
        let tr = rot.then(&Transform::from_translation(Vec3::new(
            200. * rnd(),
            200. * rnd(),
            200. * rnd(),
        )?)?)?;
        let mut pts = vec![];
        let mut length = 0.;
        let r = 3. + rnd() * 5.;
        let mut last: Option<Vec3> = None;
        let mut p = Point3::ORIGIN;
        for j in 0..n {
            if j > 0 {
                let v = Vec3::new(30. + rnd() * 30., 50. * rnd() - 25., 50. * rnd() - 25.)?;
                length += v.length();
                if let Some(u) = last {
                    let theta = u.dot(v.normalized()?).clamp(-1., 1.).acos();
                    length += r * (theta - 2. * (theta * 0.5).tan());
                }
                last = Some(v.normalized()?);
                p = Point3::new(p.x + v.x, p.y + v.y, p.z + v.z)?;
            }
            let q = tr.apply_to_point(p)?;
            pts.push([q.x, q.y, q.z]);
        }
        for wall in [0., 0.5] {
            let b = build(&mut k, add(path(&pts, r, false), round(wall)))?;
            let area = if wall == 0. { 4. } else { 1.75 };
            let walls = if wall == 0. { 1 } else { 2 };
            verify(&mut k, &b, PI * area * length, (2 * n - 3) * walls + 2)?;
            // The extreme sections along the monotone direction are the end disks.
            let axis = rot.apply_to_vector(Vec3::X)?;
            let extent = |a: [f64; 3], b: [f64; 3]| -> Result<f64> {
                let t = Vec3::new(a[0] - b[0], a[1] - b[1], a[2] - b[2])?.normalized()?;
                Ok(2. * axis.cross(t)?.length())
            };
            let origin = tr.apply_to_point(Point3::ORIGIN)?;
            let base = axis.dot(Vec3::new(origin.x, origin.y, origin.z)?);
            let bounds = k.projected_bounds(b.shape(id(7)).expect("pipe"), axis)?;
            let expected = [
                base - extent(pts[0], pts[1])?,
                base + p.x + extent(pts[n - 2], pts[n - 1])?,
            ];
            for (actual, want) in bounds.into_iter().zip(expected) {
                assert!(
                    (actual - want).abs() < 1e-6,
                    "case {i} bounds {actual} vs {want}"
                );
            }
            b.release_all(&mut k);
        }
    }
    Ok(())
}

#[test]
fn paths_straddling_contact() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    for i in 0..100 {
        for sign in [-1., 1.] {
            let h = 4. + sign * (i + 1) as f64 * 1e-5;
            let points = [
                [-30., 0., 0.],
                [30., 0., 0.],
                [30., 40., 0.],
                [0., 40., h],
                [0., -30., h],
            ];
            let b = build(&mut k, add(path(&points, 5., false), round(0.)))?;
            assert_eq!(b.all_built(), sign > 0., "{h}, {:?}", b.report());
            if sign < 0. {
                assert!(format!("{:?}", b.report()).contains("pipe touches itself"));
            }
            b.release_all(&mut k);
        }
    }
    Ok(())
}

#[test]
fn spatial_sweep_and_cache() -> Result<()> {
    if !native() {
        return Ok(());
    }
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    let mut k = OcctKernel::new()?;
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("pipe.fcad");
    let mut doc = path_model::base(
        &file,
        path_model::square(0.)?,
        path_model::bend(4.),
        Transform::IDENTITY,
    )?;
    let route = path(
        &[[0.; 3], [0., 0., 30.], [30., 0., 30.], [30., 30., 30.]],
        5.,
        false,
    );
    doc.write_changes(&[add(route, PipeSection::Sketch { profile: id(10) })])?;
    doc.close()?;
    let doc = Document::open(&file)?;
    let mut cache = CacheStore::open(
        tmp.path().join("cache.sqlite"),
        doc.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    let ctx = OperationContext::default();
    let cold = rebuild_cold(&doc, &mut k, &ctx)?;
    verify(&mut k, &cold, 4. * (70. + 5. * PI), 22)?;
    let fresh = bits(&cold, &mut k)?;
    for outcome in [CacheOutcome::Miss, CacheOutcome::Hit] {
        let (b, events) = rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
        assert!(
            events
                .iter()
                .any(|e| e.feature == id(7) && e.outcome == outcome),
            "{events:?}"
        );
        assert_eq!(
            cold.pipe_axis(id(7)).expect("cold").length().to_bits(),
            b.pipe_axis(id(7)).expect("cached").length().to_bits()
        );
        assert!(
            cold.topology().features[&id(7)]
                .bindings
                .keys()
                .eq(b.topology().features[&id(7)].bindings.keys())
        );
        verify(&mut k, &b, 4. * (70. + 5. * PI), 22)?;
        assert!(
            bits(&b, &mut k)? == fresh,
            "{outcome:?} changed volume or mesh bits"
        );
        b.release_all(&mut k);
    }
    cold.release_all(&mut k);
    Ok(())
}

fn feature(n: usize, feature: FeatureAddition) -> EditChange {
    EditChange::AddFeature {
        object: id(n),
        body: id(2),
        name: None,
        feature,
    }
}

#[test]
fn inserting_a_station_keeps_unaffected_faces_and_fillet() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let tmp = tempfile::tempdir()?;
    let mut doc = Document::create(tmp.path().join("pipe.fcad"))?;
    let mut route = path(
        &[[0.; 3], [40., 0., 0.], [40., 40., 0.], [40., 40., 40.]],
        6.,
        false,
    );
    doc.write_changes(&[add(route.clone(), round(0.))])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let names = &b.topology().features[&id(7)];
    let old: Vec<_> = names
        .topology
        .entities(Kind::Face)
        .map(|f| names.entities[&f])
        .collect();
    let rim = names
        .topology
        .entities(Kind::Edge)
        .find(|e| {
            k.analytic_edge(*e)
                .is_ok_and(|d| d.circle.is_some_and(|c| c.center.z > 39.))
        })
        .expect("last rim");
    let edge = EntityReference::new(ReferenceMeaning {
        producer: id(7),
        kind: EntityKind::Edge,
        selection: Selection::One,
        digest: names.entities[&rim].digest,
    });
    b.release_all(&mut k);
    doc.write_changes(&[feature(
        8,
        FeatureAddition::Fillet {
            edges: vec![edge],
            radius_mm: mm(0.4),
            variable: None,
        },
    )])?;
    let SpacePath::Points { points, .. } = &mut route else {
        unreachable!()
    };
    points.insert(2, station(9, [50., 20., 0.]));
    doc.write_changes(&[EditChange::SetPipe {
        object: id(7),
        section: round(0.),
        path: route,
    }])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let names = &b.topology().features[&id(7)];
    assert_eq!(
        old.iter()
            .filter(|n| names.bindings.contains_key(n))
            .count(),
        old.len() - 1
    );
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn drilled_and_patterned_pipe_and_boolean_tools() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let tmp = tempfile::tempdir()?;
    let mut doc = Document::create(tmp.path().join("tube.fcad"))?;
    doc.write_changes(&[
        add(
            path(&[[0.; 3], [50., 0., 0.], [50., 40., 0.]], 5., false),
            round(0.5),
        ),
        EditChange::AddDatumPlane {
            object: id(11),
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::from_translation(Vec3::new(0., 0., 3.)?)?,
            },
        },
        path_model::sketch(
            10,
            Sketch {
                plane: id(11),
                constraints: vec![],
                curves: vec![SketchCurve {
                    id: curve(1),
                    construction: false,
                    projection: None,
                    geometry: SketchGeometry::Point {
                        at: Point2::new(10., 0.)?,
                    },
                }],
            },
        ),
        feature(
            8,
            FeatureAddition::Hole {
                sketch: id(10),
                diameter: mm(1.),
                reversed: false,
                extent: HoleExtent::ThroughAll,
                head: HoleHead::Simple,
            },
        ),
        feature(
            9,
            FeatureAddition::Pattern {
                source: PatternSource::Body,
                transform: PatternTransform::Linear {
                    direction: PatternDirection::Vector {
                        x: 0.,
                        y: 0.,
                        z: 1.,
                    },
                    count: mm(3.),
                    spacing_mm: mm(20.),
                    reversed: false,
                    second: None,
                },
            },
        ),
        feature(
            12,
            FeatureAddition::Pipe {
                path: path(&[[20., 0., -5.], [20., 0., 45.]], 4., false),
                section: round(0.),
                operation: SolidOperation::Add,
            },
        ),
        feature(
            13,
            FeatureAddition::Pipe {
                path: path(&[[30., 0., -5.], [30., 0., 45.]], 4., false),
                section: PipeSection::Round {
                    diameter: mm(1.),
                    thickness: mm(0.),
                },
                operation: SolidOperation::Cut,
            },
        ),
    ])?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let mut volume = |i| k.shape_stats(b.shape(id(i)).expect("built")).map(|x| x.1);
    assert!(volume(7)? > volume(8)?);
    assert!((volume(9)? - 3. * volume(8)?).abs() < 1e-5);
    assert!(volume(12)? > volume(9)? && volume(13)? < volume(12)?);
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn tangent_edges_and_anchored_stations() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let tmp = tempfile::tempdir()?;
    let mut doc = path_model::base(
        &tmp.path().join("b.fcad"),
        path_model::square(0.)?,
        path_model::bend(10.),
        Transform::IDENTITY,
    )?;
    doc.write_changes(&[path_model::sweep(SolidOperation::NewBody, false)])?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let names = &b.topology().features[&id(7)];
    let source = |h, kind| DatumReference::Model {
        result: id(7),
        entity: EntityReference::new(ReferenceMeaning {
            kind,
            selection: Selection::One,
            producer: id(7),
            digest: names.entities[&h].digest,
        }),
    };
    let arc = names
        .topology
        .entities(Kind::Edge)
        .find(|h| k.analytic_edge(*h).is_ok_and(|d| d.circle.is_some()))
        .expect("arc");
    let seed = source(arc, EntityKind::Edge);
    let vertex = source(k.analytic_edge(arc)?.ends[0], EntityKind::Vertex);
    b.release_all(&mut k);
    let mut points = vec![
        station(0, [0.; 3]),
        station(1, [0., 0., 40.]),
        station(2, [30., 30., 80.]),
    ];
    points[0].anchor = Some(seed);
    points[1].anchor = Some(vertex);
    points[2].anchor = Some(DatumReference::Point {
        sketch: id(10),
        point: SketchPointRef::new(curve(0), SketchPointSelector::Start),
    });
    let new = |n, path| EditChange::AddBody {
        object: id(n + 1),
        name: None,
        feature_object: id(n),
        feature_name: None,
        feature: FeatureAddition::Pipe {
            section: round(0.),
            path,
            operation: SolidOperation::NewBody,
        },
    };
    doc.write_changes(&[
        new(
            40,
            SpacePath::Edges {
                seed,
                reversed: false,
            },
        ),
        new(
            50,
            SpacePath::Points {
                points,
                radius: mm(5.),
                closed: false,
            },
        ),
    ])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    assert_eq!(
        b.pipe_axis(id(40)).expect("tangent neighbours").runs.len(),
        3
    );
    assert_eq!(b.pipe_axis(id(50)).expect("anchors").runs.len(), 3);
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn pipe_parameters_and_bitwise_cache() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let tmp = tempfile::tempdir()?;
    let mut doc = Document::create(tmp.path().join("parameters.fcad"))?;
    let mut route = path(
        &[[0.; 3], [0., 0., 40.], [40., 0., 40.], [40., 40., 40.]],
        6.,
        false,
    );
    let SpacePath::Points { points, .. } = &mut route else {
        unreachable!()
    };
    points[1].radius = Some(mm(7.));
    let point = points[1].id;
    doc.write_changes(&[
        EditChange::AddParameter {
            object: id(9),
            name: "width".into(),
            dimension: ferritecad_types::Dimension::Length,
            expression: "4 mm".into(),
        },
        add(route, round(0.5)),
    ])?;
    use ExpressionSlot::*;
    let changes = [
        (PipeDiameter, "width"),
        (PipeThickness, "width / 8"),
        (BendRadius, "width * 2"),
        (PointRadius { point }, "width * 3"),
        (PointX { point }, "width - width"),
        (PointY { point }, "width - width"),
        (PointZ { point }, "width * 10"),
    ]
    .map(|(slot, e)| EditChange::SetExpression {
        object: id(7),
        slot,
        expression: Expression::new(e, 0.).expect("formula"),
    });
    doc.write_changes(&changes)?;
    let mut cache = CacheStore::open(
        tmp.path().join("cache.sqlite"),
        doc.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    let cold = rebuild_cold(&doc, &mut k, &ctx)?;
    let length = 80. + 10. * PI;
    verify(&mut k, &cold, 1.75 * PI * length, 12)?;
    let fresh = bits(&cold, &mut k)?;
    for result in [
        ferritecad_eval::CacheOutcome::Miss,
        ferritecad_eval::CacheOutcome::Hit,
    ] {
        let (b, events) = ferritecad_eval::rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
        assert!(
            events
                .iter()
                .any(|e| e.feature == id(7) && e.outcome == result)
        );
        assert!(
            bits(&b, &mut k)? == fresh,
            "{result:?} changed pipe volume or mesh bits"
        );
        assert_eq!(
            b.pipe_axis(id(7)).expect("cached").length().to_bits(),
            cold.pipe_axis(id(7)).expect("cold").length().to_bits()
        );
        assert!(
            cold.topology().features[&id(7)]
                .bindings
                .keys()
                .eq(b.topology().features[&id(7)].bindings.keys())
        );
        b.release_all(&mut k);
    }
    cold.release_all(&mut k);
    Ok(())
}

fn bits(b: &RebuildResult, k: &mut OcctKernel) -> Result<(u64, Vec<u32>, Vec<u32>)> {
    let shape = b.shape(id(7)).expect("pipe");
    let volume = k.shape_stats(shape)?.1.to_bits();
    let mesh = k.tessellate(shape, &Default::default(), &OperationContext::default())?;
    let floats = mesh
        .positions
        .into_iter()
        .chain(mesh.normals)
        .map(f32::to_bits)
        .collect::<Vec<_>>();
    Ok((volume, mesh.indices, floats))
}

#[test]
fn refusal_identifies_the_bad_station() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    for (p, r, reason) in [
        ([10., 0., 0.], 4., "coincide"),
        ([0.; 3], 4., "reverse direction"),
        ([10., 10., 0.], 12., "do not fit"),
        ([10., 10., 0.], 1., "bend radius"),
    ] {
        let b = build(
            &mut k,
            add(path(&[[0.; 3], [10., 0., 0.], p], r, false), round(0.)),
        )?;
        let report = format!("{:?}", b.report());
        assert!(
            report.contains("Vertex") && report.contains(reason),
            "{report}"
        );
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn circular_edge_creates_a_ring() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let tmp = tempfile::tempdir()?;
    let mut doc = Document::create(tmp.path().join("tube.fcad"))?;
    let ctx = OperationContext::default();
    doc.write_changes(&[add(
        path(&[[0.; 3], [0., 0., 10.]], 5., false),
        PipeSection::Round {
            diameter: mm(20.),
            thickness: mm(0.),
        },
    )])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let names = &b.topology().features[&id(7)];
    let rim = names
        .topology
        .entities(Kind::Edge)
        .find(|h| k.analytic_edge(*h).is_ok_and(|d| d.circle.is_some()))
        .expect("rim");
    let seed = DatumReference::Model {
        result: id(7),
        entity: EntityReference::new(ReferenceMeaning {
            producer: id(7),
            kind: EntityKind::Edge,
            selection: Selection::One,
            digest: names.entities[&rim].digest,
        }),
    };
    b.release_all(&mut k);
    doc.write_changes(&[EditChange::AddBody {
        object: id(3),
        name: None,
        feature_object: id(8),
        feature_name: None,
        feature: FeatureAddition::Pipe {
            path: SpacePath::Edges {
                seed,
                reversed: false,
            },
            section: round(0.5),
            operation: SolidOperation::NewBody,
        },
    }])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let (count, v) = k.shape_stats(b.shape(id(8)).expect("ring"))?;
    assert_eq!(count, 2);
    assert!((v - 1.75 * PI * 20. * PI).abs() < 1e-6);
    b.release_all(&mut k);
    Ok(())
}
