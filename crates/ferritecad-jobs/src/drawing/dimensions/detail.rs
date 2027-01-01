// SPDX-License-Identifier: MIT
//! Dimension distinct planes once per body. The overall span replaces
//! the longest link in each chain of steps, leaving both walls specified.
use super::*;
use crate::drawing::supports::Support;

pub(super) const EPS: f64 = 1e-6;
pub(super) fn axes(view: View) -> Option<[usize; 2]> {
    match view {
        View::Front => Some([0, 2]),
        View::Top => Some([0, 1]),
        View::Right => Some([1, 2]),
        _ => None,
    }
}

pub(super) fn span(view: View, i: usize, l: DrawingTarget, r: DrawingTarget) -> SheetDimension {
    SheetDimension {
        kind: if i == 0 { Kind::OffsetX } else { Kind::OffsetY },
        targets: vec![l, r],
        view,
        at: [0.; 2],
        automatic: true,
        style: Default::default(),
    }
}

impl Sheet {
    pub(super) fn equivalent(&self, a: &SheetDimension, d: &SheetDimension) -> bool {
        if a.kind == d.kind && a.view == d.view && a.targets == d.targets {
            return true;
        }
        if a.kind == Kind::Hole
            && d.kind == Kind::Hole
            && a.targets.len() == d.targets.len()
            && d.targets.iter().all(|t| a.targets.contains(t))
        {
            return true;
        }
        if a.kind == d.kind
            && matches!(d.kind, Kind::Radius | Kind::Diameter)
            && a.targets[0].body == d.targets[0].body
            && let (Some(l), Some(r)) = (
                self.model.members.get(&a.targets[0]),
                self.model.members.get(&d.targets[0]),
            )
        {
            return l
                .relation(r)
                .is_some_and(|(angle, offset)| angle < EPS && offset < EPS)
                && l.radius
                    .zip(r.radius)
                    .is_some_and(|(x, y)| (x - y).abs() < EPS);
        }
        false
    }

    fn seam(&self, p: &Pick, walls: &[(&Support, f64)]) -> bool {
        if walls.is_empty() {
            return false;
        }
        let edge = &self.model.members[&p.target];
        walls.iter().any(|&(c, radius)| {
            let Some((angle, distance)) = edge.relation(c) else {
                return false;
            };
            angle.abs() < EPS && (distance - radius).abs() < EPS
        })
    }

    pub(super) fn levels(
        &self,
        body: ObjectId,
        view: View,
        i: usize,
        walls: &[(&Support, f64)],
    ) -> Vec<&Pick> {
        let mut lines: Vec<_> = self
            .picks
            .values()
            .filter(|p| {
                p.view == view
                    && p.target.body == body
                    && !self.model.grids.contains(&p.target.name.producer)
                    && !self.model.threads.contains(&p.target.name.producer)
                    && !self.model.fillets.contains(&p.target.name.producer)
                    && !self.model.chamfers.contains(&p.target.name.producer)
                    && !self.model.bore_floors.contains(&p.target)
                    && (p.straight
                        || p.plane_direction.is_some() && p.target.name.kind == EntityKind::Face)
                    && (p.path[0][i] - p.path[1][i]).abs() < EPS
                    && norm(sub(p.path[0], p.path[1])) > EPS
                    && (!p.straight || !self.seam(p, walls))
            })
            .collect();
        lines.sort_by(|p, q| {
            let key = |a: &Pick| (a.path[0][i] / EPS).round();
            key(p)
                .total_cmp(&key(q))
                .then_with(|| q.depth.total_cmp(&p.depth))
                .then_with(|| {
                    norm(sub(q.path[0], q.path[1])).total_cmp(&norm(sub(p.path[0], p.path[1])))
                })
        });
        lines.dedup_by(|a, b| (a.path[0][i] - b.path[0][i]).abs() < EPS);
        lines
    }

    pub(super) fn details(&self) -> Vec<SheetDimension> {
        let mut result = vec![];
        let by_body = self.model.seam_walls();
        for (&body, size) in &self.model.sizes {
            let walls = by_body.get(&body).map_or(&[][..], Vec::as_slice);
            for (axis, &length) in size.iter().enumerate() {
                let mut options = vec![];
                for view in [View::Right, View::Front, View::Top] {
                    let Some(v) = self.plan.views.iter().find(|v| v.view == view) else {
                        continue;
                    };
                    let Some(i) = axes(view).and_then(|a| a.iter().position(|&x| x == axis)) else {
                        continue;
                    };
                    let lines = self.levels(body, view, i, walls);
                    if lines.is_empty() {
                        continue;
                    }
                    let full = (lines.last().expect("level").path[0][i]
                        - lines[0].path[0][i]
                        - length * v.scale)
                        .abs()
                        < EPS;
                    let circular = self.picks.values().find(|p| {
                        p.view == view
                            && p.target.body == body
                            && !self.model.grids.contains(&p.target.name.producer)
                            && self.model.members[&p.target].full
                            && p.radius
                                .is_some_and(|r| (2. * r - length * v.scale).abs() < EPS)
                    });
                    let mut dims = vec![];
                    if full {
                        let gaps = lines.windows(2);
                        let skip = gaps
                            .clone()
                            .enumerate()
                            .max_by(|(_, a), (_, b)| {
                                let width =
                                    |pair: &[&Pick]| pair[1].path[0][i] - pair[0].path[0][i];
                                width(a).total_cmp(&width(b))
                            })
                            .map(|(index, _)| index);
                        for (index, pair) in gaps.enumerate() {
                            if Some(index) != skip {
                                dims.push(span(view, i, pair[0].target, pair[1].target));
                            }
                        }
                    } else if let Some(circle) = circular {
                        // A keyway on a round end is located from the shaft axis.
                        let first = lines[0];
                        let axis = circle.center.expect("axis")[i];
                        let centred = lines.len() == 2
                            && (first.path[0][i] + lines[1].path[0][i] - 2. * axis).abs() < EPS;
                        if !centred && (first.path[0][i] - axis).abs() > EPS {
                            dims.push(span(view, i, circle.target, first.target));
                        }
                        for pair in lines.windows(2) {
                            dims.push(span(view, i, pair[0].target, pair[1].target));
                        }
                    } else {
                        // Partial side view, e.g. the floor of a slot at a shaft end.
                        for pair in lines.windows(2) {
                            dims.push(span(view, i, pair[0].target, pair[1].target));
                        }
                    }
                    options.push(dims);
                }
                options.sort_by_key(Vec::len);
                if let Some(dims) = options.pop() {
                    result.extend(dims);
                }
            }
        }
        result
    }
}

// Stations on one body axis form a forest. A manual distance may already
// connect two stations through a third one, even in another projection.
type Station = (ObjectId, usize, i64);
#[derive(Default)]
pub(super) struct Chains(BTreeMap<Station, Station>);

impl Chains {
    fn root(&self, mut x: Station) -> Station {
        while let Some(&parent) = self.0.get(&x) {
            x = parent;
        }
        x
    }

    /// Return true only when the requested span is already determined.
    pub(super) fn covered(&mut self, sheet: &Sheet, d: &SheetDimension) -> bool {
        if !matches!(
            d.kind,
            Kind::Length
                | Kind::Distance
                | Kind::Width
                | Kind::Height
                | Kind::OffsetX
                | Kind::OffsetY
        ) || d.targets.iter().any(|t| t.body != d.targets[0].body)
        {
            return false;
        }
        let (Some(ax), Some(mark)) = (axes(d.view), sheet.measure(d)) else {
            return false;
        };
        let Some(location) = sheet.plan.views.iter().find(|v| v.view == d.view) else {
            return false;
        };
        let Some(projection) = sheet.drawing.views.iter().find(|v| v.view == d.view) else {
            return false;
        };
        let mut tips = mark.lines.iter().filter(|l| l.fill).map(|l| l.points[0]);
        let (Some(l), Some(r)) = (tips.next(), tips.next()) else {
            return false;
        };
        let Some(i) = (0..2).find(|&i| {
            (l[1 - i] - r[1 - i]).abs() < EPS
                && ((l[i] - r[i]).abs() / location.scale - mark.value.unwrap_or_default()).abs()
                    < EPS
        }) else {
            return false;
        };
        let [a, b] = [l, r].map(|p| {
            let world = projection.midpoint[i]
                + (p[i] - location.center[i]) * [1., -1.][i] / location.scale;
            self.root((d.targets[0].body, ax[i], (world / EPS).round() as i64))
        });
        if a == b {
            return true;
        }
        self.0.insert(a, b);
        false
    }
}
