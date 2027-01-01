// SPDX-License-Identifier: MIT
//! A pattern is a reading of the named bores. No coordinates, pitch,
//! count or pattern classification are stored in the document.
use super::*;
use detail::{EPS, span};
use std::f64::consts::TAU;

struct Circle {
    center: P,
    radius: f64,
    angles: Vec<f64>,
    equal: bool,
}

impl Circle {
    fn through(points: &[P]) -> Option<Self> {
        if points.len() < 3 {
            return None;
        }
        let a = points[0];
        let offsets = || points.iter().map(|&p| sub(p, a));
        let u = offsets().max_by(|x, y| norm(*x).total_cmp(&norm(*y)))?;
        let normal = perp(u);
        let area = |v| dot(normal, v).abs();
        let v = offsets().max_by(|x, y| area(*x).total_cmp(&area(*y)))?;
        if area(v) < EPS * norm(u) {
            return None;
        }
        let center = step(
            step(a, u, 0.5),
            normal,
            dot(sub(v, u), v) / (2. * dot(normal, v)),
        );
        let radius = norm(sub(a, center));
        let mut angles = vec![];
        for &point in points {
            let p = sub(point, center);
            if (norm(p) - radius).abs() > EPS {
                return None;
            }
            let t = (-p[1]).atan2(p[0]).rem_euclid(TAU);
            angles.push(if (TAU - t) * radius < EPS { 0. } else { t });
        }
        angles.sort_by(f64::total_cmp);
        if angles
            .windows(2)
            .any(|pair| (pair[1] - pair[0]) * radius < EPS)
        {
            return None;
        }
        let interval = TAU / points.len() as f64;
        let equal = angles
            .iter()
            .enumerate()
            .all(|(i, t)| (t - angles[0] - interval * i as f64).abs() * radius < EPS);
        Some(Self {
            center,
            radius,
            angles,
            equal,
        })
    }
}

impl Sheet {
    // Equal drills on concentric pitch circles, including a possible
    // centre bore, need separate callouts even when their depths agree.
    pub(super) fn separate_rings(&self, groups: &mut Vec<SheetDimension>) {
        for mut group in std::mem::take(groups) {
            if group.targets.len() < 4 || self.circle_pattern(&group).is_some() {
                groups.push(group);
                continue;
            }
            let Some(axis) = self
                .round_end(group.targets[0].body, group.view)
                .and_then(|p| p.center)
            else {
                groups.push(group);
                continue;
            };
            let key = |t: &DrawingTarget| {
                norm(sub(
                    self.picks[&(group.view, *t)].center.expect("wall"),
                    axis,
                ))
            };
            let mut members = std::mem::take(&mut group.targets);
            members.sort_by(|a, b| key(a).total_cmp(&key(b)));
            for ring in members.chunk_by(|a, b| (key(a) - key(b)).abs() < EPS) {
                if ring.len() >= 3 {
                    groups.push(SheetDimension {
                        targets: ring.to_vec(),
                        ..group.clone()
                    });
                } else {
                    group.targets.extend(ring);
                }
            }
            if !group.targets.is_empty() {
                groups.push(group);
            }
        }
    }

    fn circle_pattern(&self, d: &SheetDimension) -> Option<Circle> {
        if d.targets.len() < 3 {
            return None;
        }
        let points = d
            .targets
            .iter()
            .map(|&t| {
                let p = self.picks.get(&(d.view, t))?;
                p.radius?;
                p.center
            })
            .collect::<Option<Vec<_>>>()?;
        let circle = Circle::through(&points)?;
        let round = self.round_end(d.targets[0].body, d.view);
        // Four corners of a rectangular array also lie on a circle.
        // Three arbitrary points always determine one.
        let concentric = round
            .and_then(|p| p.center)
            .is_some_and(|p| norm(sub(p, circle.center)) < EPS);
        if !concentric
            && ((!circle.equal && points.len() == 3)
                || (points.len() == 4 && rows(&points).is_some()))
        {
            return None;
        }
        Some(circle)
    }

    // A sloping row needs a direction in addition to the first centre.
    // Use the leftmost hole as the datum and measure counterclockwise.
    fn sloping_row(&self, d: &SheetDimension) -> Option<(f64, f64)> {
        if d.targets.len() < 3 {
            return None;
        }
        let mut points = d
            .targets
            .iter()
            .map(|&t| {
                let p = self.picks.get(&(d.view, t))?;
                p.radius?;
                p.center
            })
            .collect::<Option<Vec<_>>>()?;
        points.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let delta = sub(points[1], points[0]);
        if delta.iter().any(|v| v.abs() < EPS)
            || !points
                .windows(2)
                .all(|w| norm(sub(sub(w[1], w[0]), delta)) < EPS)
        {
            return None;
        }
        Some((norm(delta), (-delta[1]).atan2(delta[0]).rem_euclid(TAU)))
    }

    pub(super) fn pattern_marks(&self, d: &SheetDimension, a: &mut Annotation) {
        let scale = self
            .plan
            .views
            .iter()
            .find(|v| v.view == d.view)
            .expect("view")
            .scale;
        let Some(c) = self.circle_pattern(d) else {
            if let Some((pitch, angle)) = self.sloping_row(d) {
                a.label.text += &format!(
                    "  {} × {}  {}°",
                    d.targets.len() - 1,
                    self.length(pitch / scale),
                    number(angle.to_degrees(), 2)
                );
            }
            return;
        };
        a.label.text += &format!(" PCD Ø{}", self.length(2. * c.radius / scale));
        if c.equal {
            a.label.text += " EQ";
        }
        for &angle in c
            .angles
            .iter()
            .take(if c.equal { 1 } else { c.angles.len() })
        {
            if !c.equal || angle.abs() > EPS {
                a.label.text += &format!(" {}°", number(angle.to_degrees(), 2));
            }
        }
        let n = (TAU * c.radius / 0.7).ceil().clamp(96., 4096.) as usize;
        a.lines.push(Ink {
            points: (0..=n)
                .map(|i| {
                    let t = TAU * i as f64 / n as f64;
                    step(c.center, [t.cos(), t.sin()], c.radius)
                })
                .collect(),
            dash: &[6., 1., 1., 1.],
            ..Ink::line(c.center, c.center)
        });
    }

    pub(super) fn round_end(&self, body: ObjectId, view: View) -> Option<&Pick> {
        let width = self.extent(body, view, 0)?;
        let height = self.extent(body, view, 1)?;
        if (width - height).abs() > EPS {
            return None;
        }
        self.picks.values().find(|p| {
            p.view == view
                && p.target.body == body
                && p.radius.is_some()
                && self.model.members[&p.target].full
                && self.model.members[&p.target]
                    .radius
                    .is_some_and(|r| (r * 2. - width).abs() < EPS)
        })
    }

    // Two offsets specify a regular row: datum to first centre, then
    // first to last centre. Only print a pitch while all members agree.
    pub(super) fn pitch_count(&self, d: &SheetDimension, axis: usize) -> Option<usize> {
        let [l, r] = d.targets.as_slice() else {
            return None;
        };
        let a = self.picks.get(&(d.view, *l))?;
        let b = self.picks.get(&(d.view, *r))?;
        if !a.callout || !b.callout {
            return None;
        }
        let group = self.plan.dimensions.iter().find(|g| {
            g.view == d.view
                && g.kind == Kind::Hole
                && g.targets.contains(l)
                && g.targets.contains(r)
        })?;
        let points = group
            .targets
            .iter()
            .map(|&t| self.picks.get(&(d.view, t))?.center)
            .collect::<Option<Vec<_>>>()?;
        let levels = &rows(&points)?[axis];
        if !regular(levels) {
            return None;
        }
        let span = (a.center?[axis] - b.center?[axis]).abs();
        ((span - (levels.last()? - levels[0])).abs() < EPS && levels.len() > 1)
            .then(|| levels.len() - 1)
    }

    pub(super) fn locations(&self, groups: &[SheetDimension]) -> Vec<SheetDimension> {
        let mut result = vec![];
        let by_body = self.model.seam_walls();
        let mut seen = BTreeMap::<_, Vec<f64>>::new();
        for group in groups {
            let view = group.view;
            let body = group.targets[0].body;
            let first = &self.picks[&(view, group.targets[0])];
            if first.radius.is_none() {
                continue;
            }
            let round = self.round_end(body, view);
            let circle = self.circle_pattern(group);
            if let (Some(c), Some(end)) = (&circle, round)
                && norm(sub(c.center, end.center.expect("round end"))) < EPS
            {
                continue;
            }
            let points: Vec<_> = group
                .targets
                .iter()
                .map(|&t| self.picks[&(view, t)].center.expect("bore"))
                .collect();
            let grid = rows(&points);
            let sloping = self.sloping_row(group).is_some();
            for i in 0..2 {
                let walls = by_body.get(&body).map_or(&[][..], Vec::as_slice);
                let lines = self.levels(body, view, i, walls);
                let (datum, origin) = if let Some(p) = round {
                    (p.target, p.center.expect("axis")[i])
                } else if let Some(p) = if i == 0 { lines.first() } else { lines.last() } {
                    (p.target, p.path[0][i])
                } else {
                    continue;
                };
                let mut members: Vec<_> = group
                    .targets
                    .iter()
                    .copied()
                    .zip(points.iter().copied())
                    .collect();
                if circle.is_some() || sloping {
                    // Angles and pitch diameter locate all the other bores.
                    members.truncate(1);
                }
                let dir = if i == 0 { 1. } else { -1. };
                members.sort_by(|(_, a), (_, b)| {
                    let key = |p: P| [dir * (p[i] / EPS).round(), -dir * (p[1 - i] / EPS).round()];
                    key(*a).partial_cmp(&key(*b)).expect("finite centres")
                });
                members.dedup_by(|(_, a), (_, b)| (a[i] - b[i]).abs() < EPS);
                let used = seen.entry((body, view, i)).or_default();
                let mut locate = |target, coord: f64| {
                    if (coord - origin).abs() > EPS && !used.iter().any(|v| (v - coord).abs() < EPS)
                    {
                        result.push(span(view, i, datum, target));
                        used.push(coord);
                    }
                };
                if grid.as_ref().is_some_and(|rows| regular(&rows[i])) && members.len() > 1 {
                    let (l, a) = members[0];
                    let (r, _) = members[members.len() - 1];
                    locate(l, a[i]);
                    if members
                        .iter()
                        .skip(1)
                        .any(|(_, p)| !used.iter().any(|v| (v - p[i]).abs() < EPS))
                    {
                        result.push(span(view, i, l, r));
                        used.extend(members.iter().skip(1).map(|(_, p)| p[i]));
                    }
                } else {
                    for (target, p) in members {
                        locate(target, p[i]);
                    }
                }
            }
        }
        result
    }
}

// Sorting into rows also proves every cell occurs exactly once. Checking
// just the product of the two counts would accept a missing or stacked bore.
fn rows(points: &[P]) -> Option<[Vec<f64>; 2]> {
    let mut levels = [vec![], vec![]];
    for i in 0..2 {
        let v = &mut levels[i];
        v.extend(points.iter().map(|p| p[i]));
        v.sort_by(f64::total_cmp);
        v.dedup_by(|a, b| (*a - *b).abs() < EPS);
    }
    if levels[0].len() * levels[1].len() != points.len() {
        return None;
    }
    let mut cells = BTreeSet::new();
    for p in points {
        if !cells.insert(std::array::from_fn::<_, 2, _>(|i| {
            levels[i].partition_point(|v| *v < p[i] - EPS)
        })) {
            return None;
        }
    }
    Some(levels)
}

fn regular(levels: &[f64]) -> bool {
    levels
        .windows(3)
        .all(|w| (w[2] - 2. * w[1] + w[0]).abs() <= EPS)
}
