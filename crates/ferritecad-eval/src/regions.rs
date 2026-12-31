// SPDX-License-Identifier: MIT
//! Intersections and ray parity for closed profile boundaries.
pub(crate) mod cubic;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use ferritecad_kernel::{
    PlanarPoint as P, Profile, ProfileLoop, ProfileRegion, SegmentGeometry as G, SketchPlane,
};
use ferritecad_types::Result;

use crate::convert::JOIN_TOLERANCE;

pub(crate) fn profile(plane: SketchPlane, loops: Vec<ProfileLoop>) -> Result<Profile> {
    for (i, a) in loops.iter().enumerate() {
        for (j, b) in loops.iter().enumerate().skip(i) {
            for (x, first) in a.segments().iter().enumerate() {
                for (y, second) in b.segments().iter().enumerate() {
                    if i == j && x >= y {
                        continue;
                    }
                    let adjacent =
                        i == j && (y == x + 1 || (x == 0 && y + 1 == a.segments().len()));
                    let intersects =
                        intersects_except_joints(&first.geometry, &second.geometry, adjacent);
                    if intersects {
                        return Err(crate::ProfileIssue::error(
                            format!(
                                "profile curves {} and {} intersect or touch; \
                             check for self-intersections",
                                first.label, second.label
                            ),
                            vec![first.label, second.label],
                            "intersect or touch. Separate the contours.",
                        ));
                    }
                }
            }
        }
    }
    // With simple, mutually disjoint boundaries, one boundary point determines
    // inclusion of the entire loop. Ray intersections below are analytic, not samples.
    let contained: Vec<Vec<bool>> = loops
        .iter()
        .map(|a| {
            let p = boundary_point(&a.segments()[0].geometry);
            loops.iter().map(|b| contains(b, p)).collect()
        })
        .collect();
    let depth: Vec<_> = (0..loops.len())
        .map(|i| {
            (0..loops.len())
                .filter(|j| i != *j && contained[i][*j])
                .count()
        })
        .collect();
    let mut regions = Vec::new();
    for (i, outer) in loops.iter().enumerate() {
        if depth[i] % 2 != 0 {
            continue;
        }
        let inner = loops
            .iter()
            .enumerate()
            .filter(|(j, _)| depth[*j] == depth[i] + 1 && contained[*j][i])
            .map(|(_, l)| l.clone())
            .collect();
        regions.push(ProfileRegion {
            outer: outer.clone(),
            inner,
        });
    }
    Profile::from_regions(plane, regions)
}

/// Count shared endpoints only when the two edges are unrelated.
pub fn intersects_except_joints(first: &G, second: &G, adjacent: bool) -> bool {
    let endpoint = |g: &G, point| {
        [g.start(), g.end()]
            .into_iter()
            .flatten()
            .any(|p| close(p, point))
    };
    let allowed = |point| adjacent && endpoint(first, point) && endpoint(second, point);
    match (first, second) {
        (G::Spline(s), g) | (g, G::Spline(s)) => cubic::hits(s, g, &allowed),
        (a, b) => {
            let (points, overlap) = intersections(a, b);
            overlap || points.into_iter().any(|p| !allowed(p))
        }
    }
}

fn close(a: P, b: P) -> bool {
    (a.x - b.x).abs() <= JOIN_TOLERANCE && (a.y - b.y).abs() <= JOIN_TOLERANCE
}
fn sub(a: P, b: P) -> P {
    P {
        x: a.x - b.x,
        y: a.y - b.y,
    }
}
fn cross(a: P, b: P) -> f64 {
    a.x * b.y - a.y * b.x
}
fn dot(a: P, b: P) -> f64 {
    a.x * b.x + a.y * b.y
}
fn along(a: P, d: P, t: f64) -> P {
    P {
        x: a.x + d.x * t,
        y: a.y + d.y * t,
    }
}
fn circle(g: &G) -> (P, f64) {
    match *g {
        G::Circle { center, radius } | G::Arc { center, radius, .. } => (center, radius),
        _ => unreachable!("only circular geometry reaches this helper"),
    }
}
fn at(center: P, radius: f64, angle: f64) -> P {
    P {
        x: center.x + radius * angle.cos(),
        y: center.y + radius * angle.sin(),
    }
}
fn boundary_point(g: &G) -> P {
    match *g {
        G::Line { start, .. } => start,
        G::Arc {
            center,
            radius,
            start_angle,
            ..
        } => at(center, radius, start_angle),
        G::Circle { center, radius } => at(center, radius, 0.),
        G::Ellipse(e) => e.point(e.span()[0]),
        G::Spline(ref s) => s.poles[0],
        _ => unreachable!("unsupported profile geometry"),
    }
}
fn intervals(g: &G) -> Vec<(f64, f64)> {
    match *g {
        G::Circle { .. } => vec![(0., TAU)],
        G::Arc {
            start_angle,
            end_angle,
            ..
        } => {
            let length = (end_angle - start_angle).abs();
            let start = start_angle.min(end_angle).rem_euclid(TAU);
            if start + length <= TAU {
                vec![(start, start + length)]
            } else {
                vec![(start, TAU), (0., start + length - TAU)]
            }
        }
        _ => unreachable!("circular geometry"),
    }
}
fn on(g: &G, p: P) -> bool {
    match *g {
        G::Line { start, end } => {
            let d = sub(end, start);
            let t = dot(sub(p, start), d) / dot(d, d);
            (0. ..=1.).contains(&t) || close(p, start) || close(p, end)
        }
        G::Ellipse(e) => e.includes(p, JOIN_TOLERANCE),
        G::Circle { .. } => true,
        G::Arc { center, .. } => {
            let a = (p.y - center.y).atan2(p.x - center.x).rem_euclid(TAU);
            intervals(g).iter().any(|(lo, hi)| a >= *lo && a <= *hi)
                || g.start().is_ok_and(|s| close(p, s))
                || g.end().is_ok_and(|e| close(p, e))
        }
        _ => false,
    }
}

pub(crate) fn intersections(a: &G, b: &G) -> (Vec<P>, bool) {
    if let (G::Ellipse(e), g) | (g, G::Ellipse(e)) = (a, b) {
        let hits = match *g {
            G::Line { start, end } => Some(e.line_hits(start, end)),
            G::Ellipse(q) => e.intersections(q),
            G::Circle { center, radius } | G::Arc { center, radius, .. } => {
                e.intersections(ferritecad_kernel::Ellipse {
                    center,
                    a: radius,
                    b: radius,
                    angle: 0.,
                    trim: None,
                })
            }
            _ => return (vec![], true),
        };
        let Some(points) = hits else {
            let ends = [a.start(), a.end(), b.start(), b.end()]
                .into_iter()
                .flatten()
                .filter(|&p| on(a, p) && on(b, p))
                .collect::<Vec<_>>();
            let overlap = a.is_closed()
                || b.is_closed()
                || [(a, b), (b, a)].into_iter().any(|(x, y)| {
                    let inside =
                        |p| on(y, p) && !close(p, boundary_point(y)) && !close(p, end_point(y));
                    let mid = match *x {
                        G::Ellipse(q) => q.point(q.span()[0].midpoint(q.span()[1])),
                        G::Arc {
                            center,
                            radius,
                            start_angle,
                            end_angle,
                        } => at(center, radius, start_angle.midpoint(end_angle)),
                        _ => return false,
                    };
                    [boundary_point(x), end_point(x), mid]
                        .into_iter()
                        .any(inside)
                });
            return (ends, overlap);
        };
        return (
            points
                .into_iter()
                .filter(|&p| on(a, p) && on(b, p))
                .collect(),
            false,
        );
    }
    let mut points = Vec::new();
    if let G::Line { start: p, end: p1 } = *a {
        let d = sub(p1, p);
        if let G::Line { start: q, end: q1 } = *b {
            let e = sub(q1, q);
            let denominator = cross(d, e);
            if denominator != 0. {
                let point = along(p, d, cross(sub(q, p), e) / denominator);
                if on(a, point) && on(b, point) {
                    points.push(point);
                }
            } else if cross(sub(q, p), d) == 0. {
                for point in [p, p1, q, q1] {
                    if on(a, point) && on(b, point) && !points.iter().any(|old| close(*old, point))
                    {
                        points.push(point);
                    }
                }
                if points.len() > 1 {
                    return (points, true);
                }
            }
        } else {
            let (center, radius) = circle(b);
            let offset = sub(p, center);
            let dd = dot(d, d);
            let t = -dot(offset, d) / dd;
            let nearest = along(p, d, t);
            let h2 = radius * radius - dot(sub(nearest, center), sub(nearest, center));
            if h2 >= 0. {
                for v in [t - (h2 / dd).sqrt(), t + (h2 / dd).sqrt()] {
                    let point = along(p, d, v);
                    if on(a, point) && on(b, point) {
                        points.push(point);
                    }
                }
            }
        }
    } else if matches!(b, G::Line { .. }) {
        return intersections(b, a);
    } else {
        let (ca, ra) = circle(a);
        let (cb, rb) = circle(b);
        let delta = sub(cb, ca);
        let d2 = dot(delta, delta);
        if d2 == 0. && ra == rb {
            for (lo, hi) in intervals(a) {
                for (other_lo, other_hi) in intervals(b) {
                    let low = lo.max(other_lo);
                    let high = hi.min(other_hi);
                    // Reducing a shared trim across zero can add a few ulps
                    // to the upper bound. Keep that contact as a joint.
                    let overlap = high - low;
                    if overlap > 8. * f64::EPSILON * TAU || overlap * ra > JOIN_TOLERANCE {
                        return (points, true);
                    }
                    if low <= high {
                        points.push(at(ca, ra, low));
                    }
                }
            }
            // Zero and tau are the same endpoint of the supporting circle.
            for p in [a.start(), a.end(), b.start(), b.end()]
                .into_iter()
                .flatten()
            {
                if on(a, p) && on(b, p) {
                    points.push(p);
                }
            }
        } else if d2 > 0. {
            let d = d2.sqrt();
            let x = (ra * ra - rb * rb + d2) / (2. * d);
            let h2 = ra * ra - x * x;
            if h2 >= 0. {
                let base = along(ca, delta, x / d);
                for sign in [-1., 1.] {
                    let p = P {
                        x: base.x - sign * delta.y * h2.sqrt() / d,
                        y: base.y + sign * delta.x * h2.sqrt() / d,
                    };
                    if on(a, p) && on(b, p) {
                        points.push(p);
                    }
                }
            }
        }
    }
    (points, false)
}

fn end_point(g: &G) -> P {
    match *g {
        G::Line { end, .. } => end,
        G::Arc {
            center,
            radius,
            end_angle,
            ..
        } => at(center, radius, end_angle),
        G::Circle { center, radius } => at(center, radius, TAU),
        G::Ellipse(e) => e.point(e.span()[1]),
        G::Spline(ref s) => s.spans[s.spans.len() - 1][3],
        _ => unreachable!("unsupported profile geometry"),
    }
}

/// Count the pieces of the boundary that a ray along +X passes through.
///
/// Adjacent curves compute their common end separately, so its two heights can
/// differ in the last bit. A ray between them would pass both curves or
/// neither. Count the gap as a piece too, which keeps the boundary closed.
fn contains(boundary: &ProfileLoop, point: P) -> bool {
    let straight = |a: P, b: P| {
        (a.y > point.y) != (b.y > point.y)
            && a.x + (point.y - a.y) * (b.x - a.x) / (b.y - a.y) > point.x
    };
    let segments = boundary.segments();
    let mut last = end_point(&segments[segments.len() - 1].geometry);
    let mut crossings = 0;
    for segment in segments {
        let g = &segment.geometry;
        crossings += usize::from(straight(last, boundary_point(g)));
        last = end_point(g);
        match *g {
            G::Line { start, end } => crossings += usize::from(straight(start, end)),
            G::Ellipse(e) => {
                // Split at the two y extrema. Each monotone piece has at most one hit.
                let [a, b] = e.span();
                let (lo, hi) = (a.min(b), a.max(b));
                let peak = (e.b * e.angle.cos()).atan2(e.a * e.angle.sin());
                let first = lo + (peak - lo).rem_euclid(PI);
                let mut breaks = vec![lo];
                breaks.extend(
                    [first, first + PI]
                        .into_iter()
                        .filter(|&t| t > lo && t < hi),
                );
                breaks.push(hi);
                for pair in breaks.windows(2) {
                    let (mut l, mut r) = (pair[0], pair[1]);
                    let above = e.point(l).y > point.y;
                    if above == (e.point(r).y > point.y) {
                        continue;
                    }
                    for _ in 0..55 {
                        let m = l.midpoint(r);
                        if (e.point(m).y > point.y) == above {
                            l = m
                        } else {
                            r = m
                        }
                    }
                    crossings += usize::from(e.point(l).x > point.x);
                }
            }
            G::Spline(ref s) => {
                for (i, &span) in s.spans.iter().enumerate() {
                    if i > 0 {
                        crossings += usize::from(straight(s.spans[i - 1][3], span[0]));
                    }
                    crossings += usize::from(cubic::crosses(span, point, 48));
                }
            }
            G::Circle { .. } | G::Arc { .. } => {
                let (center, radius) = circle(g);
                let (from, to) = match *g {
                    G::Arc {
                        start_angle,
                        end_angle,
                        ..
                    } => (start_angle, end_angle),
                    _ => (0., TAU),
                };
                let (lo, hi) = (from.min(to), from.max(to));
                // Between two extrema of Y a piece has one crossing at most
                // and stays on one side of the centre.
                let first = FRAC_PI_2 + ((lo - FRAC_PI_2) / PI).floor() * PI;
                let mut breaks = vec![lo];
                breaks.extend(
                    [first, first + PI, first + TAU]
                        .into_iter()
                        .filter(|a| *a > lo && *a < hi),
                );
                breaks.push(hi);
                for pair in breaks.windows(2) {
                    let start = at(center, radius, pair[0]);
                    let end = at(center, radius, pair[1]);
                    if (start.y > point.y) != (end.y > point.y) {
                        let dy = point.y - center.y;
                        let dx = (radius * radius - dy * dy).max(0.).sqrt();
                        let side = ((pair[0] + pair[1]) / 2.).cos();
                        crossings += usize::from(center.x + dx.copysign(side) > point.x);
                    }
                }
            }
            _ => unreachable!("conversion admits only profile curves"),
        }
    }
    crossings % 2 == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferritecad_kernel::ProfileSegment;
    use ferritecad_types::StableEntityId;
    fn ring(x: f64, radius: f64) -> ProfileLoop {
        ProfileLoop::closed_curve(ProfileSegment::new(
            StableEntityId::new(),
            G::circle(P { x, y: 0. }, radius).expect("radius"),
        ))
        .expect("closed")
    }
    #[test]
    fn nested_and_separate_boundaries_use_parity() {
        let result = profile(
            SketchPlane::world_xy(),
            vec![ring(0., 10.), ring(1., 6.), ring(1., 2.), ring(30., 4.)],
        )
        .expect("regions");
        assert_eq!(result.regions().len(), 3);
        assert_eq!(result.regions()[0].inner.len(), 1);
        assert!(result.regions()[1].inner.is_empty());
        assert!(result.regions()[2].inner.is_empty());
    }
    #[test]
    fn intersections_and_tangencies_name_both_curves() {
        for x in [0., 1., 2.] {
            let a = ring(0., 1.);
            let b = ring(x, 1.);
            let ids = [a.segments()[0].label, b.segments()[0].label];
            let error = profile(SketchPlane::world_xy(), vec![a, b]).expect_err("touching");
            for id in ids {
                assert!(error.to_string().contains(&id.to_string()));
            }
        }
    }
    #[test]
    fn adjacent_arcs_ignore_only_roundoff_at_the_angle_seam() {
        let arc = |a, b| G::arc(P::ORIGIN, 4.605017, a, b).expect("arc");
        let first = arc(-0.7462798545264041, 0.8245164722684925);
        let last = |overlap| arc(0.8245164722684926 - overlap, 2.395312799063389);
        assert!(!intersects_except_joints(&first, &last(0.), true));
        assert!(intersects_except_joints(&first, &last(0.), false));
        assert!(intersects_except_joints(&first, &last(1e-10), true));
    }
    #[test]
    fn circular_ray_crossings_are_analytic() {
        for theta in [0., PI / 4., FRAC_PI_2, PI, 3. * FRAC_PI_2] {
            assert!(contains(&ring(0., 3.), at(P::ORIGIN, 2., theta)));
            assert!(!contains(&ring(0., 3.), at(P::ORIGIN, 4., theta)));
        }
    }
    #[test]
    fn a_ray_at_the_height_of_a_joint_counts_it_once() {
        // A hole on a bolt circle at 180 or 360 degrees sits a rounding step
        // away from the height of the flange centre.
        let flange = ring(0., 50.);
        for y in [0., 1e-17, -1e-17, 1e-15, -1e-15, 6.2e-15, -6.2e-15, -1e-14] {
            for x in [-35., 0., 35.] {
                assert!(contains(&flange, P { x, y }), "{x}, {y:e}");
            }
            assert!(!contains(&flange, P { x: -51., y }), "{y:e}");
            assert!(!contains(&flange, P { x: 51., y }), "{y:e}");
        }
        for count in 3..=12_u32 {
            let holes = (0..count).map(|i| {
                let center = at(P::ORIGIN, 35., TAU * f64::from(i) / f64::from(count));
                let hole = G::circle(center, 4.).expect("radius");
                ProfileLoop::closed_curve(ProfileSegment::new(StableEntityId::new(), hole))
                    .expect("closed")
            });
            let loops = std::iter::once(ring(0., 50.)).chain(holes).collect();
            let result = profile(SketchPlane::world_xy(), loops).expect("flange");
            assert_eq!(result.regions().len(), 1, "{count} holes");
            assert_eq!(result.regions()[0].inner.len(), count as usize);
        }
        // A plate with rounded corners, where a line ends a rounding step
        // above or below the arc it joins.
        let (w, h, r) = (40., 30., 5.);
        let step = f64::EPSILON * 16.;
        for (low, high) in [(0., 0.), (step, step), (-step, step), (step, -step)] {
            let line = |a: [f64; 2], b: [f64; 2]| G::Line {
                start: P { x: a[0], y: a[1] },
                end: P { x: b[0], y: b[1] },
            };
            let round = |x, y, quarter: f64| G::Arc {
                center: P { x, y },
                radius: r,
                start_angle: quarter * FRAC_PI_2,
                end_angle: (quarter + 1.) * FRAC_PI_2,
            };
            let plate = ProfileLoop::new(
                [
                    line([r, low], [w - r, high]),
                    round(w - r, r, -1.),
                    line([w, r + low], [w, h - r + high]),
                    round(w - r, h - r, 0.),
                    line([w - r, h + low], [r, h + high]),
                    round(r, h - r, 1.),
                    line([0., h - r + high], [0., r + low]),
                    round(r, r, 2.),
                ]
                .map(|g| ProfileSegment::new(StableEntityId::new(), g))
                .to_vec(),
            )
            .expect("closed plate");
            for joint in [0., r, h - r, h] {
                for k in -4..=4 {
                    let y = joint + f64::from(k) * step / 2.;
                    for x in [-1., w + 1.] {
                        assert!(!contains(&plate, P { x, y }), "{low:e} {high:e} {x} {y:e}");
                    }
                    if joint == r || joint == h - r {
                        assert!(contains(&plate, P { x: 9., y }), "{low:e} {high:e} {y:e}");
                    }
                }
            }
        }
    }
}
