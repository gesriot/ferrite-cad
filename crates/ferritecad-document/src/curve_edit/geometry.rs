// SPDX-License-Identifier: MIT
//! Use directed distance for lines and circles, scaled parameter for ellipses.
//! Only the curve being extended can meet a target beyond its drawn extent.
use crate::{Point2, SketchGeometry as Geometry};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug)]
enum Support {
    Elliptic(ferritecad_kernel::Ellipse, f64, f64),
    Line {
        start: Point2,
        unit: Point2,
    },
    Round {
        center: Point2,
        radius: f64,
        start: f64,
        sign: f64,
    },
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Path {
    support: Support,
    pub length: f64,
    pub closed: bool,
}

fn delta(a: Point2, b: Point2) -> Point2 {
    Point2 {
        x: a.x - b.x,
        y: a.y - b.y,
    }
}

fn along(origin: Point2, unit: Point2, length: f64) -> Point2 {
    Point2 {
        x: origin.x + unit.x * length,
        y: origin.y + unit.y * length,
    }
}

fn cross(a: Point2, b: Point2) -> f64 {
    a.x * b.y - a.y * b.x
}

pub(super) fn distance(a: Point2, b: Point2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn planar(p: Point2) -> ferritecad_kernel::PlanarPoint {
    ferritecad_kernel::PlanarPoint { x: p.x, y: p.y }
}
fn local(p: ferritecad_kernel::PlanarPoint) -> Point2 {
    Point2 { x: p.x, y: p.y }
}
impl Path {
    pub fn elliptic(self) -> bool {
        matches!(self.support, Support::Elliptic(..))
    }
    pub fn sweep_sign(self) -> Option<f64> {
        match self.support {
            Support::Elliptic(_, _, sign) | Support::Round { sign, .. } => Some(sign),
            Support::Line { .. } => None,
        }
    }

    pub fn new(g: &Geometry, eps: f64) -> Option<Self> {
        use Support::*;
        let (support, length) = match *g {
            Geometry::Ellipse { .. } => {
                let e = g.ellipse()?;
                let [a, b] = e.span();
                (Elliptic(e, a, (b - a).signum()), (b - a).abs() * e.a)
            }
            Geometry::Point { .. } => return None,
            Geometry::Line { start, end } => {
                let length = distance(start, end);
                if length <= eps {
                    return None;
                }
                let v = delta(end, start);
                let unit = Point2 {
                    x: v.x / length,
                    y: v.y / length,
                };
                (Line { start, unit }, length)
            }
            Geometry::Circle { center, radius } if radius > eps => (
                Round {
                    center,
                    radius,
                    start: 0.,
                    sign: 1.,
                },
                TAU * radius,
            ),
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } if radius > eps => {
                let sweep = end_angle - start_angle;
                if sweep.abs() >= TAU {
                    return None;
                }
                (
                    Round {
                        center,
                        radius,
                        start: start_angle,
                        sign: sweep.signum(),
                    },
                    radius * sweep.abs(),
                )
            }
            _ => return None,
        };
        (length.is_finite() && length > eps).then_some(Self {
            support,
            length,
            closed: matches!(
                g,
                Geometry::Circle { .. } | Geometry::Ellipse { trim: None, .. }
            ),
        })
    }

    pub fn period(self) -> Option<f64> {
        match self.support {
            Support::Elliptic(e, ..) => Some(TAU * e.a),
            Support::Round { radius, .. } => Some(TAU * radius),
            Support::Line { .. } => None,
        }
    }

    pub fn tangent(self, t: f64) -> Point2 {
        match self.support {
            Support::Elliptic(e, start, sign) => {
                let v = local(e.vector(start + sign * t / e.a + std::f64::consts::FRAC_PI_2));
                let k = sign / v.x.hypot(v.y);
                Point2 {
                    x: v.x * k,
                    y: v.y * k,
                }
            }
            Support::Line { unit, .. } => unit,
            Support::Round {
                radius,
                start,
                sign,
                ..
            } => {
                let (y, x) = (start + sign * t / radius).sin_cos();
                Point2 {
                    x: -sign * y,
                    y: sign * x,
                }
            }
        }
    }

    pub fn point(self, t: f64) -> Point2 {
        match self.support {
            Support::Elliptic(e, start, sign) => local(e.point(start + sign * t / e.a)),
            Support::Line { start, unit } => along(start, unit, t),
            Support::Round {
                center,
                radius,
                start,
                sign,
            } => {
                let (y, x) = (start + sign * t / radius).sin_cos();
                along(center, Point2 { x, y }, radius)
            }
        }
    }

    pub fn piece(self, a: f64, b: f64) -> Geometry {
        match self.support {
            Support::Elliptic(e, start, sign) => Geometry::Ellipse {
                center: local(e.center),
                semi_a: e.a,
                semi_b: e.b,
                angle: e.angle,
                trim: Some([start + sign * a / e.a, start + sign * b / e.a]),
            },
            Support::Line { .. } => Geometry::Line {
                start: self.point(a),
                end: self.point(b),
            },
            Support::Round {
                center,
                radius,
                start,
                sign,
            } => Geometry::Arc {
                center,
                radius,
                start_angle: start + sign * a / radius,
                end_angle: start + sign * b / radius,
            },
        }
    }

    // Snap to an end before taking a periodic angle across the seam.
    pub fn parameter(self, p: Point2, eps: f64) -> Option<f64> {
        if distance(p, self.point(0.)) <= eps {
            return Some(0.);
        }
        if !self.closed && distance(p, self.point(self.length)) <= eps {
            return Some(self.length);
        }
        let t = self.projection(p);
        (distance(p, self.point(t)) <= eps).then_some(t)
    }

    pub(super) fn projection(self, p: Point2) -> f64 {
        match self.support {
            Support::Elliptic(e, start, sign) => {
                ((e.parameter(planar(p)) - start) * sign).rem_euclid(TAU) * e.a
            }
            Support::Line { start, unit } => {
                let d = delta(p, start);
                d.x * unit.x + d.y * unit.y
            }
            Support::Round {
                center,
                radius,
                start,
                sign,
            } => {
                let v = delta(p, center);
                ((v.y.atan2(v.x) - start) * sign).rem_euclid(TAU) * radius
            }
        }
    }

    pub fn nearest(self, p: Point2) -> f64 {
        let t = self.projection(p);
        if self.contains(t) {
            t
        } else if distance(p, self.point(0.)) < distance(p, self.point(self.length)) {
            0.
        } else {
            self.length
        }
    }

    pub fn contains(self, t: f64) -> bool {
        (0. ..=self.length).contains(&t)
    }

    // The ball around the first control point contains the entire span.
    // A smaller distance requires subdivision before ruling out a cut.
    pub(super) fn may_meet(self, span: [Point2; 4], extend: bool, eps: f64, depth: u8) -> bool {
        let p = span[0];
        let radius = span.iter().map(|&q| distance(q, p)).fold(0., f64::max);
        let t = if extend {
            self.projection(p)
        } else {
            self.nearest(p)
        };
        let gap = distance(p, self.point(t));
        if gap > radius + eps {
            return false;
        }
        if gap <= eps || depth == 0 || radius <= eps {
            return true;
        }
        crate::spline::bisect(span)
            .into_iter()
            .any(|part| self.may_meet(part, extend, eps, depth - 1))
    }

    pub fn intersections(self, other: Self, eps: f64) -> Vec<Point2> {
        use Support::*;
        match (self.support, other.support) {
            (Elliptic(e, ..), g) | (g, Elliptic(e, ..)) => match g {
                Line { start, unit } => e.line_hits(planar(start), planar(along(start, unit, 1.))),
                Round { center, radius, .. } => e
                    .intersections(ferritecad_kernel::Ellipse {
                        center: planar(center),
                        a: radius,
                        b: radius,
                        angle: 0.,
                        trim: None,
                    })
                    .unwrap_or_default(),
                Elliptic(q, ..) => e.intersections(q).unwrap_or_default(),
            }
            .into_iter()
            .map(local)
            .collect(),
            (Line { start: p, unit: u }, Line { start: q, unit: v }) => {
                let det = cross(u, v);
                if det == 0. {
                    return vec![];
                }
                vec![along(p, u, cross(delta(q, p), v) / det)]
            }
            (Line { start, unit }, Round { center, radius, .. })
            | (Round { center, radius, .. }, Line { start, unit }) => {
                let v = delta(center, start);
                let foot = along(start, unit, v.x * unit.x + v.y * unit.y);
                chord(foot, unit, radius, cross(v, unit).abs(), eps)
            }
            (
                Round {
                    center: a,
                    radius: r,
                    ..
                },
                Round {
                    center: b,
                    radius: s,
                    ..
                },
            ) => {
                let d = distance(a, b);
                if d <= eps || d > r + s + eps || d < (r - s).abs() - eps {
                    return vec![];
                }
                let v = delta(b, a);
                let unit = Point2 {
                    x: v.x / d,
                    y: v.y / d,
                };
                let offset = 0.5 * (d + (r - s) * (r + s) / d);
                chord(
                    along(a, unit, offset),
                    Point2 {
                        x: -unit.y,
                        y: unit.x,
                    },
                    r,
                    offset.abs(),
                    eps,
                )
            }
        }
    }
}

fn chord(mid: Point2, unit: Point2, r: f64, offset: f64, eps: f64) -> Vec<Point2> {
    if offset > r + eps {
        return vec![];
    }
    let half = ((r - offset).max(0.) * (r + offset)).sqrt();
    if half <= eps / 2. {
        vec![mid]
    } else {
        vec![along(mid, unit, -half), along(mid, unit, half)]
    }
}

// Offset computations use oriented paths. Reversing a path only changes the
// traversal, never the stored source curve.
impl Path {
    pub fn reversed(self) -> Self {
        let support = match self.support {
            Support::Elliptic(e, a, s) => Support::Elliptic(e, a + s * self.length / e.a, -s),
            Support::Line { unit, .. } => Support::Line {
                start: self.point(self.length),
                unit: Point2 {
                    x: -unit.x,
                    y: -unit.y,
                },
            },
            Support::Round {
                center,
                radius,
                start,
                sign,
            } => Support::Round {
                center,
                radius,
                start: start + sign * self.length / radius,
                sign: -sign,
            },
        };
        Self { support, ..self }
    }

    pub fn left(self, t: f64, p: Point2) -> f64 {
        let d = delta(p, self.point(t));
        match self.support {
            Support::Elliptic(..) => cross(self.tangent(t), d),
            Support::Line { unit, .. } => cross(unit, d),
            Support::Round {
                radius,
                start,
                sign,
                ..
            } => {
                let (y, x) = (start + sign * t / radius).sin_cos();
                -sign * (d.x * x + d.y * y)
            }
        }
    }

    pub fn signed_area(self, origin: Point2) -> f64 {
        let chord = cross(
            delta(self.point(0.), origin),
            delta(self.point(self.length), origin),
        );
        let segment = match self.support {
            Support::Elliptic(e, _, s) => {
                let sweep = s * self.length / e.a;
                e.a * e.b * (sweep - sweep.sin())
            }
            Support::Line { .. } => 0.,
            Support::Round { radius, sign, .. } => {
                let sweep = sign * self.length / radius;
                radius * radius * (sweep - sweep.sin())
            }
        };
        (chord + segment) * 0.5
    }

    pub fn shifted(self, left: f64, eps: f64) -> Option<Self> {
        match self.support {
            Support::Elliptic(..) => None,
            Support::Line { start, unit } => Some(Self {
                support: Support::Line {
                    start: along(
                        start,
                        Point2 {
                            x: -unit.y,
                            y: unit.x,
                        },
                        left,
                    ),
                    unit,
                },
                ..self
            }),
            Support::Round {
                center,
                radius,
                start,
                sign,
            } => {
                let r = radius - sign * left;
                (r > eps).then_some(Self {
                    support: Support::Round {
                        center,
                        radius: r,
                        start,
                        sign,
                    },
                    length: self.length / radius * r,
                    ..self
                })
            }
        }
    }

    // Use the turn nearest this end. A small extension through angle zero
    // must not turn into a nearly complete arc.
    pub fn near_end(self, p: Point2, end: f64) -> f64 {
        let t = self.projection(p);
        match self.period() {
            Some(turn) => t + ((end - t) / turn).round() * turn,
            None => t,
        }
    }

    pub fn offset_piece(self, a: f64, b: f64, eps: f64) -> Option<Geometry> {
        if self.closed
            && let Support::Round { center, radius, .. } = self.support
        {
            return Some(Geometry::Circle { center, radius });
        }
        if b - a <= eps || self.period().is_some_and(|turn| b - a >= turn - eps) {
            return None;
        }
        let g = self.piece(a, b);
        Self::new(&g, eps).map(|_| g)
    }
}
