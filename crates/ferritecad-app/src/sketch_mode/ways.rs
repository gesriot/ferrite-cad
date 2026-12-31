// SPDX-License-Identifier: MIT
use super::{
    Draft, Pending, Tool,
    draft::PolylineSides,
    rules,
    shapes::{circumcenter, constraint},
    tangent_circle,
};
use ferritecad_document::{
    Expression, Point2 as P, SketchConstraintRule as R, SketchCurve, SketchGeometry as G,
    SketchPointRef as Ref, SketchPointSelector as S, SketchSegmentRef, SketchTangency,
};
use ferritecad_types::StableEntityId as Id;
use std::f64::consts::TAU;

fn distance(a: P, b: P) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}
fn curve(geometry: G, construction: bool) -> SketchCurve {
    SketchCurve {
        id: Id::new(),
        geometry,
        construction,
        projection: None,
    }
}

pub(super) fn second_axis(a: P, b: P, p: P) -> f64 {
    ((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)).abs() / distance(a, b)
}

impl Draft {
    pub(super) fn method_preview(&self, picks: &[P], p: P) -> Result<G, &'static str> {
        use crate::language::tr;
        let lang = self.lang;
        let a = picks[0];
        if distance(a, p) <= 1e-8 {
            return Err(tr!(lang, "Choose distinct points."));
        }
        Ok(match (self.tool, picks) {
            (Tool::MidLine, _) => G::Line {
                start: P {
                    x: 2. * a.x - p.x,
                    y: 2. * a.y - p.y,
                },
                end: p,
            },
            (Tool::Diameter, _) => G::Circle {
                center: P {
                    x: a.x.midpoint(p.x),
                    y: a.y.midpoint(p.y),
                },
                radius: distance(a, p) / 2.,
            },
            (Tool::ThreeCircle, [_, b]) => {
                let center = circumcenter(a, *b, p, lang)?;
                G::Circle {
                    center,
                    radius: distance(a, center),
                }
            }
            (Tool::Ellipse, [_, b]) => {
                let semi_b = second_axis(a, *b, p);
                if semi_b <= 1e-8 {
                    return Err(tr!(lang, "Choose a point away from the first axis."));
                }
                G::Ellipse {
                    center: a,
                    semi_a: distance(a, *b),
                    semi_b,
                    angle: (b.y - a.y).atan2(b.x - a.x),
                    trim: None,
                }
            }
            _ => G::Line { start: a, end: p },
        })
    }

    pub(super) fn method_click(&mut self, point: P) {
        let Some(Pending::Picks(points)) = &mut self.pending else {
            self.pending = Some(Pending::Picks(vec![point]));
            return;
        };
        if points.len() == 1 && matches!(self.tool, Tool::ThreeCircle | Tool::Ellipse) {
            if distance(points[0], point) < 1e-8 {
                self.message =
                    crate::language::tr!(self.lang, "Choose a different second point.").into();
                return;
            }
            points.push(point);
            self.clear_message();
            return;
        }
        let points = points.clone();
        match self.method_preview(&points, point) {
            Err(why) => self.message = why.into(),
            Ok(g) => self.method_place(g, None),
        }
    }

    pub(super) fn method_place(&mut self, g: G, sizes: Option<[Expression; 2]>) {
        let mut next = self.state.clone();
        next.selected.clear();
        let solve = ferritecad_eval::solver_available();
        let c = curve(g, self.construction || self.tool == Tool::Axis);
        let id = c.id;
        next.curves.push(c);
        let at = |s| Ref::new(id, s);
        if self.tool == Tool::MidLine {
            if !solve {
                self.message =
                    crate::language::tr!(self.lang, "Midpoint lines need a sketch solver.").into();
                return;
            }
            let Some(Pending::Picks(points)) = &self.pending else {
                return;
            };
            let guide = curve(G::Point { at: points[0] }, true);
            let point = Ref::new(guide.id, S::At);
            next.curves.push(guide);
            next.constraints.push(constraint(R::Midpoint {
                point,
                segment: SketchSegmentRef::new(at(S::Start), at(S::End)),
            }));
            if let Some((a, _)) = self
                .state
                .curves
                .iter()
                .flat_map(rules::handles)
                .find(|(_, p)| *p == points[0])
            {
                next.constraints
                    .push(constraint(R::Coincident { a, b: point }));
            }
        }
        if solve && self.tool == Tool::Ellipse {
            if let Some(sizes) = sizes {
                for (tip, distance) in [S::AxisA, S::AxisB].into_iter().zip(sizes) {
                    next.constraints.push(constraint(R::Distance {
                        a: at(S::Center),
                        b: at(tip),
                        distance,
                    }));
                }
            }
            for (b, p) in rules::handles(&next.curves[next.curves.len() - 1]) {
                if let Some((a, _)) = self
                    .state
                    .curves
                    .iter()
                    .flat_map(rules::handles)
                    .find(|(_, q)| distance(*q, p) < 1e-8)
                {
                    next.constraints.push(constraint(R::Coincident { a, b }));
                }
            }
        }
        self.placed(next, solve);
    }

    pub(super) fn contact_preview(&self, pick: Option<Id>, p: P) -> Option<G> {
        let Some(Pending::Contacts(items)) = &self.pending else {
            return None;
        };
        let [(a, u), (b, v)] = items[..] else {
            return None;
        };
        let find = |id| {
            self.state
                .curves
                .iter()
                .find(|c| c.id == id)
                .map(|c| &c.geometry)
        };
        let point = G::Point { at: p };
        let third = if self.tool == Tool::TwoTangents {
            &point
        } else {
            find(pick?)?
        };
        tangent_circle::through([(find(a)?, u), (find(b)?, v), (third, p)])
    }

    pub(super) fn contact(&mut self, pick: Option<Id>, p: P) {
        use crate::language::tr;
        let lang = self.lang;
        if !ferritecad_eval::solver_available() {
            self.message = tr!(lang, "Tangent circles need a sketch solver.").into();
            return;
        }
        let mut items = match &self.pending {
            Some(Pending::Contacts(items)) => items.clone(),
            _ => vec![],
        };
        let count = if self.tool == Tool::TwoTangents { 2 } else { 3 };
        let finish = items.len() == 2;
        if items.len() < count {
            let Some(id) = pick.filter(|id| {
                self.state
                    .curves
                    .iter()
                    .any(|c| c.id == *id && matches!(c.geometry, G::Line { .. } | G::Circle { .. }))
            }) else {
                self.message = tr!(lang, "Pick a line or circle near the contact.").into();
                return;
            };
            if items.iter().any(|(i, _)| *i == id) {
                self.message = tr!(lang, "Pick a different line or circle.").into();
                return;
            }
            items.push((id, p));
        }
        self.clear_message();
        if !finish {
            self.pending = Some(Pending::Contacts(items));
            return;
        }
        let Some(g) = self.contact_preview(pick, p) else {
            self.message = tr!(
                lang,
                "No tangent circle fits these picks. Try another contact."
            )
            .into();
            return;
        };
        let mut next = self.state.clone();
        next.selected.clear();
        let c = curve(g, self.construction);
        for (id, _) in items {
            next.constraints
                .push(constraint(R::Tangent(SketchTangency::Curves {
                    curve_a: id,
                    curve_b: c.id,
                })));
        }
        next.curves.push(c);
        self.placed(next, true);
    }

    pub(super) fn begin_tangent(&mut self) {
        let Some(c) = self
            .state
            .curves
            .iter()
            .rev()
            .find(|c| matches!(c.geometry, G::Line { .. }) && !c.construction)
        else {
            self.message = crate::language::tr!(self.lang, "Draw a line first.").into();
            return;
        };
        let G::Line { start, end } = c.geometry else {
            return;
        };
        self.pending = Some(Pending::Line {
            first: start,
            last: end,
            sides: Some(PolylineSides {
                first: c.id,
                last: c.id,
            }),
        });
    }

    pub(super) fn toggle_arc(&mut self) {
        if self.tool == Tool::TangentArc {
            self.tool = Tool::Line;
            self.clear_message();
            return;
        }
        if !ferritecad_eval::solver_available() {
            self.message =
                crate::language::tr!(self.lang, "Tangent arcs need a sketch solver.").into();
            return;
        }
        if self.tool == Tool::Line
            && matches!(self.pending, Some(Pending::Line { sides: Some(_), .. }))
        {
            self.tool = Tool::TangentArc;
            self.clear_message();
        }
    }

    pub(super) fn tangent_preview(&self, p: P) -> Option<G> {
        let Some(Pending::Line {
            last: q,
            sides: Some(sides),
            ..
        }) = self.pending
        else {
            return None;
        };
        let prev = self.state.curves.iter().find(|c| c.id == sides.last)?;
        let (nx, ny) = match prev.geometry {
            G::Line { start, .. } => (start.y - q.y, q.x - start.x),
            G::Arc {
                center,
                start_angle,
                end_angle,
                ..
            } => {
                let s = (end_angle - start_angle).signum();
                ((center.x - q.x) * s, (center.y - q.y) * s)
            }
            _ => return None,
        };
        let (x, y) = (p.x - q.x, p.y - q.y);
        let denominator = 2. * (x * nx + y * ny);
        if denominator.abs() <= 1e-10 * nx.hypot(ny) {
            return None;
        }
        let ratio = (x * x + y * y) / denominator;
        let center = P::new(q.x + ratio * nx, q.y + ratio * ny).ok()?;
        let start_angle = (q.y - center.y).atan2(q.x - center.x);
        let end = (p.y - center.y).atan2(p.x - center.x);
        let sign = ratio.signum();
        let sweep = sign * ((end - start_angle) * sign).rem_euclid(TAU);
        if sweep.abs() < 1e-10 {
            return None;
        }
        Some(G::Arc {
            center,
            radius: distance(q, center),
            start_angle,
            end_angle: start_angle + sweep,
        })
    }

    pub(super) fn tangent_click(&mut self, p: P) {
        if !ferritecad_eval::solver_available() {
            self.message =
                crate::language::tr!(self.lang, "Tangent arcs need a sketch solver.").into();
            return;
        }
        let Some(Pending::Line {
            first,
            sides: Some(sides),
            ..
        }) = self.pending
        else {
            self.begin_tangent();
            return;
        };
        let Some(g) = self.tangent_preview(p) else {
            self.message =
                crate::language::tr!(self.lang, "Pick an arc end away from the tangent line.")
                    .into();
            return;
        };
        let mut next = self.state.clone();
        let c = curve(g, self.construction);
        let id = c.id;
        next.curves.push(c);
        next.constraints
            .push(constraint(R::Tangent(SketchTangency::Ends {
                a: Ref::new(sides.last, S::End),
                b: Ref::new(id, S::Start),
            })));
        if first == p {
            next.constraints.push(constraint(R::Coincident {
                a: Ref::new(id, S::End),
                b: Ref::new(sides.first, S::Start),
            }));
        }
        if self.placed(next, true) && first != p {
            self.pending = Some(Pending::Line {
                first,
                last: p,
                sides: Some(PolylineSides {
                    first: sides.first,
                    last: id,
                }),
            });
        }
    }
}
