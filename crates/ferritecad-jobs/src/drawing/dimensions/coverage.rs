// SPDX-License-Identifier: MIT
use super::*;
use detail::{EPS, axes};

#[derive(Clone, Debug)]
pub struct Omission {
    pub text: String,
    pub view: Option<View>,
    pub target: Option<DrawingTarget>,
}

impl Sheet {
    /// Recompute on the accepted revision. A stale or invalid annotation
    /// never certifies a support that merely has the same printed number.
    pub fn omissions(&self) -> Vec<Omission> {
        let mut issues = vec![];
        let dims = &self.plan.dimensions;
        let mut valid = vec![];
        let mut chains = detail::Chains::default();
        for d in dims {
            if self.measure(d).is_some() {
                valid.push(d);
                chains.covered(self, d);
            } else {
                issues.push(Omission {
                    text: format!("{:?} – missing {:?} support", d.view, d.kind),
                    view: Some(d.view),
                    target: d.targets.first().copied(),
                });
            }
        }
        if self.model.sizes.is_empty() || self.plan.bodies.len() > self.model.sizes.len() {
            issues.push(Omission {
                text: "Convert STEP parts to dimension them".into(),
                view: None,
                target: None,
            });
        }
        let desired = self.requirements();
        for d in desired.dimensions.iter().filter(|d| d.automatic) {
            if valid.iter().any(|a| self.equivalent(a, d)) || chains.covered(self, d) {
                continue;
            }
            let reading = self.measure(d).map(|a| a.label.text).unwrap_or_default();
            let what = match d.kind {
                Kind::OffsetX => "horizontal offset",
                Kind::OffsetY => "vertical offset",
                Kind::Length if self.model.chamfers.contains(&d.targets[0].name.producer) => {
                    "chamfer"
                }
                Kind::Width => "width",
                Kind::Height => "height",
                Kind::Diameter => "diameter",
                Kind::Radius => "radius",
                Kind::Hole => "hole / thread",
                _ => "length",
            };
            issues.push(Omission {
                text: format!("{:?} – {what} {reading}", d.view),
                view: Some(d.view),
                target: d.targets.last().copied(),
            });
        }
        for (&body, size) in &self.model.sizes {
            let mut covered = [false; 3];
            for d in desired
                .dimensions
                .iter()
                .filter(|d| d.automatic && d.targets[0].body == body)
            {
                let Some(ax) = axes(d.view) else { continue };
                match d.kind {
                    Kind::Width => covered[ax[0]] = true,
                    Kind::Height => covered[ax[1]] = true,
                    Kind::Diameter => {
                        if let Some(r) = self.model.members[&d.targets[0]].radius {
                            for i in ax {
                                covered[i] |= (size[i] - r * 2.).abs() < EPS;
                            }
                        }
                    }
                    _ => {}
                }
            }
            for (i, _) in covered.iter().enumerate().filter(|(_, ok)| !**ok) {
                let view = self
                    .plan
                    .views
                    .iter()
                    .find(|v| axes(v.view).is_some_and(|a| a.contains(&i)))
                    .map(|v| v.view);
                let axis = ["X", "Y", "Z"][i];
                issues.push(Omission {
                    text: format!(
                        "Add a view or support for {axis} span {}",
                        self.length(size[i])
                    ),
                    view,
                    target: None,
                });
            }
        }
        let mut curves = BTreeSet::new();
        for (t, s) in &self.model.members {
            if !s.straight
                && !s.full
                && s.length.is_some()
                && !self.model.threads.contains(&t.name.producer)
                && !self.plan.views.iter().any(|v| {
                    self.picks
                        .get(&(v.view, *t))
                        .is_some_and(|p| p.radius.is_some())
                })
                && !valid.iter().any(|d| d.targets.contains(t))
                && curves.insert((t.body, t.name.producer))
            {
                issues.push(Omission {
                    text: format!(
                        "Review curve of length {}",
                        self.length(s.length.unwrap_or_default())
                    ),
                    view: self.plan.views.first().map(|v| v.view),
                    target: Some(*t),
                });
            }
            if s.callout.is_some()
                && !matches!(s.callout, Some(Callout::Thread { external: true, .. }))
                && !self.plan.views.iter().any(|v| {
                    self.picks
                        .get(&(v.view, *t))
                        .is_some_and(|p| p.radius.is_some())
                })
            {
                issues.push(Omission {
                    text: format!(
                        "Add an end view for Ø{}",
                        self.length(2. * s.radius.unwrap_or_default())
                    ),
                    view: self.plan.views.first().map(|v| v.view),
                    target: Some(*t),
                });
            }
        }
        issues
    }
}
