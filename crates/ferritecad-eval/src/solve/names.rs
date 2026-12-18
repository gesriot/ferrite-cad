// SPDX-License-Identifier: MIT
//! Display names follow the order of each kind in the current drawing.

use super::*;

#[derive(Debug, Default)]
pub struct Names {
    units: SketchUnits,
    curves: BTreeMap<StableEntityId, String>,
    constraints: BTreeMap<StableEntityId, String>,
}

impl Names {
    #[cfg(test)]
    pub(super) fn new(sketch: &Sketch) -> Self {
        Self::from_parts(&sketch.curves, &sketch.constraints, SketchUnits::default())
    }

    pub fn from_parts(
        curves: &[ferritecad_document::SketchCurve],
        constraints: &[SketchConstraint],
        units: SketchUnits,
    ) -> Self {
        let mut names = Self {
            units,
            ..Self::default()
        };
        let mut counts = BTreeMap::new();
        for curve in curves {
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
        for c in constraints {
            let label = names.rule(&c.rule);
            names.constraints.insert(c.id, label);
        }
        names
    }

    pub fn curve(&self, id: StableEntityId) -> &str {
        self.curves.get(&id).map_or("missing curve", String::as_str)
    }

    pub fn point(&self, p: SketchPointRef) -> String {
        let name = self.curve(p.curve);
        if p.at == SketchPointSelector::At {
            name.to_owned()
        } else {
            format!("{name} {}", p.at.as_str())
        }
    }

    pub fn constraint(&self, id: StableEntityId) -> &str {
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

    pub fn rule(&self, rule: &SketchConstraintRule) -> String {
        use SketchConstraintRule::*;
        let segment = |s: SketchSegmentRef| self.span(s.from, s.to);
        match *rule {
            Coincident { a, b } => format!("Coincident: {}, {}", self.point(a), self.point(b)),
            Fixed {
                point,
                ref x,
                ref y,
            } => format!(
                "Fixed {} at x {}, y {}",
                self.point(point),
                self.units.length(x.value()),
                self.units.length(y.value())
            ),
            Distance { a, b, ref distance } => format!(
                "Distance {} between {} and {}",
                self.units.length(distance.value()),
                self.point(a),
                self.point(b)
            ),
            Horizontal { a, b } => format!("Horizontal on {}", self.span(a, b)),
            Vertical { a, b } => format!("Vertical on {}", self.span(a, b)),
            Radius { curve, ref radius } => {
                format!(
                    "Radius {} on {}",
                    self.units.length(radius.value()),
                    self.curve(curve)
                )
            }
            DirectedAngle { a, b, ref angle } => format!(
                "Directed angle {} from {} to {}",
                self.units.angle(angle.value()),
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
