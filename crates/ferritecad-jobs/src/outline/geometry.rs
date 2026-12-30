// SPDX-License-Identifier: MIT
use super::*;
use std::f64::consts::{PI, TAU};

pub(super) fn p(x: f64, y: f64) -> P {
    P { x, y }
}
pub(super) fn add(a: P, b: P) -> P {
    p(a.x + b.x, a.y + b.y)
}
pub(super) fn sub(a: P, b: P) -> P {
    p(a.x - b.x, a.y - b.y)
}
pub(super) fn mul(a: P, k: f64) -> P {
    p(a.x * k, a.y * k)
}
pub(super) fn len(a: P) -> f64 {
    a.x.hypot(a.y)
}
pub(super) fn unit(t: f64) -> P {
    p(t.cos(), t.sin())
}
pub(super) fn line(start: P, end: P) -> G {
    G::Line { start, end }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Map(pub f64, pub f64, pub f64, pub f64, pub f64, pub f64);
impl Map {
    pub fn scale(x: f64, y: f64) -> Self {
        Self(x, 0., 0., y, 0., 0.)
    }
    pub fn offset(at: P) -> Self {
        Self(1., 0., 0., 1., at.x, at.y)
    }
    pub fn rotate(t: f64) -> Self {
        let (s, c) = t.sin_cos();
        Self(c, s, -s, c, 0., 0.)
    }
    fn vector(self, q: P) -> P {
        p(self.0 * q.x + self.2 * q.y, self.1 * q.x + self.3 * q.y)
    }
    pub fn point(self, q: P) -> P {
        add(self.vector(q), p(self.4, self.5))
    }
    pub fn compose(self, r: Self) -> Self {
        let u = self.vector(p(r.0, r.1));
        let v = self.vector(p(r.2, r.3));
        let w = self.point(p(r.4, r.5));
        Self(u.x, u.y, v.x, v.y, w.x, w.y)
    }
    pub fn curve(self, g: &G) -> Result<G> {
        let (center, a, b, angle, trim) = match *g {
            G::Line { start, end } => return Ok(line(self.point(start), self.point(end))),
            G::Bezier { poles } => {
                return Ok(G::Bezier {
                    poles: poles.map(|q| self.point(q)),
                });
            }
            G::Ellipse {
                center,
                semi_a,
                semi_b,
                angle,
                trim,
            } => (center, semi_a, semi_b, angle, trim),
            G::Circle { center, radius } => (center, radius, radius, 0., None),
            G::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => (center, radius, radius, 0., Some([start_angle, end_angle])),
            _ => return Err(CadError::input("unsupported outline edge")),
        };
        if a <= 0. || b <= 0. {
            return Err(CadError::input("nonpositive radius"));
        }
        // Orthogonalise the two transformed radius vectors by diagonalising
        // M M^T. The determinant preserves traversal through a reflection.
        let center = self.point(center);
        let (s, c) = angle.sin_cos();
        let u = self.vector(p(a * c, a * s));
        let v = self.vector(p(-b * s, b * c));
        let det = u.x * v.y - u.y * v.x;
        let x = u.x * u.x + v.x * v.x;
        let y = u.y * u.y + v.y * v.y;
        let z = 2. * (u.x * u.y + v.x * v.y);
        let major = ((x + y + (x - y).hypot(z)) * 0.5).sqrt();
        let minor = det.abs() / major;
        if !major.is_finite() || !(1e-10..=1e10).contains(&minor) || major > 1e10 {
            return Err(CadError::input("invalid transformed radii"));
        }
        let round = (major - minor).abs() <= major * 1e-14;
        let angle = if round { 0. } else { 0.5 * z.atan2(x - y) };
        let (s, c) = angle.sin_cos();
        let phase = ((-s * u.x + c * u.y) / minor).atan2((c * u.x + s * u.y) / major);
        let trim = trim.map(|ts| ts.map(|t| phase + det.signum() * t));
        Ok(match (round, trim) {
            (true, None) => G::Circle {
                center,
                radius: major,
            },
            (true, Some([start_angle, end_angle])) => G::Arc {
                center,
                radius: major,
                start_angle,
                end_angle,
            },
            _ => G::Ellipse {
                center,
                semi_a: major,
                semi_b: minor,
                angle,
                trim,
            },
        })
    }
}

/// Exact extrema, including interior stationary points. Insertion size
/// must not change with the tessellation used to draw the preview.
pub(super) fn bounds(g: &G) -> Result<[P; 2]> {
    let mut lo = p(f64::INFINITY, f64::INFINITY);
    let mut hi = mul(lo, -1.);
    let mut take = |q: P| {
        lo.x = lo.x.min(q.x);
        lo.y = lo.y.min(q.y);
        hi.x = hi.x.max(q.x);
        hi.y = hi.y.max(q.y);
    };
    match *g {
        G::Line { start, end } => {
            take(start);
            take(end);
        }
        G::Bezier { poles } => {
            let [a, _, _, d] = poles;
            take(a);
            take(d);
            for [a, b, c, d] in [poles.map(|q| q.x), poles.map(|q| q.y)] {
                let (u, v, w) = (d - 3. * c + 3. * b - a, 2. * (a - 2. * b + c), b - a);
                let r = (v * v - 4. * u * w).sqrt();
                let roots = if u == 0. {
                    [-w / v, 0.]
                } else {
                    [(-v + r) / (2. * u), (-v - r) / (2. * u)]
                };
                for t in roots {
                    if t > 0. && t < 1. {
                        let [a, b, c, d] = poles;
                        let s = 1. - t;
                        take(add(
                            add(mul(a, s * s * s), mul(b, 3. * s * s * t)),
                            add(mul(c, 3. * s * t * t), mul(d, t * t * t)),
                        ));
                    }
                }
            }
        }
        _ => {
            let (o, a, b, angle, [t, h]) = match *g {
                G::Arc {
                    center,
                    radius,
                    start_angle,
                    end_angle,
                } => (center, radius, radius, 0., [start_angle, end_angle]),
                G::Circle { center, radius } => (center, radius, radius, 0., [0., TAU]),
                G::Ellipse {
                    center,
                    semi_a,
                    semi_b,
                    angle,
                    trim,
                } => (center, semi_a, semi_b, angle, trim.unwrap_or([0., TAU])),
                _ => return Err(CadError::input("unsupported outline curve")),
            };
            let (s, c) = angle.sin_cos();
            let x = (-b * s).atan2(a * c);
            let y = (b * c).atan2(a * s);
            let map = Map::offset(o)
                .compose(Map::rotate(angle))
                .compose(Map::scale(a, b));
            for u in [t, h, x, x + PI, y, y + PI] {
                if u == t || u == h || (u - t.min(h)).rem_euclid(TAU) <= (h - t).abs() {
                    take(map.point(unit(u)));
                }
            }
        }
    }
    if [lo.x, lo.y, hi.x, hi.y]
        .iter()
        .any(|v| !v.is_finite() || v.abs() > 1e10)
    {
        return Err(CadError::input("out of range outline coordinate"));
    }
    Ok([lo, hi])
}

pub(super) fn quadratic(a: P, b: P, c: P) -> G {
    G::Bezier {
        poles: [
            a,
            add(a, mul(sub(b, a), 2. / 3.)),
            add(c, mul(sub(b, c), 2. / 3.)),
            c,
        ],
    }
}
