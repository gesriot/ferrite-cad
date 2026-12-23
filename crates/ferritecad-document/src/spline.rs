// SPDX-License-Identifier: MIT
//! Document-defined cubic interpolation, independent of a modelling kernel.
use crate::Point2 as P;
use ferritecad_types::{CadError, Result};

#[derive(Clone, Debug)]
pub struct CubicSpline {
    pub knots: Vec<f64>,
    pub poles: Vec<P>,
    /// The same curve in Bernstein form for subdivision and picking.
    pub spans: Vec<[P; 4]>,
}

fn add(a: P, t: f64, b: P) -> P {
    P {
        x: a.x + t * b.x,
        y: a.y + t * b.y,
    }
}
fn scale(t: f64, p: P) -> P {
    P {
        x: t * p.x,
        y: t * p.y,
    }
}

// Eliminate points 1..n-1 with the first second derivative
// unknown held aside. The extra column gives its coefficient in each
// solution. One final equation closes the cyclic system in linear time.
fn second(h: &[f64], slopes: &[P], closed: bool) -> Vec<P> {
    let n = h.len();
    let mut m = vec![P::ORIGIN; n + 1];
    let mut z = vec![0.; n + 1];
    let mut upper = vec![0.; n + 1];
    z[0] = 1.;
    z[n] = 1.;
    for i in 1..n {
        let a = h[i - 1];
        let b = h[i];
        let pivot = 2. * (a + b) - a * upper[i - 1];
        upper[i] = b / pivot;
        let rhs = scale(6., add(slopes[i], -1., slopes[i - 1]));
        m[i] = scale(1. / pivot, add(rhs, -a, m[i - 1]));
        z[i] = -a * z[i - 1] / pivot;
    }
    for i in (1..n).rev() {
        m[i] = add(m[i], -upper[i], m[i + 1]);
        z[i] -= upper[i] * z[i + 1];
    }
    if closed {
        let a = h[n - 1];
        let b = h[0];
        let rhs = scale(6., add(slopes[0], -1., slopes[n - 1]));
        let first = scale(
            1. / (2. * (a + b) + a * z[n - 1] + b * z[1]),
            add(add(rhs, -a, m[n - 1]), -b, m[1]),
        );
        for (v, k) in m.iter_mut().zip(z) {
            *v = add(*v, k, first);
        }
    }
    m
}

impl CubicSpline {
    /// Sample for drawing only. Every interpolation point is included
    /// exactly, including the repeated first point of a closed stroke.
    pub fn polyline(&self, tolerance: f64) -> Vec<P> {
        fn draw([a, b, c, d]: [P; 4], tol: f64, depth: u8, out: &mut Vec<P>) {
            // Compare with the straight chord in the same cubic basis.
            // The convex hull of the differences bounds the deviation.
            let near = |p: P, q: P| (p.x - q.x).hypot(p.y - q.y) <= tol;
            let chord = add(d, -1., a);
            if depth == 0 || (near(b, add(a, 1. / 3., chord)) && near(c, add(a, 2. / 3., chord))) {
                out.push(d);
                return;
            }
            let mid = |p, q| scale(0.5, add(p, 1., q));
            let (u, v, w) = (mid(a, b), mid(b, c), mid(c, d));
            let (l, r) = (mid(u, v), mid(v, w));
            let m = mid(l, r);
            draw([a, u, l, m], tol, depth - 1, out);
            draw([m, r, w, d], tol, depth - 1, out);
        }
        let mut out = Vec::new();
        if let Some(first) = self.spans.first() {
            out.push(first[0]);
        }
        for &span in &self.spans {
            draw(span, tolerance.max(1e-9), 12, &mut out);
        }
        out
    }

    pub fn interpolate(points: &[P], closed: bool, eps: f64) -> Result<Self> {
        if points.len() < 2 {
            return Err(CadError::input("a spline needs at least two points"));
        }
        if closed && points.len() < 3 {
            return Err(CadError::input(
                "a closed spline needs at least three points to avoid retracing itself",
            ));
        }
        let n = points.len() - usize::from(!closed);
        let mut knots = vec![0.];
        let mut h = Vec::with_capacity(n);
        let mut slopes = Vec::with_capacity(n);
        for i in 0..n {
            let d = add(points[(i + 1) % points.len()], -1., points[i]);
            let chord = (d.x * d.x + d.y * d.y).sqrt();
            if chord <= eps {
                return Err(CadError::input(
                    "neighbouring spline points must be distinct",
                ));
            }
            let next = knots[i] + chord.sqrt();
            if !next.is_finite() || next <= knots[i] {
                return Err(CadError::input("spline chord lengths are out of range"));
            }
            knots.push(next);
            let step = next - knots[i];
            h.push(step);
            slopes.push(scale(1. / step, d));
        }
        let m = second(&h, &slopes, closed);
        let mut poles = vec![points[0]];
        let mut spans = Vec::with_capacity(n);
        for i in 0..n {
            let p = points[i];
            let q = points[(i + 1) % points.len()];
            let step = h[i];
            let start = add(slopes[i], -step / 6., add(m[i + 1], 2., m[i]));
            let end = add(slopes[i], step / 6., add(m[i], 2., m[i + 1]));
            let b = add(p, step / 3., start);
            let c = add(q, -step / 3., end);
            spans.push([p, b, c, q]);
            // The blossom at three successive knots, expanded about
            // the middle knot. The end knots have multiplicity four.
            poles.push(if i == 0 {
                b
            } else {
                add(
                    add(p, (step - h[i - 1]) / 3., start),
                    -step * h[i - 1] / 6.,
                    m[i],
                )
            });
            if i + 1 == n {
                poles.extend([c, q]);
            }
        }
        for p in poles.iter().chain(spans.iter().flatten()) {
            P::new(p.x, p.y)?;
        }
        Ok(Self {
            knots,
            poles,
            spans,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: P, b: P) {
        assert!((a.x - b.x).hypot(a.y - b.y) < 1e-9, "{a:?} vs {b:?}");
    }

    fn derivatives([a, b, c, d]: [P; 4], h: f64) -> [(P, P); 2] {
        let first = |u, v| scale(3. / h, add(v, -1., u));
        let second = |u, v, w| scale(6. / (h * h), add(add(u, -2., v), 1., w));
        [
            (first(a, b), second(a, b, c)),
            (first(c, d), second(b, c, d)),
        ]
    }

    #[test]
    fn every_point_is_interpolated_and_both_derivatives_join() -> Result<()> {
        let points = [
            P::ORIGIN,
            P { x: 2., y: 3. },
            P { x: 8., y: 1. },
            P { x: 4., y: -3. },
        ];
        for closed in [false, true] {
            let s = CubicSpline::interpolate(&points, closed, 1e-7)?;
            let derivative = |i: usize| derivatives(s.spans[i], s.knots[i + 1] - s.knots[i]);
            for (i, b) in s.spans.iter().enumerate() {
                assert_eq!(b[0], points[i]);
                assert_eq!(b[3], points[(i + 1) % points.len()]);
                let next = (i + 1) % s.spans.len();
                if next != 0 || closed {
                    near(derivative(i)[1].0, derivative(next)[0].0);
                    near(derivative(i)[1].1, derivative(next)[0].1);
                } else {
                    near(derivative(0)[0].1, P::ORIGIN);
                    near(derivative(i)[1].1, P::ORIGIN);
                }
            }
            let transform = |p: P| P {
                x: 12. + 0.6 * p.x - 0.8 * p.y,
                y: -9. + 0.8 * p.x + 0.6 * p.y,
            };
            let transformed = CubicSpline::interpolate(&points.map(transform), closed, 1e-7)?;
            for (&a, &b) in s.poles.iter().zip(&transformed.poles) {
                near(transform(a), b);
            }
        }
        Ok(())
    }

    #[test]
    fn increasing_circle_point_count_reduces_radial_error() -> Result<()> {
        let mut previous = 1.;
        for n in [4, 8, 16, 32, 64, 128] {
            let points: Vec<_> = (0..n)
                .map(|i| {
                    let (y, x) = (std::f64::consts::TAU * i as f64 / n as f64).sin_cos();
                    P {
                        x: 10. * x,
                        y: 10. * y,
                    }
                })
                .collect();
            let s = CubicSpline::interpolate(&points, true, 1e-7)?;
            let mut error = 0_f64;
            for &[a, b, c, d] in &s.spans {
                for j in 0..=1024 {
                    let t = j as f64 / 1024.;
                    let u = 1. - t;
                    let q = add(
                        add(
                            add(scale(u * u * u, a), 3. * u * u * t, b),
                            3. * u * t * t,
                            c,
                        ),
                        t * t * t,
                        d,
                    );
                    error = error.max((q.x.hypot(q.y) - 10.).abs());
                }
            }
            assert!(error < previous, "{n} points, {error} mm");
            previous = error;
        }
        assert!(previous < 2e-7);
        Ok(())
    }
}
