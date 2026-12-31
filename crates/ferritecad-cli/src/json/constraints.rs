// SPDX-License-Identifier: MIT
//! Explicit CLI projections, never serialization of evolving document structs.
use ferritecad_document::{
    SketchConstraint, SketchConstraintRule, SketchGeometry, SketchPointRef, SketchTangency,
};
use ferritecad_types::{ObjectId, StableEntityId};
use serde::Serialize;

#[derive(Serialize)]
pub(crate) struct Point {
    curve_id: StableEntityId,
    at: ferritecad_document::SketchPointSelector,
}
impl From<SketchPointRef> for Point {
    fn from(p: SketchPointRef) -> Self {
        Self {
            curve_id: p.curve,
            at: p.at,
        }
    }
}
#[derive(Serialize)]
struct Segment {
    from: Point,
    to: Point,
}
impl From<ferritecad_document::SketchSegmentRef> for Segment {
    fn from(s: ferritecad_document::SketchSegmentRef) -> Self {
        Self {
            from: s.from.into(),
            to: s.to.into(),
        }
    }
}
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Rule {
    Reference {
        measurement: ferritecad_document::ReferenceDimension,
        value: Option<Number>,
    },
    RadiusDifference {
        source: StableEntityId,
        copy: StableEntityId,
        side: ferritecad_document::RadiusSide,
        distance: Number,
    },
    PointLineDistance {
        point: Point,
        line_id: StableEntityId,
        side: ferritecad_document::LineSide,
        distance: Number,
    },
    PointOnCurve {
        point: Point,
        curve_id: StableEntityId,
    },
    #[serde(rename = "tangent")]
    TangentCurves {
        curve_a: StableEntityId,
        curve_b: StableEntityId,
    },
    #[serde(rename = "tangent")]
    SplineEnd {
        spline: Point,
        neighbour: Point,
    },
    #[serde(rename = "tangent")]
    TangentEnds {
        a: Point,
        b: Point,
    },
    Symmetric {
        a: Point,
        b: Point,
        axis: Segment,
    },
    Midpoint {
        point: Point,
        segment: Segment,
    },
    Coincident {
        a: Point,
        b: Point,
    },
    Horizontal {
        a: Point,
        b: Point,
    },
    Vertical {
        a: Point,
        b: Point,
    },
    Fixed {
        point: Point,
        x: Number,
        y: Number,
    },
    Distance {
        a: Point,
        b: Point,
        distance: Number,
    },
    EqualLength {
        a: Segment,
        b: Segment,
    },
    Perpendicular {
        a: Segment,
        b: Segment,
    },
    Parallel {
        a: Segment,
        b: Segment,
    },
    /// A circle's own radius. Names the curve, not a point of it.
    Radius {
        curve_id: StableEntityId,
        radius: Number,
    },
    /// §31F, additive: the counter-clockwise turn from vector `a` to vector
    /// `b` in degrees, canonical in (-180, 180]. Each segment is a directed
    /// run `from -> to`, exactly as stored; unlike `parallel`/`perpendicular`
    /// the direction matters.
    Pattern {
        pattern: serde_json::Value,
    },
    DirectedAngle {
        a: Segment,
        b: Segment,
        angle: Number,
    },
    /// §31G, additive: both segments lie on one infinite line. Each is named
    /// whole, as stored; the direction of neither is part of the relation.
    Collinear {
        a: Segment,
        b: Segment,
    },
    Unknown,
}
impl Rule {
    fn display(
        r: SketchConstraintRule,
        length: ferritecad_types::Unit,
        angle_unit: ferritecad_types::Unit,
    ) -> Self {
        match r {
            SketchConstraintRule::Reference { measurement } => Self::Reference {
                measurement,
                value: None,
            },
            SketchConstraintRule::Tangent(SketchTangency::Curves { curve_a, curve_b }) => {
                Self::TangentCurves { curve_a, curve_b }
            }
            SketchConstraintRule::Tangent(SketchTangency::SplineEnd { spline, neighbour }) => {
                Self::SplineEnd {
                    spline: spline.into(),
                    neighbour: neighbour.into(),
                }
            }
            SketchConstraintRule::Tangent(SketchTangency::Ends { a, b }) => Self::TangentEnds {
                a: a.into(),
                b: b.into(),
            },
            SketchConstraintRule::Symmetric { a, b, axis } => Self::Symmetric {
                a: a.into(),
                b: b.into(),
                axis: axis.into(),
            },
            SketchConstraintRule::Midpoint { point, segment } => Self::Midpoint {
                point: point.into(),
                segment: segment.into(),
            },
            SketchConstraintRule::RadiusDifference {
                source,
                copy,
                side,
                ref distance,
            } => Self::RadiusDifference {
                source,
                copy,
                side,
                distance: Number::display(distance.value(), length),
            },
            SketchConstraintRule::PointLineDistance {
                point,
                line,
                side,
                ref distance,
            } => Self::PointLineDistance {
                point: point.into(),
                line_id: line,
                side,
                distance: Number::display(distance.value(), length),
            },
            SketchConstraintRule::PointOnCurve { point, curve } => Self::PointOnCurve {
                point: point.into(),
                curve_id: curve,
            },
            SketchConstraintRule::Coincident { a, b } => Self::Coincident {
                a: a.into(),
                b: b.into(),
            },
            SketchConstraintRule::Horizontal { a, b } => Self::Horizontal {
                a: a.into(),
                b: b.into(),
            },
            SketchConstraintRule::Vertical { a, b } => Self::Vertical {
                a: a.into(),
                b: b.into(),
            },
            SketchConstraintRule::Fixed { point, x, y } => Self::Fixed {
                point: point.into(),
                x: Number::display(x.value(), length),
                y: Number::display(y.value(), length),
            },
            SketchConstraintRule::Distance { a, b, distance } => Self::Distance {
                a: a.into(),
                b: b.into(),
                distance: Number::display(distance.value(), length),
            },
            SketchConstraintRule::EqualLength { a, b } => Self::EqualLength {
                a: a.into(),
                b: b.into(),
            },
            SketchConstraintRule::Perpendicular { a, b } => Self::Perpendicular {
                a: a.into(),
                b: b.into(),
            },
            SketchConstraintRule::Parallel { a, b } => Self::Parallel {
                a: a.into(),
                b: b.into(),
            },
            SketchConstraintRule::Radius { curve, radius } => Self::Radius {
                curve_id: curve,
                radius: Number::display(radius.value(), length),
            },
            SketchConstraintRule::Collinear { a, b } => Self::Collinear {
                a: a.into(),
                b: b.into(),
            },
            SketchConstraintRule::DirectedAngle { a, b, angle } => Self::DirectedAngle {
                a: a.into(),
                b: b.into(),
                angle: Number::display(angle.value(), angle_unit),
            },
            SketchConstraintRule::Pattern { pattern } => {
                use ferritecad_document::SketchPattern as P;
                use serde_json::json;
                let measure =
                    |v: &ferritecad_document::Expression| Number::display(v.value(), length);
                let xy = |p: ferritecad_document::Point2| json!({"x":Number::display(p.x,length),"y":Number::display(p.y,length)});
                let linked = pattern.center_point();
                let mut pattern = match pattern {
                    P::Rectangular {
                        sources,
                        columns,
                        rows,
                        x_step,
                        y_step,
                    } => json!({
                        "layout":"rectangular", "sources":sources, "columns":columns.value(), "rows":rows.value(),
                        "x_step":measure(&x_step), "y_step":measure(&y_step)
                    }),
                    P::Circular {
                        sources,
                        center,
                        center_point: _,
                        count,
                        step,
                    } => json!({
                        "layout":"circular","sources":sources,"center":xy(center),"count":count.value(),
                        "step":step.map(|s| Number::display(s.value(),angle_unit))
                    }),
                    P::BoltCircle {
                        center,
                        center_point: _,
                        count,
                        diameter,
                    } => json!({
                        "layout":"bolt_circle","center":xy(center),"count":count.value(),"diameter":measure(&diameter)
                    }),
                };
                if let Some(point) = linked {
                    pattern["center_point"] = json!(Point::from(point));
                }
                Self::Pattern { pattern }
            }
            _ => Self::Unknown,
        }
    }
}
#[derive(Serialize)]
struct Number {
    value: f64,
    unit: &'static str,
}
impl Number {
    fn display(base: f64, unit: ferritecad_types::Unit) -> Self {
        Self {
            value: super::display_value(base, unit),
            unit: unit.symbol(),
        }
    }
}
#[derive(Serialize)]
pub(crate) struct Constraint {
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    constraint_id: StableEntityId,
    rule: Rule,
}
impl From<&SketchConstraint> for Constraint {
    fn from(c: &SketchConstraint) -> Self {
        Self {
            constraint_id: c.id,
            label: None,
            rule: Rule::display(
                c.rule.clone(),
                ferritecad_types::Unit::Millimeter,
                ferritecad_types::Unit::Degree,
            ),
        }
    }
}
impl Constraint {
    pub(crate) fn display(
        c: &SketchConstraint,
        curves: Option<&[ferritecad_document::SketchCurve]>,
        label: &str,
        length: ferritecad_types::Unit,
        angle: ferritecad_types::Unit,
    ) -> Self {
        Self {
            constraint_id: c.id,
            label: Some(label.to_owned()),
            rule: if let SketchConstraintRule::Reference { measurement } = c.rule {
                let value = curves
                    .and_then(|curves| measurement.display_value(curves, length, angle).ok())
                    .map(|(value, unit)| Number {
                        value,
                        unit: unit.symbol(),
                    });
                Rule::Reference { measurement, value }
            } else {
                Rule::display(c.rule.clone(), length, angle)
            },
        }
    }
}
#[derive(Serialize)]
pub(crate) struct Curve {
    label: String,
    curve_id: StableEntityId,
    construction: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    projection: Option<serde_json::Value>,
    geometry: Geometry,
}
#[derive(Serialize)]
struct InterpolationPoint {
    id: StableEntityId,
    at_mm: [f64; 2],
}
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Geometry {
    Text {
        string: String,
        at_mm: [f64; 2],
        height_mm: f64,
        angle_deg: f64,
        height: String,
        angle: String,
        align: ferritecad_document::TextAlign,
        spacing_mm: f64,
        font: ferritecad_document::TextFont,
    },
    Bezier {
        poles_mm: [[f64; 2]; 4],
    },
    Spline {
        closed: bool,
        points: Vec<InterpolationPoint>,
    },
    Point {
        at_mm: [f64; 2],
    },
    Line {
        start_mm: [f64; 2],
        end_mm: [f64; 2],
    },
    Ellipse {
        center_mm: [f64; 2],
        semi_a_mm: f64,
        semi_b_mm: f64,
        angle_deg: f64,
        trim_deg: Option<[f64; 2]>,
    },
    Circle {
        center_mm: [f64; 2],
        radius_mm: f64,
    },
    Arc {
        center_mm: [f64; 2],
        radius_mm: f64,
        start_angle_deg: f64,
        end_angle_deg: f64,
    },
    Unknown,
}
impl Curve {
    pub(crate) fn display(c: &ferritecad_document::SketchCurve, label: &str) -> Self {
        use ferritecad_types::display_degrees;
        Self {
            curve_id: c.id,
            label: label.to_owned(),
            construction: c.construction,
            projection: c.projection.as_ref().map(|p| {
                serde_json::json!({
                    "result": p.result,
                    "entity": super::reference_json(&p.entity),
                })
            }),
            geometry: match c.geometry {
                SketchGeometry::Text { at, ref text } => Geometry::Text {
                    string: text.string().into(),
                    at_mm: [at.x, at.y],
                    height_mm: text.height.value(),
                    angle_deg: display_degrees(text.angle.value()),
                    height: text.height.source.clone(),
                    angle: text.angle.source.clone(),
                    align: text.align,
                    spacing_mm: text.spacing_mm,
                    font: text.font().clone(),
                },
                SketchGeometry::Bezier { poles } => Geometry::Bezier {
                    poles_mm: poles.map(|p| [p.x, p.y]),
                },
                SketchGeometry::Spline {
                    ref points, closed, ..
                } => Geometry::Spline {
                    closed,
                    points: points
                        .iter()
                        .map(|p| InterpolationPoint {
                            id: p.id,
                            at_mm: [p.at.x, p.at.y],
                        })
                        .collect(),
                },
                SketchGeometry::Point { at } => Geometry::Point {
                    at_mm: [at.x, at.y],
                },
                SketchGeometry::Line { start, end } => Geometry::Line {
                    start_mm: [start.x, start.y],
                    end_mm: [end.x, end.y],
                },
                SketchGeometry::Ellipse {
                    center,
                    semi_a,
                    semi_b,
                    angle,
                    trim,
                } => Geometry::Ellipse {
                    center_mm: [center.x, center.y],
                    semi_a_mm: semi_a,
                    semi_b_mm: semi_b,
                    angle_deg: display_degrees(angle),
                    trim_deg: trim.map(|t| t.map(display_degrees)),
                },
                SketchGeometry::Circle { center, radius } => Geometry::Circle {
                    center_mm: [center.x, center.y],
                    radius_mm: radius,
                },
                SketchGeometry::Arc {
                    center,
                    radius,
                    start_angle,
                    end_angle,
                } => Geometry::Arc {
                    center_mm: [center.x, center.y],
                    radius_mm: radius,
                    start_angle_deg: display_degrees(start_angle),
                    end_angle_deg: display_degrees(end_angle),
                },
                _ => Geometry::Unknown,
            },
        }
    }
}

#[derive(Serialize)]
pub(super) struct Conflict {
    sketch_id: ObjectId,
    constraints: Vec<Constraint>,
}
impl From<&ferritecad_eval::SketchConflict> for Conflict {
    fn from(c: &ferritecad_eval::SketchConflict) -> Self {
        Self {
            sketch_id: c.sketch(),
            constraints: c
                .constraints()
                .iter()
                .map(|c| Constraint {
                    label: None,
                    constraint_id: c.id(),
                    rule: Rule::display(
                        c.rule().clone(),
                        ferritecad_types::Unit::Millimeter,
                        ferritecad_types::Unit::Degree,
                    ),
                })
                .collect(),
        }
    }
}
