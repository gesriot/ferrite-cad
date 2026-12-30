// SPDX-License-Identifier: MIT
//! A third point is a circle of radius zero. This also covers a circle
//! through the cursor tangent to the first two picked supports.
use ferritecad_document::{Point2 as P, SketchGeometry as G};

#[derive(Clone, Copy)]
enum Support {
    Line(P, f64),
    Circle(P, f64),
}

fn distance(a: P, b: P) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}
fn dot(a: P, b: P) -> f64 {
    a.x * b.x + a.y * b.y
}
fn delta(a: P, b: P) -> P {
    P {
        x: a.x - b.x,
        y: a.y - b.y,
    }
}
fn along(a: P, b: P, t: f64) -> P {
    P {
        x: a.x + t * b.x,
        y: a.y + t * b.y,
    }
}

impl Support {
    fn from(g: &G, origin: P) -> Option<Self> {
        match *g {
            G::Line { start, end } => {
                let length = distance(start, end);
                if length <= 1e-9 {
                    return None;
                }
                let n = P {
                    x: (start.y - end.y) / length,
                    y: (end.x - start.x) / length,
                };
                Some(Self::Line(n, dot(n, delta(start, origin))))
            }
            G::Circle { center, radius } => Some(Self::Circle(delta(center, origin), radius)),
            G::Point { at } => Some(Self::Circle(delta(at, origin), 0.)),
            _ => None,
        }
    }

    // Subtract the first squared distance equation from all the others.
    // Each remaining row is linear in (centre x, centre y, radius).
    fn row(self, sign: f64) -> [f64; 4] {
        match self {
            Self::Line(n, h) => [n.x, n.y, -sign, h],
            Self::Circle(p, r) => [2. * p.x, 2. * p.y, 2. * sign * r, dot(p, p) - r * r],
        }
    }

    fn score(self, center: P, r: f64, sign: f64, pick: P) -> Option<f64> {
        let hit = match self {
            Self::Line(n, h) => {
                if (dot(n, center) - h - sign * r).abs() > 1e-7 {
                    return None;
                }
                along(center, n, -sign * r)
            }
            Self::Circle(p, radius) => {
                let gap = r + sign * radius;
                if gap.abs() < 1e-9 || (distance(p, center) - gap.abs()).abs() > 1e-7 {
                    return None;
                }
                along(center, delta(p, center), r / gap)
            }
        };
        Some(distance(pick, hit).powi(2))
    }
}

fn cross(a: [f64; 4], b: [f64; 4]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn candidates(supports: [Support; 3], signs: [f64; 3]) -> Vec<(P, f64)> {
    let mut base = None;
    let mut rows = Vec::new();
    for (s, sign) in supports.into_iter().zip(signs) {
        let row = s.row(sign);
        if matches!(s, Support::Line(..)) {
            rows.push(row)
        } else if let Some(first) = base {
            let first: [f64; 4] = first;
            rows.push(std::array::from_fn(|i| row[i] - first[i]));
        } else {
            base = Some(row)
        }
    }
    let (u, v) = (rows[0], rows[1]);
    let dir = cross(u, v);
    // Eliminate the two best-conditioned columns, leaving one free parameter.
    let mut k = 0;
    for i in [1, 2] {
        if dir[i].abs() > dir[k].abs() {
            k = i
        }
    }
    let det = dir[k];
    if det.abs() < 1e-12 {
        return vec![];
    }
    let (i, j) = ((k + 1) % 3, (k + 2) % 3);
    let mut origin = [0.; 3];
    origin[i] = (u[3] * v[j] - v[3] * u[j]) / det;
    origin[j] = (u[i] * v[3] - v[i] * u[3]) / det;
    let [x, y, r] = origin;
    let [dx, dy, dr] = dir.map(|d| d / det);
    let roots = if let Some([a, b, c, h]) = base {
        let aa = dx * dx + dy * dy - dr * dr;
        let bb = 2. * (x * dx + y * dy - r * dr) - a * dx - b * dy - c * dr;
        let cc = x * x + y * y - r * r - a * x - b * y - c * r + h;
        if aa.abs() < 1e-14 {
            if bb.abs() < 1e-14 {
                return vec![];
            }
            vec![-cc / bb]
        } else {
            let disc = bb * bb - 4. * aa * cc;
            if disc < -1e-12 * bb.powi(2).max(1.) {
                return vec![];
            }
            let q = -0.5 * (bb + disc.max(0.).sqrt().copysign(bb));
            if q == 0. {
                vec![0.]
            } else {
                vec![q / aa, cc / q]
            }
        }
    } else {
        let [a, b, c, h] = rows[2];
        let denom = a * dx + b * dy + c * dr;
        if denom.abs() < 1e-12 {
            return vec![];
        }
        vec![(h - a * x - b * y - c * r) / denom]
    };
    roots
        .into_iter()
        .map(|t| {
            (
                P {
                    x: x + t * dx,
                    y: y + t * dy,
                },
                r + t * dr,
            )
        })
        .collect()
}

pub(super) fn through(picks: [(&G, P); 3]) -> Option<G> {
    let origin = picks[0].1;
    let [a, b, c] = picks.map(|(g, _)| Support::from(g, origin));
    let supports = [a?, b?, c?];
    let mut best = None;
    let mut cost = f64::INFINITY;
    for mask in 0..8 {
        let signs = [1, 2, 4].map(|bit| if mask & bit == 0 { 1. } else { -1. });
        for (center, radius) in candidates(supports, signs) {
            if !(radius > 1e-7 && radius.is_finite()) {
                continue;
            }
            let score: Option<f64> = (0..3)
                .map(|i| supports[i].score(center, radius, signs[i], delta(picks[i].1, origin)))
                .sum();
            if let Some(score) = score
                && score < cost
            {
                cost = score;
                best = Some(G::Circle {
                    center: along(origin, center, 1.),
                    radius,
                });
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contact_points_choose_between_opposite_solutions_even_far_from_the_origin() {
        for offset in [0., 100_000.] {
            let at = |x, y| P {
                x: x + offset,
                y: y - offset,
            };
            let line = G::Line {
                start: at(-20., 0.),
                end: at(20., 0.),
            };
            let cross = G::Line {
                start: at(0., -20.),
                end: at(0., 20.),
            };
            let side = G::Line {
                start: at(10., -20.),
                end: at(10., 20.),
            };
            for s in [-1., 1.] {
                let b = at(0., 5. * s);
                let c = at(10., 5. * s);
                let left = G::Circle {
                    center: at(-3., 5. * s),
                    radius: 3.,
                };
                let right = G::Circle {
                    center: at(13., 5. * s),
                    radius: 3.,
                };
                let outside = G::Circle {
                    center: at(5., 13. * s),
                    radius: 3.,
                };
                let third = G::Point { at: at(8., 9. * s) };
                for picks in [
                    [(&line, at(5., 0.)), (&cross, b), (&side, c)],
                    [(&line, at(5., 0.)), (&cross, b), (&third, at(8., 9. * s))],
                    [(&line, at(5., 0.)), (&left, b), (&right, c)],
                    [(&outside, at(5., 10. * s)), (&left, b), (&right, c)],
                ] {
                    let result = through(picks);
                    assert!(
                        matches!(result,Some(G::Circle{center,radius}) if
                        distance(center,at(5.,5.*s))<1e-7 && (radius-5.).abs()<1e-7),
                        "{result:?}"
                    );
                }
            }
        }
    }
}
