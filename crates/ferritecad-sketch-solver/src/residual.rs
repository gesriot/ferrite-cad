// SPDX-License-Identifier: MIT
//! How far a state is from satisfying the caller's constraints.
//!
//! Measurement, not solving. There is no step, no damping and no Jacobian
//! here: this evaluates the constraints once at one state and reports the
//! largest violation. The product path never substitutes arithmetic of its own
//! for planegcs, and this is not that — it is the check that what planegcs
//! handed back is what the caller asked for.
//!
//! It exists because the native boundary distinguishes a solution that zeroes
//! the error function from one that only minimises it, and the second is what
//! an impossible sketch produces. Believing the status alone would report the
//! 10-10-40 triangle as solved, which is the one failure that turns a solver
//! problem into a wrong drawing.

use crate::Constraint;
use crate::prepared::Prepared;

/// The largest single constraint residual at `state` and `radii`.
///
/// In the units of whichever constraint produced it: lengths for distances,
/// squared quantities for equal-length and perpendicularity. That is why the
/// limit it is judged against is a number and not a tolerance in millimetres.
pub(crate) fn worst(prepared: &Prepared, state: &[f64], radii: &[f64], arcs: &[crate::Arc]) -> f64 {
    let at = |slot: usize| (state[slot], state[slot + 1]);
    let mut worst = 0.0f64;
    let mut note = |value: f64| {
        // max alone ignores a NaN, including one from overflowing differences.
        worst = if value.is_finite() {
            worst.max(value.abs())
        } else {
            f64::INFINITY
        };
    };

    // Reconstruct both endpoints independently of the native equations.
    for arc in arcs {
        let (x, y) = at(prepared.slot_of(arc.center));
        for (point, angle) in [(arc.start, arc.start_angle), (arc.end, arc.end_angle)] {
            let (px, py) = at(prepared.slot_of(point));
            let (sin, cos) = angle.sin_cos();
            let error = (px - x - arc.radius * cos).hypot(py - y - arc.radius * sin);
            if !error.is_finite() {
                return f64::INFINITY;
            }
            note(error);
        }
    }

    // Keep the starting radii alongside the solved ones. The choice of
    // internal or external tangency was made before any point moved.
    let circular = |curve| match curve {
        crate::CircularCurve::Circle(id) => {
            let i = prepared.circle_slot(id);
            let c = prepared.circles()[i];
            (prepared.slot_of(c.center), c.radius, radii[i])
        }
        crate::CircularCurve::Arc(id) => {
            let i = prepared.arc_slot(id);
            let a = prepared.arcs[i];
            (prepared.slot_of(a.center), a.radius, arcs[i].radius)
        }
    };
    let unit = |(a, b)| {
        let (x, y) = delta(state, prepared.slot_of(b), prepared.slot_of(a));
        let length = x.hypot(y);
        (length > crate::MIN_ANGLE_VECTOR && length.is_finite()).then(|| (x / length, y / length))
    };
    for constraint in prepared.caller_constraints() {
        let slot = |point| prepared.slot_of(point);
        match *constraint {
            // Measured against the radius that came back, which is the whole
            // point: planegcs reports "minimised" for a system it could not
            // satisfy, and the number it was asked for is the one thing that
            // would agree with itself no matter what it returned.
            Constraint::ArcRadius { arc, radius } => {
                note(arcs[prepared.arc_slot(arc)].radius - radius);
            }
            Constraint::Radius { circle, radius } => {
                note(radii[prepared.circle_slot(circle)] - radius);
            }
            Constraint::PointOnLine { point, line } => {
                let Some((ux, uy)) = unit(line) else {
                    return f64::INFINITY;
                };
                let (x, y) = delta(state, slot(point), slot(line.0));
                note(x * uy - y * ux);
            }
            Constraint::PointLineDistance {
                point,
                line,
                signed_distance,
            } => {
                let Some((ux, uy)) = unit(line) else {
                    return f64::INFINITY;
                };
                let (x, y) = delta(state, slot(point), slot(line.0));
                let actual = ux * y - uy * x;
                // Even a sub-tolerance distance must stay on the requested side.
                if actual == 0. || actual.is_sign_positive() != signed_distance.is_sign_positive() {
                    return f64::INFINITY;
                }
                note(actual - signed_distance);
            }
            Constraint::PointOnCircle { point, curve } => {
                let (center, _, radius) = circular(curve);
                let (x, y) = delta(state, slot(point), center);
                note(x.hypot(y) - radius);
            }
            Constraint::RadiusDifference {
                a,
                b,
                signed_distance,
            } => {
                let actual = circular(b).2 - circular(a).2;
                if actual == 0. || actual.is_sign_positive() != signed_distance.is_sign_positive() {
                    return f64::INFINITY;
                }
                note(actual - signed_distance);
            }
            Constraint::PointOnEllipse {
                axes: [o, u, v],
                point,
            } => {
                let (x, y) = delta(state, slot(point), slot(o));
                let coord = |p| {
                    let (a, b) = delta(state, slot(p), slot(o));
                    (x * a + y * b) / (a * a + b * b)
                };
                note(coord(u).hypot(coord(v)) - 1.);
            }
            Constraint::TangentEllipse {
                axes: [o, u, v],
                line,
            } => {
                let Some((x, y)) = unit(line) else {
                    return f64::INFINITY;
                };
                let normal = |p| {
                    let (a, b) = delta(state, slot(p), slot(o));
                    x * b - y * a
                };
                let (dx, dy) = delta(&prepared.state, slot(line.1), slot(line.0));
                let (px, py) = delta(&prepared.state, slot(line.0), slot(o));
                note(normal(line.0) - normal(u).hypot(normal(v)).copysign(dx * py - dy * px));
            }
            Constraint::TangentCircles { a, b } => {
                let (i, ra0, ra) = circular(a);
                let (j, rb0, rb) = circular(b);
                let (x, y) = delta(&prepared.state, i, j);
                // Same strict boundary as PlaneGCS, including the equality case.
                let internal = (x * x + y * y).sqrt() < ra0.max(rb0);
                let (x, y) = delta(state, i, j);
                let distance = x.hypot(y);
                if distance == 0. || internal != (distance < ra.max(rb)) {
                    return f64::INFINITY;
                }
                note(distance - if internal { (ra - rb).abs() } else { ra + rb });
            }
            Constraint::TangentLine { line, curve } => {
                let Some((ux, uy)) = unit(line) else {
                    return f64::INFINITY;
                };
                let (center, _, radius) = circular(curve);
                let (x, y) = delta(state, center, slot(line.0));
                note((x * uy - y * ux).abs() - radius);
            }
            Constraint::Joint {
                a,
                b,
                perpendicular,
            } => {
                let (Some((ax, ay)), Some((bx, by))) = (unit(a), unit(b)) else {
                    return f64::INFINITY;
                };
                let (x, y) = delta(state, slot(a.0), slot(b.0));
                note(x.hypot(y));
                note(if perpendicular {
                    ax * bx + ay * by
                } else {
                    ax * by - ay * bx
                });
            }
            Constraint::Symmetric { a, b, axis } => {
                let Some((ux, uy)) = unit(axis) else {
                    return f64::INFINITY;
                };
                let (x, y) = delta(state, slot(a), slot(axis.0));
                let (bx, by) = delta(state, slot(b), slot(axis.0));
                let projection = x * ux + y * uy;
                note((2. * projection * ux - x - bx).hypot(2. * projection * uy - y - by));
            }
            Constraint::Midpoint { point, segment } => {
                let (x, y) = delta(state, slot(segment.0), slot(point));
                let (bx, by) = delta(state, slot(segment.1), slot(point));
                note((x + bx).hypot(y + by) / 2.);
            }
            Constraint::Coincident { a, b } => {
                let ((ax, ay), (bx, by)) = (at(slot(a)), at(slot(b)));
                note(ax - bx);
                note(ay - by);
            }
            Constraint::Fixed { point, x, y } => {
                let (px, py) = at(slot(point));
                note(px - x);
                note(py - y);
            }
            Constraint::Distance { a, b, distance } => {
                let ((ax, ay), (bx, by)) = (at(slot(a)), at(slot(b)));
                let (dx, dy) = (ax - bx, ay - by);
                note((dx * dx + dy * dy).sqrt() - distance);
            }
            Constraint::Horizontal { a, b } => {
                note(at(slot(a)).1 - at(slot(b)).1);
            }
            Constraint::Vertical { a, b } => {
                note(at(slot(a)).0 - at(slot(b)).0);
            }
            Constraint::EqualLength { a, b } => {
                let (ax, ay) = delta(state, slot(a.0), slot(a.1));
                let (bx, by) = delta(state, slot(b.0), slot(b.1));
                note((ax * ax + ay * ay) - (bx * bx + by * by));
            }
            Constraint::Perpendicular { a, b } => {
                let (ax, ay) = delta(state, slot(a.1), slot(a.0));
                let (bx, by) = delta(state, slot(b.1), slot(b.0));
                note(ax * bx + ay * by);
            }
            Constraint::Parallel { a, b } => {
                let (ax, ay) = delta(state, slot(a.1), slot(a.0));
                let (bx, by) = delta(state, slot(b.1), slot(b.0));
                note(ax * by - ay * bx);
            }
            Constraint::DirectedAngle { a, b, angle } => {
                let a = delta(state, slot(a.1), slot(a.0));
                let b = delta(state, slot(b.1), slot(b.0));
                note(directed_angle_error(a, b, angle));
            }
            Constraint::Collinear { a, b } => {
                let ends = |(from, to): (_, _)| (at(slot(from)), at(slot(to)));
                note(collinear_error(ends(a), ends(b)));
            }
        }
    }
    worst
}

fn delta(state: &[f64], from: usize, to: usize) -> (f64, f64) {
    (state[from] - state[to], state[from + 1] - state[to + 1])
}

/// How far the turn from `a` to `b` is from `angle`, in radians, wrapped across
/// `±π` so that `-π` and `+π` — one direction measured from either side — agree.
///
/// Signed on purpose: `atan2(cross, dot)` is the counter-clockwise angle, so
/// `+30°` is `60°` away from a request for `-30°` and `0` is `π` away from `π`.
/// `acos(dot)` could not tell those apart. A vector with no direction is
/// infinitely far: `atan2(0, 0)` is `0`, and without this a collapsed segment
/// would satisfy a `0°` request.
fn directed_angle_error(a: (f64, f64), b: (f64, f64), angle: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    if a.0.hypot(a.1) <= crate::MIN_ANGLE_VECTOR || b.0.hypot(b.1) <= crate::MIN_ANGLE_VECTOR {
        return f64::INFINITY;
    }
    let measured = (a.0 * b.1 - a.1 * b.0).atan2(a.0 * b.0 + a.1 * b.1);
    let error = measured - angle;
    if error > PI {
        error - TAU
    } else if error < -PI {
        error + TAU
    } else {
        error
    }
}

/// How far two segments are from lying on one line: the worst of
///
/// * the sine of the angle between them, which is dimensionless, and
/// * the distance of each end of each segment from the line through the
///   other, which is a length.
///
/// Both are needed. The sine alone is the cross product, which two parallel
/// segments on different lines also zero; the distances alone say little about
/// the direction of a short segment. Taking each segment's ends against the
/// other's line makes the answer the same whichever segment is called `a`.
/// Neither the direction nor the order of the ends enters, and the segments
/// need not touch. A segment with no length has no line and is infinitely far.
fn collinear_error(a: ((f64, f64), (f64, f64)), b: ((f64, f64), (f64, f64))) -> f64 {
    let run = |(from, to): ((f64, f64), (f64, f64))| (to.0 - from.0, to.1 - from.1);
    let cross = |u: (f64, f64), v: (f64, f64)| u.0 * v.1 - u.1 * v.0;
    let (ra, rb) = (run(a), run(b));
    let (la, lb) = (ra.0.hypot(ra.1), rb.0.hypot(rb.1));
    if la <= crate::MIN_ANGLE_VECTOR || lb <= crate::MIN_ANGLE_VECTOR {
        return f64::INFINITY;
    }
    // Signed distance of `p` from the line through `from` along `along`.
    let off = |p: (f64, f64), from: (f64, f64), along: (f64, f64), length: f64| {
        cross(along, (p.0 - from.0, p.1 - from.1)) / length
    };
    let measured = [
        cross(ra, rb) / (la * lb),
        off(a.0, b.0, rb, lb),
        off(a.1, b.0, rb, lb),
        off(b.0, a.0, ra, la),
        off(b.1, a.0, ra, la),
    ];
    // `f64::max` skips a NaN, so a state that is not a number would otherwise
    // read as the best answer there is.
    if measured.iter().any(|value| !value.is_finite()) {
        return f64::INFINITY;
    }
    measured
        .into_iter()
        .fold(0.0, |worst: f64, value| worst.max(value.abs()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn point_line_distance_rejects_a_mirror_even_below_tolerance() {
        use crate::{Constraint, ConstraintId, PointId, Sketch};
        let (a, b, p) = (PointId(0), PointId(1), PointId(2));
        let mut sketch = Sketch::new();
        sketch
            .add_point(a, 0., 0.)
            .add_point(b, 1., 0.)
            .add_point(p, 8., -1e-10)
            .add_constraint(
                ConstraintId(0),
                Constraint::PointLineDistance {
                    point: p,
                    line: (a, b),
                    signed_distance: -1e-10,
                },
            );
        let line = super::Prepared::new(&sketch, None).expect("line");
        assert_eq!(super::worst(&line, &line.state, &[], &[]), 0.);
        for y in [0., 1e-10] {
            assert!(super::worst(&line, &[0., 0., 1., 0., 8., y], &[], &[]).is_infinite());
        }
    }

    #[test]
    fn point_on_curve_measures_normal_and_radial_distance_in_length_units() {
        use crate::{CircleId, CircularCurve, Constraint, ConstraintId, PointId, Sketch};
        let (a, b, point) = (PointId(3), PointId(7), PointId(9));
        let mut s = Sketch::new();
        s.add_point(a, 2., 1.)
            .add_point(b, 5., 5.)
            .add_point(point, 2., 6.);
        s.add_constraint(
            ConstraintId(1),
            Constraint::PointOnLine {
                point,
                line: (a, b),
            },
        );
        let line = super::Prepared::new(&s, None).expect("line");
        assert_eq!(super::worst(&line, &line.state, &[], &[]), 3.);
        assert!(super::worst(&line, &[2., 1., 2., 1., 2., 6.], &[], &[]).is_infinite());

        let mut s = Sketch::new();
        let circle = CircleId(29);
        s.add_point(a, 2., 1.)
            .add_point(point, 5., 5.)
            .add_circle(circle, a, 5.);
        s.add_constraint(
            ConstraintId(2),
            Constraint::PointOnCircle {
                point,
                curve: CircularCurve::Circle(circle),
            },
        );
        let round = super::Prepared::new(&s, None).expect("circle");
        assert_eq!(super::worst(&round, &round.state, &[7.], &[]), 2.);
        assert_eq!(super::worst(&round, &[5., 1., 5., 5.], &[4.], &[]), 0.);
    }

    #[test]
    fn arc_residual_checks_both_ends_and_the_requested_radius() {
        use crate::{Arc, ArcId, Constraint, ConstraintId, PointId, Sketch};
        let arc = Arc {
            arc: ArcId(7),
            center: PointId(0),
            start: PointId(1),
            end: PointId(2),
            radius: 2.,
            start_angle: 0.,
            end_angle: std::f64::consts::FRAC_PI_2,
        };
        let mut sketch = Sketch::new();
        sketch
            .add_point(arc.center, 1., 1.)
            .add_point(arc.start, 3., 1.)
            .add_point(arc.end, 1., 3.)
            .add_arc(arc);
        let prepared = super::Prepared::new(&sketch, None).expect("arc");
        let check = |state: &[f64]| super::worst(&prepared, state, &[], &[arc]);
        assert!(check(&prepared.state) < 1e-12);
        for i in 0..6 {
            let mut moved = prepared.state.clone();
            moved[i] += 0.5;
            assert!((check(&moved) - 0.5).abs() < 1e-12);
        }
        sketch.add_constraint(
            ConstraintId(12),
            Constraint::ArcRadius {
                arc: arc.arc,
                radius: 3.,
            },
        );
        let sized = super::Prepared::new(&sketch, None).expect("arc radius");
        assert_eq!(super::worst(&sized, &sized.state, &[], &[arc]), 1.);
    }

    #[test]
    fn tangency_keeps_the_initial_branch_even_below_the_residual_limit() {
        use crate::{CircleId, CircularCurve::Circle, Constraint, ConstraintId, PointId, Sketch};
        for (seed, expected, wrong) in [(4.99, 3., 7.), (5., 7., 3.)] {
            let mut s = Sketch::new();
            s.add_point(PointId(9), 0., 0.)
                .add_point(PointId(4), seed, 0.)
                .add_circle(CircleId(2), PointId(9), 5.)
                .add_circle(CircleId(1), PointId(4), 2.)
                .add_constraint(
                    ConstraintId(7),
                    Constraint::TangentCircles {
                        a: Circle(CircleId(1)),
                        b: Circle(CircleId(2)),
                    },
                );
            let p = super::Prepared::new(&s, None).expect("two circles");
            let check = |d, r| super::worst(&p, &[0., 0., d, 0.], &[5., r], &[]);
            assert_eq!(check(expected, 2.), 0.);
            assert!(check(wrong, 2.).is_infinite());
            assert!(check(5. + (wrong - 5.) * 1e-8, 2e-8).is_infinite());
            assert_eq!(check(expected + 0.5, 2.), 0.5);
        }
    }

    #[test]
    fn independent_residual_checks_both_conditions_of_each_point_relation() {
        use crate::{Constraint, ConstraintId, PointId, Sketch};
        let [a, b, c, d] = [0, 1, 2, 3].map(PointId);
        let check = |rule, positions: [(f64, f64); 4]| {
            let mut s = Sketch::new();
            for (p, (x, y)) in [a, b, c, d].into_iter().zip(positions) {
                s.add_point(p, x, y);
            }
            s.add_constraint(ConstraintId(1), rule);
            let p = super::Prepared::new(&s, None).expect("points");
            let error = |state: &[f64]| super::worst(&p, state, &[], &[]);
            assert_eq!(error(&p.state), 0.);
            for i in 0..2 {
                let mut moved = p.state.clone();
                moved[i] += 0.5;
                assert!(error(&moved) >= 0.5);
            }
        };
        check(
            Constraint::Symmetric { a, b, axis: (c, d) },
            [(-1., 0.), (1., 0.), (0., 0.), (0., 1.)],
        );
        check(
            Constraint::Midpoint {
                point: a,
                segment: (b, c),
            },
            [(0., 0.), (-1., 0.), (1., 0.), (0., 1.)],
        );
        check(
            Constraint::Joint {
                a: (a, b),
                b: (c, d),
                perpendicular: true,
            },
            [(0., 0.), (1., 0.), (0., 0.), (0., 1.)],
        );
    }

    use super::collinear_error;
    use super::directed_angle_error as error;
    use std::f64::consts::PI;

    fn unit(degrees: f64) -> (f64, f64) {
        (degrees.to_radians().cos(), degrees.to_radians().sin())
    }

    #[test]
    fn the_residual_is_signed_wraps_across_the_boundary_and_refuses_a_vector_with_no_direction() {
        let x = (3.0, 0.0);
        // Signed: +30° holds for +30° and is a 60° miss for -30°.
        assert!(error(x, unit(30.0), 30f64.to_radians()).abs() < 1e-12);
        assert!(error(x, unit(-30.0), (-30f64).to_radians()).abs() < 1e-12);
        let miss = error(x, unit(30.0), (-30f64).to_radians());
        assert!((miss - 60f64.to_radians()).abs() < 1e-12, "{miss}");
        // 0° is codirectional and is a full half-turn from 180°, either way.
        assert!(error(x, (2.0, 0.0), 0.0).abs() < 1e-12);
        assert!((error(x, (2.0, 0.0), PI).abs() - PI).abs() < 1e-12);
        assert!((error(x, (-2.0, 0.0), 0.0).abs() - PI).abs() < 1e-12);
        // Opposite is +π whichever side of the axis rounding put the noise on:
        // atan2 returns -π for -0.0 and +π for +0.0.
        for noise in [1e-17, -1e-17, 0.0, -0.0] {
            assert!(error(x, (-2.0, noise), PI).abs() < 1e-12, "noise {noise}");
        }
        // Across ±180°: 170° measured against -170° is a 20° miss, not 340°.
        let near = error(x, unit(170.0), (-170f64).to_radians());
        assert!((near.abs() - 20f64.to_radians()).abs() < 1e-12, "{near}");
        let near = error(x, unit(-170.0), 170f64.to_radians());
        assert!((near.abs() - 20f64.to_radians()).abs() < 1e-12, "{near}");
        // A vector with no direction is infinitely far, even though
        // atan2(0, 0) = 0 would satisfy a 0° request.
        for (a, b) in [
            (x, (0.0, 0.0)),
            ((0.0, 0.0), x),
            (x, (1e-10, 0.0)),
            ((0.0, -1e-10), x),
        ] {
            assert_eq!(error(a, b, 0.0), f64::INFINITY, "{a:?} {b:?}");
        }
    }

    #[test]
    fn the_collinear_residual_holds_direction_and_offset_and_nothing_else() {
        let on_x = ((0.0, 0.0), (4.0, 0.0));
        let flip = |s: ((f64, f64), (f64, f64))| (s.1, s.0);
        // Disjoint, reversed, nested and touching segments of one line are
        // satisfied alike: neither overlap nor order is part of the relation.
        for other in [
            ((10.0, 0.0), (30.0, 0.0)),
            ((30.0, 0.0), (10.0, 0.0)),
            ((-9.0, 0.0), (-2.0, 0.0)),
            ((1.0, 0.0), (2.0, 0.0)),
            ((4.0, 0.0), (6.0, 0.0)),
        ] {
            for (a, b) in [(on_x, other), (other, on_x), (flip(on_x), other)] {
                assert_eq!(collinear_error(a, b), 0.0, "{a:?} {b:?}");
            }
        }
        // Parallel is not enough: the cross product is zero here and the
        // segments are a full 3 units apart, which is what the offset says.
        let parallel = ((10.0, 3.0), (30.0, 3.0));
        assert_eq!(collinear_error(on_x, parallel), 3.0);
        assert_eq!(collinear_error(parallel, on_x), 3.0);
        assert_eq!(collinear_error(on_x, flip(parallel)), 3.0);
        // A segment turned about a point of the line: its far end is 1 away
        // from it, whichever segment is called `a`.
        let turned = ((10.0, 0.0), (20.0, 1.0));
        assert_eq!(collinear_error(on_x, turned), 1.0);
        assert_eq!(collinear_error(turned, on_x), 1.0);
        // Among short segments the angle is what is wrong, and it is read as a
        // dimensionless sine (about 1e-3) rather than as the 1e-6 length that
        // the far end happens to be off the line.
        let small = ((0.0, 0.0), (1e-3, 0.0));
        let small_turned = ((2e-3, 0.0), (3e-3, 1e-6));
        let got = collinear_error(small, small_turned);
        assert!((got - 1e-3).abs() < 1e-6, "{got}");
        assert_eq!(got, collinear_error(small_turned, small), "symmetric");
        // An offset that is tiny against the lengths still counts as itself.
        let nudged = ((10.0, 1e-5), (30.0, 1e-5));
        assert!((collinear_error(on_x, nudged) - 1e-5).abs() < 1e-15);
        let nudged = ((10.0, 1e-7), (30.0, 1e-7));
        assert!(collinear_error(on_x, nudged) < crate::RESIDUAL_LIMIT);
        // A segment with no length has no line, and lies on every line.
        for (a, b) in [
            (on_x, ((9.0, 0.0), (9.0, 0.0))),
            (((9.0, 0.0), (9.0, 0.0)), on_x),
            (on_x, ((9.0, 0.0), (9.0 + 1e-10, 0.0))),
        ] {
            assert_eq!(collinear_error(a, b), f64::INFINITY, "{a:?} {b:?}");
        }
        // And a state that is not a number is not a satisfied one.
        for bad in [f64::NAN, f64::INFINITY] {
            assert_eq!(
                collinear_error(on_x, ((10.0, bad), (30.0, 0.0))),
                f64::INFINITY,
                "{bad}"
            );
        }
    }
}
