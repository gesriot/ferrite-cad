// SPDX-License-Identifier: MIT
//! Dimension distinct planes once per body. The overall span replaces
//! the longest link in each chain of steps, leaving both walls specified.
use super::*;
use crate::drawing::supports::Support;

const EPS: f64 = 1e-6;
fn axes(view: View) -> Option<[usize; 2]> {
    match view {
        View::Front => Some([0, 2]),
        View::Top => Some([0, 1]),
        View::Right => Some([1, 2]),
        _ => None,
    }
}

fn span(view: View, i: usize, l: DrawingTarget, r: DrawingTarget) -> SheetDimension {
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
        if a.targets[0].body != d.targets[0].body
            || !matches!(a.kind, Kind::Length | Kind::Distance)
            || !matches!(
                d.kind,
                Kind::Width | Kind::Height | Kind::OffsetX | Kind::OffsetY
            )
        {
            return false;
        }
        let (Some(m), Some(n)) = (self.measure(a), self.measure(d)) else {
            return false;
        };
        let axis = usize::from(matches!(d.kind, Kind::Height | Kind::OffsetY));
        if axes(a.view).is_none()
            || axes(a.view) != axes(d.view)
            || (m.value.unwrap_or_default() - n.value.unwrap_or_default()).abs() > EPS
        {
            return false;
        }
        let ends = |ann: &Annotation| {
            let mut values: Vec<_> = ann
                .lines
                .iter()
                .filter(|l| l.fill)
                .map(|l| l.points[0][axis])
                .collect();
            values.sort_by(f64::total_cmp);
            values
        };
        let (x, y) = (ends(&m), ends(&n));
        x.len() == 2 && y.len() == 2 && x.iter().zip(y).all(|(l, r)| (l - r).abs() < EPS)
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

    fn levels(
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
                    && p.straight
                    && (p.path[0][i] - p.path[1][i]).abs() < EPS
                    && norm(sub(p.path[0], p.path[1])) > EPS
                    && !self.seam(p, walls)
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
                        if (first.path[0][i] - circle.center.expect("axis")[i]).abs() > EPS {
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
            // Locate each bore from the same left and lower datum. Aligned
            // centres share an ordinate and the centreline through the row.
            for v in &self.plan.views {
                let Some(axes) = axes(v.view) else { continue };
                for (i, axis) in axes.into_iter().enumerate() {
                    let lines = self.levels(body, v.view, i, walls);
                    let Some(datum) = (if i == 0 { lines.first() } else { lines.last() }) else {
                        continue;
                    };
                    let mut seen: Vec<f64> = vec![];
                    let mut holes: Vec<_> = self
                        .picks
                        .values()
                        .filter(|p| {
                            p.view == v.view
                                && p.target.body == body
                                && !self.model.grids.contains(&p.target.name.producer)
                                && p.callout
                                && p.radius.is_some()
                        })
                        .collect();
                    holes.sort_by(|p, q| p.center.partial_cmp(&q.center).expect("finite centres"));
                    for p in holes {
                        let s = &self.model.members[&p.target];
                        if s.radius.is_some_and(|r| 2. * r >= size[axis] - EPS) {
                            continue;
                        }
                        let c = p.center.expect("bore centre")[i];
                        if (c - datum.path[0][i]).abs() < EPS
                            || seen.iter().any(|&a| (a - c).abs() < EPS)
                        {
                            continue;
                        }
                        seen.push(c);
                        result.push(span(v.view, i, datum.target, p.target));
                    }
                }
            }
        }
        result
    }

    pub(super) fn coverage(&self) -> Vec<&'static str> {
        let mut issues = BTreeSet::new();
        let dims = &self.plan.dimensions;
        if self.model.sizes.is_empty() || self.plan.bodies.len() > self.model.sizes.len() {
            issues.insert("Convert STEP parts to dimension them");
        }
        for (&body, size) in &self.model.sizes {
            let mut covered = [false; 3];
            for d in dims.iter().filter(|d| d.targets[0].body == body) {
                let Some(ax) = axes(d.view) else { continue };
                match d.kind {
                    Kind::Distance | Kind::Length => {
                        if let Some(a) = self.measure(d) {
                            for (i, &axis) in ax.iter().enumerate() {
                                if let Some(v) = self.plan.views.iter().find(|v| v.view == d.view) {
                                    let b = Bounds::of(
                                        a.lines.iter().filter(|l| l.fill).map(|l| l.points[0]),
                                    );
                                    covered[axis] |=
                                        (b.1[i] - b.0[i] - size[axis] * v.scale).abs() < EPS;
                                }
                            }
                        }
                    }
                    Kind::Width => covered[ax[0]] = true,
                    Kind::Height => covered[ax[1]] = true,
                    Kind::Diameter => {
                        if let Some(r) =
                            self.model.members.get(&d.targets[0]).and_then(|s| s.radius)
                        {
                            for i in ax {
                                covered[i] |= (2. * r - size[i]).abs() < EPS;
                            }
                        }
                    }
                    _ => {}
                }
            }
            if covered.contains(&false) {
                issues.insert("Check overall sizes");
            }
        }
        for (t, s) in &self.model.members {
            if self.model.grids.contains(&t.name.producer) {
                continue;
            }
            if s.callout.is_some() {
                if !dims
                    .iter()
                    .any(|d| d.kind == Kind::Hole && d.targets.contains(t))
                {
                    issues.insert("Add bore or thread callouts");
                }
                if !self
                    .picks
                    .values()
                    .any(|p| p.target == *t && p.radius.is_some())
                {
                    issues.insert("Add an end view for bore locations");
                }
            } else if s.length.is_some()
                && !s.straight
                && !s.full
                && !self.model.threads.contains(&t.name.producer)
            {
                issues.insert("Check curves and radii");
            }
        }
        if self
            .details()
            .iter()
            .any(|d| !dims.iter().any(|a| self.equivalent(a, d)))
        {
            issues.insert("Check wall thicknesses and locations");
        }
        issues.into_iter().collect()
    }
}
