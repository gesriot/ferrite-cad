// SPDX-License-Identifier: MIT
use super::*;
use detail::EPS;

impl Sheet {
    // The two ends of a constant section project to the same arc.
    pub(super) fn arcs(&self, p: &Pick) -> Vec<&Pick> {
        let mut arcs = vec![];
        for q in self.picks.values() {
            if q.view != p.view
                || p.target.body != q.target.body
                || q.target.name.kind != EntityKind::Edge
                || self.model.members[&q.target].full
                || self.model.threads.contains(&q.target.name.producer)
                || !q
                    .radius
                    .zip(p.radius)
                    .is_some_and(|(r, s)| (r - s).abs() < EPS)
            {
                continue;
            }
            if !arcs.iter().any(|other: &&Pick| {
                norm(sub(other.center.expect("arc"), q.center.expect("arc"))) < EPS
            }) {
                arcs.push(q);
            }
        }
        arcs.sort_by(|l, r| l.center.partial_cmp(&r.center).expect("finite centres"));
        arcs
    }

    fn leg(&self, p: &Pick) -> Option<f64> {
        if !p.straight || !self.model.chamfers.contains(&p.target.name.producer) {
            return None;
        }
        let scale = self.plan.views.iter().find(|v| v.view == p.view)?.scale;
        let [x, y] = sub(p.path[0], p.path[1]).map(|v| v.abs() / scale);
        let length = self.model.members[&p.target].length?;
        (x > EPS && (x - y).abs() < EPS && (length - x.hypot(y)).abs() < EPS).then_some(x)
    }

    pub(super) fn chamfer(&self, p: &Pick) -> Option<(f64, usize)> {
        let leg = self.leg(p)?;
        let mut centres = vec![];
        for q in self
            .picks
            .values()
            .filter(|q| q.view == p.view && q.target.body == p.target.body)
        {
            if self.leg(q).is_some_and(|v| (leg - v).abs() < EPS) {
                let mid = step(q.path[0], sub(q.path[1], q.path[0]), 0.5);
                if !centres.iter().any(|&c| norm(sub(c, mid)) < EPS) {
                    centres.push(mid);
                }
            }
        }
        Some((leg, centres.len()))
    }

    pub(super) fn features(&self, plan: &mut DrawingSheet) {
        let mut bevels = vec![];
        for p in self.picks.values() {
            if p.view == View::Isometric || self.model.threads.contains(&p.target.name.producer) {
                continue;
            }
            let s = &self.model.members[&p.target];
            let kind = if let Some(leg) = self.leg(p) {
                if bevels.iter().any(|&(body, view, d): &(_, _, f64)| {
                    body == p.target.body && view == p.view && (leg - d).abs() < EPS
                }) {
                    continue;
                }
                bevels.push((p.target.body, p.view, leg));
                Kind::Length
            } else if p.radius.is_some()
                && !s.full
                && self.arcs(p).first().is_some_and(|q| q.target == p.target)
            {
                Kind::Radius
            } else if s.full
                && p.radius.is_some()
                && p.target.name.kind == EntityKind::Face
                && s.callout.is_none()
            {
                // A turned step has a distinct outside diameter. Its rims
                // already locate the shoulders in a longitudinal view.
                Kind::Diameter
            } else {
                continue;
            };
            let d = SheetDimension {
                view: p.view,
                kind,
                targets: vec![p.target],
                at: [0.; 2],
                automatic: true,
                style: Default::default(),
            };
            if !plan
                .dimensions
                .iter()
                .any(|a| a.automatic && self.equivalent(a, &d))
            {
                plan.dimensions.push(d);
            }
        }
    }
}
