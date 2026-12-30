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

pub(super) fn sides(first: Point2, opposite: Point2) -> [G; 4] {
    let corners = [
        first,
        Point2 {
            x: opposite.x,
            y: first.y,
        },
        opposite,
        Point2 {
            x: first.x,
            y: opposite.y,
        },
    ];
    std::array::from_fn(|i| G::Line {
        start: corners[i],
        end: corners[(i + 1) % 4],
    })
}

pub(super) fn constraint(rule: Rule) -> SketchConstraint {
    SketchConstraint {
        id: Id::new(),
        rule,
    }
}

impl Draft {
    pub(super) fn prompt(&self) -> Option<&'static str> {
        Some(match (self.tool, &self.pending) {
            (Tool::Trim, _) => "Pick the portion to remove.",
            (Tool::Extend, _) => "Pick the end to extend.",
            (Tool::Rectangle, None) => "Pick the first corner.",
            (Tool::ThreePointArc, None) => "Pick the start of the arc.",
            (Tool::CenterArc, None) => "Pick the center.",
            (Tool::ThreePointArc, Some(Pending::Arc { second: None, .. })) => {
                "Pick the end of the arc."
            }
            (Tool::CenterArc, Some(Pending::Arc { second: None, .. })) => {
                "Pick the start of the arc."
            }
            (Tool::ThreePointArc, _) => "Pick a point on the arc.",
            (Tool::CenterArc, _) => "Pick the end direction.",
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
                Tool::Slot | Tool::Polygon => next.curves.last(),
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

    pub(super) fn rectangle(
        &mut self,
        first: Point2,
        opposite: Point2,
        sizes: Option<[Expression; 2]>,
    ) {
        if first.x == opposite.x
            || first.y == opposite.y
            || !opposite.x.is_finite()
            || !opposite.y.is_finite()
        {
            self.message = "Choose a rectangle with nonzero width and height.".into();
            return;
        }
        let ids: [Id; 4] = std::array::from_fn(|_| Id::new());
        let mut next = self.state.clone();
        for (id, geometry) in ids.into_iter().zip(sides(first, opposite)) {
            next.curves.push(SketchCurve {
                projection: None,
                id,
                geometry,
                construction: self.construction,
            });
        }
        let solve = ferritecad_eval::solver_available();
        if solve {
            for (i, id) in ids.into_iter().enumerate() {
                let (a, b) = (P::new(id, Start), P::new(id, End));
                next.constraints.push(constraint(Rule::Coincident {
                    a: b,
                    b: P::new(ids[(i + 1) % 4], Start),
                }));
                next.constraints.push(constraint(if i % 2 == 0 {
                    Rule::Horizontal { a, b }
                } else {
                    Rule::Vertical { a, b }
                }));
            }
            if let Some(sizes) = sizes {
                for (id, length) in ids.into_iter().zip(sizes) {
                    next.constraints.push(constraint(Rule::Distance {
                        a: P::new(id, Start),
                        b: P::new(id, End),
                        distance: length,
                    }));
                }
            }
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
                    self.message = "Choose a different second point.".into();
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
        let (geometry, ends) = match arc(self.tool, first, second, point) {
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

fn circumcenter(a: Point2, b: Point2, c: Point2) -> Result<Point2, &'static str> {
    // Translate to the first point before taking the perpendicular bisectors.
    let (x, y) = (b.x - a.x, b.y - a.y);
    let (u, v) = (c.x - a.x, c.y - a.y);
    let cross = x * v - y * u;
    if cross.abs() <= f64::EPSILON * x.hypot(y) * u.hypot(v) * 8. {
        return Err("Choose three distinct points that are not on one line.");
    }
    let p = (x * x + y * y) / (2. * cross);
    let q = (u * u + v * v) / (2. * cross);
    Point2::new(a.x + v * p - y * q, a.y + x * q - u * p)
        .map_err(|_| "Cannot locate a finite arc center.")
}

/// Return the chosen sweep and the original picks for endpoint snaps. Reconstructing
/// the picks from the angles would lose exact equality with the target coordinates.
pub(super) fn arc(
    tool: Tool,
    a: Point2,
    b: Point2,
    c: Point2,
) -> Result<(G, [Point2; 2]), &'static str> {
    let (center, start, end) = match tool {
        Tool::ThreePointArc => (circumcenter(a, b, c)?, a, b),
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
        return Err("Choose a nonzero radius and a different end direction.");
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
