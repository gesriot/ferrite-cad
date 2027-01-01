// SPDX-License-Identifier: MIT
//! Construction geometry shared by pointer previews and the single accepted drawing step.
use super::{
    draft::{Draft, Pending, Tool},
    rules,
};
use ferritecad_document::{
    Expression, Point2, SketchConstraint, SketchConstraintRule as Rule, SketchCurve,
    SketchGeometry as G, SketchPointRef as P,
    SketchPointSelector::{End, Start},
};
use ferritecad_types::StableEntityId as Id;
use std::f64::consts::{PI, TAU};

use ferritecad_document::SketchRectangle;

pub(super) fn rectangle(tool: Tool, first: Point2, opposite: Point2) -> SketchRectangle {
    if tool == Tool::CenterRectangle {
        SketchRectangle::centered(first, opposite)
    } else {
        SketchRectangle::corners(first, opposite)
    }
}

pub(super) fn constraint(rule: Rule) -> SketchConstraint {
    SketchConstraint {
        id: Id::new(),
        rule,
    }
}

impl Draft {
    pub(super) fn prompt(&self, lang: ferritecad_ui::Language) -> Option<&'static str> {
        use crate::language::tr;
        Some(match (self.tool, &self.pending) {
            (Tool::Line, Some(Pending::Line { sides: Some(_), .. })) => {
                tr!(lang, "Space switches to a tangent arc.")
            }
            (Tool::TangentArc, Some(Pending::Line { .. })) => {
                tr!(lang, "Pick the arc end. Space returns to a line.")
            }
            (Tool::TangentArc, _) => tr!(lang, "Draw a line first."),
            (Tool::Axis, None) => tr!(lang, "Pick the start of the construction axis."),
            (Tool::Axis, _) => tr!(lang, "Pick the end for Revolve or Mirror."),
            (Tool::MidLine, None) => tr!(lang, "Pick the midpoint."),
            (Tool::MidLine, _) => tr!(lang, "Pick either end."),
            (Tool::Ellipse, None) => tr!(lang, "Pick the center."),
            (Tool::Ellipse, Some(Pending::Picks(p))) if p.len() == 1 => {
                tr!(lang, "Pick the first axis tip or enter both semi-axes.")
            }
            (Tool::Ellipse, _) => tr!(lang, "Set the perpendicular semi-axis."),
            (Tool::Diameter, None) => tr!(lang, "Pick one end of the diameter."),
            (Tool::Diameter, _) => tr!(lang, "Pick the opposite end."),
            (Tool::ThreeCircle, Some(Pending::Picks(p))) if p.len() == 2 => {
                tr!(lang, "Pick the third point on the circle.")
            }
            (Tool::ThreeCircle, _) => tr!(lang, "Pick two points on the circle."),
            (Tool::TwoTangents, Some(Pending::Contacts(p))) if p.len() == 2 => {
                tr!(lang, "Pick a point on the new circle.")
            }
            (Tool::TwoTangents | Tool::ThreeTangents, _) => {
                tr!(
                    lang,
                    "Pick distinct lines or circles near the intended contacts."
                )
            }
            (Tool::Trim, _) => tr!(lang, "Pick the portion to remove."),
            (Tool::Extend, _) => tr!(lang, "Pick the end to extend."),
            (Tool::Rectangle | Tool::ThreePointRectangle, None) => {
                tr!(lang, "Pick the first corner.")
            }
            (Tool::CenterRectangle, None) => tr!(lang, "Pick the center."),
            (Tool::CenterRectangle, _) => {
                tr!(lang, "Pick a corner or enter the full width and height.")
            }
            (Tool::ThreePointRectangle, Some(Pending::Rectangle(_))) => {
                tr!(lang, "Pick the end of the first side.")
            }
            (Tool::ThreePointRectangle, _) => {
                tr!(lang, "Pick the opposite side or enter both sizes.")
            }
            (Tool::ThreePointArc, None) => tr!(lang, "Pick the start of the arc."),
            (Tool::CenterArc, None) => tr!(lang, "Pick the center."),
            (Tool::ThreePointArc, Some(Pending::Arc { second: None, .. })) => {
                tr!(lang, "Pick the end of the arc.")
            }
            (Tool::CenterArc, Some(Pending::Arc { second: None, .. })) => {
                tr!(lang, "Pick the start of the arc.")
            }
            (Tool::ThreePointArc, _) => tr!(lang, "Pick a point on the arc."),
            (Tool::CenterArc, _) => tr!(lang, "Pick the end direction."),
            _ => return None,
        })
    }

    #[cfg(test)]
    pub(super) fn sized_rectangle(&mut self, first: Point2, fields: &[String; 2]) {
        self.pending = Some(Pending::Rectangle(first));
        self.enter_sizes(fields, first);
    }

    // Fix the actual picked point. A slot starts on the last cap and a
    // polygon uses the construction circle, not the first visible side.
    pub(super) fn placed(&mut self, mut next: super::draft::State, solve: bool) -> bool {
        let mut pinned = false;
        if self.pin_first && self.state.curves.is_empty() && ferritecad_eval::solver_available() {
            let first = match self.tool {
                Tool::MidLine | Tool::Slot | Tool::Polygon | Tool::CenterRectangle => {
                    next.curves.last()
                }
                _ => next.curves.first(),
            };
            let handle = first.and_then(|c| {
                let handles = rules::handles(c);
                match self.tool {
                    Tool::Slot | Tool::CenterArc => handles.last().copied(),
                    _ => handles.first().copied(),
                }
            });
            if let Some((point, at)) = handle
                && at.x.hypot(at.y) < 1e-9
            {
                let zero = Expression::constant(0.).expect("finite");
                next.constraints.push(constraint(Rule::Fixed {
                    point,
                    x: zero.clone(),
                    y: zero,
                }));
                pinned = true;
            }
        }
        self.accept(next, solve || pinned)
    }

    pub(super) fn rectangle_click(&mut self, point: Point2) {
        match self.pending {
            Some(Pending::Rectangle(first)) if self.tool == Tool::ThreePointRectangle => {
                if (point.x - first.x).hypot(point.y - first.y) <= 1e-9 {
                    self.message = crate::language::tr!(
                        self.lang,
                        "Pick two different corners for the first side."
                    )
                    .into();
                    return;
                }
                self.clear_message();
                self.pending = Some(Pending::RectangleEdge { first, end: point });
            }
            Some(Pending::Rectangle(first)) => {
                self.rectangle(rectangle(self.tool, first, point), None)
            }
            Some(Pending::RectangleEdge { first, end }) => {
                if let Ok(shape) = SketchRectangle::three_points(first, end, point) {
                    self.rectangle(shape, None);
                }
            }
            _ => self.pending = Some(Pending::Rectangle(point)),
        }
    }

    pub(super) fn rectangle(&mut self, shape: SketchRectangle, sizes: Option<[Expression; 2]>) {
        let Ok(profile) = shape.profile(sizes) else {
            self.message = crate::language::tr!(
                self.lang,
                "Choose a rectangle with nonzero width and height."
            )
            .into();
            return;
        };
        let mut next = self.state.clone();
        let solve = ferritecad_eval::solver_available();
        for mut curve in profile.curves {
            curve.construction |= self.construction;
            next.curves.push(curve);
        }
        if solve {
            next.constraints.extend(profile.constraints);
        }
        next.selected.clear();
        self.placed(next, solve);
    }

    pub(super) fn arc_click(&mut self, point: Point2) {
        let (first, second) = match self.pending {
            Some(Pending::Arc {
                first,
                second: Some(second),
            }) => (first, second),
            Some(Pending::Arc {
                first,
                second: None,
            }) => {
                if point == first {
                    self.message =
                        crate::language::tr!(self.lang, "Choose a different second point.").into();
                    return;
                }
                self.pending = Some(Pending::Arc {
                    first,
                    second: Some(point),
                });
                self.clear_message();
                return;
            }
            _ => {
                self.pending = Some(Pending::Arc {
                    first: point,
                    second: None,
                });
                return;
            }
        };
        let (geometry, ends) = match arc(self.tool, first, second, point, self.lang) {
            Ok(result) => result,
            Err(reason) => {
                self.message = reason.into();
                return;
            }
        };
        self.place_arc(geometry, ends, None);
    }

    pub(super) fn place_arc(&mut self, geometry: G, ends: [Point2; 2], radius: Option<Expression>) {
        let id = Id::new();
        let mut next = self.state.clone();
        let solve = ferritecad_eval::solver_available();
        if solve {
            if let Some(radius) = radius {
                next.constraints
                    .push(constraint(Rule::Radius { curve: id, radius }));
            }
            for (selector, target) in [Start, End].into_iter().zip(ends) {
                if let Some((a, _)) = self
                    .state
                    .curves
                    .iter()
                    .flat_map(rules::handles)
                    .find(|(_, p)| *p == target)
                {
                    next.constraints.push(constraint(Rule::Coincident {
                        a,
                        b: P::new(id, selector),
                    }));
                }
            }
        }
        next.curves.push(SketchCurve {
            projection: None,
            id,
            geometry,
            construction: self.construction,
        });
        next.selected.clear();
        self.placed(next, solve);
    }
}

pub(super) fn circumcenter(
    a: Point2,
    b: Point2,
    c: Point2,
    lang: ferritecad_ui::Language,
) -> Result<Point2, &'static str> {
    // Translate to the first point before taking the perpendicular bisectors.
    let (x, y) = (b.x - a.x, b.y - a.y);
    let (u, v) = (c.x - a.x, c.y - a.y);
    let cross = x * v - y * u;
    if cross.abs() <= f64::EPSILON * x.hypot(y) * u.hypot(v) * 8. {
        return Err(crate::language::tr!(
            lang,
            "Choose three distinct points that are not on one line."
        ));
    }
    let p = (x * x + y * y) / (2. * cross);
    let q = (u * u + v * v) / (2. * cross);
    Point2::new(a.x + v * p - y * q, a.y + x * q - u * p)
        .map_err(|_| crate::language::tr!(lang, "Cannot locate a finite arc center."))
}

/// Return the chosen sweep and the original picks for endpoint snaps. Reconstructing
/// the picks from the angles would lose exact equality with the target coordinates.
pub(super) fn arc(
    tool: Tool,
    a: Point2,
    b: Point2,
    c: Point2,
    lang: ferritecad_ui::Language,
) -> Result<(G, [Point2; 2]), &'static str> {
    let (center, start, end) = match tool {
        Tool::ThreePointArc => (circumcenter(a, b, c, lang)?, a, b),
        Tool::CenterArc => (a, b, c),
        _ => unreachable!("only arc tools have three picks"),
    };
    let angle = |p: Point2| (p.y - center.y).atan2(p.x - center.x);
    let length = |p: Point2| (p.x - center.x).hypot(p.y - center.y);
    let radius = length(start);
    let start_angle = angle(start);
    let positive = (angle(end) - start_angle).rem_euclid(TAU);
    let reverse = if tool == Tool::ThreePointArc {
        (angle(c) - start_angle).rem_euclid(TAU) > positive
    } else {
        positive > PI
    };
    let sweep = if reverse { positive - TAU } else { positive };
    if end == center || radius == 0. || !radius.is_finite() || sweep == 0. || sweep.abs() >= TAU {
        return Err(crate::language::tr!(
            lang,
            "Choose a nonzero radius and a different end direction."
        ));
    }
    let geometry = G::Arc {
        center,
        radius,
        start_angle,
        end_angle: start_angle + sweep,
    };
    // A center arc uses the last pick for direction. Only an actual endpoint
    // on the rim can join another curve without moving it.
    let hit = if tool == Tool::CenterArc && (length(end) - radius).abs() > 1e-7 {
        super::geometry::polar(center, radius, start_angle + sweep)
    } else {
        end
    };
    Ok((geometry, [start, hit]))
}
