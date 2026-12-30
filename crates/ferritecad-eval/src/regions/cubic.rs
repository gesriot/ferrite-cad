// SPDX-License-Identifier: MIT
//! Intersections use convex hulls of restricted Bernstein cubics. A chord
//! used for rendering must never decide whether a profile is admissible.
use super::{G, P, close, dot, on, sub};
use ferritecad_kernel::SplineGeometry;

type Span = [P; 4];
const RESOLUTION: f64 = 1e-9;

pub(crate) fn split([a, b, c, d]: Span) -> [Span; 2] {
    let mid = |p: P, q: P| P {
        x: (p.x + q.x) * 0.5,
        y: (p.y + q.y) * 0.5,
    };
    let (u, v, w) = (mid(a, b), mid(b, c), mid(c, d));
    let (l, r) = (mid(u, v), mid(v, w));
    let m = mid(l, r);
    [[a, u, l, m], [m, r, w, d]]
}

fn range(p: Span, axis: P) -> (f64, f64) {
    p.into_iter()
        .map(|v| dot(v, axis))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), t| {
            (lo.min(t), hi.max(t))
        })
}
const X: P = P { x: 1., y: 0. };
const Y: P = P { x: 0., y: 1. };

fn size(p: Span) -> f64 {
    let (x, u) = range(p, X);
    let (y, v) = range(p, Y);
    (u - x).max(v - y)
}

fn meet(a: Span, b: Span, allowed: &impl Fn(P) -> bool, depth: u8) -> bool {
    // The two normals cull nearly parallel runs that share large XY boxes.
    let normal = |s: Span| P {
        x: s[3].y - s[0].y,
        y: s[0].x - s[3].x,
    };
    for axis in [X, Y, normal(a), normal(b)] {
        let (l, h) = range(a, axis);
        let (u, v) = range(b, axis);
        if l > v || u > h {
            return false;
        }
    }
    let (sa, sb) = (size(a), size(b));
    if depth == 0 || sa.max(sb) <= RESOLUTION {
        return !allowed(a[0]) || !allowed(b[0]);
    }
    if sa >= sb {
        split(a)
            .into_iter()
            .any(|part| meet(part, b, allowed, depth - 1))
    } else {
        split(b)
            .into_iter()
            .any(|part| meet(a, part, allowed, depth - 1))
    }
}

// A nonconstant monotone projection is injective on the entire span.
fn direction(p: Span, axis: P) -> i8 {
    let t = p.map(|v| dot(v, axis));
    if t[0] < t[3] && t.is_sorted() {
        1
    } else if t[0] > t[3] && t.is_sorted_by(|a, b| a >= b) {
        -1
    } else {
        0
    }
}

fn folded(p: Span, depth: u8) -> bool {
    if [X, Y].into_iter().any(|axis| direction(p, axis) != 0) {
        return false;
    }
    if depth == 0 || size(p) <= RESOLUTION {
        return true;
    }
    let [a, b] = split(p);
    folded(a, depth - 1) || folded(b, depth - 1) || meet(a, b, &|q| close(q, b[0]), 96)
}

pub(crate) fn self_intersects(s: &SplineGeometry) -> bool {
    // Sweep the bounds so separated spans never enter subdivision.
    let mut order = Vec::with_capacity(s.spans.len());
    for (i, &span) in s.spans.iter().enumerate() {
        if folded(span, 48) {
            return true;
        }
        let (lo, hi) = range(span, X);
        order.push((lo, hi, i));
    }
    order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    for (index, &(_, right, first)) in order.iter().enumerate() {
        for &(left, _, second) in &order[index + 1..] {
            if left > right {
                break;
            }
            let (i, j) = (first.min(second), first.max(second));
            let (a, b) = (s.spans[i], s.spans[j]);
            let joint = if i + 1 == j {
                Some(b[0])
            } else if s.closed && i == 0 && j + 1 == s.spans.len() {
                Some(a[0])
            } else {
                None
            };
            // A common monotone projection proves that the two halves
            // can only meet at their shared endpoint.
            if joint.is_some()
                && [X, Y]
                    .into_iter()
                    .any(|axis| direction(a, axis) * direction(b, axis) == 1)
            {
                continue;
            }
            if meet(a, b, &|p| joint.is_some_and(|q| close(p, q)), 96) {
                return true;
            }
        }
    }
    false
}

fn round_hit(p: Span, g: &G, allowed: &impl Fn(P) -> bool, depth: u8) -> bool {
    let (q, r) = if let G::Ellipse(e) = g {
        (p.map(|v| e.local(v)), 1.)
    } else {
        let (c, r) = super::circle(g);
        (p.map(|v| sub(v, c)), r)
    };
    if q.iter().all(|&v| dot(v, v) < r * r) {
        return false;
    }
    let (x, u) = range(q, X);
    let (y, v) = range(q, Y);
    let near = P {
        x: 0f64.clamp(x, u),
        y: 0f64.clamp(y, v),
    };
    if dot(near, near) > r * r {
        return false;
    }
    if depth == 0 || size(p) <= RESOLUTION {
        return on(g, p[0]) && !allowed(p[0]);
    }
    split(p)
        .into_iter()
        .any(|part| round_hit(part, g, allowed, depth - 1))
}

pub(super) fn hits(s: &SplineGeometry, other: &G, allowed: &impl Fn(P) -> bool) -> bool {
    s.spans.iter().any(|&a| match *other {
        G::Spline(ref b) => b.spans.iter().any(|&p| meet(a, p, allowed, 96)),
        G::Line { start, end } => meet(a, [start, start, end, end], allowed, 96),
        G::Circle { .. } | G::Arc { .. } | G::Ellipse(_) => round_hit(a, other, allowed, 48),
        _ => true,
    })
}

// A hull wholly to the right contributes odd parity exactly when its
// ends straddle the ray. Only hulls containing the query need a split.
pub(super) fn crosses(p: Span, q: P, depth: u8) -> bool {
    let (lo, hi) = range(p, Y);
    if hi <= q.y || lo > q.y {
        return false;
    }
    let (lo, hi) = range(p, X);
    if hi <= q.x {
        return false;
    }
    if lo > q.x || depth == 0 {
        return (p[0].y > q.y) != (p[3].y > q.y);
    }
    let [a, b] = split(p);
    crosses(a, q, depth - 1) ^ crosses(b, q, depth - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::spline_geometry;
    use ferritecad_document::Point2;

    fn fit(data: &[(f64, f64)], closed: bool) -> Box<SplineGeometry> {
        let points: Vec<_> = data.iter().map(|&(x, y)| Point2 { x, y }).collect();
        let G::Spline(s) = spline_geometry(&points, closed).expect("spline") else {
            unreachable!()
        };
        s
    }

    #[test]
    fn spline_intersections_check_the_actual_curve_and_the_seam() {
        let s = fit(&[(0., -10.), (10., 0.), (0., 10.), (-10., 0.)], true);
        assert!(!self_intersects(&s));
        let crossed = [(0., 0.), (10., 10.), (0., 10.), (10., 0.)].map(|(x, y)| Point2 { x, y });
        assert!(spline_geometry(&crossed, true).is_err());
        let inside = |q| s.spans.iter().filter(|&&p| crosses(p, q, 48)).count() % 2 == 1;
        assert!(inside(P::ORIGIN));
        assert!(inside(P { x: 6., y: 6. }));
        assert!(!inside(P { x: 8., y: 8. }));
        assert!(hits(
            &s,
            &G::Line {
                start: P { x: 2., y: 7. },
                end: P { x: 9., y: 7. }
            },
            &|_| false
        ));
        for (radius, expected) in [(9., false), (10., true), (11., false)] {
            assert_eq!(
                hits(
                    &s,
                    &G::Circle {
                        center: P::ORIGIN,
                        radius
                    },
                    &|_| false
                ),
                expected
            );
        }
        let crossing = fit(&[(0., 0.), (6., 6.), (12., 12.)], false);
        assert!(hits(&s, &G::Spline(crossing), &|_| false));
    }

    #[test]
    fn spline_single_span_loop_and_collinear_retrace_are_not_simple() {
        assert!(folded(
            [
                P::ORIGIN,
                P { x: 4., y: 4. },
                P { x: -2., y: 4. },
                P { x: 2., y: 0. }
            ],
            48
        ));
        assert!(folded(
            [
                P::ORIGIN,
                P { x: 5., y: 0. },
                P { x: -1., y: 0. },
                P { x: 2., y: 0. }
            ],
            48
        ));
    }
}
