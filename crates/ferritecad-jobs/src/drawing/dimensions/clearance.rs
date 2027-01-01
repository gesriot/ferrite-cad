// SPDX-License-Identifier: MIT
use super::*;

// Parameter interval where the segment lies inside a paper rectangle.
fn clip(a: P, b: P, bounds: Bounds) -> Option<(f64, f64)> {
    let mut lo = 0_f64;
    let mut hi = 1_f64;
    for i in 0..2 {
        let dx = b[i] - a[i];
        if dx.abs() < 1e-9 {
            if a[i] < bounds.0[i] || a[i] > bounds.1[i] {
                return None;
            }
        } else {
            let x = (bounds.0[i] - a[i]) / dx;
            let y = (bounds.1[i] - a[i]) / dx;
            lo = lo.max(x.min(y));
            hi = hi.min(x.max(y));
        }
    }
    (lo <= hi).then_some((lo, hi))
}

fn intersection(a: P, b: P, c: P, d: P) -> Option<f64> {
    let u = sub(b, a);
    let v = sub(d, c);
    let det = dot(perp(u), v);
    if det.abs() < 1e-9 {
        return None;
    }
    let t = dot(perp(sub(c, a)), v) / det;
    let s = dot(perp(sub(c, a)), u) / det;
    ((0. ..=1.).contains(&t) && (0. ..=1.).contains(&s)).then_some(t)
}

impl Ink {
    pub(super) fn hits(&self, b: Bounds) -> bool {
        self.points
            .windows(2)
            .any(|p| clip(p[0], p[1], b).is_some())
    }

    pub(super) fn crosses(&self, other: &Self) -> bool {
        self.points.windows(2).any(|p| {
            other
                .points
                .windows(2)
                .any(|q| intersection(p[0], p[1], q[0], q[1]).is_some())
        })
    }
}

// Where an extension or leader must leave a view, break the thin line
// around the outline, text and other dimensions. Keep the arrow and its
// dimension line continuous. Two coincident extensions can share ink.
fn interrupted(line: &Ink, obstacles: &[&Ink], labels: &[Bounds]) -> Vec<Ink> {
    let [a, b] = line.points[..] else {
        return vec![line.clone()];
    };
    let delta = sub(b, a);
    let length = norm(delta);
    if length < 1e-7 {
        return vec![];
    }
    let mut gaps = vec![];
    let space = 0.6 / length;
    for &rect in labels {
        if let Some(hit) = clip(a, b, rect) {
            gaps.push(hit);
        }
    }
    let bounds = Bounds::of([a, b].into_iter());
    for other in obstacles {
        for seg in other.points.windows(2) {
            let (c, d) = (seg[0], seg[1]);
            if (0..2).any(|i| c[i].min(d[i]) > bounds.1[i] || c[i].max(d[i]) < bounds.0[i]) {
                continue;
            }
            if let Some(t) = intersection(a, b, c, d) {
                if t > 1e-7 && t < 1. - 1e-7 {
                    gaps.push(((t - space).max(0.), (t + space).min(1.)));
                }
            } else if [c, d]
                .iter()
                .all(|p| dot(perp(delta), sub(*p, a)).abs() < 1e-7 * length)
            {
                let [l, r] = [c, d].map(|p| dot(sub(p, a), delta) / length.powi(2));
                gaps.push((l.min(r).max(0.), l.max(r).min(1.)));
            }
        }
    }
    gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut parts = vec![];
    let mut start = 0_f64;
    for (l, r) in gaps.into_iter().chain([(1., 1.)]) {
        if (l - start) * length > 0.15 {
            parts.push(Ink::line(step(a, delta, start), step(a, delta, l)));
        }
        start = start.max(r);
    }
    parts
}

pub(super) fn clear(
    dimensions: &mut [Annotation],
    plan: &DrawingSheet,
    lines: &[Ink],
    labels: &[Label],
) {
    if !plan.dimensions.iter().any(|d| d.automatic) {
        return;
    }
    // Hidden edges and centre marks also cross extensions in a dense array.
    let mut obstacles: Vec<_> = lines.iter().collect();
    let text: Vec<_> = labels
        .iter()
        .chain(dimensions.iter().map(|a| &a.label))
        .map(Label::bounds)
        .collect();
    let mut placed = vec![];
    for (index, (a, d)) in dimensions.iter().zip(&plan.dimensions).enumerate() {
        let mut output = vec![];
        // A short extension can reach a longer dimension placed later.
        // Break the extension, keeping both dimension lines continuous.
        let prior = obstacles.len();
        for (later, spec) in dimensions[index + 1..]
            .iter()
            .zip(&plan.dimensions[index + 1..])
        {
            if matches!(
                spec.kind,
                Kind::Width | Kind::Height | Kind::OffsetX | Kind::OffsetY
            ) {
                obstacles.extend(later.lines.iter().rev().take(3));
            }
        }
        let leader = matches!(
            d.kind,
            Kind::Hole | Kind::Radius | Kind::Diameter | Kind::Length
        );
        for (i, line) in a.lines.iter().enumerate() {
            let extend = if leader {
                i == 0
            } else {
                i + 3 < a.lines.len()
            };
            if d.automatic && extend {
                output.extend(interrupted(line, &obstacles, &text));
            } else {
                output.push(line.clone());
            }
        }

        obstacles.truncate(prior);
        obstacles.extend(&a.lines);
        placed.push(output);
    }
    for (a, lines) in dimensions.iter_mut().zip(placed) {
        a.lines = lines;
    }
}
