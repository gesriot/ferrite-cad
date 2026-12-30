// SPDX-License-Identifier: MIT
//! What a caller says to the sketch solver, and what it hears back.
//!
//! Everything here is stated in the caller's own terms. A point is whichever
//! point the caller called it; a constraint is whichever constraint the caller
//! numbered. planegcs has its own numbering for both — a parameter block, and
//! an integer tag per equation group — and neither ever reaches this file. A
//! diagnosis that named a native tag would be asking the person who drew the
//! sketch to know how the solver stored it.

/// A point in the sketch plane, named by whoever owns the sketch.
///
/// The value is the caller's and is never re-issued, re-based or compacted.
/// Sparse and non-sequential identifiers are ordinary: a sketch that has had
/// points deleted from it has exactly that shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PointId(pub u64);

/// One constraint, named by whoever owns the sketch.
///
/// The same promise as [`PointId`], and the one that matters most: this is
/// what a conflict is reported in. planegcs blames its own tags, the solver
/// maps them back here, and a caller never learns that tags existed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConstraintId(pub u64);

/// A circle of the sketch, named by whoever owns the sketch.
///
/// The same promise as [`PointId`], and kept in its own numbering rather than
/// borrowed from the points: a circle is not a point, and a caller that had to
/// know which point identifier stood for which circle would be keeping the
/// solver's bookkeeping on its behalf.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CircleId(pub u64);

/// An arc named independently of points and circles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ArcId(pub u64);

/// A circular arc with continuous angles in radians. Its points also take
/// ordinary point constraints. The native rules tie them to the scalars.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arc {
    /// The caller's identifier.
    pub arc: ArcId,
    /// Centre of the supporting circle.
    pub center: PointId,
    /// First endpoint in solver order.
    pub start: PointId,
    /// Last endpoint in solver order.
    pub end: PointId,
    /// Radius in sketch units.
    pub radius: f64,
    /// Continuous angle at `start`.
    pub start_angle: f64,
    /// Continuous angle at `end`.
    pub end_angle: f64,
}

/// A circle: a centre that is an addressable point, and a radius of its own.
///
/// Three unknowns, said as what they are. The centre is a [`PointId`] because
/// it *is* a point of the sketch — everything that can be said about a point
/// can be said about it, and [`Constraint::Fixed`] pins it without a second
/// vocabulary for doing so. The radius is a scalar with no position, so it is
/// not a second point and not a length between invented endpoints: either of
/// those would give the solver two parameters where the geometry has one, and
/// would report degrees of freedom nobody's drawing has.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Circle {
    pub circle: CircleId,
    pub center: PointId,
    /// On the way in a starting guess, on the way out an answer.
    pub radius: f64,
}

impl Circle {
    pub fn new(circle: CircleId, center: PointId, radius: f64) -> Self {
        Self {
            circle,
            center,
            radius,
        }
    }
}

/// Where a point is: on the way in as a starting guess, on the way out as an
/// answer.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Position {
    pub point: PointId,
    pub x: f64,
    pub y: f64,
}

impl Position {
    pub fn new(point: PointId, x: f64, y: f64) -> Self {
        Self { point, x, y }
    }
}

/// A supporting circle with its original identity, including for an arc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircularCurve {
    /// A complete circle.
    Circle(CircleId),
    /// The circle carrying an arc.
    Arc(ArcId),
}

/// One relationship a solved sketch has to satisfy.
///
/// Arc endpoints and centres have ordinary point identities. A radius
/// constraint names its circle or arc directly.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Constraint {
    /// Centre and the positive tips of two orthogonal semi-axes.
    PointOnEllipse { axes: [PointId; 3], point: PointId },
    TangentEllipse {
        axes: [PointId; 3],
        line: (PointId, PointId),
    },
    /// The infinite line through two distinct points contains the point.
    PointOnLine {
        point: PointId,
        line: (PointId, PointId),
    },
    /// Signed distance to an infinite oriented line. Positive on the left.
    PointLineDistance {
        point: PointId,
        line: (PointId, PointId),
        signed_distance: f64,
    },
    /// The point lies on a circle, including the full circle carrying an arc.
    PointOnCircle {
        point: PointId,
        curve: CircularCurve,
    },
    /// A circle has the radius it is told.
    Radius { circle: CircleId, radius: f64 },
    /// An arc has the given radius.
    ArcRadius { arc: ArcId, radius: f64 },
    /// Two points occupy the same place.
    Coincident { a: PointId, b: PointId },
    /// A point is pinned where it is told.
    Fixed { point: PointId, x: f64, y: f64 },
    /// The distance between two points.
    Distance {
        a: PointId,
        b: PointId,
        distance: f64,
    },
    /// Two points share a y coordinate.
    Horizontal { a: PointId, b: PointId },
    /// Two points share an x coordinate.
    Vertical { a: PointId, b: PointId },
    /// Two segments are the same length.
    EqualLength {
        a: (PointId, PointId),
        b: (PointId, PointId),
    },
    /// Two segments meet at a right angle.
    Perpendicular {
        a: (PointId, PointId),
        b: (PointId, PointId),
    },
    /// Two segments run in the same direction.
    Parallel {
        a: (PointId, PointId),
        b: (PointId, PointId),
    },
    /// The vector `b.0 -> b.1` is the vector `a.0 -> a.1` turned counter-
    /// clockwise by `angle` radians, in the sketch's own XY.
    ///
    /// Unlike [`Constraint::Parallel`], which scores the cross product and so
    /// accepts both directions, this one has a sign and a direction: `+30°`
    /// does not satisfy `-30°` and `0` does not satisfy `π`. The canonical
    /// value is in `(-π, π]`; the opposite is `+π` only. A value outside is
    /// refused rather than wrapped, because wrapping would be a second policy
    /// chosen by floating-point arithmetic. A vector no longer than `1e-9`
    /// of the sketch's length unit has no direction and is refused, at the
    /// start and again in the answer.
    DirectedAngle {
        a: (PointId, PointId),
        b: (PointId, PointId),
        angle: f64,
    },
    /// The segment `a.0 -> a.1` lies on the same infinite line as the segment
    /// `b.0 -> b.1`, in the sketch's own XY.
    ///
    /// Neither the direction nor the order of the ends matters, and the
    /// segments need not touch or overlap. It is not [`Constraint::Parallel`]:
    /// two parallel segments on different lines are not collinear. Two
    /// equations stand behind it, both ends of `a` on the line through `b`: for
    /// two segments sharing no point it removes two degrees of freedom, the
    /// direction and the offset.
    /// Neither segment may have zero length (no longer than `1e-9` of the
    /// sketch's length unit), at the start and again in the answer.
    Collinear {
        a: (PointId, PointId),
        b: (PointId, PointId),
    },
    /// An infinite line tangent to a supporting circle.
    TangentLine {
        line: (PointId, PointId),
        curve: CircularCurve,
    },
    /// Radius of b minus radius of a, with an explicit nonzero sign.
    RadiusDifference {
        a: CircularCurve,
        b: CircularCurve,
        signed_distance: f64,
    },
    /// The initial centres and radii select internal or external tangency.
    TangentCircles { a: CircularCurve, b: CircularCurve },
    /// Each vector runs from the joint end to the opposite end or arc centre.
    /// They are perpendicular for one arc and parallel for zero or two.
    Joint {
        a: (PointId, PointId),
        b: (PointId, PointId),
        perpendicular: bool,
    },
    /// Reflection in the line through the two axis points.
    Symmetric {
        a: PointId,
        b: PointId,
        axis: (PointId, PointId),
    },
    /// Both ends are equally far from the point in opposite directions.
    Midpoint {
        point: PointId,
        segment: (PointId, PointId),
    },
}

impl Constraint {
    /// Every point this constraint refers to, in the order it names them.
    ///
    /// One list, used by validation, by encoding and by residual evaluation
    /// alike, so that a constraint cannot be checked against one set of
    /// references and solved against another.
    pub(crate) fn points(&self) -> Vec<PointId> {
        match *self {
            Self::Radius { .. }
            | Self::ArcRadius { .. }
            | Self::RadiusDifference { .. }
            | Self::TangentCircles { .. } => Vec::new(),
            Self::PointOnEllipse {
                axes: [o, u, v],
                point,
            } => vec![o, u, v, point],
            Self::TangentEllipse {
                axes: [o, u, v],
                line,
            } => vec![o, u, v, line.0, line.1],
            Self::Symmetric { a, b, axis } => vec![a, b, axis.0, axis.1],
            Self::Midpoint { point, segment } => vec![point, segment.0, segment.1],
            Self::TangentLine { line, .. } => vec![line.0, line.1],
            Self::PointOnLine { point, line } | Self::PointLineDistance { point, line, .. } => {
                vec![point, line.0, line.1]
            }
            Self::Fixed { point, .. } | Self::PointOnCircle { point, .. } => vec![point],
            Self::Coincident { a, b }
            | Self::Distance { a, b, .. }
            | Self::Horizontal { a, b }
            | Self::Vertical { a, b } => vec![a, b],
            Self::EqualLength { a, b }
            | Self::Perpendicular { a, b }
            | Self::Parallel { a, b }
            | Self::DirectedAngle { a, b, .. }
            | Self::Joint { a, b, .. }
            | Self::Collinear { a, b } => vec![a.0, a.1, b.0, b.1],
        }
    }

    /// All references to circular curves, in the order the rule names them.
    pub(crate) fn circular_curves(&self) -> Vec<CircularCurve> {
        match *self {
            Self::Radius { circle, .. } => vec![CircularCurve::Circle(circle)],
            Self::ArcRadius { arc, .. } => vec![CircularCurve::Arc(arc)],
            Self::TangentLine { curve, .. } | Self::PointOnCircle { curve, .. } => vec![curve],
            Self::RadiusDifference { a, b, .. } | Self::TangentCircles { a, b } => vec![a, b],
            _ => Vec::new(),
        }
    }

    /// The numbers this constraint carries, which must all be finite.
    pub(crate) fn parameters(&self) -> Vec<f64> {
        match *self {
            Self::Fixed { x, y, .. } => vec![x, y],
            Self::RadiusDifference {
                signed_distance, ..
            }
            | Self::PointLineDistance {
                signed_distance, ..
            } => vec![signed_distance],
            Self::Distance { distance, .. } => vec![distance],
            Self::Radius { radius, .. } | Self::ArcRadius { radius, .. } => vec![radius],
            Self::DirectedAngle { angle, .. } => vec![angle],
            _ => Vec::new(),
        }
    }
}

/// A sketch: points, where they start, and the rules between them.
///
/// Stored in the order the caller added them, which is the order this crate
/// hands to planegcs. That order is an implementation detail of the native
/// system and never appears in a result: a caller who adds the same
/// constraints in a different order gets the same identifiers back.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sketch {
    points: Vec<Position>,
    circles: Vec<Circle>,
    arcs: Vec<Arc>,
    constraints: Vec<(ConstraintId, Constraint)>,
}

impl Sketch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_point(&mut self, id: PointId, x: f64, y: f64) -> &mut Self {
        self.points.push(Position::new(id, x, y));
        self
    }

    /// Add an arc whose three points belong to the sketch.
    pub fn add_arc(&mut self, arc: Arc) -> &mut Self {
        self.arcs.push(arc);
        self
    }

    /// Adds a circle whose centre is a point this sketch already has.
    ///
    /// The centre is named rather than created here, so a caller that wants to
    /// constrain it says so with an ordinary point constraint. A centre this
    /// sketch does not contain is refused when the sketch is prepared, beside
    /// every other reference that names nothing.
    pub fn add_circle(&mut self, id: CircleId, center: PointId, radius: f64) -> &mut Self {
        self.circles.push(Circle::new(id, center, radius));
        self
    }

    pub fn add_constraint(&mut self, id: ConstraintId, constraint: Constraint) -> &mut Self {
        self.constraints.push((id, constraint));
        self
    }

    pub fn points(&self) -> &[Position] {
        &self.points
    }

    /// Arcs in the order the caller supplied them.
    pub fn arcs(&self) -> &[Arc] {
        &self.arcs
    }

    pub fn circles(&self) -> &[Circle] {
        &self.circles
    }

    pub fn constraints(&self) -> &[(ConstraintId, Constraint)] {
        &self.constraints
    }
}

/// What the solver makes of a system's structure, before it is solved.
///
/// The three things planegcs actually reports about a system it has
/// diagnosed, and no fourth thing invented beside them.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Diagnosis {
    degrees_of_freedom: usize,
    conflicting: Vec<ConstraintId>,
    redundant: Vec<ConstraintId>,
}

impl Diagnosis {
    pub(crate) fn new(
        degrees_of_freedom: usize,
        conflicting: Vec<ConstraintId>,
        redundant: Vec<ConstraintId>,
    ) -> Self {
        Self {
            degrees_of_freedom,
            conflicting,
            redundant,
        }
    }

    /// How much freedom is left. Zero means the sketch cannot move.
    pub fn degrees_of_freedom(&self) -> usize {
        self.degrees_of_freedom
    }

    /// Constraints that cannot all hold at once, in the caller's numbering.
    pub fn conflicting(&self) -> &[ConstraintId] {
        &self.conflicting
    }

    /// Constraints that say something already said, in the caller's numbering.
    ///
    /// Kept apart from [`Diagnosis::conflicting`] because they are different
    /// facts about a sketch and call for different answers: a redundant sketch
    /// still solves, and telling somebody to delete a constraint that is
    /// merely repeated is different advice from telling them their drawing is
    /// impossible.
    pub fn redundant(&self) -> &[ConstraintId] {
        &self.redundant
    }

    pub fn is_under_constrained(&self) -> bool {
        self.degrees_of_freedom > 0
    }
}

/// A solved sketch.
///
/// Only ever produced when every constraint is satisfied to within
/// [`crate::RESIDUAL_LIMIT`]. A sketch that is under-constrained or carries
/// redundant constraints still solves, and both facts travel with the answer
/// rather than withholding it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Solution {
    positions: Vec<Position>,
    circles: Vec<Circle>,
    arcs: Vec<Arc>,
    degrees_of_freedom: usize,
    redundant: Vec<ConstraintId>,
    worst_residual: f64,
}

impl Solution {
    pub(crate) fn new(
        positions: Vec<Position>,
        circles: Vec<Circle>,
        arcs: Vec<Arc>,
        degrees_of_freedom: usize,
        redundant: Vec<ConstraintId>,
        worst_residual: f64,
    ) -> Self {
        Self {
            positions,
            circles,
            arcs,
            degrees_of_freedom,
            redundant,
            worst_residual,
        }
    }

    /// Where every point ended up, one entry per point of the sketch.
    pub fn positions(&self) -> &[Position] {
        &self.positions
    }

    pub fn position(&self, point: PointId) -> Option<Position> {
        self.positions.iter().copied().find(|p| p.point == point)
    }

    /// Every circle as it ended up, one entry per circle of the sketch.
    ///
    /// The centre is here as well as in [`Solution::positions`], and is the
    /// same answer read twice rather than two answers: a circle's centre is a
    /// point of the sketch, and this is the convenience of not having to know
    /// which one.
    pub fn circles(&self) -> &[Circle] {
        &self.circles
    }

    /// Solved arc parameters in the caller's numbering.
    pub fn arc(&self, id: ArcId) -> Option<Arc> {
        self.arcs.iter().copied().find(|a| a.arc == id)
    }

    pub fn circle(&self, circle: CircleId) -> Option<Circle> {
        self.circles.iter().copied().find(|c| c.circle == circle)
    }

    pub fn degrees_of_freedom(&self) -> usize {
        self.degrees_of_freedom
    }

    pub fn is_under_constrained(&self) -> bool {
        self.degrees_of_freedom > 0
    }

    pub fn redundant(&self) -> &[ConstraintId] {
        &self.redundant
    }

    /// The largest single constraint residual left, measured by this crate
    /// against the caller's own constraints rather than reported by planegcs.
    ///
    /// In the units of whichever constraint produced it: a distance residual
    /// is a length and an equal-length residual is an area, so this is a
    /// numeric quantity and not one physical measurement.
    pub fn worst_residual(&self) -> f64 {
        self.worst_residual
    }
}

/// What became of a sketch that was handed to the solver.
///
/// The distinctions are the ones the native boundary really draws. planegcs
/// separates a solution that zeroes the error function from one that only
/// minimises it, reports degrees of freedom, and names conflicting and
/// redundant constraints apart; those are the differences here. It does not
/// distinguish, say, a sketch that is impossible from one the solver merely
/// could not reach, so neither does this.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Outcome {
    /// Every constraint holds. Possibly under-constrained, possibly with
    /// redundant constraints; both are reported inside.
    Solved(Solution),
    /// Constraints that cannot all hold at once, named in the caller's
    /// numbering. No positions: a sketch that was refused is not a sketch
    /// that was half moved.
    Conflicting {
        constraints: Vec<ConstraintId>,
        redundant: Vec<ConstraintId>,
    },
    /// The system was built and solved, and the answer does not satisfy it.
    ///
    /// Carries no positions, for the same reason. A partially moved sketch
    /// published after a refusal is the one failure mode that turns a solver
    /// error into a wrong drawing.
    ///
    /// `worst_residual` is `None` when the native solver reported ordinary
    /// non-convergence and no state was read. An ABI error or native exception
    /// is a [`crate::SolverError`], not this geometric outcome.
    DidNotConverge { worst_residual: Option<f64> },
}

impl Outcome {
    pub fn solution(&self) -> Option<&Solution> {
        match self {
            Self::Solved(solution) => Some(solution),
            _ => None,
        }
    }

    pub fn is_solved(&self) -> bool {
        matches!(self, Self::Solved(_))
    }
}
