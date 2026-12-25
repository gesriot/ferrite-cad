// SPDX-License-Identifier: MIT
use super::*;
use DatumReference as R;
use ferritecad_fixtures::result_sets::{extrusion, rectangle};
use ferritecad_kernel::{SketchPlane, SubShapeHandle};
use ferritecad_types::{Dimension, Point3, Result, Transform};
use projection_model::{base, body, cid, depth, id, link};
use std::f64::consts::PI;

fn add(n: usize, plane: DatumPlane) -> EditChange {
    EditChange::AddDatumPlane {
        object: id(n),
        name: Some(format!("Guide {n}")),
        plane,
    }
}

fn source(n: usize) -> R {
    R::Plane { object: id(n) }
}

fn frame(b: &RebuildResult, n: usize) -> SketchPlane {
    b.plane(id(n)).expect("constructed plane")
}

fn position(p: Point3, expected: [f64; 3]) {
    for (a, b) in [p.x, p.y, p.z].into_iter().zip(expected) {
        assert!((a - b).abs() <= 1e-9, "{a} != {b}");
    }
}

fn direction(v: Vec3, expected: Vec3) {
    assert!(
        v.dot(expected) > 0. && v.cross(expected).expect("unit vectors").length() <= 1e-12,
        "{v:?} != {expected:?}"
    );
}

fn block(dir: &tempfile::TempDir) -> Result<Document> {
    let mut doc = base(&dir.path().join("plate.fcad"))?;
    doc.write_changes(&body(
        10,
        rectangle(id(1), [0., 0.], [60., 40.])?,
        extrusion(id(11), SolidOperation::NewBody, 10.)?,
    ))?;
    Ok(doc)
}

fn reference(b: &RebuildResult, h: SubShapeHandle) -> R {
    let Projection { result, entity } = link(b, 12, h);
    R::Model { result, entity }
}

fn top(b: &RebuildResult, k: &mut OcctKernel) -> Result<R> {
    let result = id(12);
    Ok(R::Model {
        result,
        entity: sweep_face(b, k, result, NamingInput::Cap { end: true })?,
    })
}

fn vertex(b: &RebuildResult, k: &mut OcctKernel, xyz: [f64; 3]) -> SubShapeHandle {
    b.topology().features[&id(12)]
        .topology
        .entities(SubShapeKind::Vertex)
        .find(|h| {
            let p = k.vertex_point(*h).expect("box vertex");
            [p.x, p.y, p.z] == xyz
        })
        .expect("box vertex")
}

fn edge(b: &RebuildResult, k: &mut OcctKernel, a: SubShapeHandle, c: SubShapeHandle) -> R {
    let h = b.topology().features[&id(12)]
        .topology
        .entities(SubShapeKind::Edge)
        .find(|h| {
            let ends = k.analytic_edge(*h).expect("box edge").ends;
            ends == [a, c] || ends == [c, a]
        })
        .expect("box edge");
    reference(b, h)
}

fn signed_edge(b: &RebuildResult, k: &mut OcctKernel) -> (R, f64) {
    let a = vertex(b, k, [0., 0., 10.]);
    let c = vertex(b, k, [60., 0., 10.]);
    let names = &b.topology().features[&id(12)].entities;
    (
        edge(b, k, a, c),
        if names[&a] < names[&c] { 1. } else { -1. },
    )
}

fn check_angle(f: SketchPlane, degrees: f64, s: f64, height: f64) -> Result<()> {
    let a = degrees.to_radians();
    position(f.origin(), [if s > 0. { 0. } else { 60. }, 0., height]);
    direction(f.x_axis(), Vec3::new(s, 0., 0.)?);
    direction(f.normal(), Vec3::new(0., -s * a.sin(), a.cos())?);
    Ok(())
}

#[test]
fn named_axis_tracks_the_angle_parameter_without_flipping() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut d = block(&root)?;
    let mut k = OcctKernel::new()?;
    let b = build(&d, &mut k);
    let (line, s) = signed_edge(&b, &mut k);
    let base = top(&b, &mut k)?;
    b.release_all(&mut k);
    d.write_changes(&[
        EditChange::AddParameter {
            object: id(20),
            name: "tilt".into(),
            dimension: Dimension::Angle,
            expression: "0 deg".into(),
        },
        add(
            21,
            DatumPlane::Angle {
                base,
                line,
                angle: Expression::new("tilt", 0.)?,
            },
        ),
    ])?;
    for degrees in (0..=180).chain([-45]) {
        d.write_changes(&[EditChange::SetParameter {
            object: id(20),
            expression: format!("{degrees} deg"),
        }])?;
        let b = build(&d, &mut k);
        check_angle(frame(&b, 21), f64::from(degrees), s, 10.)?;
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn both_ends_of_every_box_edge_follow_vertex_names() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut d = block(&root)?;
    let mut k = OcctKernel::new()?;
    let b = build(&d, &mut k);
    let names = &b.topology().features[&id(12)];
    let mut expected = Vec::new();
    let mut changes = Vec::new();
    for h in names.topology.entities(SubShapeKind::Edge) {
        let mut ends = k.analytic_edge(h)?.ends;
        ends.sort_by_key(|h| names.entities[h]);
        let [p, q] = ends.map(|h| k.vertex_point(h).expect("end vertex"));
        let n = Vec3::new(q.x - p.x, q.y - p.y, q.z - p.z)?.normalized()?;
        for (end, at) in [(DatumEnd::Start, p), (DatumEnd::End, q)] {
            let i = 30 + expected.len();
            changes.push(add(
                i,
                DatumPlane::Normal {
                    curve: reference(&b, h),
                    end,
                },
            ));
            expected.push((i, at, n));
        }
    }
    assert_eq!(expected.len(), 24);
    b.release_all(&mut k);
    d.write_changes(&changes)?;
    let b = build(&d, &mut k);
    for (i, p, n) in expected {
        let f = frame(&b, i);
        position(f.origin(), [p.x, p.y, p.z]);
        direction(f.normal(), n);
    }
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn three_vertices_and_plane_bisectors_follow_the_box() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut d = block(&root)?;
    let mut k = OcctKernel::new()?;
    let b = build(&d, &mut k);
    let points = [[0., 0., 10.], [60., 0., 10.], [0., 40., 10.]]
        .map(|p| reference(&b, vertex(&b, &mut k, p)));
    let face = top(&b, &mut k)?;
    let underside = R::Model {
        result: id(12),
        entity: sweep_face(&b, &mut k, id(12), NamingInput::Cap { end: false })?,
    };
    b.release_all(&mut k);
    d.write_changes(&[
        add(
            20,
            DatumPlane::Points {
                points: Box::new(points),
            },
        ),
        add(
            21,
            DatumPlane::Midplane {
                first: face,
                second: underside,
            },
        ),
        add(
            22,
            DatumPlane::Angle {
                base: source(20),
                line: R::Curve {
                    sketch: id(11),
                    curve: cid(1000),
                },
                angle: number(PI / 3.),
            },
        ),
        add(
            23,
            DatumPlane::Midplane {
                first: source(20),
                second: source(22),
            },
        ),
        EditChange::SetDatumPlane {
            object: id(22),
            plane: DatumPlane::Angle {
                base: source(1),
                line: R::Curve {
                    sketch: id(11),
                    curve: cid(1000),
                },
                angle: number(PI / 3.),
            },
        },
    ])?;
    for z in [10., 30., 1000.] {
        d.write_changes(&[depth(12, z)?])?;
        let b = build(&d, &mut k);
        for (i, h) in [(20, z), (21, z / 2.)] {
            position(frame(&b, i).origin(), [0., 0., h]);
            direction(frame(&b, i).normal(), Vec3::Z);
            direction(frame(&b, i).x_axis(), Vec3::X);
        }
        let f = frame(&b, 23);
        direction(f.normal(), Vec3::new(0., -0.5, 3f64.sqrt() / 2.)?);
        position(f.origin(), [0., z / (4. * 3f64.sqrt()), 0.75 * z]);
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn inclined_pocket_keeps_its_names_and_matches_the_oblique_cylinder() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut d = block(&root)?;
    let mut k = OcctKernel::new()?;
    let b = build(&d, &mut k);
    let (line, s) = signed_edge(&b, &mut k);
    let base = top(&b, &mut k)?;
    b.release_all(&mut k);
    let mut sketch = circle(id(21), [30., 4. * s], 1.)?;
    sketch.curves[0].id = cid(900);
    d.write_changes(&[
        add(
            20,
            DatumPlane::Angle {
                base,
                line,
                angle: number(PI / 6.),
            },
        ),
        add(
            21,
            DatumPlane::Offset {
                from: id(20),
                distance_mm: number(4.),
            },
        ),
        EditChange::AddSketch {
            object: id(22),
            name: None,
            sketch,
        },
        EditChange::AddFeature {
            object: id(23),
            body: id(10),
            name: None,
            feature: FeatureAddition::Extrude {
                profile: id(22),
                regions: vec![],
                end_condition: EndCondition::Blind {
                    distance: number(8.),
                },
                reversed: true,
                operation: SolidOperation::Cut,
            },
        },
    ])?;
    let mut table = measurement::header();
    let mut previous = None;
    for z in [10., 15.] {
        d.write_changes(&[depth(12, z)?])?;
        let opened = Document::open(root.path().join("plate.fcad"))?;
        let b = build(&opened, &mut k);
        check_angle(frame(&b, 20), 30., s, z)?;
        assert_eq!(
            b.sketch_presentation(id(22)).expect("circle").plane(),
            frame(&b, 21)
        );
        let volume = k.shape_stats(b.shape(id(23)).expect("cut"))?.1;
        let removed = PI * (4. - 4. * s * (PI / 6.).tan());
        near(volume, 60. * 40. * z - removed);
        if let Some(old) = previous.replace(names(&b)) {
            assert_eq!(names(&b), old);
        }
        assert_eq!(b.topology().features[&id(23)].ambiguous().count(), 0);
        table.push_str(&measurement::row(
            &format!("pocket-{z}"),
            &b,
            &mut k,
            id(23),
        )?);
        table.push('\n');
        warm(&opened, &mut k, &b, root.path());
        b.release_all(&mut k);
    }
    if let Some(root) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        std::fs::write(std::path::Path::new(&root).join("datum-planes.tsv"), table)?;
    }
    Ok(())
}

fn curve(sketch: usize, n: usize) -> R {
    R::Curve {
        sketch: id(sketch),
        curve: cid(n),
    }
}
fn end(n: usize, at: SketchPointSelector) -> SketchPointRef {
    SketchPointRef { curve: cid(n), at }
}
fn path(geometry: SketchGeometry, constraints: Vec<SketchConstraint>) -> EditChange {
    EditChange::AddSketch {
        object: id(20),
        name: None,
        sketch: Sketch {
            plane: id(1),
            curves: vec![SketchCurve {
                id: cid(200),
                projection: None,
                geometry,
                construction: false,
            }],
            constraints,
        },
    }
}

#[test]
fn a_hundred_normal_sections_sweep_from_the_solved_path_end() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let mut rows = measurement::header();
    let mut seed = 430u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(seed) / f64::from(u32::MAX)
    };
    for i in 0..100 {
        let tmp = tempfile::tempdir()?;
        let mut d = base(&tmp.path().join("rail.fcad"))?;
        let a = random() * 2. * PI;
        let (sin, cos) = a.sin_cos();
        let len = 10. + random() * 900.;
        let start = Point2::new(5., 2.)?;
        let to = Point2::new(start.x + cos * len, start.y + sin * len)?;
        let mut seed = to;
        let mut constraints = Vec::new();
        if i % 2 == 1 && ferritecad_eval::solver_available() {
            seed.x += 0.5;
            seed.y -= 0.25;
            for (at, p, j) in [
                (SketchPointSelector::Start, start, 1),
                (SketchPointSelector::End, to, 2),
            ] {
                constraints.push(SketchConstraint {
                    id: cid(210 + j),
                    rule: SketchConstraintRule::Fixed {
                        point: end(200, at),
                        x: number(p.x),
                        y: number(p.y),
                    },
                });
            }
        }
        let mut sketch = circle(id(21), [0., 0.], 1.)?;
        sketch.curves[0].id = cid(300);
        d.write_changes(&[
            path(SketchGeometry::Line { start, end: seed }, constraints),
            add(
                21,
                DatumPlane::Normal {
                    curve: curve(20, 200),
                    end: DatumEnd::End,
                },
            ),
            EditChange::AddSketch {
                object: id(30),
                name: None,
                sketch,
            },
            EditChange::AddBody {
                object: id(40),
                feature_object: id(41),
                name: None,
                feature_name: None,
                feature: FeatureAddition::Sweep {
                    profile: id(30),
                    path: id(20),
                    reversed: false,
                    operation: SolidOperation::NewBody,
                },
            },
        ])?;
        let b = build(&d, &mut k);
        let f = frame(&b, 21);
        position(f.origin(), [to.x, to.y, 0.]);
        direction(f.normal(), Vec3::new(cos, sin, 0.)?);
        direction(f.x_axis(), Vec3::new(-sin, cos, 0.)?);
        near(k.shape_stats(b.shape(id(41)).expect("sweep"))?.1, PI * len);
        assert_eq!(b.topology().features[&id(41)].ambiguous().count(), 0);
        rows.push_str(&measurement::row(
            &format!("normal-{i}"),
            &b,
            &mut k,
            id(41),
        )?);
        rows.push('\n');
        b.release_all(&mut k);
    }
    if let Some(root) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        std::fs::write(
            std::path::Path::new(&root).join("normal-sections.tsv"),
            rows,
        )?;
    }
    Ok(())
}

#[test]
fn arc_points_and_tangents_keep_the_stored_sweep_sense() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let mut d = base(&tmp.path().join("arc.fcad"))?;
    use SketchPointSelector::{Center, End, Start};
    d.write_changes(&[
        path(
            SketchGeometry::Arc {
                center: Point2::new(3., 5.)?,
                radius: 10.,
                start_angle: PI / 2.,
                end_angle: 0.,
            },
            vec![],
        ),
        add(
            21,
            DatumPlane::Normal {
                curve: curve(20, 200),
                end: DatumEnd::Start,
            },
        ),
        add(
            22,
            DatumPlane::Normal {
                curve: curve(20, 200),
                end: DatumEnd::End,
            },
        ),
        add(
            23,
            DatumPlane::Points {
                points: Box::new([Center, End, Start].map(|at| R::Point {
                    sketch: id(20),
                    point: end(200, at),
                })),
            },
        ),
    ])?;
    let b = build(&d, &mut k);
    position(frame(&b, 21).origin(), [3., 15., 0.]);
    position(frame(&b, 22).origin(), [13., 5., 0.]);
    direction(frame(&b, 21).normal(), Vec3::X);
    direction(frame(&b, 22).normal(), Vec3::new(0., -1., 0.)?);
    direction(frame(&b, 23).normal(), Vec3::Z);
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn combined_edge_and_projected_line_use_the_same_original_producer() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut d = block(&tmp)?;
    let mut k = OcctKernel::new()?;
    let b = build(&d, &mut k);
    let (R::Model { entity, .. }, s) = signed_edge(&b, &mut k) else {
        unreachable!()
    };
    b.release_all(&mut k);
    assert_eq!(entity.meaning.producer, id(12));
    d.write_changes(&projection_model::block(30, 54., 10., 7.)?)?;
    let result = id(13);
    d.write_changes(&[
        projection_model::combine(10, &[30], SolidOperation::Add),
        projection_model::sketch(41, 1),
        projection_model::add(
            41,
            500,
            Projection { result, entity },
            SketchGeometry::Line {
                start: Point2::new(0., 0.)?,
                end: Point2::new(0., 2.)?,
            },
            true,
        ),
        add(
            42,
            DatumPlane::Normal {
                curve: R::Model { result, entity },
                end: DatumEnd::Start,
            },
        ),
        add(
            43,
            DatumPlane::Normal {
                curve: curve(41, 500),
                end: DatumEnd::Start,
            },
        ),
    ])?;
    let b = build(&d, &mut k);
    let x = if s > 0. { 0. } else { 60. };
    for (n, z) in [(42, 10.), (43, 0.)] {
        position(frame(&b, n).origin(), [x, 0., z]);
        direction(frame(&b, n).normal(), Vec3::new(s, 0., 0.)?);
    }
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn a_split_edge_cannot_pick_a_piece_by_traversal_order() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut d = block(&tmp)?;
    let mut k = OcctKernel::new()?;
    let b = build(&d, &mut k);
    let (R::Model { entity, .. }, _) = signed_edge(&b, &mut k) else {
        unreachable!()
    };
    b.release_all(&mut k);
    d.write_changes(&[
        add(
            30,
            DatumPlane::Offset {
                from: id(1),
                distance_mm: number(7.),
            },
        ),
        EditChange::AddSketch {
            object: id(31),
            name: None,
            sketch: rectangle(id(30), [7., -1.], [13., 41.])?,
        },
        EditChange::AddFeature {
            object: id(13),
            body: id(10),
            name: Some("Cross".into()),
            feature: extrusion(id(31), SolidOperation::Cut, 7.)?,
        },
        add(
            41,
            DatumPlane::Normal {
                curve: R::Model {
                    result: id(13),
                    entity,
                },
                end: DatumEnd::Start,
            },
        ),
    ])?;
    let b = rebuild_cold(&d, &mut k, &OperationContext::default())?;
    let failed = b.report().failed;
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].id, id(41));
    assert_eq!(
        failed[0].message,
        "invalid input: the selected edge split into 2 pieces – replace the reference"
    );
    assert!(b.plane(id(41)).is_none());
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn use_the_fitted_spline_tangent_and_refuse_a_closed_spline_without_ends() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    for closed in [false, true] {
        let mut d = base(&tmp.path().join(format!("spline-{closed}.fcad")))?;
        let points = [[0., 0.], [5., 5.], [10., 0.]]
            .into_iter()
            .enumerate()
            .map(|(i, [x, y])| SplinePoint {
                id: cid(600 + i),
                at: Point2::new(x, y).expect("spline point"),
            })
            .collect();
        d.write_changes(&[
            path(SketchGeometry::Spline { points, closed }, vec![]),
            add(
                21,
                DatumPlane::Normal {
                    curve: curve(20, 200),
                    end: DatumEnd::End,
                },
            ),
        ])?;
        let b = rebuild_cold(&d, &mut k, &OperationContext::default())?;
        if closed {
            let failed = b.report().failed;
            assert_eq!(failed.len(), 1);
            assert_eq!(failed[0].id, id(21));
            assert_eq!(
                failed[0].message,
                "invalid input: a closed spline has no endpoint tangent"
            );
        } else {
            let f = frame(&b, 21);
            position(f.origin(), [10., 0., 0.]);
            // Natural cubic through three equidistant samples: final slope -3/2.
            direction(f.normal(), Vec3::new(2., -3., 0.)?.normalized()?);
        }
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn line_offset_and_point_separation_use_opposite_sides_of_linear_tolerance() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let eps = ctx.tolerance().linear();
    for factor in [0.99, 1., 1.01] {
        let mut d = base(&tmp.path().join(format!("gap-{factor}.fcad")))?;
        let distance = factor * eps;
        let points = [[0., 0.], [5., 0.], [2., distance]];
        let curves = points
            .into_iter()
            .enumerate()
            .map(|(i, [x, y])| SketchCurve {
                id: cid(300 + i),
                construction: true,
                projection: None,
                geometry: SketchGeometry::Point {
                    at: Point2::new(x, y).expect("point"),
                },
            })
            .collect();
        d.write_changes(&[
            path(
                SketchGeometry::Line {
                    start: Point2::new(0., 0.)?,
                    end: Point2::new(2., 0.)?,
                },
                vec![],
            ),
            add(
                21,
                DatumPlane::Offset {
                    from: id(1),
                    distance_mm: number(distance),
                },
            ),
            EditChange::AddSketch {
                object: id(30),
                name: None,
                sketch: Sketch {
                    plane: id(1),
                    curves,
                    constraints: vec![],
                },
            },
        ])?;
        let b = build(&d, &mut k);
        let angle = DatumPlane::Angle {
            base: source(21),
            line: curve(20, 200),
            angle: number(0.),
        };
        let points = DatumPlane::Points {
            points: Box::new([300, 301, 302].map(|i| R::Point {
                sketch: id(30),
                point: end(i, SketchPointSelector::At),
            })),
        };
        assert_eq!(
            b.evaluate_plane(id(40), &angle, &mut k, &ctx).is_ok(),
            factor <= 1.
        );
        assert_eq!(
            b.evaluate_plane(id(41), &points, &mut k, &ctx).is_ok(),
            factor > 1.
        );
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn rounding_neither_flips_a_right_angle_bisector_nor_refuses_a_short_axis() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    for i in 0..24 {
        let root = tempfile::tempdir()?;
        let turn = Transform::from_rotation(Vec3::X, 0.21 + 0.37 * f64::from(i))?
            .then(&Transform::from_rotation(Vec3::Z, 0.43 * f64::from(i))?)?
            .then(&Transform::from_translation(Vec3::new(
                -876.543, 789.12, 654.321,
            )?)?)?;
        let mut d = base(&root.path().join("turned.fcad"))?;
        d.write_changes(&[add(2, DatumPlane::Fixed { placement: turn })])?;
        // The sides along Y are only 0.012 mm long.
        d.write_changes(&body(
            10,
            rectangle(id(2), [3.3, 4.7], [23.4, 4.712])?,
            extrusion(id(11), SolidOperation::NewBody, 7.1)?,
        ))?;
        let b = build(&d, &mut k);
        let cap = top(&b, &mut k)?;
        let ends = [23.4, 3.3].map(|x| {
            let [p, q] = [4.7, 4.712].map(|y| {
                let p = turn
                    .apply_to_point(Point3::new(x, y, 7.1).expect("corner"))
                    .expect("corner");
                b.topology().features[&id(12)]
                    .topology
                    .entities(SubShapeKind::Vertex)
                    .find(|h| {
                        let v = k.vertex_point(*h).expect("vertex");
                        (v.x - p.x).hypot(v.y - p.y).hypot(v.z - p.z) < 1e-6
                    })
                    .expect("corner")
            });
            edge(&b, &mut k, p, q)
        });
        b.release_all(&mut k);
        let side = |curve: usize| R::Curve {
            sketch: id(11),
            curve: cid(1000 + curve),
        };
        // Two planes through the sides of the sketch stand at right angles.
        let upright = |line| DatumPlane::Angle {
            base: source(2),
            line,
            angle: number(PI / 2.),
        };
        d.write_changes(&[
            add(20, upright(side(0))),
            add(21, upright(side(1))),
            add(
                22,
                DatumPlane::Midplane {
                    first: source(20),
                    second: source(21),
                },
            ),
            add(
                23,
                DatumPlane::Angle {
                    base: cap,
                    line: ends[0],
                    angle: number(0.3),
                },
            ),
            add(
                24,
                DatumPlane::Angle {
                    base: cap,
                    line: ends[1],
                    angle: number(0.3),
                },
            ),
        ])?;
        let b = build(&d, &mut k);
        let [u, v] = [20, 21].map(|n| frame(&b, n).normal());
        direction(
            frame(&b, 22).normal(),
            Vec3::new(u.x + v.x, u.y + v.y, u.z + v.z)?.normalized()?,
        );
        b.release_all(&mut k);
    }
    Ok(())
}
