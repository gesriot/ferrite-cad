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
        G::Bezier { poles } => vec![at(S::Start, poles[0]), at(S::End, poles[3])],
        G::Spline { ref points, .. } => points
            .iter()
            .map(|p| at(S::SplinePoint(p.id), p.at))
            .collect(),
        G::Line { start, end } => vec![at(S::Start, start), at(S::End, end)],
        G::Point { at: p } | G::Text { at: p, .. } => vec![at(S::At, p)],
        G::Ellipse { .. } => [
            S::Center,
            S::AxisA,
            S::AxisB,
            S::OppositeA,
            S::OppositeB,
            S::Start,
            S::End,
        ]
        .into_iter()
        .filter_map(|s| Some(at(s, curve.geometry.ellipse_point(s)?)))
        .collect(),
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

impl Button {
    #[cfg(test)]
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
    pub fn text(self) -> ferritecad_ui::Text {
        use crate::language::text;
        match self {
            Self::Coincident => text!("Coincident"),
            Self::Horizontal => text!("Horizontal"),
            Self::Vertical => text!("Vertical"),
            Self::Parallel => text!("Parallel"),
            Self::Perpendicular => text!("Perpendicular"),
            Self::Equal => text!("Equal"),
            Self::Collinear => text!("Collinear"),
            Self::Fix => text!("Fix"),
            Self::Distance => text!("Distance"),
            Self::Radius => text!("Radius"),
            Self::Diameter => text!("Diameter"),
            Self::Angle => text!("Angle"),
            Self::Tangent => text!("Tangent"),
            Self::Symmetric => text!("Symmetric"),
            Self::Midpoint => text!("Midpoint"),
            Self::PointOnCurve => text!("Point on curve"),
        }
    }

    #[cfg(test)]
    pub fn label(self) -> &'static str {
        self.text().en
    }
    pub fn rule(
        self,
        curves: &[SketchCurve],
        selection: &[Selection],
        available: bool,
        lang: ferritecad_ui::Language,
    ) -> Result<Rule, String> {
        use crate::language::tr;
        if !available {
            return Err(tr!(
                lang,
                "This build has no sketch solver, so constraints cannot be added."
            )
            .into());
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
            return Err(tr!(
                lang,
                "Select an open spline end and the end of a line or arc."
            )
            .into());
        }
        if self == Self::PointOnCurve
            && selection.iter().any(|s| {
                curves
                    .iter()
                    .any(|c| s.whole() == Some(c.id) && matches!(c.geometry, G::Spline { .. }))
            })
        {
            return Err(tr!(
                lang,
                "Point on curve needs a line, circle or arc as its target."
            )
            .into());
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
                .ok_or_else(|| tr!(lang, "Select two points or one line.")),
            _ if self == Self::Coincident => Err(tr!(lang, "Select two points.")),
            _ => Err(tr!(lang, "Select two points or one line.")),
        };
        let lines = || {
            match selection {
                [Selection::Curve(a), Selection::Curve(b)] => line(*a).zip(line(*b)),
                _ => None,
            }
            .ok_or_else(|| tr!(lang, "Select two lines."))
        };
        let at = |p| {
            position(curves, p).ok_or_else(|| tr!(lang, "That point is no longer in the sketch."))
        };
        let expr = |v| Expression::constant(v).map_err(|e| e.to_string());
        Ok(match self {
            Self::Tangent => {
                let round = |id| {
                    curves.iter().any(|c| {
                        c.id == id && matches!(c.geometry, G::Circle { .. } | G::Arc { .. })
                    })
                };
                let ellipse = |id| {
                    curves
                        .iter()
                        .any(|c| c.id == id && c.geometry.ellipse().is_some())
                };
                let end = |p: P| {
                    !ellipse(p.curve)
                        && matches!(p.at, S::Start | S::End)
                        && position(curves, p).is_some()
                };
                let contact = match *selection {
                    [Selection::Curve(a), Selection::Curve(b)]
                        if a != b
                            && ((round(a) && (round(b) || line(b).is_some()))
                                || (line(a).is_some() && (round(b) || ellipse(b)))
                                || (ellipse(a) && line(b).is_some())) =>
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
                        return Err(tr!(
                            lang,
                            "Select a line and a circle or arc, two circular curves, or two ends on different curves."
                        )
                        .into());
                    }
                };
                Rule::Tangent(contact)
            }
            Self::Symmetric => {
                use Selection::{Curve, Point};
                let why = tr!(lang, "Select two points and one axis line.");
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
                let why = tr!(lang, "Select a point and a separate line, circle or arc.");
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
                                G::Line { .. }
                                    | G::Ellipse { .. }
                                    | G::Circle { .. }
                                    | G::Arc { .. }
                            )
                    })
                {
                    return Err(why.into());
                }
                Rule::PointOnCurve { point, curve }
            }
            Self::Midpoint => {
                use Selection::{Curve, Point};
                let why = tr!(lang, "Select one point and one line.");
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
                    return Err(tr!(lang, "Select one point.").into());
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
                super::point_line::measure(curves, selection, lang)?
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
                    return Err(tr!(lang, "Select one circle or arc.").into());
                };
                Rule::Radius {
                    curve: *id,
                    radius: expr(*radius)?,
                }
            }
        })
    }
}

pub(super) fn text(
    e: &Expression,
    units: ferritecad_document::SketchUnits,
    diameter: bool,
    rule: &Rule,
) -> String {
    if matches!(rule, Rule::DirectedAngle { .. }) {
        if units.angle_unit() == ferritecad_types::Unit::Degree
            && e.numeric_form_refusal().is_none()
            && let Ok(a) = DirectedAngle::from_radians(e.value())
        {
            return crate::sketch::dimension::editable_degrees(a).to_string();
        }
        return crate::quantity::text(e, units.angle_unit());
    }
    if diameter {
        if e.numeric_form_refusal().is_some() {
            format!("({}) * 2", e.source)
        } else {
            crate::quantity::shown(e.value() * 2., units.length_unit())
        }
    } else {
        crate::quantity::text(e, units.length_unit())
    }
}
pub(super) fn set_in(
    rule: &mut Rule,
    text: &str,
    diameter: bool,
    inputs: &crate::quantity::Inputs,
    lang: ferritecad_ui::Language,
) -> Result<(), String> {
    let point_line = matches!(rule, Rule::PointLineDistance { .. });
    let unit = if matches!(rule, Rule::DirectedAngle { .. }) {
        inputs.angle()
    } else {
        inputs.length()
    };
    let mut expr = inputs.value(text, unit, None).map_err(|e| e.to_string())?;
    let v = expr.value();
    let slot = match rule {
        Rule::RadiusDifference { distance, .. }
        | Rule::PointLineDistance { distance, .. }
        | Rule::Distance { distance, .. } => {
            if point_line && v == 0. {
                return Err(super::point_line::zero_refusal(lang).into());
            }
            LineLengthMm::new(v).map_err(|e| e.to_string())?;
            distance
        }
        Rule::Radius { radius, .. } => {
            if diameter {
                let r = CircleRadiusMm::from_diameter_mm(v)
                    .map_err(|e| e.to_string())?
                    .get();
                expr = if expr.numeric_form_refusal().is_some() {
                    Expression::new(format!("({}) / 2", expr.source), r)
                } else {
                    Expression::constant(r)
                }
                .map_err(|e| e.to_string())?;
            } else {
                CircleRadiusMm::new(v).map_err(|e| e.to_string())?;
            }
            radius
        }
        Rule::DirectedAngle { angle, .. } => {
            if expr.numeric_form_refusal().is_none()
                && unit == ferritecad_types::Unit::Degree
                && let Ok(deg) = crate::quantity::number(text, ferritecad_types::Unit::Unitless)
            {
                expr = Expression::constant(
                    DirectedAngle::from_degrees(deg)
                        .map_err(|e| e.to_string())?
                        .radians(),
                )
                .map_err(|e| e.to_string())?;
            } else if v == -std::f64::consts::PI && expr.numeric_form_refusal().is_none() {
                expr = Expression::constant(-v).map_err(|e| e.to_string())?;
            }
            DirectedAngle::from_radians(expr.value()).map_err(|e| e.to_string())?;
            angle
        }
        _ => return Err(crate::language::tr!(lang, "Select a dimension.").into()),
    };
    *slot = expr;
    Ok(())
}
