// SPDX-License-Identifier: MIT
//! Resolve a cue once, in screen space, and keep the exact operands for the click.
use super::{Camera, Draft, Pending, Point2, Tool, geometry, rules};
use ferritecad_document::{
    Expression, SketchConstraint, SketchConstraintRule as R, SketchGeometry as G,
    SketchPointRef as P, SketchPointSelector as S, SketchSegmentRef as Segment,
    SketchTangency as Touch,
};
use ferritecad_kernel::SketchPlane;
use ferritecad_types::StableEntityId as Id;

#[derive(Clone, Copy, Debug)]
enum Hit {
    Joint(P),
    Middle(Id),
    On(Id),
}

fn segment(id: Id) -> Segment {
    Segment::new(P::new(id, S::Start), P::new(id, S::End))
}

impl Hit {
    fn rule(self, point: P) -> R {
        match self {
            Self::Joint(a) => R::Coincident { a, b: point },
            Self::Middle(line) => R::Midpoint {
                point,
                segment: segment(line),
            },
            Self::On(curve) => R::PointOnCurve { point, curve },
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Direction {
    Horizontal,
    Vertical,
    Parallel(Id),
    Perpendicular(Id),
    Tangent(Id),
}

#[derive(Clone, Copy, Default, Debug)]
struct Cue {
    hit: Option<Hit>,
    direction: Option<Direction>,
    length: Option<f64>,
    continuing: bool,
    disabled: bool,
}

#[derive(Default, Debug)]
pub(super) struct Inference {
    pub disabled: bool,
    pub at: Option<[f64; 2]>,
    first: Option<Hit>,
    second: Option<Hit>,
    cue: Cue,
}

fn delta(a: Point2, b: Point2) -> (f64, f64) {
    (b.x - a.x, b.y - a.y)
}
fn distance(a: Point2, b: Point2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

impl Inference {
    pub fn clear(&mut self) {
        self.at = None;
        self.cue = Cue::default();
    }
    pub fn label(
        &self,
        units: ferritecad_document::SketchUnits,
        lang: ferritecad_ui::Language,
    ) -> String {
        use crate::language::tr;
        let c = self.cue;
        let mut words: Vec<String> = vec![];
        if c.continuing || matches!(c.hit, Some(Hit::Joint(_))) {
            words.push(tr!(lang, "Coincident").into());
        }
        match c.hit {
            Some(Hit::Middle(_)) => words.push(tr!(lang, "Midpoint").into()),
            Some(Hit::On(_)) => words.push(tr!(lang, "Point on curve").into()),
            _ => {}
        }
        if let Some(dir) = c.direction {
            words.push(
                match dir {
                    Direction::Horizontal => tr!(lang, "Horizontal"),
                    Direction::Vertical => tr!(lang, "Vertical"),
                    Direction::Parallel(_) => tr!(lang, "Parallel"),
                    Direction::Perpendicular(_) => tr!(lang, "Perpendicular"),
                    Direction::Tangent(_) => tr!(lang, "Tangent"),
                }
                .into(),
            );
        }
        if let Some(mm) = c.length {
            words.push(units.length(mm));
        }
        words.join(" · ")
    }

    pub fn resolve(
        &mut self,
        d: &Draft,
        camera: &Camera,
        plane: SketchPlane,
        point: Point2,
        grid: bool,
    ) -> Point2 {
        self.cue = Cue::default();
        if self.disabled
            || !ferritecad_eval::solver_available()
            || !matches!(
                d.tool,
                Tool::Line
                    | Tool::Circle
                    | Tool::Point
                    | Tool::ThreePointArc
                    | Tool::CenterArc
                    | Tool::Rectangle
                    | Tool::CenterRectangle
                    | Tool::ThreePointRectangle
            )
        {
            self.cue.disabled = true;
            return point;
        }
        let Some(at) = geometry::screen(camera, plane, point) else {
            return point;
        };
        let pixels = |q| {
            geometry::screen(camera, plane, q)
                .map_or(f64::INFINITY, |[x, y]| (x - at[0]).hypot(y - at[1]))
        };
        let anchor = match d.pending {
            Some(Pending::Line { last, sides, .. }) => {
                self.cue.continuing = sides.is_some();
                Some(last)
            }
            _ => None,
        };
        let mut p = point;
        if matches!(
            d.pending,
            Some(Pending::Circle(_) | Pending::Rectangle(_) | Pending::RectangleEdge { .. })
        ) || (d.tool == Tool::ThreePointArc
            && matches!(
                d.pending,
                Some(Pending::Arc {
                    second: Some(_),
                    ..
                })
            ))
        {
            return p;
        }
        let mut best = if grid { 0.00001 } else { 6. };
        let mut offer = |q, hit| {
            let error = pixels(q);
            if error < best {
                best = error;
                p = q;
                self.cue.hit = Some(hit);
            }
        };
        for c in &d.state.curves {
            for (handle, q) in rules::handles(c) {
                if q == point {
                    offer(q, Hit::Joint(handle));
                }
            }
        }
        for c in &d.state.curves {
            if let G::Line { start, end } = c.geometry {
                offer(
                    Point2 {
                        x: (start.x + end.x) * 0.5,
                        y: (start.y + end.y) * 0.5,
                    },
                    Hit::Middle(c.id),
                );
            }
        }
        if self.cue.hit.is_none() {
            for c in &d.state.curves {
                let q = match c.geometry {
                    G::Line { start, end } => {
                        let (x, y) = delta(start, end);
                        let (u, v) = delta(start, point);
                        let t = (x * u + y * v) / (x * x + y * y);
                        if !(0.0..1.0).contains(&t) {
                            continue;
                        }
                        Point2 {
                            x: start.x + t * x,
                            y: start.y + t * y,
                        }
                    }
                    G::Circle { center, radius } | G::Arc { center, radius, .. } => {
                        let (x, y) = delta(center, point);
                        let angle = y.atan2(x);
                        if let G::Arc {
                            start_angle,
                            end_angle,
                            ..
                        } = c.geometry
                        {
                            let span = end_angle - start_angle;
                            if ((angle - start_angle) * span.signum())
                                .rem_euclid(std::f64::consts::TAU)
                                > span.abs()
                            {
                                continue;
                            }
                        }
                        geometry::polar(center, radius, angle)
                    }
                    _ => continue,
                };
                let error = pixels(q);
                if error < best {
                    best = error;
                    p = q;
                    self.cue.hit = Some(Hit::On(c.id));
                }
            }
        }
        if d.tool == Tool::CenterArc
            && let Some(Pending::Arc {
                first,
                second: Some(second),
            }) = d.pending
            && (distance(first, p) - distance(first, second)).abs() > 1e-7
        {
            // The final pick gives only a direction if it is off the rim.
            self.cue.hit = None;
            return point;
        }
        let Some(a) = anchor else {
            return p;
        };
        let (x, y) = delta(a, p);
        let l = x.hypot(y);
        if l < 1e-8 {
            return p;
        }
        let mut limit = if self.cue.hit.is_some() || grid {
            1e-6
        } else {
            5.
        };
        let mut align = |u: f64, v: f64, dir| {
            let k = (x * u + y * v) / (u * u + v * v);
            let q = Point2 {
                x: a.x + k * u,
                y: a.y + k * v,
            };
            let error = pixels(q);
            let contact = matches!(dir, Direction::Tangent(_)) && !grid && error < 1e-6;
            if (error < limit || contact) && distance(p, q) < l * 0.08 {
                limit = error;
                self.cue.direction = Some(dir);
                return Some(q);
            }
            None
        };
        let mut snapped = align(1., 0., Direction::Horizontal);
        snapped = align(0., 1., Direction::Vertical).or(snapped);
        for c in d.state.curves.iter().rev() {
            match c.geometry {
                G::Line { start, end } => {
                    let (u, v) = delta(start, end);
                    snapped = align(u, v, Direction::Parallel(c.id)).or(snapped);
                    snapped = align(-v, u, Direction::Perpendicular(c.id)).or(snapped);
                }
                G::Circle { center, radius } | G::Arc { center, radius, .. }
                    if (distance(center, a) - radius).abs() < 1e-7
                        && !self.cue.continuing
                        && matches!(self.first, Some(Hit::On(id) | Hit::Joint(P { curve: id, .. })) if c.id == id) =>
                {
                    let (u, v) = delta(center, a);
                    snapped = align(-v, u, Direction::Tangent(c.id)).or(snapped);
                }
                _ => {}
            }
        }
        if self.cue.hit.is_none() && !grid {
            p = snapped.unwrap_or(p);
        }
        if grid
            && self.cue.hit.is_none()
            && let Some(Pending::Line { first, .. }) = d.pending
            && ((p.y == a.y && p.x != first.x) || (p.x == a.x && p.y != first.y))
        {
            // The difference of two grid points carries their rounding error.
            let unit = d.units.length_unit().per_base_unit();
            let steps = (distance(a, p) / unit * 1e9).round() / 1e9;
            self.cue.length = Some(steps * unit);
        }
        p
    }
    pub fn click(&mut self, d: &mut Draft, p: Point2) {
        if !matches!(
            d.tool,
            Tool::Line
                | Tool::Circle
                | Tool::Point
                | Tool::ThreePointArc
                | Tool::CenterArc
                | Tool::Rectangle
                | Tool::CenterRectangle
                | Tool::ThreePointRectangle
        ) || !ferritecad_eval::solver_available()
        {
            d.click(p);
            return;
        }
        if d.pending.is_none() {
            self.first = self.cue.hit;
            self.second = None;
        } else if matches!(d.pending, Some(Pending::Arc { second: None, .. })) {
            self.second = self.cue.hit;
        }
        let (first, second, cue) = (self.first, self.second, self.cue);
        if d.tool != Tool::Point
            && ((d.tool == Tool::ThreePointRectangle
                && matches!(d.pending, Some(Pending::Rectangle(_))))
                || d.pending.is_none()
                || matches!(d.pending, Some(Pending::Arc { second: None, .. })))
        {
            d.click(p);
        } else if d.defer(d.state.curves.len() + 4, d.state.constraints.len() + 5) {
            d.edit_later(move |d| place(d, p, first, second, cue));
        } else {
            place(d, p, first, second, cue);
        }
    }
}

fn place(d: &mut Draft, p: Point2, first: Option<Hit>, second: Option<Hit>, cue: Cue) {
    let before = d.state.curves.len();
    let old = d.state.constraints.len();
    d.click(p);
    let Some(c) = d.state.curves.get(before) else {
        return;
    };
    let id = c.id;
    if cue.disabled {
        // The joints of the drawn chain belong to the tool and stay.
        return;
    }
    let a = P::new(id, S::Start);
    let b = P::new(id, S::End);
    let tangent = matches!(cue.direction, Some(Direction::Tangent(_)));
    if !cue.continuing
        && !tangent
        && let Some(hit) = first
    {
        let selector = match d.tool {
            Tool::Circle | Tool::CenterArc => S::Center,
            Tool::Point => S::At,
            _ => S::Start,
        };
        let at = if d.tool == Tool::CenterRectangle {
            P::new(d.state.curves.last().expect("center").id, S::At)
        } else {
            P::new(id, selector)
        };
        propose(d, hit.rule(at));
    }
    if d.tool == Tool::CenterArc
        && let Some(hit) = second
    {
        propose(d, hit.rule(a));
    }
    let end = match d.tool {
        Tool::ThreePointArc => second,
        Tool::CenterArc | Tool::Line => cue.hit,
        _ => None,
    };
    if let Some(hit) = end {
        propose(d, hit.rule(b));
    }
    if d.tool != Tool::Line {
        return;
    }
    let line = segment(id);
    if let Some(dir) = cue.direction {
        propose(
            d,
            match dir {
                Direction::Horizontal => R::Horizontal { a, b },
                Direction::Vertical => R::Vertical { a, b },
                Direction::Parallel(other) => R::Parallel {
                    a: segment(other),
                    b: line,
                },
                Direction::Perpendicular(other) => R::Perpendicular {
                    a: segment(other),
                    b: line,
                },
                Direction::Tangent(other) => match first {
                    Some(Hit::Joint(endpoint)) => R::Tangent(Touch::Ends { a: endpoint, b: a }),
                    _ => R::Tangent(Touch::Curves {
                        curve_a: other,
                        curve_b: id,
                    }),
                },
            },
        );
    }
    if let (Some(Direction::Tangent(other)), Some(Hit::On(_))) = (cue.direction, first) {
        // Point-on-circle and tangent have dependent derivatives at contact.
        // Keep the contact at the line start with the normal through the centre.
        if d.state.constraints[old..]
            .iter()
            .any(|c| matches!(c.rule, R::Tangent(_)))
        {
            propose(
                d,
                R::Perpendicular {
                    a: Segment::new(P::new(other, S::Center), a),
                    b: line,
                },
            );
        } else {
            propose(
                d,
                R::PointOnCurve {
                    point: a,
                    curve: other,
                },
            );
        }
    }
    if let Some(n) = cue.length
        && let Ok(distance) = Expression::constant(n)
    {
        propose(d, R::Distance { a, b, distance });
    }
}

// Automatic relations may only remove freedom from the picked geometry.
// Refuse a different branch, even if the solver can satisfy it by moving an old curve.
fn propose(d: &mut Draft, rule: R) {
    if let R::Coincident { a, b } = rule
        && rules::coincident_with(&d.state.constraints, a).contains(&b)
    {
        return;
    }
    let n = d.state.constraints.len();
    d.state.constraints.push(SketchConstraint {
        id: Id::new(),
        rule,
    });
    if !refresh(d) {
        d.state.constraints.truncate(n);
    }
}

fn refresh(d: &mut Draft) -> bool {
    let candidate = ferritecad_document::Sketch {
        plane: d.planes[d.plane].id,
        curves: d.state.curves.clone(),
        constraints: d.state.constraints.clone(),
    };
    match d.solve(&candidate) {
        Ok(None) => {
            d.state.report = None;
            true
        }
        Ok(Some((solved, report)))
            if report.redundant().is_empty()
                && candidate
                    .curves
                    .iter()
                    .zip(&solved.curves)
                    .all(|(a, b)| super::prediction::agrees(&a.geometry, &b.geometry)) =>
        {
            d.state.report = Some(report);
            true
        }
        _ => false,
    }
}
