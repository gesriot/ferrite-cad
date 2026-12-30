// SPDX-License-Identifier: MIT
//! Keep the branch drawn at each tangent joint. Only a failed direct solve
//! needs a path from measured dimensions to the requested ones.
use super::{ObjectId, Sketch, SketchSolveReport, Translation, solver};
use ferritecad_types::{CadError, Result};
use solver::{CircularCurve, Constraint as C, PointId, Position, Solution};

// A translation emits positions in order. A solution is free to return
// them in another order, so even the fast path must check the identity.
fn position(points: &[Position], id: PointId) -> Option<Position> {
    points
        .get(usize::try_from(id.0).ok()?)
        .filter(|p| p.point == id)
        .or_else(|| points.iter().find(|p| p.point == id))
        .copied()
}

fn vector(points: &[Position], (a, b): (PointId, PointId)) -> Option<(f64, f64)> {
    let a = position(points, a)?;
    let b = position(points, b)?;
    Some((b.x - a.x, b.y - a.y))
}

impl Translation {
    pub(super) fn check_joints(&self, solution: &Solution) -> Result<()> {
        for &(id, rule) in self.stated.constraints() {
            let C::Joint {
                a,
                b,
                perpendicular,
            } = rule
            else {
                continue;
            };
            // Both vectors point inwards from the joint. An arc contributes
            // a radius instead of its tangent. With one radius rotate once,
            // with two their relative orientation is already the right one.
            // Fixed endpoint order and sweep sign cancel in this comparison.
            let orientation = |points: &[Position]| {
                let (x, y) = vector(points, a)?;
                let (u, v) = vector(points, b)?;
                Some(if perpendicular {
                    x * v - y * u
                } else {
                    x * u + y * v
                })
            };
            let before = orientation(self.stated.points());
            let after = orientation(solution.positions());
            // An initially perpendicular pair of tangents has no preferred branch.
            if let (Some(x), Some(y)) = (before, after)
                && x != 0.
                && (y == 0. || x.is_sign_positive() != y.is_sign_positive())
            {
                return Err(CadError::constraint(format!(
                    "{} would switch between a smooth joint and a cusp",
                    self.name(id)
                )));
            }
        }
        Ok(())
    }

    /// Every attempt uses the same fraction for all dimensions. Halve a
    /// failed step and grow from the last accepted solution. No failed or
    /// partially solved state is ever used as a seed.
    pub(super) fn follow_dimensions(
        &self,
        sketch: &Sketch,
        id: ObjectId,
        cancel: &ferritecad_kernel::CancelToken,
        folded: &dyn Fn(&Sketch) -> bool,
    ) -> Option<(Sketch, SketchSolveReport)> {
        // Bound the cost of an impossible dimension, including a sequence
        // of accepted steps converging on a collapse just short of the goal.
        const ATTEMPTS: usize = 48;
        // A failed solve costs several times a good one, and the person
        // waits for the refusal. No path over 4800 edits of eight drawings
        // needed more than seven failures.
        const FAILURES: usize = 10;
        // For tangent circles the solver chooses internal or external
        // contact from the input centres and radii. A predicted centre
        // paired with an old radius could flip that choice. Reuse the
        // complete last solution in that case, including the centres.
        let predict = !self
            .stated
            .constraints()
            .iter()
            .any(|(_, c)| matches!(c, C::TangentCircles { .. } | C::TangentEllipse { .. }));
        let mut seed = None;
        let mut prior: Option<Solution> = None;
        let mut stride = 1.;
        let mut t = 0.;
        let mut step: f64 = 0.5;
        let mut failures = 0;
        for _ in 0..ATTEMPTS {
            if cancel.is_cancelled() {
                return None;
            }
            step = step.min(1. - t);
            let next = t + step;
            let ratio = if predict { step / stride } else { 0. };
            let trial = self.trial(seed.as_ref(), prior.as_ref(), ratio, next)?;
            // A prediction can itself be singular. Reject that step just
            // like a solution on the wrong side and shorten it.
            let answer = solver::solve(&trial);
            if next == 1. {
                if let Ok(outcome) = answer
                    && let Ok(result) = self.interpret(sketch, id, outcome)
                    && !folded(&result.0)
                {
                    return Some(result);
                }
            } else if let Ok(solver::Outcome::Solved(solution)) = answer
                && self.apply(sketch, &solution).is_ok_and(|s| !folded(&s))
            {
                prior = seed.replace(solution);
                stride = step;
                t = next;
                step *= 2.;
                continue;
            }
            step *= 0.5;
            failures += 1;
            if failures == FAILURES {
                break;
            }
        }
        None
    }

    fn trial(
        &self,
        seed: Option<&Solution>,
        prior: Option<&Solution>,
        ratio: f64,
        t: f64,
    ) -> Option<solver::Sketch> {
        let mut trial = solver::Sketch::new();
        // Extrapolate point motion along the last accepted secant. It is
        // exact for translation. Leave angles and radii at the last valid
        // values so a guess cannot turn an arc over or negate its radius.
        for &p in self.stated.points() {
            let (x, y) = if let Some(s) = seed {
                let q = position(s.positions(), p.point)?;
                let old = match prior {
                    Some(s) => position(s.positions(), p.point)?,
                    None => p,
                };
                (q.x + ratio * (q.x - old.x), q.y + ratio * (q.y - old.y))
            } else {
                (p.x, p.y)
            };
            trial.add_point(p.point, x, y);
        }
        for &arc in self.stated.arcs() {
            trial.add_arc(match seed {
                Some(s) => s.arc(arc.arc)?,
                None => arc,
            });
        }
        for &circle in self.stated.circles() {
            let c = match seed {
                Some(s) => s.circle(circle.circle)?,
                None => circle,
            };
            trial.add_circle(c.circle, c.center, c.radius);
        }
        // Use the exact, unmodified targets on the last step.
        let mut changed = false;
        for &(id, mut rule) in self.stated.constraints() {
            if t < 1. && !self.pins.contains(&id) {
                changed |= interpolate(&self.stated, &mut rule, t)?;
            }
            trial.add_constraint(id, rule);
        }
        (changed || t == 1.).then_some(trial)
    }
}

fn interpolate(s: &solver::Sketch, rule: &mut C, t: f64) -> Option<bool> {
    let radius = |curve| match curve {
        CircularCurve::Circle(id) => s
            .circles()
            .iter()
            .find(|c| c.circle == id)
            .map(|c| c.radius),
        CircularCurve::Arc(id) => s.arcs().iter().find(|c| c.arc == id).map(|c| c.radius),
    };
    let mut changed = false;
    let mut blend = |value: &mut f64, from: f64| {
        changed |= *value != from;
        *value = from + (*value - from) * t;
    };
    match rule {
        C::Distance { a, b, distance } => {
            let (x, y) = vector(s.points(), (*a, *b))?;
            blend(distance, x.hypot(y));
        }
        C::Fixed { point, x, y } => {
            let p = position(s.points(), *point)?;
            blend(x, p.x);
            blend(y, p.y);
        }
        C::PointLineDistance {
            line,
            point,
            signed_distance,
        } => {
            let (x, y) = vector(s.points(), *line)?;
            let (u, v) = vector(s.points(), (line.0, *point))?;
            let length = x.hypot(y);
            if length == 0. {
                return None;
            }
            blend(signed_distance, (x * v - y * u) / length);
        }
        C::RadiusDifference {
            a,
            b,
            signed_distance,
        } => blend(signed_distance, radius(*b)? - radius(*a)?),
        C::ArcRadius { arc, radius: r } => blend(r, radius(CircularCurve::Arc(*arc))?),
        C::Radius { circle, radius: r } => blend(r, radius(CircularCurve::Circle(*circle))?),
        _ => {}
    }
    Some(changed)
}
