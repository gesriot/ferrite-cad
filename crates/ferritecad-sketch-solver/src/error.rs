// SPDX-License-Identifier: MIT
//! Why the solver refused, in terms the caller can act on.
//!
//! Every variant names the caller's own point or constraint. None of them
//! carries a native pointer, a native tag, an equation index, a status code or
//! anything else that would only mean something inside planegcs: a caller
//! cannot act on those, and a message containing one invites somebody to
//! depend on it.

use crate::{ArcId, CircleId, ConstraintId, PointId};

/// Why there is no solver to call.
///
/// A distinct, typed answer rather than a skipped test or a panic. The point
/// of naming it is that the caller above must decide what to do — and that a
/// build without planegcs can never quietly become a build that solved the
/// sketch some other way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Unavailable {
    /// This build did not link planegcs, so there is nothing to ask.
    #[error(
        "this build did not link planegcs, so FerriteCAD has no sketch solver; build it with \
         tools/build-planegcs.sh and point FCAD_PLANEGCS_DIR at the result"
    )]
    NotLinked,
}

/// Which number was not a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum NotFinite {
    #[error("point {0:?} has a coordinate that is not finite")]
    PointCoordinate(PointId),
    #[error("constraint {0:?} carries a value that is not finite")]
    ConstraintParameter(ConstraintId),
    /// A radius that is not a positive finite length. Zero and negative are
    /// not small circles; they are not circles.
    #[error("circle {0:?} has a radius that is not a positive finite length")]
    CircleRadius(CircleId),
    /// An invalid starting radius or a non-finite angle.
    #[error("arc {0:?} needs a positive finite radius and finite angles")]
    ArcParameters(ArcId),
}

/// A refusal from the native solver itself.
///
/// Deliberately three named situations rather than the native status number.
/// The number is planegcs's, it is not stable across releases of it, and a
/// caller who matched on it would be depending on the library rather than on
/// this contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum NativeFailure {
    #[error("the sketch solver could not build this system")]
    CouldNotBuild,
    #[error("the sketch solver could not analyse this system")]
    CouldNotDiagnose,
    #[error("the sketch solver refused the request")]
    Refused,
}

/// Everything the public boundary can say instead of an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SolverError {
    #[error(transparent)]
    Unavailable(#[from] Unavailable),

    /// A constraint refers to a point the sketch does not contain.
    #[error("constraint {constraint:?} refers to {point:?}, which is not in this sketch")]
    UnknownPoint {
        constraint: ConstraintId,
        point: PointId,
    },

    /// A constraint refers to a circle the sketch does not contain.
    #[error("constraint {constraint:?} refers to {circle:?}, which is not in this sketch")]
    UnknownCircle {
        constraint: ConstraintId,
        circle: CircleId,
    },

    /// A circle names a centre the sketch does not contain.
    #[error("circle {circle:?} is centred on {point:?}, which is not in this sketch")]
    UnknownCenter { circle: CircleId, point: PointId },

    /// The same point identifier was used twice.
    #[error("{0:?} appears more than once in this sketch")]
    DuplicatePoint(PointId),

    /// The same circle identifier was used twice.
    #[error("{0:?} appears more than once in this sketch")]
    DuplicateCircle(CircleId),
    /// Two arcs with one identity.
    #[error("arc {0:?} occurs twice")]
    DuplicateArc(ArcId),
    /// The centre or one endpoint was omitted.
    #[error("arc {arc:?} names unknown point {point:?}")]
    UnknownArcPoint { arc: ArcId, point: PointId },
    /// A radius rule refers to a missing arc.
    #[error("constraint {constraint:?} names unknown arc {arc:?}")]
    UnknownArc {
        constraint: ConstraintId,
        arc: ArcId,
    },

    /// The same constraint identifier was used twice.
    ///
    /// Refused rather than tolerated because a conflict is reported by
    /// identifier: two constraints sharing one would make the answer
    /// ambiguous exactly when it matters most.
    #[error("{0:?} appears more than once in this sketch")]
    DuplicateConstraint(ConstraintId),

    #[error(transparent)]
    NotFinite(#[from] NotFinite),

    /// A directed angle outside `(-π, π]`. Refused, never wrapped: `270°`
    /// would otherwise be read as `-90°` by arithmetic nobody chose.
    #[error("constraint {0:?} asks for a directed angle outside (-pi, pi] radians")]
    AngleOutOfRange(ConstraintId),

    /// A directed angle or a collinearity measured against a vector that has
    /// no direction: it names one point twice, or its ends coincide at the
    /// start.
    #[error("constraint {0:?} is measured against a vector of zero length")]
    DegenerateVector(ConstraintId),

    /// A starting state that is not one position per point of the sketch.
    #[error("this sketch has {expected} point(s) and the starting state has {actual}")]
    StateSize { expected: usize, actual: usize },

    /// A starting state that names a point the sketch does not contain.
    #[error("the starting state names {0:?}, which is not in this sketch")]
    UnknownPointInState(PointId),

    #[error(transparent)]
    Native(#[from] NativeFailure),
}

impl SolverError {
    /// Whether this refusal is "there is no solver here" rather than
    /// "this sketch is wrong".
    pub fn is_unavailable(&self) -> bool {
        matches!(self, Self::Unavailable(_))
    }
}
