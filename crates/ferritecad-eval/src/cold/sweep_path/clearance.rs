// SPDX-License-Identifier: MIT
//! Test the planar band before handing any wires to the solid builder.
//! At signed left offset n its derivative is (1 - n k) times the
//! centreline derivative. Once that factor is positive throughout,
//! distant overlaps require a crossing or contact of the band boundary.
use super::{CadError, Edge, G, P, Result, SketchLabels, delta, dot, left, length, unit};
use crate::regions::cubic;
use ferritecad_types::{Refusal, Spelling};
use std::f64::consts::FRAC_PI_8;

#[derive(Clone, Copy)]
enum Piece {
    Line(P, P),
    Arc(P, f64, f64, f64),
    Ellipse(ferritecad_kernel::Ellipse, f64, f64),
    Cubic([P; 4]),
}

fn shift(p: P, n: P, r: f64) -> P {
    P {
        x: p.x + n.x * r,
        y: p.y + n.y * r,
    }
}
fn polar(a: f64) -> P {
    P {
        x: a.cos(),
        y: a.sin(),
    }
}

impl Piece {
    fn halves(self) -> [Self; 2] {
        match self {
            Self::Line(a, b) => {
                let mid = shift(a, delta(b, a), 0.5);
                [Self::Line(a, mid), Self::Line(mid, b)]
            }
            Self::Arc(c, r, a, b) => [
                Self::Arc(c, r, a, a.midpoint(b)),
                Self::Arc(c, r, a.midpoint(b), b),
            ],
            Self::Ellipse(e, a, b) => [
                Self::Ellipse(e, a, a.midpoint(b)),
                Self::Ellipse(e, a.midpoint(b), b),
            ],
            Self::Cubic(span) => cubic::split(span).map(Self::Cubic),
        }
    }

    fn ends(self, n: f64) -> [P; 2] {
        let offset = |a, b| shift(a, left(unit(b)), n);
        match self {
            Self::Line(a, b) => [offset(a, delta(b, a)), offset(b, delta(b, a))],
            Self::Arc(c, r, a, b) => [a, b].map(|t| shift(c, polar(t), r - n * (b - a).signum())),
            Self::Ellipse(e, a, b) => {
                let [u, _, v] = self.directions();
                [offset(e.point(a), u), offset(e.point(b), v)]
            }
            Self::Cubic([a, b, c, d]) => [offset(a, delta(b, a)), offset(d, delta(d, c))],
        }
    }

    // Every tangent lies in the cone of the derivative controls. Restrict
    // arcs and cubic spans first so this cone is narrower than a right angle.
    fn directions(self) -> [P; 3] {
        match self {
            Self::Line(a, b) => [delta(b, a); 3],
            Self::Arc(_, _, a, b) => [a, a.midpoint(b), b].map(|t| {
                let d = left(polar(t));
                if b > a { d } else { delta(P::ORIGIN, d) }
            }),
            Self::Ellipse(e, a, b) => [a, a.midpoint(b), b]
                .map(|t| e.vector(t + std::f64::consts::FRAC_PI_2 * (b - a).signum())),
            Self::Cubic([a, b, c, d]) => [delta(b, a), delta(c, b), delta(d, c)],
        }
    }
}

fn partition(
    curve: Piece,
    reach: [f64; 2],
    eps: f64,
    depth: u8,
    out: &mut Vec<Piece>,
) -> std::result::Result<(), f64> {
    match curve {
        Piece::Line(..) => {}
        Piece::Arc(_, r, a, b) => {
            let inside = if b > a { reach[1] } else { -reach[0] };
            if r <= inside + eps {
                return Err(r);
            }
            if (a - b).abs() > FRAC_PI_8 {
                for half in curve.halves() {
                    partition(half, reach, eps, depth + 1, out)?
                }
                return Ok(());
            }
        }
        Piece::Ellipse(e, a, b) => {
            let inside = if b > a { reach[1] } else { -reach[0] };
            let [u, _, v] = curve.directions();
            let r = |d| length(d).powi(3) / (e.a * e.b);
            let min = r(u).min(r(v));
            if min <= inside + eps {
                return Err(min);
            }
            // Split until both the tangent cone and local curvature are bounded.
            let (lo, hi) = (a.min(b), a.max(b));
            let axis = if e.a >= e.b {
                0.
            } else {
                std::f64::consts::FRAC_PI_2
            };
            let critical = lo + (axis - lo).rem_euclid(std::f64::consts::PI);
            let bound = e.a.min(e.b).powi(2) / e.a.max(e.b);
            if critical <= hi && bound <= inside + eps {
                return Err(bound);
            }
            if hi - lo > FRAC_PI_8 || dot(unit(u), unit(v)) < FRAC_PI_8.cos() {
                if depth >= 32 {
                    return Err(min);
                }
                for half in curve.halves() {
                    partition(half, reach, eps, depth + 1, out)?
                }
                return Ok(());
            }
        }
        Piece::Cubic([a, _, _, d]) => {
            let axis = unit(delta(d, a));
            let ds = curve.directions();
            // C' has controls 3 D_i, C'' has controls 6 (D_{i+1}-D_i).
            // Bound the signed numerator by all control pairs and speed
            // from below by projection onto the chord.
            let min = ds
                .iter()
                .map(|v| dot(*v, axis))
                .fold(f64::INFINITY, f64::min);
            let dd = [delta(ds[1], ds[0]), delta(ds[2], ds[1])];
            let narrow = ds
                .iter()
                .all(|v| dot(*v, axis) > FRAC_PI_8.cos() * length(*v));
            let safe = |v, w, speed: f64| {
                let k = dot(left(v), w) * 2. / 3.;
                k * (if k > 0. {
                    reach[1] + eps
                } else {
                    reach[0] - eps
                }) < speed.powi(3)
            };
            if !narrow || !ds.iter().all(|v| dd.iter().all(|w| safe(*v, *w, min))) {
                for (v, w) in [(ds[0], dd[0]), (ds[2], dd[1])] {
                    if !safe(v, w, length(v)) {
                        let cross = dot(left(v), w).abs();
                        return Err(if cross > 0. {
                            1.5 * length(v).powi(3) / cross
                        } else {
                            0.
                        });
                    }
                }
                if depth >= 32 {
                    return Err(0.);
                }
                for half in curve.halves() {
                    partition(half, reach, eps, depth + 1, out)?
                }
                return Ok(());
            }
        }
    }
    out.push(curve);
    Ok(())
}

#[derive(Clone, Copy)]
struct Side {
    curve: Piece,
    n: f64,
    edge: usize,
}

impl Side {
    fn halves(self) -> [Self; 2] {
        self.curve.halves().map(|curve| Self { curve, ..self })
    }
    fn chord(self) -> P {
        let [a, b] = self.curve.ends(self.n);
        delta(b, a)
    }

    // Bound projection by the chord plus the largest possible lateral
    // drift. The whole offset has the same tangent cone as the path.
    fn range(self, axis: P) -> (f64, f64) {
        let [a, b] = self.curve.ends(self.n);
        let v = delta(b, a);
        let mut drift = 0_f64;
        for d in self.curve.directions() {
            drift = drift.max((dot(left(v), d) / dot(v, d)).abs());
        }
        let extra = 0.5 * drift * dot(left(v), axis).abs();
        let (x, y) = (dot(a, axis), dot(b, axis));
        (x.min(y) - extra, x.max(y) + extra)
    }
}

fn touches(a: Side, b: Side, eps: f64, depth: u8) -> bool {
    let (p, q) = (a.chord(), b.chord());
    for axis in [unit(p), left(unit(p)), unit(q), left(unit(q))] {
        let (lo, hi) = a.range(axis);
        let (l, h) = b.range(axis);
        if lo > h + eps || l > hi + eps {
            return false;
        }
    }
    if depth >= 88 || length(p).max(length(q)) <= eps {
        return true;
    }
    let (long, other) = if length(p) > length(q) {
        (a, b)
    } else {
        (b, a)
    };
    long.halves()
        .into_iter()
        .any(|h| touches(h, other, eps, depth + 1))
}

// For a left turn through theta, the offset n meets the bisector
// n tan(theta/2) before the joint. A negative cut extends the side.
// Store both ends of each straight run, including the closed seam.
fn mitres(
    path: &[Edge],
    closed: bool,
    reach: [f64; 2],
    tol: ferritecad_types::Tolerance,
    labels: &SketchLabels,
) -> Result<Vec<[f64; 2]>> {
    // The sketch solver leaves about 1e-11 radian at a Tangent joint, above
    // the angular tolerance. Beside a curve accept any turn that moves no
    // wall by more than the linear tolerance.
    let tangent = tol.linear() / reach[0].abs().max(reach[1].abs());
    let mut cuts = Vec::new();
    for i in 1..path.len() + usize::from(closed) {
        let j = i % path.len();
        let (a, b) = (&path[i - 1], &path[j]);
        let u = super::frame(&a.geometry, true).1;
        let v = super::frame(&b.geometry, false).1;
        let turn = dot(left(u), v).atan2(dot(u, v));
        if turn.abs() <= tol.angular() {
            continue;
        }
        let names = || (labels.curve(a.label), labels.curve(b.label));
        if !turn.is_finite() || std::f64::consts::PI - turn.abs() <= tol.angular() {
            let (a, b) = names();
            return Err(CadError::invalid(
                Refusal::new(format!("{a} and {b} turn back through "))
                    .degrees(180.)
                    .then(", change the path direction"),
            ));
        }
        if !matches!((&a.geometry, &b.geometry), (G::Line { .. }, G::Line { .. })) {
            if turn.abs() <= tangent {
                continue;
            }
            let (a, b) = names();
            return Err(CadError::invalid(
                Refusal::new(format!("{a} and {b} meet at a "))
                    .number(turn.abs().to_degrees(), Spelling::ShortDegreeSign)
                    .then(" turn, insert a short tangent line or round the joint"),
            ));
        }
        if cuts.is_empty() {
            cuts.resize(path.len(), [0.; 2]);
        }
        let cut = (turn * 0.5).tan();
        cuts[i - 1][1] = cut;
        cuts[j][0] = cut;
    }
    Ok(cuts)
}

pub(super) fn check(
    path: &[Edge],
    closed: bool,
    reach: [f64; 2],
    tol: ferritecad_types::Tolerance,
    labels: &SketchLabels,
) -> Result<Vec<[f64; 2]>> {
    let eps = tol.linear();
    let cuts = mitres(path, closed, reach, tol, labels)?;
    let mut boundary = Vec::new();
    for (edge, e) in path.iter().enumerate() {
        let mut parts = Vec::new();
        let mut add = |curve| {
            partition(curve, reach, eps, 0, &mut parts).map_err(|r| {
                CadError::invalid(
                    Refusal::new(labels.curve(e.label))
                        .then(" has insufficient bend radius (")
                        .mm(r)
                        .then(") for offsets ")
                        .number(reach[0], Spelling::ImplicitMillimeters)
                        .then(" to ")
                        .mm(reach[1])
                        .then(", increase the radius or reduce the profile"),
                )
            })
        };
        match &e.geometry {
            G::Line { start, end } => {
                if let Some([a, b]) = cuts.get(edge) {
                    // Minimise the remaining length over the entire section.
                    // Opposite turns can cancel at the same offset.
                    let need = ((a + b) * reach[0]).max((a + b) * reach[1]);
                    let have = length(delta(*end, *start));
                    if have <= need + eps {
                        return Err(CadError::invalid(
                            Refusal::new(labels.curve(e.label))
                                .then(" is ")
                                .number(have, Spelling::ShortMillimeters)
                                .then(" long, its corners need more than ")
                                .number(need, Spelling::ShortMillimeters),
                        ));
                    }
                }
                add(Piece::Line(*start, *end))?;
            }
            G::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => add(Piece::Arc(*center, *radius, *start_angle, *end_angle))?,
            G::Ellipse(el) => {
                let [a, b] = el.span();
                if el.trim.is_none() && e.stored_end(false) {
                    add(Piece::Ellipse(*el, b, a))?
                } else {
                    add(Piece::Ellipse(*el, a, b))?
                }
            }
            G::Spline(s) => {
                for span in &s.spans {
                    add(Piece::Cubic(*span))?
                }
            }
            _ => unreachable!("checked path geometry"),
        }
        boundary.extend(parts.into_iter().map(|curve| Side {
            curve,
            n: reach[0],
            edge,
        }));
    }
    let count = boundary.len();
    for i in (0..count).rev() {
        boundary.push(Side {
            n: reach[1],
            ..boundary[i]
        })
    }
    if !closed {
        for (i, end) in [(0, 0), (count - 1, 1)] {
            let side = boundary[i];
            let [a, b] = reach.map(|n| side.curve.ends(n)[end]);
            boundary.push(Side {
                curve: Piece::Line(a, b),
                n: 0.,
                edge: side.edge,
            });
        }
    }
    // Caps already have their final positions. Trim or extend each line
    // on the two offsets separately before comparing distant pieces.
    if !cuts.is_empty() {
        for side in &mut boundary[..2 * count] {
            if let Piece::Line(a, b) = side.curve {
                let direction = unit(delta(b, a));
                let [p, q] = side.curve.ends(side.n);
                let [start, end] = cuts[side.edge];
                side.curve = Piece::Line(
                    shift(p, direction, side.n * start),
                    shift(q, direction, -side.n * end),
                );
                side.n = 0.;
            }
        }
    }
    for (i, &a) in boundary.iter().enumerate() {
        for (j, &b) in boundary.iter().enumerate().skip(i + 1) {
            // Smooth neighbours have a common monotone projection.
            // Mitred lines meet only at their joint. Caps are normal
            // to the adjacent tangents.
            let adjacent = if j < 2 * count {
                i / count == j / count && (j == i + 1 || closed && j - i == count - 1)
            } else if j == 2 * count {
                i == 0 || i == 2 * count - 1
            } else {
                i == count - 1 || i == count
            };
            if !adjacent && touches(a, b, eps, 0) {
                return Err(CadError::invalid(
                    Refusal::new(labels.curve(path[a.edge].label))
                        .then(" and ")
                        .then(labels.curve(path[b.edge].label))
                        .then(" overlap within ")
                        .mm(eps)
                        .then(" along the swept profile, separate the path sections"),
                ));
            }
        }
    }
    Ok(cuts)
}
