// SPDX-License-Identifier: MIT
//! Display names follow the order of each kind in the current drawing.

use super::*;

#[derive(Default)]
pub(super) struct Names {
    curves: BTreeMap<StableEntityId, String>,
    constraints: BTreeMap<StableEntityId, String>,
}

impl Names {
    pub(super) fn new(sketch: &Sketch) -> Self {
        let mut names = Self::default();
        let mut counts = BTreeMap::new();
        for curve in &sketch.curves {
            let kind = match curve.geometry {
                SketchGeometry::Point { .. } => "Point",
                SketchGeometry::Line { .. } => "Line",
                SketchGeometry::Circle { .. } => "Circle",
                SketchGeometry::Arc { .. } => "Arc",
                _ => "Curve",
            };
            let index = counts.entry(kind).or_insert(0usize);
            *index += 1;
            names
                .curves
                .entry(curve.id)
                .or_insert_with(|| format!("{kind} {index}"));
        }
        for c in &sketch.constraints {
            let label = names.rule(&c.rule);
            names.constraints.insert(c.id, label);
        }
        names
    }

    pub(super) fn curve(&self, id: StableEntityId) -> &str {
        self.curves.get(&id).map_or("missing curve", String::as_str)
    }

    pub(super) fn point(&self, p: SketchPointRef) -> String {
        let name = self.curve(p.curve);
        if p.at == SketchPointSelector::At {
            name.to_owned()
        } else {
            format!("{name}.{}", p.at.as_str())
        }
    }

    pub(super) fn constraint(&self, id: StableEntityId) -> &str {
        self.constraints
            .get(&id)
            .map_or("missing constraint", String::as_str)
    }

    fn span(&self, a: SketchPointRef, b: SketchPointRef) -> String {
        if a.curve == b.curve
            && a.at == SketchPointSelector::Start
            && b.at == SketchPointSelector::End
        {
            self.curve(a.curve).to_owned()
        } else {
            format!("{} to {}", self.point(a), self.point(b))
        }
    }

    fn rule(&self, rule: &SketchConstraintRule) -> String {
        use SketchConstraintRule::*;
        let segment = |s: SketchSegmentRef| self.span(s.from, s.to);
        match *rule {
            Coincident { a, b } => format!("Coincident {} and {}", self.point(a), self.point(b)),
            Fixed {
                point,
                ref x,
                ref y,
            } => format!(
                "Fixed {} at ({}, {}) mm",
                self.point(point),
                x.value(),
                y.value()
            ),
            Distance { a, b, ref distance } => format!(
                "Distance {} mm between {} and {}",
                distance.value(),
                self.point(a),
                self.point(b)
            ),
            Horizontal { a, b } => format!("Horizontal on {}", self.span(a, b)),
            Vertical { a, b } => format!("Vertical on {}", self.span(a, b)),
            Radius { curve, ref radius } => {
                format!("Radius {} mm on {}", radius.value(), self.curve(curve))
            }
            DirectedAngle { a, b, ref angle } => format!(
                "Directed angle {}° from {} to {}",
                angle.value().to_degrees(),
                segment(a),
                segment(b)
            ),
            EqualLength { a, b }
            | Parallel { a, b }
            | Perpendicular { a, b }
            | Collinear { a, b } => {
                let kind = match rule {
                    EqualLength { .. } => "Equal length",
                    Parallel { .. } => "Parallel",
                    Perpendicular { .. } => "Perpendicular",
                    _ => "Collinear",
                };
                format!("{kind} on {} and {}", segment(a), segment(b))
            }
            _ => "Unknown constraint".to_owned(),
        }
    }
}
