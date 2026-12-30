// SPDX-License-Identifier: MIT
//! A sketch checked and laid out for the native solver, and the table that
//! brings the caller's identifiers back.
//!
//! Everything the public boundary refuses is refused here, which is before any
//! FFI call is made: a sketch that names a point it does not contain, that
//! uses one identifier twice, that carries a coordinate or a dimension which
//! is not a number, or that is given a starting state of the wrong shape.
//! Sending any of those across a C boundary and hoping the other side notices
//! would make the check a property of planegcs rather than of this contract.
//!
//! The other half of this file is the identifier table. planegcs is told about
//! constraints by position and blames them by tag; the caller knows neither.
//! `caller_ids` is the only route between the two, and it is a lookup rather
//! than arithmetic on purpose — an identifier that happened to equal its own
//! position would otherwise hide every mistake in this direction.

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    Arc, ArcId, Circle, CircleId, CircularCurve, Constraint, ConstraintId, NotFinite, PointId,
    Position, Sketch, SolverError,
};

pub(crate) struct Prepared {
    /// Points in storage order; the native parameter block is two doubles per
    /// entry, in this order.
    point_ids: Vec<PointId>,
    index_of: BTreeMap<PointId, usize>,
    /// Circles in storage order; the native radius block is one double per
    /// entry, in this order, and sits after the point block.
    circles: Vec<Circle>,
    pub(crate) arcs: Vec<Arc>,
    arc_index_of: BTreeMap<ArcId, usize>,
    circle_index_of: BTreeMap<CircleId, usize>,
    /// Two values per point, x then y.
    pub(crate) state: Vec<f64>,
    /// Constraints in storage order, as the caller stated them.
    pub(crate) constraints: Vec<Constraint>,
    /// The caller's identifier for each stored constraint, by storage
    /// position. Shorter than `constraints` when a gesture has appended a pin
    /// of its own, which is not the caller's and has no identifier.
    caller_ids: Vec<ConstraintId>,
}

/// A `Debug` that cannot leak the native layout.
///
/// Written out rather than derived because the derived one would print the
/// parameter block and the storage order, and something printed is something
/// somebody will read a meaning into. What is true of this type from outside
/// is how big the sketch is.
impl std::fmt::Debug for Prepared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prepared")
            .field("points", &self.point_ids.len())
            .field("circles", &self.circles.len())
            .field("constraints", &self.constraints.len())
            .finish()
    }
}

impl Prepared {
    /// Checks a sketch and lays it out, optionally from a supplied state.
    pub(crate) fn new(sketch: &Sketch, start: Option<&[Position]>) -> Result<Self, SolverError> {
        let mut index_of = BTreeMap::new();
        let mut point_ids = Vec::with_capacity(sketch.points().len());
        for (index, position) in sketch.points().iter().enumerate() {
            if index_of.insert(position.point, index).is_some() {
                return Err(SolverError::DuplicatePoint(position.point));
            }
            point_ids.push(position.point);
        }

        let mut state = vec![0.0; point_ids.len() * 2];
        let positions = match start {
            None => sketch.points(),
            Some(given) => {
                if given.len() != point_ids.len() {
                    return Err(SolverError::StateSize {
                        expected: point_ids.len(),
                        actual: given.len(),
                    });
                }
                given
            }
        };
        // Written by identity rather than by position, so a state given in a
        // different order still lands on the right point, and one that names a
        // point twice is caught by the seen-set rather than by silently
        // overwriting the first.
        let mut seen = BTreeSet::new();
        for position in positions {
            let Some(&index) = index_of.get(&position.point) else {
                return Err(SolverError::UnknownPointInState(position.point));
            };
            if !seen.insert(position.point) {
                return Err(SolverError::DuplicatePoint(position.point));
            }
            if !position.x.is_finite() || !position.y.is_finite() {
                return Err(NotFinite::PointCoordinate(position.point).into());
            }
            state[index * 2] = position.x;
            state[index * 2 + 1] = position.y;
        }

        // Circles after the points, because a circle names a centre and the
        // centre has to exist before it can be named. A circle whose centre is
        // not a point of this sketch is refused here rather than range-checked
        // by the shim: the shim can say the index is out of range, but only
        // this side knows which circle the caller called it.
        let mut circles = Vec::with_capacity(sketch.circles().len());
        let mut circle_index_of = BTreeMap::new();
        for circle in sketch.circles() {
            if circle_index_of
                .insert(circle.circle, circles.len())
                .is_some()
            {
                return Err(SolverError::DuplicateCircle(circle.circle));
            }
            if !index_of.contains_key(&circle.center) {
                return Err(SolverError::UnknownCenter {
                    circle: circle.circle,
                    point: circle.center,
                });
            }
            // A radius is a length. Zero and negative are not small circles,
            // they are not circles, and planegcs would take either as a
            // starting guess and wander from it.
            if !circle.radius.is_finite() || circle.radius <= 0.0 {
                return Err(NotFinite::CircleRadius(circle.circle).into());
            }
            circles.push(*circle);
        }

        let mut arc_index_of = BTreeMap::new();
        for (index, a) in sketch.arcs().iter().enumerate() {
            let arc = a.arc;
            if arc_index_of.insert(arc, index).is_some() {
                return Err(SolverError::DuplicateArc(arc));
            }
            for point in [a.center, a.start, a.end] {
                if !index_of.contains_key(&point) {
                    return Err(SolverError::UnknownArcPoint { arc, point });
                }
            }
            if !a.radius.is_finite()
                || a.radius <= 0.0
                || !a.start_angle.is_finite()
                || !a.end_angle.is_finite()
            {
                return Err(NotFinite::ArcParameters(arc).into());
            }
        }

        let mut caller_ids = Vec::with_capacity(sketch.constraints().len());
        let mut constraints = Vec::with_capacity(sketch.constraints().len());
        let mut named = BTreeSet::new();
        for &(id, constraint) in sketch.constraints() {
            if !named.insert(id) {
                return Err(SolverError::DuplicateConstraint(id));
            }
            for point in constraint.points() {
                if !index_of.contains_key(&point) {
                    return Err(SolverError::UnknownPoint {
                        constraint: id,
                        point,
                    });
                }
            }
            for curve in constraint.circular_curves() {
                match curve {
                    CircularCurve::Circle(circle) if !circle_index_of.contains_key(&circle) => {
                        return Err(SolverError::UnknownCircle {
                            constraint: id,
                            circle,
                        });
                    }
                    CircularCurve::Arc(arc) if !arc_index_of.contains_key(&arc) => {
                        return Err(SolverError::UnknownArc {
                            constraint: id,
                            arc,
                        });
                    }
                    _ => {}
                }
            }
            if constraint.parameters().iter().any(|v| !v.is_finite()) {
                return Err(NotFinite::ConstraintParameter(id).into());
            }
            if let Constraint::RadiusDifference {
                signed_distance: 0.,
                ..
            }
            | Constraint::PointLineDistance {
                signed_distance: 0.,
                ..
            } = constraint
            {
                return Err(NotFinite::ConstraintParameter(id).into());
            }
            // A radius constraint asking for nothing or for less than nothing
            // is refused here rather than handed over: planegcs would accept
            // the equation and solve towards a circle that cannot exist.
            if let Constraint::Radius { radius, .. } | Constraint::ArcRadius { radius, .. } =
                constraint
                && radius <= 0.0
            {
                return Err(NotFinite::ConstraintParameter(id).into());
            }
            // A directed angle is canonical in (-pi, pi]: refused outside, not
            // wrapped.
            if let Constraint::DirectedAngle { angle, .. } = constraint
                && (angle <= -std::f64::consts::PI || angle > std::f64::consts::PI)
            {
                return Err(SolverError::AngleOutOfRange(id));
            }
            // These directions must exist before the solver takes a gradient.
            let directions = match constraint {
                Constraint::DirectedAngle { a, b, .. }
                | Constraint::Collinear { a, b }
                | Constraint::Joint { a, b, .. } => [Some(a), Some(b)],
                Constraint::PointOnLine { line, .. }
                | Constraint::PointLineDistance { line, .. }
                | Constraint::TangentEllipse { line, .. }
                | Constraint::TangentLine { line, .. }
                | Constraint::Symmetric { axis: line, .. }
                | Constraint::Midpoint { segment: line, .. } => [Some(line), None],
                _ => [None, None],
            };
            for direction in directions.into_iter().flatten() {
                let length = |(from, to): (PointId, PointId)| {
                    let slot = |point: PointId| {
                        *index_of
                            .get(&point)
                            .expect("every point of this constraint was checked above")
                            * 2
                    };
                    let (from, to) = (slot(from), slot(to));
                    (state[to] - state[from]).hypot(state[to + 1] - state[from + 1])
                };
                if length(direction) <= crate::MIN_ANGLE_VECTOR {
                    return Err(SolverError::DegenerateVector(id));
                }
            }
            caller_ids.push(id);
            constraints.push(constraint);
        }

        Ok(Self {
            point_ids,
            index_of,
            circles,
            circle_index_of,
            arcs: sketch.arcs().to_vec(),
            arc_index_of,
            state,
            constraints,
            caller_ids,
        })
    }

    pub(crate) fn points(&self) -> usize {
        self.point_ids.len()
    }

    pub(crate) fn arc_slot(&self, arc: ArcId) -> usize {
        self.arc_index_of[&arc]
    }

    pub(crate) fn circle_count(&self) -> usize {
        self.circles.len()
    }

    /// The circles in storage order, as the caller stated them.
    pub(crate) fn circles(&self) -> &[Circle] {
        &self.circles
    }

    /// Where a circle's radius sits in the native radius block.
    pub(crate) fn circle_slot(&self, circle: CircleId) -> usize {
        self.circle_index_of
            .get(&circle)
            .copied()
            .expect("every stored constraint names a circle this table contains")
    }

    /// The circles, as the caller named them, at the radii in `radii`.
    pub(crate) fn solved_circles(&self, radii: &[f64]) -> Vec<Circle> {
        self.circles
            .iter()
            .enumerate()
            .map(|(index, circle)| Circle::new(circle.circle, circle.center, radii[index]))
            .collect()
    }

    /// Where a point's x sits in the parameter block. Its y is the next slot.
    pub(crate) fn slot_of(&self, point: PointId) -> usize {
        // Every point named by a stored constraint was checked to exist when
        // this was built, and nothing adds constraints afterwards except
        // `pin`, which names a point it was given from this same table.
        self.index_of
            .get(&point)
            .copied()
            .expect("every stored constraint names a point this table contains")
            * 2
    }

    /// The rules of the drawing, excluding the optional final gesture target.
    pub(crate) fn caller_constraints(&self) -> &[Constraint] {
        &self.constraints[..self.caller_ids.len()]
    }

    /// The caller's identifier for a stored constraint, if it has one.
    ///
    /// A gesture's own pin is stored past the end of `caller_ids` and answers
    /// `None`: it is this crate's constraint, not the caller's, and naming it
    /// in a diagnosis would invent an identifier the caller never issued.
    pub(crate) fn caller_id(&self, stored: usize) -> Result<Option<ConstraintId>, SolverError> {
        if let Some(id) = self.caller_ids.get(stored).copied() {
            return Ok(Some(id));
        }
        if stored < self.constraints.len() {
            // A gesture's pin is a real stored constraint but has no caller
            // identity. It is the only answer that may be omitted.
            return Ok(None);
        }
        // A replaceable library returning a tag outside the system it was
        // given is not a diagnosis with one less fact. Treat it as a broken
        // native answer rather than silently losing the blamed constraint.
        Err(crate::NativeFailure::CouldNotDiagnose.into())
    }

    /// Appends a pin holding `point` where the state currently has it, and
    /// answers where it was stored.
    ///
    /// What a drag is: one more constraint in the system, whose target moves.
    pub(crate) fn pin(&mut self, point: PointId) -> Result<usize, SolverError> {
        let Some(&index) = self.index_of.get(&point) else {
            return Err(SolverError::UnknownPointInState(point));
        };
        self.constraints.push(Constraint::Fixed {
            point,
            x: self.state[index * 2],
            y: self.state[index * 2 + 1],
        });
        Ok(self.constraints.len() - 1)
    }

    /// Moves a stored pin's target, so the copy a result is judged against
    /// says the same thing as the native system does.
    pub(crate) fn move_pin(&mut self, stored: usize, x: f64, y: f64) {
        if let Some(Constraint::Fixed {
            x: target_x,
            y: target_y,
            ..
        }) = self.constraints.get_mut(stored)
        {
            *target_x = x;
            *target_y = y;
        }
    }

    /// The state, as positions in the caller's own terms.
    pub(crate) fn positions(&self, state: &[f64]) -> Vec<Position> {
        self.point_ids
            .iter()
            .enumerate()
            .map(|(index, &point)| Position::new(point, state[index * 2], state[index * 2 + 1]))
            .collect()
    }
}
