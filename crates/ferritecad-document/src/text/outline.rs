// SPDX-License-Identifier: MIT
//! Convert directed font contours to disjoint boundaries before the sketch's
//! parity test. Split at intersections, then retain only transitions to zero
//! winding. The kernel receives subcurves of the original Béziers.
use super::text_id;
use crate::{Point2 as P, spline::bisect as split};
use ferritecad_types::{CadError, Result, StableEntityId as Id};
type Span = [P; 4];
const EPS: f64 = 1e-9;

fn mix(a: P, b: P, t: f64) -> P {
    P {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
    }
}
fn delta(a: P, b: P) -> P {
    P {
        x: a.x - b.x,
        y: a.y - b.y,
    }
}
fn norm(p: P) -> f64 {
    p.x.abs().max(p.y.abs())
}
fn cross(a: P, b: P) -> f64 {
    a.x * b.y - a.y * b.x
}
fn cut([a, b, c, d]: Span, t: f64) -> [Span; 2] {
    let (u, v, w) = (mix(a, b, t), mix(b, c, t), mix(c, d, t));
    let (l, r) = (mix(u, v, t), mix(v, w, t));
    let m = mix(l, r, t);
    [[a, u, l, m], [m, r, w, d]]
}
fn line(s: Span) -> bool {
    s[0] == s[1] && s[2] == s[3]
}
fn part(s: Span, l: f64, h: f64) -> Span {
    if l == 0. && h == 1. {
        return s;
    }
    if line(s) {
        let a = mix(s[0], s[3], l);
        let b = mix(s[0], s[3], h);
        return [a, a, b, b];
    }
    let left = if h == 1. { s } else { cut(s, h)[0] };
    if l == 0. { left } else { cut(left, l / h)[1] }
}

#[derive(Clone, Copy)]
struct Section {
    s: Span,
    lo: f64,
    hi: f64,
}
impl Section {
    fn new(s: Span) -> Self {
        Self { s, lo: 0., hi: 1. }
    }
    fn halves(self) -> [Self; 2] {
        let [a, b] = split(self.s);
        let mid = (self.lo + self.hi) * 0.5;
        [
            Self {
                s: a,
                hi: mid,
                ..self
            },
            Self {
                s: b,
                lo: mid,
                ..self
            },
        ]
    }
    fn error(self) -> f64 {
        if line(self.s) {
            return 0.;
        }
        let [a, b, c, d] = self.s;
        norm(delta(b, mix(a, d, 1. / 3.))).max(norm(delta(c, mix(a, d, 2. / 3.))))
    }
    fn parameter(self, t: f64) -> f64 {
        self.lo + (self.hi - self.lo) * t.clamp(0., 1.)
    }
}

fn bounds(s: Span) -> [f64; 4] {
    let mut b = [s[0].x, s[0].x, s[0].y, s[0].y];
    for p in &s[1..] {
        b = [b[0].min(p.x), b[1].max(p.x), b[2].min(p.y), b[3].max(p.y)];
    }
    b
}
fn separate(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] > b[1] || a[1] < b[0] || a[2] > b[3] || a[3] < b[2]
}

fn intersections(
    a: Section,
    b: Section,
    hits: &mut Vec<(f64, f64)>,
    budget: &mut usize,
) -> Result<()> {
    *budget = budget
        .checked_sub(1)
        .ok_or_else(|| CadError::input("Too many overlapping text outlines."))?;
    if separate(bounds(a.s), bounds(b.s)) {
        return Ok(());
    }
    let (ea, eb) = (a.error(), b.error());
    if ea.max(eb) > EPS {
        if a.hi - a.lo <= f64::EPSILON || b.hi - b.lo <= f64::EPSILON {
            return Err(CadError::input("Text outlines exceed modelling precision."));
        }
        if ea >= eb {
            for half in a.halves() {
                intersections(half, b, hits, budget)?;
            }
        } else {
            for half in b.halves() {
                intersections(a, half, hits, budget)?;
            }
        }
        return Ok(());
    }
    let (p, q) = (a.s[0], b.s[0]);
    let (u, v, w) = (delta(a.s[3], p), delta(b.s[3], q), delta(q, p));
    let det = cross(u, v);
    let mut hit = |s: f64, t: f64| {
        if (-EPS..=1. + EPS).contains(&s) && (-EPS..=1. + EPS).contains(&t) {
            hits.push((a.parameter(s), b.parameter(t)));
        }
    };
    if det.abs() > 1e-13 * norm(u) * norm(v) {
        hit(cross(w, v) / det, cross(w, u) / det);
    } else if cross(w, u).abs() <= EPS * norm(u) {
        // Both limits of a shared straight interval are potential junctions.
        let ratio = |p: P, d: P| {
            if d.x.abs() > d.y.abs() {
                p.x / d.x
            } else {
                p.y / d.y
            }
        };
        hit(0., ratio(delta(p, q), v));
        hit(1., ratio(delta(a.s[3], q), v));
        hit(ratio(w, u), 0.);
        hit(ratio(delta(b.s[3], p), u), 1.);
    }
    Ok(())
}

// Signed horizontal ray crossings. A hull strictly to the right contributes
// just the difference of its endpoint signs, even across a local extremum.
fn winding(s: Span, q: P, depth: u8) -> i32 {
    let [x, r, y, t] = bounds(s);
    if t <= q.y || y > q.y || r <= q.x {
        return 0;
    }
    if x > q.x || depth == 0 {
        return i32::from(s[3].y > q.y) - i32::from(s[0].y > q.y);
    }
    let [a, b] = split(s);
    winding(a, q, depth - 1) + winding(b, q, depth - 1)
}

fn same(a: Span, b: Span) -> bool {
    a.iter().zip(b).all(|(&p, q)| norm(delta(p, q)) <= EPS * 8.)
        || a.iter()
            .rev()
            .zip(b)
            .all(|(&p, q)| norm(delta(p, q)) <= EPS * 8.)
}

pub(super) fn boundaries(curve: Id, spans: &[(Id, Span)]) -> Result<Vec<(Id, Span)>> {
    let boxes: Vec<_> = spans.iter().map(|(_, s)| bounds(*s)).collect();
    let mut cuts = vec![vec![0., 1.]; spans.len()];
    let mut budget = 2_000_000;
    let mut hits = vec![];
    for (i, &(_, a)) in spans.iter().enumerate() {
        for j in i + 1..spans.len() {
            if separate(boxes[i], boxes[j]) {
                continue;
            }
            let b = spans[j].1;
            if same(a, b) {
                continue;
            }
            intersections(Section::new(a), Section::new(b), &mut hits, &mut budget)?;
            for (s, t) in hits.drain(..) {
                cuts[i].push(s);
                cuts[j].push(t);
            }
        }
    }
    let mut out = vec![];
    let mut seen = vec![];
    for ((id, s), mut ts) in spans.iter().zip(cuts) {
        ts.sort_by(f64::total_cmp);
        ts.dedup_by(|a, b| (*a - *b).abs() < EPS);
        for (i, pair) in ts.windows(2).enumerate() {
            let span = part(*s, pair[0], pair[1]);
            let [a, b] = split(span);
            let d = delta(b[1], a[2]);
            if norm(d) < EPS {
                continue;
            }
            let filled = |side: f64| {
                let t = side * 1e-7 / norm(d);
                let p = P {
                    x: b[0].x - d.y * t,
                    y: b[0].y + d.x * t,
                };
                spans
                    .iter()
                    .zip(&boxes)
                    .filter(|(_, r)| r[3] > p.y && r[2] <= p.y && r[1] > p.x)
                    .map(|((_, s), _)| winding(*s, p, 48))
                    .sum::<i32>()
                    != 0
            };
            if filled(1.) == filled(-1.) || seen.iter().any(|&old| same(old, span)) {
                continue;
            }
            seen.push(span);
            let label = if i == 0 { *id } else { text_id(curve, *id, i) };
            out.push((label, span));
        }
    }
    Ok(out)
}
