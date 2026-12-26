// SPDX-License-Identifier: MIT
//! Both paths run outwards from the virtual sharp vertex. A cut changes
//! only the near end, even across the angular seam of an arc.
use super::{
    geometry::{Path, distance},
    transfer,
};
use crate::{
    EditChange, Expression, Point2, Sketch, SketchConstraint, SketchConstraintRule as Rule,
    SketchCurve, SketchGeometry as G, SketchPointRef as Point, SketchPointSelector as At,
    SketchTangency, SketchUnits,
};
use ferritecad_types::{CadError, Result, StableEntityId as Id};
use std::f64::consts::TAU;

struct Join {
    ends: [Point; 2],
    paths: [Path; 2],
    side: f64,
    construction: bool,
}

struct Cut {
    travel: [f64; 2],
    bridge: G,
}

fn cross(u: Point2, v: Point2) -> f64 {
    u.x * v.y - u.y * v.x
}

impl Join {
    fn new(curves: &[SketchCurve], a: Point, b: Point, eps: f64) -> Result<Self> {
        let outgoing = |p: Point| {
            let curve = curves
                .iter()
                .find(|c| c.id == p.curve)
                .ok_or_else(|| CadError::input("choose two ends in this drawing"))?;
            if curve.projection.is_some() {
                return Err(CadError::input(
                    "Detach the projection before shortening it",
                ));
            }
            let invalid = || CadError::input("choose a start or end of a line or arc");
            let path = Path::new(&curve.geometry, eps)
                .filter(|p| !p.closed)
                .ok_or_else(invalid)?;
            Ok((
                match p.at {
                    At::Start => path,
                    At::End => path.reversed(),
                    _ => return Err(invalid()),
                },
                curve.construction,
            ))
        };
        let (u, left) = outgoing(a)?;
        let (v, right) = outgoing(b)?;
        if a.curve == b.curve || distance(u.point(0.), v.point(0.)) > eps {
            return Err(CadError::input(
                "choose two different curves meeting at their ends",
            ));
        }
        let turn = cross(u.tangent(0.), v.tangent(0.));
        if turn.abs() < 1e-12 {
            return Err(CadError::input(
                "choose a corner, not a smooth or overlapping joint",
            ));
        }
        Ok(Self {
            ends: [a, b],
            paths: [u, v],
            side: turn.signum(),
            construction: left || right,
        })
    }

    // Follow the intersection continuous from the vertex at radius zero.
    // The other root has the opposite orientation, even if both contacts
    // happen to be on the finite arcs.
    fn fillet(&self, r: f64, eps: f64) -> Option<Cut> {
        let [u, v] = self.paths;
        let s = self.side;
        let a = u.shifted(s * r, 0.)?;
        let b = v.shifted(-s * r, 0.)?;
        for center in a.intersections(b, 0.) {
            let ta = a.projection(center);
            let tb = b.projection(center);
            let x = ta / a.length * u.length;
            let y = tb / b.length * v.length;
            if !(x >= 0.
                && y >= 0.
                && u.length - x > eps
                && v.length - y > eps
                && cross(a.tangent(ta), b.tangent(tb)) * s > 0.)
            {
                continue;
            }
            let angle = |p: Point2| (p.y - center.y).atan2(p.x - center.x);
            let start_angle = angle(u.point(x));
            let sweep = -s * ((start_angle - angle(v.point(y))) * s).rem_euclid(TAU);
            return Some(Cut {
                travel: [x, y],
                bridge: G::Arc {
                    center,
                    radius: r,
                    start_angle,
                    end_angle: start_angle + sweep,
                },
            });
        }
        None
    }

    fn round(&self, r: f64, eps: f64, units: SketchUnits) -> Result<Cut> {
        if !r.is_finite() || r <= eps {
            return Err(CadError::input(
                "enter a positive radius above sketch tolerance",
            ));
        }
        if let Some(cut) = self.fillet(r, eps) {
            if Path::new(&cut.bridge, eps).is_none() || cut.travel.iter().any(|&t| t <= eps) {
                return Err(CadError::input(
                    "radius makes a detail smaller than sketch tolerance",
                ));
            }
            return Ok(cut);
        }
        // Only a refusal needs the limiting radius. At the limit an end
        // disappears, a support collapses or the two roots coalesce.
        let mut lo = 0.;
        let mut hi = r;
        while hi > 1. && self.fillet(hi * 0.5, 0.).is_none() {
            hi *= 0.5;
        }
        for _ in 0..60 {
            let mid = lo + (hi - lo) * 0.5;
            if self.fillet(mid, 0.).is_some() {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Err(CadError::input(format!(
            "Radius too large. Use less than {} and leave both sides above sketch tolerance.",
            units.length(hi)
        )))
    }

    fn bevel(&self, distances: [f64; 2], eps: f64) -> Result<Cut> {
        let mut travel = distances;
        for (t, path) in travel.iter_mut().zip(self.paths) {
            if let Some(turn) = path.period() {
                let diameter = turn / std::f64::consts::PI;
                *t = diameter * (*t / diameter).asin();
            }
            if !(*t > eps && path.length - *t > eps) {
                return Err(CadError::input(
                    "enter positive chamfer distances that leave both sides intact",
                ));
            }
        }
        let start = self.paths[0].point(travel[0]);
        let end = self.paths[1].point(travel[1]);
        if distance(start, end) <= eps {
            return Err(CadError::input("the chamfer would have zero length"));
        }
        Ok(Cut {
            travel,
            bridge: G::Line { start, end },
        })
    }
}

fn plan(
    change: &EditChange,
    curves: &[SketchCurve],
    eps: f64,
    units: SketchUnits,
) -> Result<(Join, Cut)> {
    match *change {
        EditChange::FilletCorner { a, b, radius, .. } => {
            let join = Join::new(curves, a, b, eps)?;
            let cut = join.round(radius, eps, units)?;
            Ok((join, cut))
        }
        EditChange::ChamferCorner {
            a,
            b,
            distance,
            second,
            ..
        } => {
            let join = Join::new(curves, a, b, eps)?;
            let cut = join.bevel([distance, second.unwrap_or(distance)], eps)?;
            Ok((join, cut))
        }
        _ => Err(CadError::input("choose Fillet or Chamfer")),
    }
}

impl EditChange {
    /// The new corner on a solved drawing, without building rules or solving.
    pub fn corner_preview(
        &self,
        curves: &[SketchCurve],
        eps: f64,
        units: SketchUnits,
    ) -> Result<G> {
        Ok(plan(self, curves, eps, units)?.1.bridge)
    }
}

pub(super) fn apply(
    change: &EditChange,
    edited: &mut Sketch,
    drawing: &mut Sketch,
    written: &mut Vec<Id>,
    eps: f64,
    units: SketchUnits,
    constrain: bool,
) -> Result<Vec<Id>> {
    let (join, cut) = plan(change, &drawing.curves, eps, units)?;
    // A smooth joint to a third curve cannot move to the corner point, which
    // has no direction. Dropping it silently would free that curve.
    if edited.constraints.iter().any(|c| match c.rule {
        Rule::Tangent(SketchTangency::Ends { a, b }) => {
            join.ends.contains(&a) || join.ends.contains(&b)
        }
        Rule::Tangent(SketchTangency::SplineEnd { neighbour, .. }) => {
            join.ends.contains(&neighbour)
        }
        _ => false,
    }) {
        return Err(CadError::input(
            "another curve is tangent to a side at this corner. Replace that Tangent with Coincident first",
        ));
    }
    for ((p, path), t) in join.ends.into_iter().zip(join.paths).zip(cut.travel) {
        let i = drawing
            .curves
            .iter()
            .position(|c| c.id == p.curve)
            .expect("checked end");
        let geometry = if p.at == At::Start {
            path.piece(t, path.length)
        } else {
            path.reversed().piece(0., path.length - t)
        };
        edited.curves[i].geometry = geometry.clone();
        drawing.curves[i].geometry = geometry;
        written.push(p.curve);
    }
    let mut append = |geometry, construction| {
        let id = Id::new();
        let curve = SketchCurve {
            id,
            geometry,
            construction,
            projection: None,
        };
        edited.curves.push(curve.clone());
        drawing.curves.push(curve);
        written.push(id);
        id
    };
    let bridge = append(cut.bridge, join.construction);
    if !constrain {
        return Ok(vec![]);
    }
    let vertex = Point::new(
        append(
            G::Point {
                at: join.paths[0].point(0.),
            },
            true,
        ),
        At::At,
    );
    let mut removed = Vec::new();
    // Build the joint graph away from the cut first. If both ends were
    // tied to a third curve, only one link to that curve survives.
    let mut joints = super::Joints::default();
    for c in &edited.constraints {
        if let Rule::Coincident { a, b } | Rule::Tangent(SketchTangency::Ends { a, b }) = c.rule
            && !join.ends.contains(&a)
            && !join.ends.contains(&b)
        {
            joints.join(a, b);
        }
    }
    let mut supports = std::collections::BTreeSet::new();
    edited.constraints.retain_mut(|c| {
        transfer::map_points(&mut c.rule, |p| {
            if join.ends.contains(p) {
                *p = vertex;
            }
            Some(())
        });
        let redundant = match c.rule {
            Rule::Coincident { a, b } if a == vertex || b == vertex => !joints.join(a, b),
            Rule::Horizontal { a, b } | Rule::Vertical { a, b } => a == vertex && b == vertex,
            Rule::PointOnCurve { point, curve } if point == vertex => !supports.insert(curve),
            _ => false,
        };
        if redundant {
            removed.push(c.id);
            return false;
        }
        true
    });
    let mut add = |rule| {
        edited.constraints.push(SketchConstraint {
            id: Id::new(),
            rule,
        })
    };
    for (a, at) in join.ends.into_iter().zip([At::Start, At::End]) {
        let b = Point::new(bridge, at);
        if !supports.contains(&a.curve) {
            add(Rule::PointOnCurve {
                point: vertex,
                curve: a.curve,
            });
        }
        match change {
            EditChange::FilletCorner { .. } => add(Rule::Tangent(SketchTangency::Ends { a, b })),
            EditChange::ChamferCorner {
                distance, second, ..
            } => {
                let n = if at == At::Start {
                    *distance
                } else {
                    second.unwrap_or(*distance)
                };
                add(Rule::Coincident { a, b });
                add(Rule::Distance {
                    a: vertex,
                    b: a,
                    distance: Expression::constant(n)?,
                });
            }
            _ => unreachable!("checked corner"),
        }
    }
    if let EditChange::FilletCorner {
        radius, parameter, ..
    } = change
    {
        let radius = match parameter {
            Some(name) => Expression::new(name, *radius)?,
            None => Expression::constant(*radius)?,
        };
        add(Rule::Radius {
            curve: bridge,
            radius,
        });
    }
    Ok(removed)
}
