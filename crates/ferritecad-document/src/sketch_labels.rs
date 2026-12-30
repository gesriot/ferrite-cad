// SPDX-License-Identifier: MIT
//! Display names follow the order of each kind in the current drawing.

use crate::{
    Sketch, SketchConstraint, SketchConstraintRule, SketchCurve, SketchGeometry, SketchPointRef,
    SketchPointSelector, SketchSegmentRef, SketchTangency, SketchUnits,
};
use ferritecad_types::StableEntityId;
use std::collections::BTreeMap;

#[derive(Debug, Default)]
pub struct SketchLabels {
    units: SketchUnits,
    curves: BTreeMap<StableEntityId, String>,
    spline_points: BTreeMap<SketchPointRef, usize>,
    constraints: BTreeMap<StableEntityId, String>,
}

impl SketchLabels {
    pub fn new(sketch: &Sketch, units: SketchUnits) -> Self {
        Self::from_parts(&sketch.curves, &sketch.constraints, units)
    }

    pub fn from_parts(
        curves: &[SketchCurve],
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
                SketchGeometry::Text { .. } => "Text",
                SketchGeometry::Point { .. } => "Point",
                SketchGeometry::Bezier { .. } => "Bezier",
                SketchGeometry::Line { .. } => "Line",
                SketchGeometry::Ellipse { trim: None, .. } => "Ellipse",
                SketchGeometry::Ellipse { .. } => "Elliptical arc",
                SketchGeometry::Circle { .. } => "Circle",
                SketchGeometry::Spline { ref points, .. } => {
                    for (index, p) in points.iter().enumerate() {
                        names.spline_points.insert(
                            SketchPointRef::new(curve.id, SketchPointSelector::SplinePoint(p.id)),
                            index + 1,
                        );
                    }
                    "Spline"
                }
                SketchGeometry::Arc { .. } => "Arc",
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
        if matches!(p.at, SketchPointSelector::SplinePoint(_)) {
            return self.spline_points.get(&p).map_or_else(
                || format!("{name} missing point"),
                |i| format!("{name} point {i}"),
            );
        }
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
        let pair = |kind: &str, a, b| format!("{kind} on {} and {}", segment(a), segment(b));
        match *rule {
            Reference { measurement } => match measurement {
                crate::ReferenceDimension::Distance { a, b } => {
                    format!("Reference distance on {}", self.span(a, b))
                }
                crate::ReferenceDimension::Radius { curve } => {
                    format!("Reference radius of {}", self.curve(curve))
                }
                crate::ReferenceDimension::DirectedAngle { a, b } => pair("Reference angle", a, b),
                crate::ReferenceDimension::PointLineDistance { point, line } => format!(
                    "Reference distance from {} to {}",
                    self.point(point),
                    self.curve(line)
                ),
                crate::ReferenceDimension::RadiusDifference { source, copy } => format!(
                    "Reference radius difference on {} and {}",
                    self.curve(source),
                    self.curve(copy)
                ),
            },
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
            RadiusDifference {
                source,
                copy,
                side,
                ref distance,
            } => format!(
                "Radius of {} is {} {} than {}",
                self.curve(copy),
                self.units.length(distance.value()),
                match side {
                    crate::RadiusSide::Smaller => "smaller",
                    crate::RadiusSide::Larger => "larger",
                },
                self.curve(source)
            ),
            PointLineDistance {
                point,
                line,
                ref distance,
                ..
            } => format!(
                "Distance {} from {} to {}",
                self.units.length(distance.value()),
                self.point(point),
                self.curve(line)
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
            Pattern { ref pattern } => pattern.label(),
            DirectedAngle { a, b, ref angle } => format!(
                "Directed angle {} from {} to {}",
                self.units.angle(angle.value()),
                segment(a),
                segment(b)
            ),
            EqualLength { a, b } => pair("Equal length", a, b),
            Parallel { a, b } => pair("Parallel", a, b),
            Perpendicular { a, b } => pair("Perpendicular", a, b),
            Collinear { a, b } => pair("Collinear", a, b),
            PointOnCurve { point, curve } => format!(
                "Point on curve: {} on {}",
                self.point(point),
                self.curve(curve)
            ),
            Tangent(SketchTangency::Curves { curve_a, curve_b }) => format!(
                "Tangent: {} and {}",
                self.curve(curve_a),
                self.curve(curve_b)
            ),
            Tangent(
                SketchTangency::Ends { a, b }
                | SketchTangency::SplineEnd {
                    spline: a,
                    neighbour: b,
                },
            ) => {
                format!("Tangent joint: {} and {}", self.point(a), self.point(b))
            }
            Symmetric { a, b, axis } => format!(
                "Symmetric: {} and {} about {}",
                self.point(a),
                self.point(b),
                segment(axis)
            ),
            Midpoint {
                point,
                segment: line,
            } => format!("Midpoint: {} on {}", self.point(point), segment(line)),
        }
    }
}
