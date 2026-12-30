// SPDX-License-Identifier: MIT
//! A measurement stores operands only. Compute its value on the same
//! coordinates as the drawing, including during a disposable drag.
use crate::{
    Expression, LineSide, Point2, RadiusSide, SketchConstraintRule as Rule, SketchCurve,
    SketchGeometry as G, SketchPointRef as P, SketchPointSelector as At,
    SketchSegmentRef as Segment,
};
use ferritecad_types::{CadError, Result, StableEntityId as Id};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReferenceDimension {
    Distance { a: P, b: P },
    Radius { curve: Id },
    DirectedAngle { a: Segment, b: Segment },
    PointLineDistance { point: P, line: Id },
    RadiusDifference { source: Id, copy: Id },
}

impl Rule {
    pub fn convert(&self, reference: bool, curves: &[SketchCurve]) -> Result<Self> {
        if self.is_reference() == reference {
            return Err(CadError::input("The dimension already has this mode"));
        }
        if reference {
            return self.as_reference();
        }
        let Self::Reference { measurement } = self else {
            return Err(CadError::input("Select a reference dimension"));
        };
        measurement.measure(curves)
    }

    pub fn is_reference(&self) -> bool {
        matches!(self, Self::Reference { .. })
    }

    pub fn measurement(&self) -> Option<ReferenceDimension> {
        use ReferenceDimension as M;
        Some(match *self {
            Self::Reference { measurement } => measurement,
            Self::Distance { a, b, .. } => M::Distance { a, b },
            Self::Radius { curve, .. } => M::Radius { curve },
            Self::DirectedAngle { a, b, .. } => M::DirectedAngle { a, b },
            Self::PointLineDistance { point, line, .. } => M::PointLineDistance { point, line },
            Self::RadiusDifference { source, copy, .. } => M::RadiusDifference { source, copy },
            _ => return None,
        })
    }

    pub fn as_reference(&self) -> Result<Self> {
        self.measurement()
            .map(|measurement| Self::Reference { measurement })
            .ok_or_else(|| CadError::input("Select a dimension to make it a reference"))
    }
}

impl ReferenceDimension {
    /// Return the unrounded number in the requested display units.
    pub fn display_value(
        self,
        curves: &[SketchCurve],
        length: ferritecad_types::Unit,
        angle: ferritecad_types::Unit,
    ) -> Result<(f64, ferritecad_types::Unit)> {
        let mm = match self.measure(curves)? {
            Rule::Distance { distance, .. }
            | Rule::PointLineDistance { distance, .. }
            | Rule::RadiusDifference { distance, .. } => distance.value(),
            Rule::Radius { radius, .. } => radius.value(),
            Rule::DirectedAngle { angle: expr, .. } => {
                let value = if angle == ferritecad_types::Unit::Degree {
                    ferritecad_types::display_degrees(expr.value())
                } else {
                    expr.value()
                };
                return Ok((value, angle));
            }
            _ => return Err(CadError::input("Expected a dimension")),
        };
        Ok((mm / length.per_base_unit(), length))
    }

    /// Build a value for presentation or conversion. Validation of a driving
    /// value still applies on conversion, e.g. a reference distance can be zero.
    pub fn measure(self, curves: &[SketchCurve]) -> Result<Rule> {
        let missing = || CadError::input("The reference dimension needs its original geometry");
        let curve = |id| {
            curves
                .iter()
                .find(|c| c.id == id)
                .map(|c| &c.geometry)
                .ok_or_else(missing)
        };
        let point = |p: P| -> Result<Point2> {
            match (curve(p.curve)?, p.at) {
                (g @ G::Ellipse { .. }, s) => g.ellipse_point(s).ok_or_else(missing),
                (G::Bezier { poles }, At::Start) => Ok(poles[0]),
                (G::Bezier { poles }, At::End) => Ok(poles[3]),
                (G::Line { start, .. }, At::Start) => Ok(*start),
                (G::Line { end, .. }, At::End) => Ok(*end),
                (G::Circle { center, .. } | G::Arc { center, .. }, At::Center) => Ok(*center),
                (G::Point { at } | G::Text { at, .. }, At::At) => Ok(*at),
                (G::Spline { points, .. }, At::SplinePoint(id)) => points
                    .iter()
                    .find(|s| s.id == id)
                    .map(|s| s.at)
                    .ok_or_else(missing),
                (
                    G::Arc {
                        center,
                        radius,
                        start_angle,
                        end_angle,
                    },
                    At::Start | At::End,
                ) => {
                    let angle = if p.at == At::Start {
                        start_angle
                    } else {
                        end_angle
                    };
                    Point2::new(
                        center.x + radius * angle.cos(),
                        center.y + radius * angle.sin(),
                    )
                }
                _ => Err(missing()),
            }
        };
        let radius = |id| match curve(id)? {
            G::Arc { radius, .. } | G::Circle { radius, .. } => Ok(*radius),
            _ => Err(missing()),
        };
        let unit = |a: Point2, b: Point2| {
            let (x, y) = (b.x - a.x, b.y - a.y);
            let d = x.hypot(y);
            if d > 0. {
                Ok((x / d, y / d))
            } else {
                Err(CadError::input(
                    "A reference direction needs two distinct points",
                ))
            }
        };
        Ok(match self {
            Self::Distance { a, b } => {
                let (p, q) = (point(a)?, point(b)?);
                Rule::Distance {
                    a,
                    b,
                    distance: Expression::constant((p.x - q.x).hypot(p.y - q.y))?,
                }
            }
            Self::Radius { curve } => Rule::Radius {
                curve,
                radius: Expression::constant(radius(curve)?)?,
            },
            Self::DirectedAngle { a, b } => {
                let (x, y) = unit(point(a.from)?, point(a.to)?)?;
                let (u, v) = unit(point(b.from)?, point(b.to)?)?;
                let theta = (x * v - y * u).atan2(x * u + y * v);
                let pi = std::f64::consts::PI;
                Rule::DirectedAngle {
                    a,
                    b,
                    angle: Expression::constant(if theta == -pi { pi } else { theta })?,
                }
            }
            Self::PointLineDistance { point: p, line } => {
                let q = point(p)?;
                let G::Line { start, end } = curve(line)? else {
                    return Err(missing());
                };
                let (x, y) = unit(*start, *end)?;
                let h = x * (q.y - start.y) - y * (q.x - start.x);
                Rule::PointLineDistance {
                    point: p,
                    line,
                    side: if h < 0. {
                        LineSide::Right
                    } else {
                        LineSide::Left
                    },
                    distance: Expression::constant(h.abs())?,
                }
            }
            Self::RadiusDifference { source, copy } => {
                let d = radius(copy)? - radius(source)?;
                Rule::RadiusDifference {
                    source,
                    copy,
                    side: if d < 0. {
                        RadiusSide::Smaller
                    } else {
                        RadiusSide::Larger
                    },
                    distance: Expression::constant(d.abs())?,
                }
            }
        })
    }
}
