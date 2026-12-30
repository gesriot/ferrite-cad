// SPDX-License-Identifier: MIT
//! Drag document points through the same translation used by a rebuild.
use ferritecad_document::{
    Point2, Sketch, SketchConstraint, SketchConstraintRule as Rule, SketchCurve, SketchGeometry,
    SketchPointRef, SketchPointSelector,
};
use ferritecad_eval::{SketchDrag, solve_sketch};
use ferritecad_types::{ObjectId, StableEntityId};
use std::time::Instant;

fn point(x: f64, y: f64) -> Point2 {
    Point2::new(x, y).expect("finite fixture coordinates")
}

fn rectangles(count: usize) -> Sketch {
    let mut s = Sketch {
        plane: ObjectId::new(),
        curves: vec![],
        constraints: vec![],
    };
    for i in 0..count {
        let x = 20. * i as f64;
        let corners = [
            point(x, 0.),
            point(x + 10., 0.),
            point(x + 10., 5.),
            point(x, 5.),
        ];
        let sides = corners.map(|_| StableEntityId::new());
        for side in 0..4 {
            let id = sides[side];
            let next = (side + 1) % 4;
            s.curves.push(SketchCurve {
                projection: None,
                id,
                construction: false,
                geometry: SketchGeometry::Line {
                    start: corners[side],
                    end: corners[next],
                },
            });
            let a = SketchPointRef::new(id, SketchPointSelector::Start);
            let b = SketchPointRef::new(id, SketchPointSelector::End);
            let next_start = SketchPointRef::new(sides[next], SketchPointSelector::Start);
            let alignment = if side % 2 == 0 {
                Rule::Horizontal { a, b }
            } else {
                Rule::Vertical { a, b }
            };
            for rule in [
                alignment,
                Rule::Coincident {
                    a: b,
                    b: next_start,
                },
            ] {
                s.constraints.push(SketchConstraint {
                    id: StableEntityId::new(),
                    rule,
                });
            }
        }
    }
    s
}

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_eval::solver_available(), "PlaneGCS")])
}

fn ends(curve: &SketchCurve) -> [Point2; 2] {
    let SketchGeometry::Line { start, end } = curve.geometry else {
        unreachable!()
    };
    [start, end]
}

fn near(a: Point2, b: Point2, limit: f64) {
    assert!(
        (a.x - b.x).abs() <= limit && (a.y - b.y).abs() <= limit,
        "{a:?} and {b:?}"
    );
}

#[test]
fn dragging_a_rectangle_corner_keeps_every_side_connected_and_stable_on_rebuild() {
    if !native() {
        return;
    }
    let s = rectangles(1);
    let id = ObjectId::new();
    let p = SketchPointRef::new(s.curves[0].id, SketchPointSelector::Start);
    let mut drag = SketchDrag::begin(s, id, p).expect("start the gesture");
    for target in [point(2., 3.), point(-4., -1.)] {
        let shown = drag.move_to(target).expect("solved sample");
        near(ends(&shown.curves[0])[0], target, 1e-6);
        let (rebuilt, _) = solve_sketch(&shown, id)
            .expect("solve shown drawing")
            .expect("eight rules");
        for side in 0..4 {
            let [a, b] = ends(&shown.curves[side]);
            let (v, w) = if side % 2 == 0 {
                (a.y, b.y)
            } else {
                (a.x, b.x)
            };
            assert!((v - w).abs() <= 1e-9);
            near(b, ends(&shown.curves[(side + 1) % 4])[0], 1e-9);
            for (before, after) in [a, b].into_iter().zip(ends(&rebuilt.curves[side])) {
                near(before, after, 1e-9);
            }
        }
    }
}

#[test]
fn dragging_without_the_solver_reports_the_same_missing_component_as_rebuild() {
    if ferritecad_eval::solver_available() {
        return;
    }
    let s = rectangles(1);
    let id = ObjectId::new();
    let p = SketchPointRef::new(s.curves[0].id, SketchPointSelector::Start);
    let expected = solve_sketch(&s, id).expect_err("missing solver");
    let actual = SketchDrag::begin(s, id, p).expect_err("missing solver");
    assert_eq!(actual.to_string(), expected.to_string());
}

#[test]
fn measure_one_hundred_drag_samples_on_twelve_rectangles() {
    if !native() {
        return;
    }
    let s = rectangles(12);
    let p = SketchPointRef::new(s.curves[0].id, SketchPointSelector::Start);
    let mut drag = SketchDrag::begin(s, ObjectId::new(), p).expect("start the gesture");
    let mut samples = Vec::new();
    for step in 1..=100 {
        let target = point(f64::from(step) / 100., -f64::from(step) / 50.);
        let start = Instant::now();
        let shown = drag.move_to(target).expect("solved sample");
        samples.push(start.elapsed());
        near(ends(&shown.curves[0])[0], target, 1e-6);
    }
    samples.sort_unstable();
    let median = (samples[49] + samples[50]) / 2;
    eprintln!(
        "100 samples on 48 lines: median {median:?}, maximum {:?}",
        samples[99]
    );
}

#[test]
fn dragging_a_fixed_document_point_keeps_its_coordinates() {
    if !native() {
        return;
    }
    let mut s = rectangles(1);
    let id = ObjectId::new();
    let p = SketchPointRef::new(s.curves[0].id, SketchPointSelector::Start);
    s.constraints.push(SketchConstraint {
        id: StableEntityId::new(),
        rule: Rule::Fixed {
            point: p,
            x: ferritecad_document::Expression::constant(0.).expect("x"),
            y: ferritecad_document::Expression::constant(0.).expect("y"),
        },
    });
    let mut drag = SketchDrag::begin(s, id, p).expect("fixed corner accepts a soft target");
    let shown = drag.move_to(point(14., 3.)).expect("solved fixed corner");
    near(ends(&shown.curves[0])[0], point(0., 0.), 1e-6);
}

fn rounded_loop(n: usize) -> Sketch {
    use SketchPointSelector::{End, Start};
    use ferritecad_document::{Expression, SketchTangency};
    let mut sketch = rectangles(0);
    let at = |angle: f64, r: f64| point(r * angle.cos(), r * angle.sin());
    let contact = |a: Point2, theta: f64| point(a.x + theta.cos(), a.y + theta.sin());
    let step = std::f64::consts::TAU / n as f64;
    let sides: Vec<_> = (0..n).map(|_| StableEntityId::new()).collect();
    for (i, &id) in sides.iter().enumerate() {
        let angle = i as f64 * step;
        let center = at(angle, 300.);
        let prev = at(angle - step, 300.);
        let start_angle = angle - step / 2.;
        let end_angle = angle + step / 2.;
        let curve = StableEntityId::new();
        for (id, geometry) in [
            (
                id,
                SketchGeometry::Line {
                    start: contact(prev, start_angle),
                    end: contact(center, start_angle),
                },
            ),
            (
                curve,
                SketchGeometry::Arc {
                    center,
                    radius: 1.,
                    start_angle,
                    end_angle,
                },
            ),
        ] {
            sketch.curves.push(SketchCurve {
                id,
                geometry,
                construction: false,
                projection: None,
            });
        }
        let joint = |a, b| {
            Rule::Tangent(SketchTangency::Ends {
                a: SketchPointRef::new(a, End),
                b: SketchPointRef::new(b, Start),
            })
        };
        for rule in [
            joint(id, curve),
            joint(curve, sides[(i + 1) % n]),
            Rule::Radius {
                curve,
                radius: Expression::constant(1.).expect("radius"),
            },
        ] {
            sketch.constraints.push(SketchConstraint {
                id: StableEntityId::new(),
                rule,
            });
        }
    }
    sketch
}

#[test]
fn a_round_trip_on_a_dense_contour_reaches_the_handle_then_calls_the_native_solver() {
    if !native() {
        return;
    }
    for count in [43, 83] {
        let sketch = rounded_loop(count);
        let id = sketch.plane;
        let handle = SketchPointRef::new(sketch.curves[0].id, SketchPointSelector::Start);
        let origin = ends(&sketch.curves[0])[0];
        let drag = SketchDrag::begin(sketch, id, handle).expect("start");
        for i in 0..=17 {
            let theta = f64::from(i) * std::f64::consts::TAU / 16.;
            let shift = if i == 17 { 500. } else { 1. };
            let target = point(
                origin.x + shift * theta.cos(),
                origin.y + shift * theta.sin(),
            );
            let shown = drag.preview(target).expect("reachable preview");
            near(ends(&shown.curves[0])[0], target, 1e-6);
            if i % 8 == 0 || i == 17 {
                let before = ferritecad_sketch_solver::native_solves();
                let confirmed = drag
                    .confirm(&shown.curves, target, Default::default())
                    .expect("release");
                assert!(ferritecad_sketch_solver::native_solves() > before);
                for (a, b) in shown.curves.iter().zip(&confirmed.curves) {
                    if let (
                        SketchGeometry::Arc {
                            center: p,
                            radius: r,
                            start_angle: s,
                            end_angle: t,
                        },
                        SketchGeometry::Arc {
                            center: q,
                            radius: z,
                            start_angle: u,
                            end_angle: v,
                        },
                    ) = (&a.geometry, &b.geometry)
                    {
                        near(*p, *q, 1e-6);
                        assert!((r - z).abs() + (s - u).abs() + (t - v).abs() < 1e-6);
                    } else {
                        near(ends(a)[0], ends(b)[0], 1e-6);
                        near(ends(a)[1], ends(b)[1], 1e-6);
                    }
                }
            }
        }
    }
}

#[test]
fn polygon_vertices_and_mirror_pairs_move_beside_a_fillet_loop() {
    if !native() {
        return;
    }
    use SketchPointSelector::{Center, End, Start};
    use ferritecad_document::{Expression, SketchProfile, SketchSegmentRef};
    for n in [43, 83] {
        let mut sketch = rounded_loop(n);
        let ring =
            SketchProfile::polygon(point(10., 10.), point(25., 15.), 7, true).expect("polygon");
        let first = sketch.curves.len();
        sketch.curves.extend(ring.curves);
        sketch.constraints.extend(ring.constraints);
        let axis = StableEntityId::new();
        let left = StableEntityId::new();
        let right = StableEntityId::new();
        let mid = |id| SketchPointRef::new(id, Center);
        for (id, x) in [(left, -40.), (right, 40.)] {
            sketch.curves.push(SketchCurve {
                id,
                construction: false,
                projection: None,
                geometry: SketchGeometry::Circle {
                    center: point(x, 60.),
                    radius: 2.,
                },
            });
        }
        sketch.curves.push(SketchCurve {
            id: axis,
            construction: true,
            projection: None,
            geometry: SketchGeometry::Line {
                start: point(0., 0.),
                end: point(0., 100.),
            },
        });
        for rule in [
            Rule::Symmetric {
                a: mid(left),
                b: mid(right),
                axis: SketchSegmentRef::new(
                    SketchPointRef::new(axis, Start),
                    SketchPointRef::new(axis, End),
                ),
            },
            Rule::Fixed {
                point: SketchPointRef::new(axis, Start),
                x: Expression::constant(0.).expect("x"),
                y: Expression::constant(0.).expect("y"),
            },
            Rule::Fixed {
                point: SketchPointRef::new(axis, End),
                x: Expression::constant(0.).expect("x"),
                y: Expression::constant(100.).expect("y"),
            },
        ] {
            sketch.constraints.push(SketchConstraint {
                id: StableEntityId::new(),
                rule,
            });
        }
        for (handle, target) in [
            (
                SketchPointRef::new(sketch.curves[0].id, Start),
                point(303., 5.),
            ),
            (
                SketchPointRef::new(sketch.curves[first].id, Start),
                point(500., -6.),
            ),
            (mid(left), point(25., 30.)),
        ] {
            let drag = SketchDrag::begin(sketch.clone(), sketch.plane, handle).expect("drag");
            let shown = drag
                .preview(target)
                .expect("all components support preview");
            let confirmed = drag
                .confirm(&shown.curves, target, Default::default())
                .expect("confirm");
            for sample in [&shown, &confirmed] {
                for j in 0..7 {
                    let [a, b] = ends(&sample.curves[first + j]);
                    let [c, d] = ends(&sample.curves[first + (j + 1) % 7]);
                    near(b, c, 1e-6);
                    assert!((b.x - a.x) * (d.y - c.y) > (b.y - a.y) * (d.x - c.x));
                }
                if handle == mid(left) {
                    let SketchGeometry::Circle { center, .. } = sample.curves[first + 9].geometry
                    else {
                        unreachable!()
                    };
                    near(center, point(-25., 30.), 1e-6);
                }
            }
        }
    }
}
