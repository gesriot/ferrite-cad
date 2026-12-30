// SPDX-License-Identifier: MIT
use crate::PlanarPoint as P;
use ferritecad_types::{CadError, Result};
use std::f64::consts::{PI, TAU};

/// The first radius follows the stored direction even when it is shorter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ellipse {
    pub center: P,
    pub a: f64,
    pub b: f64,
    pub angle: f64,
    pub trim: Option<[f64; 2]>,
}

impl Ellipse {
    pub fn validate(self) -> Result<()> {
        P::new(self.center.x, self.center.y)?;
        if !self.angle.is_finite()
            || !self.a.is_finite()
            || !self.b.is_finite()
            || self.a <= 0.
            || self.b <= 0.
        {
            return Err(CadError::input(
                "An ellipse needs two positive finite semi-axes and a finite angle.",
            ));
        }
        if let Some([a, b]) = self.trim
            && (!(0. ..TAU).contains(&(b - a).abs()) || a == b)
        {
            return Err(CadError::input(
                "An elliptical arc must span more than zero and less than one turn.",
            ));
        }
        Ok(())
    }
    pub fn span(self) -> [f64; 2] {
        self.trim.unwrap_or([0., TAU])
    }
    pub fn point(self, t: f64) -> P {
        let v = self.vector(t);
        P {
            x: self.center.x + v.x,
            y: self.center.y + v.y,
        }
    }
    pub fn vector(self, t: f64) -> P {
        let (s, c) = self.angle.sin_cos();
        let (y, x) = t.sin_cos();
        P {
            x: self.a * x * c - self.b * y * s,
            y: self.a * x * s + self.b * y * c,
        }
    }
    pub fn local(self, p: P) -> P {
        let (s, c) = self.angle.sin_cos();
        let (x, y) = (p.x - self.center.x, p.y - self.center.y);
        P {
            x: (x * c + y * s) / self.a,
            y: (y * c - x * s) / self.b,
        }
    }
    pub fn parameter(self, p: P) -> f64 {
        let q = self.local(p);
        q.y.atan2(q.x)
    }
    pub fn includes(self, p: P, eps: f64) -> bool {
        let Some([a, b]) = self.trim else { return true };
        let t = ((self.parameter(p) - a) * (b - a).signum()).rem_euclid(TAU);
        t <= (b - a).abs()
            || [a, b].iter().any(|&u| {
                let q = self.point(u);
                (q.x - p.x).hypot(q.y - p.y) <= eps
            })
    }
    /// Intersection with the supporting line, evaluated in the unit circle frame.
    pub fn line_hits(self, a: P, b: P) -> Vec<P> {
        let (u, v) = (self.local(a), self.local(b));
        let (x, y) = (v.x - u.x, v.y - u.y);
        let len = x.hypot(y);
        if len == 0. {
            return vec![];
        }
        let (nx, ny) = (-y / len, x / len);
        let d = nx * u.x + ny * u.y;
        if d.abs() > 1. + 1e-13 {
            return vec![];
        }
        let theta = ny.atan2(nx);
        let delta = d.clamp(-1., 1.).acos();
        [theta - delta, theta + delta]
            .map(|t| self.point(t))
            .to_vec()
    }

    /// Substitute the rational unit semicircles in the other conic.
    /// Two bounded intervals avoid the pole of tan(t/2) at pi.
    pub fn intersections(self, other: Self) -> Option<Vec<P>> {
        let mut hits = Vec::new();
        let d = other.local(self.center);
        let zero = Self {
            center: P { x: 0., y: 0. },
            ..other
        };
        let u = zero.local(self.vector(0.));
        let v = zero.local(self.vector(PI / 2.));
        for sign in [1., -1.] {
            let mut poly = [-1., 0., -2., 0., -1.];
            for (p, q, r) in [(d.x, u.x, v.x), (d.y, u.y, v.y)] {
                let coord = [p + sign * q, 2. * sign * r, p - sign * q];
                for (i, x) in coord.iter().enumerate() {
                    for (j, y) in coord.iter().enumerate() {
                        poly[i + j] += x * y;
                    }
                }
            }
            if poly.iter().all(|v| v.abs() < 1e-13) {
                return None;
            }
            for root in roots(&poly) {
                hits.push(self.point(2. * root.atan() + if sign < 0. { PI } else { 0. }));
            }
        }
        Some(hits)
    }
}

// Split at all stationary points so that even a tangent root is visited.
fn roots(c: &[f64]) -> Vec<f64> {
    if c.len() == 1 {
        return Vec::new();
    }
    let derivative: Vec<_> = c
        .iter()
        .enumerate()
        .skip(1)
        .map(|(i, x)| *x * i as f64)
        .collect();
    let mut bounds = vec![-1.];
    bounds.extend(roots(&derivative));
    bounds.push(1.);
    let at = |x: f64| c.iter().rev().fold(0., |y, v| y * x + v);
    let tol = c.iter().map(|x| x.abs()).sum::<f64>() * 1e-13;
    let mut out = vec![];
    for (i, &a) in bounds.iter().enumerate() {
        let y = at(a);
        if y.abs() <= tol {
            out.push(a);
            continue;
        }
        let Some(&b) = bounds.get(i + 1) else { break };
        if y * at(b) >= 0. || at(b).abs() <= tol {
            continue;
        }
        let (mut lo, mut hi) = (a, b);
        for _ in 0..60 {
            let m = (lo + hi) * 0.5;
            if y * at(m) > 0. { lo = m } else { hi = m }
        }
        out.push((lo + hi) * 0.5);
    }
    out
}
