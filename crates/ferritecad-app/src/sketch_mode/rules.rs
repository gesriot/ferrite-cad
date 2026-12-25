// SPDX-License-Identifier: MIT
//! Selection order, measured dimensions and button availability have no screen dependencies.
use ferritecad_document::{
    CircleRadiusMm, DirectedAngle, Expression, LineLengthMm, Point2, SketchConstraint,
    SketchConstraintRule as Rule, SketchCurve, SketchGeometry as G, SketchPointRef as P,
    SketchPointSelector as S, SketchSegmentRef, SketchTangency,
};
use ferritecad_types::StableEntityId as Id;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Selection {
    Curve(Id),
    Point(P),
    Constraint(Id),
}

impl Selection {
    pub fn whole(self) -> Option<Id> {
        match self {
            Self::Curve(id)
            | Self::Point(P {
                curve: id,
                at: S::At,
            }) => Some(id),
            Self::Point(_) | Self::Constraint(_) => None,
        }
    }
}

pub(crate) fn handles(curve: &SketchCurve) -> Vec<(P, Point2)> {
    let at = |s, p| (P::new(curve.id, s), p);
    match curve.geometry {
        G::Spline { ref points, .. } => points
            .iter()
            .map(|p| at(S::SplinePoint(p.id), p.at))
            .collect(),
        G::Line { start, end } => vec![at(S::Start, start), at(S::End, end)],
        G::Point { at: p } => vec![at(S::At, p)],
        G::Circle { center, .. } => vec![at(S::Center, center)],
        G::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => vec![
            at(
                S::Start,
                super::geometry::polar(center, radius, start_angle),
            ),
            at(S::End, super::geometry::polar(center, radius, end_angle)),
            at(S::Center, center),
        ],
        _ => vec![],
    }
}

/// The point and every point that a chain of coincident or tangent ends keeps in its place.
pub(super) fn coincident_with(constraints: &[SketchConstraint], point: P) -> Vec<P> {
    let mut group = vec![point];
    let mut next = 0;
    while let Some(&p) = group.get(next) {
        next += 1;
        for c in constraints {
            if let Rule::Coincident { a, b }
            | Rule::Tangent(
                SketchTangency::Ends { a, b }
                | SketchTangency::SplineEnd {
                    spline: a,
                    neighbour: b,
                },
            ) = c.rule
            {
                let other = if a == p {
                    b
                } else if b == p {
                    a
                } else {
                    continue;
                };
                if !group.contains(&other) {
                    group.push(other);
                }
            }
        }
    }
    group
}

pub(super) fn position(curves: &[SketchCurve], point: P) -> Option<Point2> {
    handles(curves.iter().find(|c| c.id == point.curve)?)
        .into_iter()
        .find(|(p, _)| *p == point)
        .map(|(_, at)| at)
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub(super) enum Button {
    Coincident,
    Horizontal,
    Vertical,
    Parallel,
    Perpendicular,
    Equal,
    Collinear,
    Fix,
    Distance,
    Radius,
    Diameter,
    Angle,
    Tangent,
    Symmetric,
    Midpoint,
    PointOnCurve,
}

pub(super) const NO_SOLVER: &str =
    "This build has no sketch solver, so constraints cannot be added.";
pub(super) const READ_ONLY: &str = "This value is an expression; edit it in Parameters.";

impl Button {
    pub const ALL: [Self; 16] = [
        Self::Coincident,
        Self::Horizontal,
        Self::Vertical,
        Self::Parallel,
        Self::Perpendicular,
        Self::Equal,
        Self::Collinear,
        Self::Fix,
        Self::Distance,
        Self::Radius,
        Self::Diameter,
        Self::Angle,
        Self::Tangent,
        Self::Symmetric,
        Self::Midpoint,
        Self::PointOnCurve,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Coincident => "Coincident",
            Self::Horizontal => "Horizontal",
            Self::Vertical => "Vertical",
            Self::Parallel => "Parallel",
            Self::Perpendicular => "Perpendicular",
            Self::Equal => "Equal",
            Self::Collinear => "Collinear",
            Self::Fix => "Fix",
            Self::Distance => "Distance",
            Self::Radius => "Radius",
            Self::Diameter => "Diameter",
            Self::Angle => "Angle",
            Self::Tangent => "Tangent",
            Self::Symmetric => "Symmetric",
            Self::Midpoint => "Midpoint",
            Self::PointOnCurve => "Point on curve",
        }
    }
    pub fn rule(
        self,
        curves: &[SketchCurve],
        selection: &[Selection],
        available: bool,
    ) -> Result<Rule, String> {
        if !available {
            return Err(NO_SOLVER.into());
        }
        if self == Self::Tangent
            && selection.iter().any(|s| {
                matches!(
                    s,
                    Selection::Point(P {
                        at: S::SplinePoint(_),
                        ..
                    })
                ) || curves
                    .iter()
                    .any(|c| s.whole() == Some(c.id) && matches!(c.geometry, G::Spline { .. }))
            })
        {
            if let [Selection::Point(a), Selection::Point(b)] = *selection {
                let (spline, neighbour) = if matches!(a.at, S::SplinePoint(_)) {
                    (a, b)
                } else {
                    (b, a)
                };
                return SketchTangency::spline_end(curves, spline, neighbour)
                    .map(Rule::Tangent)
                    .map_err(str::to_owned);
            }
            return Err("Select an open spline end and the end of a line or arc.".into());
        }
        if self == Self::PointOnCurve
            && selection.iter().any(|s| {
                curves
                    .iter()
                    .any(|c| s.whole() == Some(c.id) && matches!(c.geometry, G::Spline { .. }))
            })
        {
            return Err("Point on curve needs a line, circle or arc as its target.".into());
        }
        let line = |id| {
            let c = curves.iter().find(|c| c.id == id)?;
            matches!(c.geometry, G::Line { .. })
                .then(|| SketchSegmentRef::new(P::new(id, S::Start), P::new(id, S::End)))
        };
        let points = || match selection {
            [Selection::Point(a), Selection::Point(b)] => Ok((*a, *b)),
            [Selection::Curve(id)] if self != Self::Coincident => line(*id)
                .map(|s| (s.from, s.to))
                .ok_or("Select two points or one line."),
            _ if self == Self::Coincident => Err("Select two points."),
            _ => Err("Select two points or one line."),
        };
        let lines = || {
            match selection {
                [Selection::Curve(a), Selection::Curve(b)] => line(*a).zip(line(*b)),
                _ => None,
            }
            .ok_or("Select two lines.")
        };
        let at = |p| position(curves, p).ok_or("That point is no longer in the sketch.");
        let expr = |v| Expression::constant(v).map_err(|e| e.to_string());
        Ok(match self {
            Self::Tangent => {
                let round = |id| {
                    curves.iter().any(|c| {
                        c.id == id && matches!(c.geometry, G::Circle { .. } | G::Arc { .. })
                    })
                };
                let end = |p: P| matches!(p.at, S::Start | S::End) && position(curves, p).is_some();
                let contact = match *selection {
                    [Selection::Curve(a), Selection::Curve(b)]
                        if a != b
                            && ((round(a) && (round(b) || line(b).is_some()))
                                || (line(a).is_some() && round(b))) =>
                    {
                        SketchTangency::Curves {
                            curve_a: a,
                            curve_b: b,
                        }
                    }
                    [Selection::Point(a), Selection::Point(b)]
                        if a.curve != b.curve && end(a) && end(b) =>
                    {
                        SketchTangency::Ends { a, b }
                    }
                    _ => {
                        return Err("Select a line and a circle or arc, two circular curves, \
                        or two ends on different curves."
                            .into());
                    }
                };
                Rule::Tangent(contact)
            }
            Self::Symmetric => {
                use Selection::{Curve, Point};
                let why = "Select two points and one axis line.";
                let ([Point(a), Point(b), Curve(id)]
                | [Point(a), Curve(id), Point(b)]
                | [Curve(id), Point(a), Point(b)]) = *selection
                else {
                    return Err(why.into());
                };
                Rule::Symmetric {
                    a,
                    b,
                    axis: line(id).ok_or(why)?,
                }
            }
            Self::PointOnCurve => {
                use Selection::{Curve, Point};
                let why = "Select a point and a separate line, circle or arc.";
                let ([Point(point), Curve(curve)] | [Curve(curve), Point(point)]) = *selection
                else {
                    return Err(why.into());
                };
                if point.curve == curve
                    || position(curves, point).is_none()
                    || !curves.iter().any(|c| {
                        c.id == curve
                            && matches!(
                                c.geometry,
                                G::Line { .. } | G::Circle { .. } | G::Arc { .. }
                            )
                    })
                {
                    return Err(why.into());
                }
                Rule::PointOnCurve { point, curve }
            }
            Self::Midpoint => {
                use Selection::{Curve, Point};
                let why = "Select one point and one line.";
                let ([Point(point), Curve(id)] | [Curve(id), Point(point)]) = *selection else {
                    return Err(why.into());
                };
                Rule::Midpoint {
                    point,
                    segment: line(id).ok_or(why)?,
                }
            }
            Self::Fix => {
                let [Selection::Point(p)] = selection else {
                    return Err("Select one point.".into());
                };
                let pxy = at(*p)?;
                Rule::Fixed {
                    point: *p,
                    x: expr(pxy.x)?,
                    y: expr(pxy.y)?,
                }
            }
            Self::Coincident => {
                let (a, b) = points()?;
                Rule::Coincident { a, b }
            }
            Self::Horizontal => {
                let (a, b) = points()?;
                Rule::Horizontal { a, b }
            }
            Self::Vertical => {
                let (a, b) = points()?;
                Rule::Vertical { a, b }
            }
            Self::Distance
                if matches!(
                    selection,
                    [Selection::Curve(_), _] | [_, Selection::Curve(_)]
                ) =>
            {
                super::point_line::measure(curves, selection)?
            }
            Self::Distance => {
                let (a, b) = points()?;
                let (p, q) = (at(a)?, at(b)?);
                let value =
                    LineLengthMm::new((p.x - q.x).hypot(p.y - q.y)).map_err(|e| e.to_string())?;
                Rule::Distance {
                    a,
                    b,
                    distance: expr(value.get())?,
                }
            }
            Self::Parallel => {
                let (a, b) = lines()?;
                Rule::Parallel { a, b }
            }
            Self::Perpendicular => {
                let (a, b) = lines()?;
                Rule::Perpendicular { a, b }
            }
            Self::Equal => {
                let (a, b) = lines()?;
                Rule::EqualLength { a, b }
            }
            Self::Collinear => {
                let (a, b) = lines()?;
                Rule::Collinear { a, b }
            }
            Self::Angle => {
                let (a, b) = lines()?;
                let vector = |s: SketchSegmentRef| -> Result<_, String> {
                    let (p, q) = (at(s.from)?, at(s.to)?);
                    Ok((q.x - p.x, q.y - p.y))
                };
                let ((x, y), (u, v)) = (vector(a)?, vector(b)?);
                let turn = (x * v - y * u).atan2(x * u + y * v);
                let radians = if turn == -std::f64::consts::PI {
                    -turn
                } else {
                    turn
                };
                Rule::DirectedAngle {
                    a,
                    b,
                    angle: expr(radians)?,
                }
            }
            Self::Radius | Self::Diameter => {
                let circle = match selection {
                    [Selection::Curve(id)] => curves.iter().find(|c| c.id == *id),
                    _ => None,
                };
                let Some(SketchCurve {
                    id,
                    geometry: G::Circle { radius, .. } | G::Arc { radius, .. },
                    ..
                }) = circle
                else {
                    return Err("Select one circle or arc.".into());
                };
                Rule::Radius {
                    curve: *id,
                    radius: expr(*radius)?,
                }
            }
        })
    }
}

pub(super) fn set_number(rule: &mut Rule, text: &str, diameter: bool) -> Result<(), String> {
    let (slot, value) = match rule {
        Rule::PointLineDistance { .. } if text.trim().parse::<f64>() == Ok(0.) => {
            return Err(super::point_line::ZERO.into());
        }
        Rule::RadiusDifference { distance, .. }
        | Rule::PointLineDistance { distance, .. }
        | Rule::Distance { distance, .. } => (distance, parse_length(text)?.get()),
        Rule::Radius { radius, .. } => (radius, parse_radius(text, diameter)?.get()),
        Rule::DirectedAngle { angle, .. } => (angle, parse_angle(text)?.radians()),
        _ => return Err("Select a dimension.".into()),
    };
    *slot = Expression::constant(value).map_err(|e| e.to_string())?;
    Ok(())
}

/// A typed line length in millimetres, with the dimension field's refusal.
pub(super) fn parse_length(text: &str) -> std::result::Result<LineLengthMm, String> {
    text.trim()
        .parse::<f64>()
        .map_err(|_| ferritecad_types::CadError::input("enter a finite positive Line length in mm"))
        .and_then(LineLengthMm::new)
        .map_err(|e| e.to_string())
}
/// A positive radius, converting a diameter field to the stored radius.
fn parse_radius(text: &str, diameter: bool) -> std::result::Result<CircleRadiusMm, String> {
    Ok(match diameter {
        false => text
            .trim()
            .parse::<f64>()
            .ok()
            .and_then(|v| CircleRadiusMm::new(v).ok())
            .ok_or_else(|| "Enter a positive radius in mm.".to_owned())?,
        true => text
            .trim()
            .parse::<f64>()
            .map_err(|_| "Enter a positive diameter in mm.".to_owned())
            .and_then(|v| CircleRadiusMm::from_diameter_mm(v).map_err(|e| e.to_string()))?,
    })
}
/// A directed angle typed in degrees, retaining the validated angle in radians.
fn parse_angle(text: &str) -> std::result::Result<DirectedAngle, String> {
    text.trim()
        .parse::<f64>()
        .map_err(|_| {
            ferritecad_types::CadError::input("enter the angle in degrees, from -180 to 180")
        })
        .and_then(DirectedAngle::from_degrees)
        .map_err(|e| e.to_string())
}
