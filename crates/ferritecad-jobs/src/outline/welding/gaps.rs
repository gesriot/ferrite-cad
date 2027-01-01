// SPDX-License-Identifier: MIT
//! Match free ends simultaneously, without growing transitive clusters.
use super::*;
use std::f64::consts::{PI, TAU};

fn endpoints(c: &SketchCurve) -> Result<Option<[P; 2]>> {
    Ok(Some(match c.geometry {
        G::Line { start, end } => [start, end],
        G::Bezier { poles } => [poles[0], poles[3]],
        G::Arc { .. } | G::Ellipse { trim: Some(_), .. } => {
            let g = ferritecad_eval::segment_geometry(c)?;
            [g.start()?, g.end()?].map(|q| p(q.x, q.y))
        }
        _ => return Ok(None),
    }))
}

#[derive(Clone, Copy)]
struct Nearest {
    distance: f64,
    other: Option<usize>,
}
impl Nearest {
    fn consider(&mut self, distance: f64, other: usize) {
        if distance < self.distance {
            self.distance = distance;
            self.other = Some(other);
        } else if distance == self.distance {
            self.other = None;
        }
    }
}

// End 2*i is the start of curve i, 2*i+1 its finish. Only isolated
// endpoints participate. An exact vertex cannot acquire a third edge.
fn matches(
    free: &[usize],
    points: &[P],
    gap: f64,
    cancel: &CancelToken,
) -> Result<Option<Vec<Nearest>>> {
    let mut nearest = vec![
        Nearest {
            distance: f64::INFINITY,
            other: None
        };
        points.len()
    ];
    let mut grid: BTreeMap<_, Vec<usize>> = BTreeMap::new();
    let mut work = 2_000_000usize;
    for &i in free {
        cancel.check()?;
        let a = points[i];
        let x = (a.x / gap).floor() as i64;
        let y = (a.y / gap).floor() as i64;
        for u in x - 1..=x + 1 {
            for v in y - 1..=y + 1 {
                for &j in grid.get(&(u, v)).into_iter().flatten() {
                    if work == 0 {
                        // Discard the whole partial search, regardless of file order.
                        return Ok(None);
                    }
                    work -= 1;
                    if i / 2 == j / 2 {
                        continue;
                    }
                    let d = len(sub(a, points[j]));
                    if d <= gap {
                        nearest[i].consider(d, j);
                        nearest[j].consider(d, i);
                    }
                }
            }
        }
        grid.entry((x, y)).or_default().push(i);
    }
    Ok(Some(nearest))
}

pub(super) fn join(
    curves: &mut [SketchCurve],
    mut joints: Joints,
    report: &mut Report,
    cancel: &CancelToken,
) -> Result<()> {
    let mut members = vec![Vec::new(); joints.count];
    let mut points = vec![P::ORIGIN; 2 * curves.len()];
    for (i, c) in curves.iter().enumerate() {
        cancel.check()?;
        if let Some(pair) = endpoints(c)? {
            for (k, mut q) in pair.into_iter().enumerate() {
                let end = 2 * i + k;
                points[end] = q;
                let joint = joints.snap(&mut q);
                if joint == members.len() {
                    members.push(Vec::new());
                }
                members[joint].push(end);
            }
        }
    }
    let mut free = Vec::new();
    for group in members {
        match group.as_slice() {
            [] => {}
            [i] => free.push(*i),
            [a, b] if a / 2 != b / 2 => {}
            [a, b] => free.extend([*a, *b]),
            _ => {
                report.branches.push(group.iter().map(|i| i / 2).collect());
                report.note("branches with more than two ends");
            }
        }
    }
    let mut peers = vec![None; points.len()];
    let mut targets = points.clone();
    if let Some(nearest) = matches(&free, &points, report.join_mm, cancel)? {
        for &i in &free {
            if let Some(j) = nearest[i].other
                && j > i
                && nearest[j].other == Some(i)
            {
                let q = joint(
                    &curves[i / 2].geometry,
                    points[i],
                    &curves[j / 2].geometry,
                    points[j],
                );
                peers[i] = Some(j);
                peers[j] = Some(i);
                targets[i] = q;
                targets[j] = q;
            }
        }
        // A short arc may require an arbitrarily distant centre to
        // hold the other end fixed. Translate that end with the arc
        // only if it has no neighbour at all inside the search radius.
        for &i in &free {
            let opposite = i ^ 1;
            if nearest[i].distance.is_infinite()
                && peers[opposite].is_some()
                && targets[opposite] != points[opposite]
            {
                let k = i / 2;
                let c = &curves[k];
                if matches!(c.geometry, G::Arc { .. } | G::Ellipse { .. }) {
                    let ends = [2 * k, 2 * k + 1];
                    let old = ends.map(|e| points[e]);
                    let new = ends.map(|e| targets[e]);
                    if fit(c, old, new, nearest[opposite].distance).is_none() {
                        targets[i] = add(points[i], sub(targets[opposite], points[opposite]));
                    }
                }
            }
        }
    } else {
        report.note("joining skipped (dense drawing)");
    }

    // Fit both ends together. Reject a connected set of proposals as a
    // unit if any of them would collapse, reverse or distort a curve.
    let mut visited = vec![false; curves.len()];
    for i in 0..curves.len() {
        if visited[i] || peers[2 * i..2 * i + 2] == [None, None] {
            continue;
        }
        let mut pending = vec![i];
        let mut edits = Vec::new();
        while let Some(k) = pending.pop() {
            cancel.check()?;
            if std::mem::replace(&mut visited[k], true) {
                continue;
            }
            let ends = [2 * k, 2 * k + 1];
            pending.extend(ends.iter().filter_map(|&e| peers[e].map(|j| j / 2)));
            let before = ends.map(|e| points[e]);
            let after = ends.map(|e| targets[e]);
            let limit = ends
                .into_iter()
                .filter_map(|e| peers[e].map(|j| len(sub(points[e], points[j]))))
                .fold(0., f64::max);
            edits.push((k, fit(&curves[k], before, after, limit)));
        }
        if edits.iter().all(|(_, g)| g.is_some()) {
            for (k, geometry) in edits {
                curves[k].geometry = geometry.expect("checked component");
            }
        } else {
            for (k, _) in edits {
                for end in [2 * k, 2 * k + 1] {
                    peers[end] = None;
                    targets[end] = points[end];
                }
            }
            report.note("unsafe joins left open");
        }
    }
    for i in free {
        if let Some(j) = peers[i] {
            report.joined_ends += 1;
            report.largest_gap_mm = report.largest_gap_mm.max(len(sub(points[i], points[j])));
        } else {
            report.open_ends.push(targets[i]);
        }
    }
    report
        .open_ends
        .sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    Ok(())
}

fn support(g: &G) -> Option<ferritecad_kernel::Ellipse> {
    if let G::Arc { center, radius, .. } = *g {
        return Some(ferritecad_kernel::Ellipse {
            center: ferritecad_kernel::PlanarPoint {
                x: center.x,
                y: center.y,
            },
            a: radius,
            b: radius,
            angle: 0.,
            trim: None,
        });
    }
    let mut e = g.ellipse()?;
    e.trim = None;
    Some(e)
}

fn joint(first: &G, a: P, second: &G, b: P) -> P {
    let mid = mul(add(a, b), 0.5);
    match (support(first), support(second)) {
        (Some(_), None) => a,
        (None, Some(_)) => b,
        // Two trims of one curve need only a shared parameter. Project
        // their midpoint back to the support to keep the tangent continuous.
        (Some(u), Some(v)) if u == v => {
            let t = u.parameter(ferritecad_kernel::PlanarPoint { x: mid.x, y: mid.y });
            let q = u.point(t);
            p(q.x, q.y)
        }
        (Some(u), Some(v)) if u.a == u.b && v.a == v.b => {
            // If two supporting circles already touch, restore that exact
            // contact when the gap straddles it. Do not bend either arc.
            let (o, t) = (p(u.center.x, u.center.y), p(v.center.x, v.center.y));
            let distance = len(sub(o, t));
            let gap = len(sub(a, b));
            for signed in [v.a, -v.a] {
                let sum = u.a + signed;
                if sum != 0. && (distance - sum.abs()).abs() <= 16. * f64::EPSILON * distance {
                    let contact = mul(add(mul(o, signed), mul(t, u.a)), 1. / sum);
                    if len(sub(a, contact)) <= gap && len(sub(b, contact)) <= gap {
                        return contact;
                    }
                }
            }
            mid
        }
        _ => mid,
    }
}

fn dot(a: P, b: P) -> f64 {
    a.x * b.x + a.y * b.y
}

fn fit(c: &SketchCurve, old: [P; 2], new: [P; 2], limit: f64) -> Option<G> {
    if old == new {
        return Some(c.geometry.clone());
    }
    let [a, b] = new;
    let chord = sub(b, a);
    if len(chord) <= JOIN_MM || dot(chord, sub(old[1], old[0])) <= 0. {
        return None;
    }
    let g = match c.geometry {
        G::Line { .. } => line(a, b),
        G::Bezier { mut poles } => {
            // Carry the adjacent handle to retain each endpoint tangent.
            poles[1] = add(poles[1], sub(a, poles[0]));
            poles[2] = add(poles[2], sub(b, poles[3]));
            poles[0] = a;
            poles[3] = b;
            G::Bezier { poles }
        }
        G::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let (center, radius, [start_angle, end_angle]) =
                conic(center, radius, 1., 0., [start_angle, end_angle], new, limit)?;
            G::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            }
        }
        G::Ellipse {
            center,
            semi_a,
            semi_b,
            angle,
            trim: Some(span),
        } => {
            let ratio = semi_b / semi_a;
            let (center, semi_a, span) = conic(center, semi_a, ratio, angle, span, new, limit)?;
            G::Ellipse {
                center,
                semi_a,
                semi_b: semi_a * ratio,
                angle,
                trim: Some(span),
            }
        }
        _ => return None,
    };
    g.validate().ok()?;
    bounds(&g).ok()?;
    // Check the actual stored parameters as well as the ideal fit.
    if matches!(g, G::Arc { .. } | G::Ellipse { .. }) {
        let mut candidate = c.clone();
        candidate.geometry = g;
        let actual = endpoints(&candidate).ok()??;
        if actual
            .into_iter()
            .zip(new)
            .any(|(q, t)| len(sub(q, t)) > JOIN_MM * 0.5)
        {
            return None;
        }
        return Some(candidate.geometry);
    }
    Some(g)
}

// In the axes of the conic, equidistance in the circularised frame
// is a linear constraint on the centre. Project onto that line in mm
// to minimise centre displacement, then recover the radius and trims.
fn conic(
    origin: P,
    radius: f64,
    ratio: f64,
    angle: f64,
    span: [f64; 2],
    ends: [P; 2],
    limit: f64,
) -> Option<(P, f64, [f64; 2])> {
    let [a, b] = ends.map(|q| Map::rotate(-angle).point(sub(q, origin)));
    let d = sub(b, a);
    let normal = p(d.x, d.y / (ratio * ratio));
    let on_support = [a, b]
        .iter()
        .all(|q| (q.x.hypot(q.y / ratio) - radius).abs() <= 64. * f64::EPSILON * radius);
    let offset = if on_support {
        P::ORIGIN
    } else {
        mul(
            normal,
            dot(mul(add(a, b), 0.5), normal) / dot(normal, normal),
        )
    };
    let center = add(origin, Map::rotate(angle).point(offset));
    let [u, v] = [a, b].map(|q| {
        let w = sub(q, offset);
        p(w.x, w.y / ratio)
    });
    let r = if on_support { radius } else { len(u) };
    if len(sub(center, origin)) > limit || (radius - r).abs() > limit {
        return None;
    }
    // Unwrap each parameter around its original value, including
    // reflected and major arcs and trims crossing the angle seam.
    let angle_at = |q: P, t: f64| t + ((q.y.atan2(q.x) - t + PI).rem_euclid(TAU) - PI);
    let trim = [angle_at(u, span[0]), angle_at(v, span[1])];
    let sweep = trim[1] - trim[0];
    if sweep * (span[1] - span[0]) <= 0. || sweep.abs() >= TAU {
        return None;
    }
    Some((center, r, trim))
}
