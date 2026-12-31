// SPDX-License-Identifier: MIT
//! Reflect in sketch coordinates. The signed distance to the axis
//! distinguishes a joint on the seam from a pair of free reflected ends.
use super::{Joints, geometry::Path};
use crate::{
    Point2, Sketch, SketchConstraint, SketchConstraintRule as Rule, SketchCurve,
    SketchGeometry as G, SketchPointRef as P, SketchPointSelector as At,
    SketchSegmentRef as Segment, SketchTangency, SplinePoint,
};
use ferritecad_types::{CadError, Result, StableEntityId as Id};
use std::collections::{BTreeMap, BTreeSet};

fn reflect(line: Path, p: Point2) -> Point2 {
    let d = 2. * line.left(0., p);
    let u = line.tangent(0.);
    Point2 {
        x: p.x + d * u.y,
        y: p.y - d * u.x,
    }
}

impl G {
    /// Reflect sketch points about this line for a pointer preview.
    pub fn reflection(&self, eps: f64) -> Option<impl Fn(Point2) -> Point2> {
        if !matches!(self, G::Line { .. }) {
            return None;
        }
        let line = Path::new(self, eps)?;
        Some(move |p| reflect(line, p))
    }
}

struct Reflection {
    axis: Segment,
    line: Path,
    eps: f64,
    rules: Vec<Rule>,
    guides: Vec<SketchCurve>,
    seam: Vec<P>,
}

fn curve(geometry: G, construction: bool) -> SketchCurve {
    SketchCurve {
        id: Id::new(),
        geometry,
        projection: None,
        construction,
    }
}

impl Reflection {
    fn new(drawing: &Sketch, axis: Id, eps: f64) -> Result<Self> {
        let line = drawing
            .curves
            .iter()
            .find(|c| c.id == axis && matches!(c.geometry, G::Line { .. }))
            .and_then(|c| Path::new(&c.geometry, eps))
            .ok_or_else(|| CadError::input("choose a nonzero line as the mirror axis"))?;
        Ok(Self {
            axis: Segment::new(P::new(axis, At::Start), P::new(axis, At::End)),
            line,
            eps,
            rules: Vec::new(),
            guides: Vec::new(),
            seam: Vec::new(),
        })
    }

    fn on_axis(&self, p: Point2) -> bool {
        self.line.left(0., p).abs() <= self.eps
    }
    fn reflect(&self, p: Point2) -> Point2 {
        reflect(self.line, p)
    }

    fn guide(&mut self, p: Point2) -> P {
        let c = curve(G::Point { at: p }, true);
        let point = P::new(c.id, At::At);
        self.guides.push(c);
        point
    }

    fn link(&mut self, a: P, b: P) {
        self.rules.push(Rule::Symmetric {
            a,
            b,
            axis: self.axis,
        });
    }

    fn end(&mut self, a: P, b: P, at: Point2) {
        if self.on_axis(at) {
            self.seam.push(a);
            self.rules.push(Rule::Coincident { a, b });
        } else {
            self.link(a, b);
        }
    }

    fn copy(&mut self, source: &SketchCurve, id: Id, clamps: &BTreeMap<P, P>) -> Result<G> {
        let pair = |at| (P::new(source.id, at), P::new(id, at));
        Ok(match &source.geometry {
            G::Bezier { .. } => {
                return Err(CadError::input("Mirror cannot constrain Bezier handles."));
            }
            G::Text { .. } => return Err(CadError::input("Mirror does not accept sketch text.")),
            G::Point { at } => {
                let (a, b) = pair(At::At);
                self.link(a, b);
                G::Point {
                    at: self.reflect(*at),
                }
            }
            &G::Line { start, end } => {
                for (at, p) in [(At::Start, start), (At::End, end)] {
                    let (a, b) = pair(at);
                    self.end(a, b, p);
                }
                G::Line {
                    start: self.reflect(start),
                    end: self.reflect(end),
                }
            }
            &G::Ellipse {
                center,
                semi_a,
                semi_b,
                angle,
                trim,
            } => {
                for (from, to) in [
                    (At::Center, At::Center),
                    (At::AxisA, At::AxisA),
                    (At::AxisB, At::OppositeB),
                ] {
                    self.end(
                        P::new(source.id, from),
                        P::new(id, to),
                        source.geometry.ellipse_point(from).expect("axis point"),
                    );
                }
                if trim.is_some() {
                    for at in [At::Start, At::End] {
                        let (a, b) = pair(at);
                        self.end(a, b, source.geometry.ellipse_point(at).expect("arc end"));
                    }
                }
                let d = self.line.tangent(0.);
                G::Ellipse {
                    center: self.reflect(center),
                    semi_a,
                    semi_b,
                    angle: 2. * d.y.atan2(d.x) - angle,
                    trim: trim.map(|[a, b]| [-a, -b]),
                }
            }
            &G::Circle { center, radius } => {
                let (a, b) = pair(At::Center);
                self.link(a, b);
                // A circle stores no point at its radius. Fix the direction
                // of one radial handle, then reflect that handle too.
                let dx = if self.line.left(0., center) * self.line.tangent(0.).y > 0. {
                    -radius
                } else {
                    radius
                };
                let rim = Point2 {
                    x: center.x + dx,
                    y: center.y,
                };
                let p = self.guide(rim);
                let q = self.guide(self.reflect(rim));
                self.rules.push(Rule::Horizontal { a, b: p });
                self.rules.push(Rule::PointOnCurve {
                    point: p,
                    curve: source.id,
                });
                self.link(p, q);
                self.rules.push(Rule::PointOnCurve {
                    point: q,
                    curve: id,
                });
                G::Circle {
                    center: self.reflect(center),
                    radius,
                }
            }
            &G::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => {
                let path = Path::new(&source.geometry, self.eps)
                    .ok_or_else(|| CadError::input("cannot mirror a degenerate arc"))?;
                for (at, p) in [
                    (At::Start, path.point(0.)),
                    (At::End, path.point(path.length)),
                ] {
                    let (a, b) = pair(at);
                    self.end(a, b, p);
                }
                // Five independent coordinates. The two reflected ends
                // already put the centre on the chord bisector. One radial
                // direction intersects that bisector even for a semicircle.
                let (a, b) = pair(At::Center);
                let target = self.reflect(center);
                let witness = if self.on_axis(center) {
                    self.seam.push(a);
                    a
                } else {
                    let p = self.guide(target);
                    self.link(a, p);
                    p
                };
                let start = P::new(id, At::Start);
                self.rules.push(Rule::Parallel {
                    a: Segment::new(start, witness),
                    b: Segment::new(start, b),
                });
                let d = self.line.tangent(0.);
                let angle = 2. * d.y.atan2(d.x) - start_angle;
                G::Arc {
                    center: target,
                    radius,
                    start_angle: angle,
                    end_angle: angle - (end_angle - start_angle),
                }
            }
            G::Spline { points, closed } => {
                let points = points
                    .iter()
                    .map(|p| {
                        let point = SplinePoint {
                            id: Id::new(),
                            at: self.reflect(p.at),
                        };
                        let a = P::new(source.id, At::SplinePoint(p.id));
                        let b = P::new(id, At::SplinePoint(point.id));
                        if let Some(&neighbour) = clamps.get(&a) {
                            self.rules.push(Rule::Tangent(SketchTangency::SplineEnd {
                                spline: b,
                                neighbour,
                            }));
                        } else {
                            self.end(a, b, p.at);
                        }
                        point
                    })
                    .collect();
                G::Spline {
                    points,
                    closed: *closed,
                }
            }
        })
    }
}

fn constraint(rule: Rule) -> SketchConstraint {
    SketchConstraint {
        id: Id::new(),
        rule,
    }
}

pub(super) fn append(
    edited: &mut Sketch,
    drawing: &Sketch,
    selection: &[Id],
    axis: Id,
    eps: f64,
    degrees_before: Option<usize>,
    solve: &mut impl FnMut(&Sketch) -> Result<Option<(Sketch, usize)>>,
) -> Result<()> {
    let mut mirror = Reflection::new(drawing, axis, eps)?;
    let selected: BTreeSet<_> = selection.iter().copied().collect();
    if selected.len() != selection.len() || selected.contains(&axis) {
        return Err(CadError::input(
            "pick each curve once and leave the mirror axis out of the selection",
        ));
    }
    let mut copies = BTreeMap::new();
    let mut seams = Vec::new();
    for &id in selection {
        let source = drawing
            .curves
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| CadError::input("choose curves in this drawing"))?;
        match source.geometry {
            G::Point { at } if mirror.on_axis(at) => seams.push(P::new(id, At::At)),
            G::Line { start, end } if mirror.on_axis(start) && mirror.on_axis(end) => {
                seams.extend([P::new(id, At::Start), P::new(id, At::End)])
            }
            G::Circle { center, .. } if mirror.on_axis(center) => {
                seams.push(P::new(id, At::Center))
            }
            _ => {
                copies.insert(id, Id::new());
            }
        }
    }
    if copies.is_empty() {
        return Err(CadError::input(
            "the selected geometry already lies on or across the mirror axis",
        ));
    }
    // A clamped spline needs its neighbour's reflected tangent. When the
    // neighbour was not selected, use a construction copy as a guide.
    let mut clamps = BTreeMap::new();
    for c in &drawing.constraints {
        if let Rule::Tangent(SketchTangency::SplineEnd { spline, neighbour }) = c.rule
            && selected.contains(&spline.curve)
        {
            let id = if neighbour.curve == axis
                || (selected.contains(&neighbour.curve) && !copies.contains_key(&neighbour.curve))
            {
                neighbour.curve
            } else {
                *copies.entry(neighbour.curve).or_insert_with(Id::new)
            };
            clamps.insert(spline, P::new(id, neighbour.at));
        }
    }
    for source in &drawing.curves {
        if let Some(&id) = copies.get(&source.id) {
            let geometry = mirror.copy(source, id, &clamps)?;
            edited.curves.push(SketchCurve {
                id,
                geometry,
                projection: None,
                construction: source.construction || !selected.contains(&source.id),
            });
        }
    }
    let Some(mut free) = degrees_before else {
        return Ok(());
    };
    mirror.seam.extend(seams);
    // A point may already be pinned to the axis indirectly. Only keep a
    // seam equation if it actually removes a degree of freedom.
    let mut joints = Joints::default();
    for c in &drawing.constraints {
        if let Rule::Coincident { a, b } | Rule::Tangent(SketchTangency::Ends { a, b }) = c.rule {
            joints.join(a, b);
        }
    }
    let mut seen = BTreeSet::from([joints.group(mirror.axis.from), joints.group(mirror.axis.to)]);
    let mut trial =
        (!drawing.constraints.is_empty() && !mirror.seam.is_empty()).then(|| drawing.clone());
    for point in mirror.seam {
        if !seen.insert(joints.group(point)) {
            continue;
        }
        let rule = constraint(Rule::PointOnCurve { point, curve: axis });
        if let Some(trial) = trial.as_mut() {
            trial.constraints.push(rule.clone());
            let after = super::solved_drawing(trial, solve(trial)?)?.1;
            if after >= free {
                trial.constraints.pop();
                continue;
            }
            free = after;
        }
        edited.constraints.push(rule);
    }
    edited.curves.extend(mirror.guides);
    edited
        .constraints
        .extend(mirror.rules.into_iter().map(constraint));
    Ok(())
}
