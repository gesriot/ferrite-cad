// SPDX-License-Identifier: MIT
//! Solving a stored sketch, and putting the answer back where it belongs.
//!
//! This is the whole of what the document and the sketch solver have to say to
//! each other, and it lasts one solve.
//!
//! # Two vocabularies, and why neither may borrow the other's words
//!
//! A document names a point by the curve it belongs to and which point of that
//! curve it is — a [`SketchPointRef`] — and names a constraint by a
//! [`StableEntityId`] that was minted once and is never reissued. Those words
//! outlive the file, the session and whichever solver happens to be linked.
//!
//! The solver names a point by a [`solver::PointId`] and a constraint by a
//! [`solver::ConstraintId`], and those are the caller's to choose precisely so
//! that the solver has no vocabulary of its own to impose. Here the caller is
//! this file, and what it chooses is sequential and follows storage order,
//! because it is thrown away at the end of the call. Nothing that leaves this
//! module may depend on those numbers: a conflict is reported against the
//! document's own identifiers, and the same sketch stored in a different order
//! gives the same diagnosis with different numbers behind it.
//!
//! [`Translation`] is the only road between the two, in both directions, and
//! it is a lookup rather than arithmetic on either side. An identifier that
//! happened to equal its own storage position would hide every mistake that
//! matters here.
//!
//! # What a refusal carries
//!
//! Three of the four answers are a sentence and nothing more. The fourth is
//! not: a sketch whose constraints cannot all hold has something a program can
//! act on — which constraints, and what each of them says — and there is
//! nowhere for it to travel except with the refusal, because a conflict makes
//! no profile, no solid and no scene. So it goes out as the source of the
//! [`CadError::Constraint`] it produces, as a [`SketchConflict`], and
//! [`SketchConflict::of`] is the only road back. The message stays what it
//! was: a sentence for a person, not a record for a caller to take apart.
//!
//! # What a solve is allowed to change
//!
//! Nothing in the document. The answer is applied to a clone, which is handed
//! to the profile arithmetic and dropped. Constraints, identifiers,
//! construction flags, the plane and the order of the curves are carried
//! across untouched. Only the temporary clone receives the solved point,
//! circle and arc geometry.

use std::collections::{BTreeMap, BTreeSet};

use ferritecad_document::{
    Point2, Sketch, SketchConstraint, SketchConstraintRule, SketchGeometry, SketchLabels as Names,
    SketchPointRef, SketchPointSelector, SketchSegmentRef, SketchTangency, SketchUnits,
};
use ferritecad_sketch_solver as solver;
use ferritecad_types::{CadError, ObjectId, Result, StableEntityId, Tolerance, normalize_f64};

mod continuation;
mod polygon;

/// Solves `sketch` if it has anything to solve.
///
/// `Ok(None)` means there were no constraints, and is the one answer that asks
/// the solver nothing at all: a document written before constraints existed
/// must rebuild in a build that never linked a solver, exactly as it did.
///
/// `Ok(Some(_))` is a temporary sketch at the solved coordinates together with
/// a [`SketchSolveReport`] for the same solve. The sketch is not stored, not
/// returned to the caller of a rebuild and not compared against the original:
/// it exists to be turned into a profile. The report outlives it, because what
/// a solve found out about a drawing is a fact about the drawing.
///
/// The same accepted solution supplies both geometry and diagnostics.
/// A dimension change can need intermediate steps. No report or geometry
/// from an intermediate step escapes this module.
///
/// `Err` is every other outcome, and one of them carries more than a sentence:
/// a solve whose constraints cannot all hold refuses with a [`SketchConflict`]
/// naming `id` and each blamed constraint. That is built here because here is
/// the only place the stored sketch and the solver's answer are both in hand,
/// and nothing downstream gets a second chance to build it: a conflict makes
/// no profile, no solid and no scene for it to travel in.
pub(crate) fn solved(sketch: &Sketch, id: ObjectId) -> Result<Option<(Sketch, SketchSolveReport)>> {
    solved_at(sketch, id, Tolerance::default(), SketchUnits::default())
}

pub fn solved_at(
    sketch: &Sketch,
    id: ObjectId,
    tolerance: Tolerance,
    units: SketchUnits,
) -> Result<Option<(Sketch, SketchSolveReport)>> {
    solve_cancellable(sketch, id, tolerance, units, &Default::default())
}

/// Check for cancellation between native calls. Each individual call owns
/// its inputs until it returns, including when the editor has gone away.
pub fn solve_cancellable(
    sketch: &Sketch,
    id: ObjectId,
    tolerance: Tolerance,
    units: SketchUnits,
    cancel: &ferritecad_kernel::CancelToken,
) -> Result<Option<(Sketch, SketchSolveReport)>> {
    cancel.check()?;
    if !sketch.has_driving_constraints() {
        return Ok(None);
    }

    let translation = Translation::read_at(sketch, tolerance, units)?;
    if translation.constraint_ref.is_empty() {
        // Pattern placements need only the defining strokes.
        return Ok(None);
    }
    let outcome =
        solver::solve(translation.stated()).map_err(|error| translation.refusal(&error))?;
    // A diagnosed conflict must keep its list of named rules. Only a
    // geometric failure or a rejected solution can benefit from a new seed.
    let retry = matches!(
        outcome,
        solver::Outcome::Solved(_) | solver::Outcome::DidNotConverge { .. }
    );
    cancel.check()?;
    let direct = translation.interpret(sketch, id, outcome);
    // Retain every regular direct answer. Only a folded or failed polygon
    // needs a different seed. Keep the same solver and the same constraints.
    let folded = |s: &Sketch| polygon::retry(sketch, Some(s)).is_some();
    let seed = retry
        .then(|| polygon::retry(sketch, direct.as_ref().ok().map(|(s, _)| s)))
        .flatten();
    if let Some(seed) = &seed {
        cancel.check()?;
        let seeded = Translation::read_at(seed, tolerance, units)?;
        if let Ok(outcome) = solver::solve(seeded.stated())
            && let Ok(answer) = translation.interpret(sketch, id, outcome)
            && !folded(&answer.0)
        {
            cancel.check()?;
            return Ok(Some(answer));
        }
    }
    // The seed only scales the polygon. If other dimensions change with it,
    // the whole drawing may still need the path below.
    if retry
        && (seed.is_some() || direct.is_err())
        && let Some(answer) = translation.follow_dimensions(sketch, id, cancel, &folded)
    {
        cancel.check()?;
        return Ok(Some(answer));
    }
    cancel.check()?;
    if seed.is_some() {
        direct?;
        return Err(CadError::constraint("The size would fold the polygon."));
    }
    direct.map(Some)
}

/// A gesture on a document point, using a single translated sketch and native solver session.
#[derive(Debug)]
pub struct SketchDrag {
    sketch: Sketch,
    id: ObjectId,
    translation: Translation,
    drag: solver::Drag,
}

impl SketchDrag {
    /// Capture the drawing at press time and diagnose its constraints before the first sample.
    pub fn begin(sketch: Sketch, id: ObjectId, point: SketchPointRef) -> Result<Self> {
        Self::begin_with_units(sketch, id, point, SketchUnits::default())
    }

    pub fn begin_with_units(
        sketch: Sketch,
        id: ObjectId,
        point: SketchPointRef,
        units: SketchUnits,
    ) -> Result<Self> {
        if sketch
            .curves
            .iter()
            .any(|c| c.id == point.curve && c.projection.is_some())
        {
            return Err(CadError::input(
                "This projection follows the model. Detach it before dragging.",
            ));
        }
        let translation = Translation::read_at(&sketch, Tolerance::default(), units)?;
        let solver_point = translation.point_of.get(&point).copied().ok_or_else(|| {
            CadError::constraint(format!(
                "This sketch has no draggable point {}",
                translation.names.point(point)
            ))
        })?;
        let drag = solver::Drag::begin(translation.stated(), solver_point)
            .map_err(|e| translation.refusal(&e))?;
        if let Some(conflict) = drag.initial_conflict() {
            translation.interpret(&sketch, id, conflict)?;
        }
        Ok(Self {
            sketch,
            id,
            translation,
            drag,
        })
    }

    /// Transient drawing for the viewport only. A preview must be confirmed
    /// with a fresh PlaneGCS drag from the displayed coordinates on release.
    pub fn preview(&self, target: Point2) -> Option<Sketch> {
        if self.sketch.curves.iter().any(|c| {
            c.projection.is_some()
                || matches!(
                    c.geometry,
                    ferritecad_document::SketchGeometry::Spline { .. }
                )
        }) {
            return None;
        }
        let outcome = self.drag.preview(target.x, target.y)?;
        self.translation
            .interpret(&self.sketch, self.id, outcome)
            .ok()
            .map(|(sketch, _)| sketch)
            .filter(|shown| polygon::retry(&self.sketch, Some(shown)).is_none())
    }

    /// Confirm only a drawing from this gesture, preserving its original
    /// branch checks and the point identities used by the translation.
    pub fn confirm(
        &self,
        curves: &[ferritecad_document::SketchCurve],
        target: Point2,
        units: SketchUnits,
    ) -> Option<Sketch> {
        if !self
            .sketch
            .curves
            .iter()
            .map(|c| c.id)
            .eq(curves.iter().map(|c| c.id))
        {
            return None;
        }
        let mut shown = self.sketch.clone();
        shown.curves.clone_from_slice(curves);
        let seed = Translation::read_at(&shown, self.translation.tolerance, units).ok()?;
        if seed.point_of != self.translation.point_of {
            return None;
        }
        let result = self.drag.confirm(seed.stated(), target.x, target.y)?;
        self.translation
            .interpret(&self.sketch, self.id, result)
            .ok()
            .map(|(sketch, _)| sketch)
    }

    /// Solve for the reachable position nearest the target and return the complete drawing.
    pub fn move_to(&mut self, target: Point2) -> Result<Sketch> {
        let outcome = self
            .drag
            .move_to(target.x, target.y)
            .map_err(|e| self.translation.refusal(&e))?;
        self.translation
            .interpret(&self.sketch, self.id, outcome)
            .map(|(sketch, _)| sketch)
    }
}

/// What one successful solve found out about the sketch it solved.
///
/// Everything here is said in the document's words and outlives the solve that
/// produced it. There is no [`solver::PointId`], no [`solver::ConstraintId`],
/// no native tag, no equation index and no position: those number one call to
/// one library and mean nothing after it, and a report is read after it.
///
/// Not serialisable, and deliberately. This is what a rebuild found out, not
/// something a document holds: storing it would make a file's meaning depend
/// on which solver last opened it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SketchSolveReport {
    degrees_of_freedom: usize,
    redundant: Vec<StableEntityId>,
}

impl SketchSolveReport {
    /// How much freedom the drawing has left. Zero means it cannot move.
    pub fn degrees_of_freedom(&self) -> usize {
        self.degrees_of_freedom
    }

    /// Whether anything about this sketch is still undecided.
    ///
    /// Read from the degrees of freedom rather than stored beside them. A
    /// separate flag is a second account of one fact, free to disagree with
    /// the first the moment either is written by hand.
    pub fn is_under_constrained(&self) -> bool {
        self.degrees_of_freedom > 0
    }

    /// The constraints that repeat what the rest already said, named as the
    /// document names them and in the order the document stores them.
    ///
    /// Document order, because that is the order a person reading their own
    /// drawing expects; the solver's own order is an artefact of how it
    /// numbered a system it has since thrown away.
    pub fn redundant(&self) -> &[StableEntityId] {
        &self.redundant
    }
}

/// Why a sketch could not be solved: the constraints a solve said cannot all
/// hold, said in the document's words.
///
/// A conflicting solve produces no coordinates, no profile and no scene, so
/// there is nowhere for this to be filed the way [`SketchSolveReport`] is
/// filed against a successful rebuild. It travels with the refusal instead,
/// as the source of a [`CadError::Constraint`], and [`SketchConflict::of`] is
/// the only way to get it back.
///
/// Everything here outlives the solve that produced it: the document's own
/// identifier for the sketch, the document's own identifier for each blamed
/// constraint, and the rule the document stores under exactly that
/// identifier. There is no [`solver::ConstraintId`], no [`solver::PointId`],
/// no equation index, no session identity and no position, so the derived
/// `Debug` cannot publish one.
///
/// Not serialisable, for the same reason a report is not: this is what one
/// rebuild found out, not something a document holds.
///
/// The fields are private and there is no constructor outside this module.
/// A pair of an identifier and a rule that disagreed with each other would be
/// this type saying something no solve ever said, and the compiler is what
/// stops it being written rather than a test.
#[derive(Debug, Clone, PartialEq)]
pub struct SketchConflict {
    name: Option<String>,
    sketch: ObjectId,
    constraints: Vec<ConflictingConstraint>,
}

/// A solver diagnosis without a conflict set, such as a collapsed arc.
#[derive(Debug)]
pub(crate) struct SketchDiagnosis(String);

impl std::fmt::Display for SketchDiagnosis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SketchDiagnosis {}

impl SketchConflict {
    /// Attach the tree name where the document or draft is available. A
    /// standalone sketch has no name of its own. Keep the structured cause.
    pub fn in_sketch(error: CadError, name: &str) -> CadError {
        if let CadError::Constraint {
            message,
            source: None,
        } = &error
        {
            return CadError::constraint_because(
                format!("Sketch {name:?}: {message}"),
                SketchDiagnosis(message.clone()),
            );
        }
        let Some(mut conflict) = Self::of(&error).cloned() else {
            return error;
        };
        conflict.name = Some(name.to_owned());
        CadError::constraint_because(conflict.to_string(), conflict)
    }

    /// The sketch whose constraints disagree.
    ///
    /// The document's word for it, supplied by the caller that was rebuilding
    /// that sketch. A solver has no notion of a document object and could not
    /// have said this.
    pub fn sketch(&self) -> ObjectId {
        self.sketch
    }

    /// The blamed constraints, in the order the document stores them.
    pub fn constraints(&self) -> &[ConflictingConstraint] {
        &self.constraints
    }

    /// The conflict behind a refusal, if that refusal is one.
    ///
    /// The one road back. A caller asks the type whether an error is one of
    /// its own; it does not read the message, which is a sentence written for
    /// a person and free to be rewritten. Every other failure – a document
    /// that would not open, a sketch that would not converge, a build with no
    /// solver – answers `None`, because none of them put one here.
    pub fn of(error: &CadError) -> Option<&Self> {
        if error.kind() != ferritecad_types::ErrorKind::Constraint {
            return None;
        }
        if let Some(refusal) = crate::RebuildRefusal::from_error(error) {
            return refusal.errors.values().find_map(Self::of);
        }
        let source = std::error::Error::source(error)?;
        source.downcast_ref::<Self>()
    }
}

/// A sentence for the error chain, and nothing a window would show.
///
/// Names the sketch and the identifiers, because those are what a reader of a
/// log can look up. What each constraint *says* is deliberately absent: a
/// vocabulary for the rules is the interface's to choose, and one
/// written here would be a second one to disagree with it.
impl std::fmt::Display for SketchConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Some(name) = &self.name {
            write!(f, "Sketch \"{name}\"")?;
        } else {
            f.write_str("This sketch")?;
        }
        f.write_str(" has constraints that disagree:")?;
        for (index, constraint) in self.constraints.iter().enumerate() {
            let separator = if index == 0 { " " } else { ", " };
            write!(f, "{separator}{}", constraint.label)?;
        }
        Ok(())
    }
}

impl std::error::Error for SketchConflict {}

/// One constraint a solve said cannot hold with the rest, named durably and
/// carrying what the document stores under exactly that name.
///
/// The identifier is the solve's own answer, translated back; the rule is read
/// out of the sketch under that identifier and nothing else. Not by where a
/// constraint sits in a list, not by what a solver numbered it, not by two
/// rules happening to say the same thing. Two identical rules stored under two
/// identifiers are two of these, because they are two constraints.
///
/// The rule is carried whole rather than turned into a sentence: choosing
/// anybody's words is the interface's job, and the document's own vocabulary
/// is the smallest durable thing that can be explained later.
#[derive(Debug, Clone, PartialEq)]
pub struct ConflictingConstraint {
    label: String,
    id: StableEntityId,
    rule: SketchConstraintRule,
}

impl ConflictingConstraint {
    /// Rule and operands in the drawing's display order.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The identifier the document stores this constraint under.
    pub fn id(&self) -> StableEntityId {
        self.id
    }

    /// The exact rule stored under that identifier.
    pub fn rule(&self) -> &SketchConstraintRule {
        &self.rule
    }
}

/// The stored constraint behind each identifier a solve blamed for a conflict.
///
/// A pure function over two document values, so it can be held to its contract
/// with no solver in the room.
///
/// Joined by [`StableEntityId`] alone. Not by position, because the blamed
/// order and the storage order are both the document's and matching them up by
/// index would pass every test that compared two lists of the same length; not
/// by what a rule says, because two constraints are allowed to say the same
/// thing; not by a solver's numbering, which does not outlive the call that
/// issued it. An identifier this sketch does not store – one that belongs to
/// the sketch next to it, or to nothing at all – is a refusal rather than a
/// gap, because reporting the part that resolved would publish a partial
/// account of a drawing as a complete one.
fn conflicting_constraints(
    sketch: &Sketch,
    reported: &[StableEntityId],
    names: &Names,
) -> Result<Vec<ConflictingConstraint>> {
    reported
        .iter()
        .map(|id| {
            sketch
                .constraints
                .iter()
                .find(|constraint| constraint.id == *id)
                .map(|constraint| ConflictingConstraint {
                    id: *id,
                    rule: constraint.rule.clone(),
                    label: names.constraint(*id).to_owned(),
                })
                .ok_or_else(|| {
                    CadError::constraint("the solver blamed a constraint missing from this sketch")
                })
        })
        .collect()
}

/// Addressable points in stored order. Arc ends are derived from their
/// respective angles and solved together with the centre and radius.
///
/// A geometry this build does not know is treated as having no stored points.
/// A constraint that reached into one would then fail to resolve and be
/// refused, which is the honest answer: this build cannot say where that point
/// went.
fn stored_points(geometry: &SketchGeometry) -> Vec<SketchPointSelector> {
    use SketchPointSelector::{At, Center, End, Start};
    match geometry {
        SketchGeometry::Point { .. } | SketchGeometry::Text { .. } => vec![At],
        SketchGeometry::Bezier { .. } | SketchGeometry::Line { .. } => vec![Start, End],
        // A circle's centre is a point of the sketch like any other, so it is
        // solved for like any other and `Fixed` pins it with no second
        // vocabulary. Its radius is not a point and is carried separately; see
        // [`Translation::read`].
        SketchGeometry::Ellipse { trim, .. } => {
            use SketchPointSelector::{AxisA, AxisB, OppositeA, OppositeB};
            let mut ids = vec![Center, AxisA, AxisB, OppositeA, OppositeB];
            if trim.is_some() {
                ids.extend([Start, End])
            }
            ids
        }
        SketchGeometry::Circle { .. } => vec![Center],
        SketchGeometry::Arc { .. } => vec![Center, Start, End],
        SketchGeometry::Spline { points, .. } => points
            .iter()
            .map(|p| SketchPointSelector::SplinePoint(p.id))
            .collect(),
        _ => vec![],
    }
}

/// Writes one solved coordinate into the field it came from.
///
/// The pairing is spelled out rather than derived, because getting it wrong is
/// silent: a line whose start and end were exchanged is still a line, still
/// closes a loop with its neighbours, and extrudes into a solid nobody drew.
fn write_point(
    geometry: &mut SketchGeometry,
    selector: SketchPointSelector,
    value: Point2,
) -> Result<()> {
    match (selector, geometry) {
        (SketchPointSelector::SplinePoint(id), SketchGeometry::Spline { points, .. }) => {
            let point = points
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or_else(|| CadError::constraint("missing spline point in solver result"))?;
            point.at = value;
            Ok(())
        }
        (
            SketchPointSelector::At,
            SketchGeometry::Point { at } | SketchGeometry::Text { at, .. },
        ) => {
            *at = value;
            Ok(())
        }
        (SketchPointSelector::Start, SketchGeometry::Bezier { poles }) => {
            poles[0] = value;
            Ok(())
        }
        (SketchPointSelector::End, SketchGeometry::Bezier { poles }) => {
            poles[3] = value;
            Ok(())
        }
        (SketchPointSelector::Start, SketchGeometry::Line { start, .. }) => {
            *start = value;
            Ok(())
        }
        (SketchPointSelector::End, SketchGeometry::Line { end, .. }) => {
            *end = value;
            Ok(())
        }
        (SketchPointSelector::Center, SketchGeometry::Circle { center, .. }) => {
            *center = value;
            Ok(())
        }
        (selector, geometry) => Err(CadError::constraint(format!(
            "the solver answered for the {} of a {}, which stores no such point",
            selector.as_str(),
            match geometry {
                SketchGeometry::Point { .. } => "point",
                SketchGeometry::Line { .. } => "line",
                SketchGeometry::Circle { .. } => "circle",
                SketchGeometry::Spline { .. } => "spline",
                SketchGeometry::Arc { .. } => "arc",
                _ => "shape this build does not know",
            }
        ))),
    }
}

/// One sketch stated in the solver's terms, and the way back.
///
/// Built for a single solve and dropped with it. Both directions are stored
/// rather than recomputed: the forward one builds the constraints, the reverse
/// one turns an answer — a solved position, a blamed constraint — back into
/// something a person who drew the sketch can act on.
struct Translation {
    names: Names,
    stated: solver::Sketch,
    /// The document's word for a point to the solver's, for this solve only.
    point_of: BTreeMap<SketchPointRef, solver::PointId>,
    /// And back again.
    point_ref: BTreeMap<solver::PointId, SketchPointRef>,
    /// The document's word for a circle to the solver's, for this solve only.
    ///
    /// A circle is a curve, so it is keyed by the curve's own identity rather
    /// than by a point reference: its centre has one of those already, and the
    /// two would be two names for different things under one key.
    circle_of: BTreeMap<StableEntityId, solver::CircleId>,
    arc_of: BTreeMap<StableEntityId, solver::ArcId>,
    tolerance: Tolerance,
    /// The solver's word for a constraint back to the document's.
    ///
    /// Only this direction is kept. The forward one is the act of allocating,
    /// which happens once, in order, in [`Translation::read`]; storing it as
    /// well would be a second copy of the same fact for nothing to read.
    pins: BTreeSet<solver::ConstraintId>,
    constraint_ref: BTreeMap<solver::ConstraintId, StableEntityId>,
}

/// A `Debug` that cannot publish a number that lasts one call.
///
/// Written out rather than derived. The derived one would print every
/// transient identifier this type exists to keep transient, and something
/// printed is something somebody will read a meaning into.
impl std::fmt::Debug for Translation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Translation")
            .field("points", &self.point_of.len())
            .field("arcs", &self.arc_of.len())
            .field("circles", &self.circle_of.len())
            .field("constraints", &self.constraint_ref.len())
            .finish()
    }
}

impl Translation {
    /// Reads a stored sketch into the solver's terms.
    ///
    /// Every stored point of every curve gets an identifier of its own, model
    /// geometry and construction geometry alike. Two points at the same
    /// coordinates stay two points: a document that welded them would be
    /// deciding that the user meant them to be coincident, which is a thing
    /// the user says with a constraint and which this file must never say on
    /// their behalf. It is also why `Coincident` exists.
    #[cfg(test)]
    fn read(sketch: &Sketch) -> Result<Self> {
        Self::read_at(sketch, Tolerance::default(), SketchUnits::default())
    }

    fn read_at(sketch: &Sketch, tolerance: Tolerance, units: SketchUnits) -> Result<Self> {
        let mut arc_of = BTreeMap::new();
        let names = Names::new(sketch, units);
        let mut stated = solver::Sketch::new();
        let mut point_of = BTreeMap::new();
        let mut point_ref = BTreeMap::new();
        let mut circle_of = BTreeMap::new();
        // Collected while the points are walked and added afterwards, because
        // a circle names its centre and the solver contract requires the
        // centre to exist by the time it is named.
        let mut circles: Vec<(StableEntityId, SketchPointRef, f64)> = Vec::new();

        for curve in &sketch.curves {
            if let SketchGeometry::Circle { radius, .. } = curve.geometry {
                circles.push((
                    curve.id,
                    SketchPointRef::new(curve.id, SketchPointSelector::Center),
                    radius,
                ));
            }
            for selector in stored_points(&curve.geometry) {
                let reference = SketchPointRef::new(curve.id, selector);
                let Some(at) = stored_coordinate(&curve.geometry, selector) else {
                    continue;
                };
                let id = solver::PointId(point_of.len() as u64);
                if point_of.insert(reference, id).is_some() {
                    // Persistence refuses a sketch with two curves of one
                    // identifier, so reaching this means the document was
                    // built in memory and never validated. Refusing is the
                    // only answer that does not silently solve one of them.
                    return Err(CadError::constraint(format!(
                        "this sketch names {} twice, so there is no one point to solve for",
                        names.point(reference)
                    )));
                }
                point_ref.insert(id, reference);
                stated.add_point(id, at.x, at.y);
            }
            if let SketchGeometry::Arc {
                radius,
                start_angle,
                end_angle,
                ..
            } = curve.geometry
            {
                use SketchPointSelector::{Center, End, Start};
                let at = |selector| point_of[&SketchPointRef::new(curve.id, selector)];
                let arc = solver::ArcId(arc_of.len() as u64);
                arc_of.insert(curve.id, arc);
                // Only native traversal changes. A stored Start always names at(Start).
                let (start, end) = if end_angle < start_angle {
                    ((at(End), end_angle), (at(Start), start_angle))
                } else {
                    ((at(Start), start_angle), (at(End), end_angle))
                };
                stated.add_arc(solver::Arc {
                    arc,
                    center: at(Center),
                    radius,
                    start: start.0,
                    start_angle: start.1,
                    end: end.0,
                    end_angle: end.1,
                });
            }
        }

        for (curve, center, radius) in circles {
            let id = solver::CircleId(circle_of.len() as u64);
            let Some(&at) = point_of.get(&center) else {
                // Persistence refuses a circle whose centre this walk did not
                // record, so reaching this means a sketch built in memory and
                // never validated. Refusing beats solving a circle with a
                // centre nobody stated.
                return Err(CadError::constraint(format!(
                    "{} has no centre to solve for",
                    names.curve(curve)
                )));
            };
            circle_of.insert(curve, id);
            stated.add_circle(id, at, radius);
        }

        let mut translation = Self {
            names,
            stated,
            point_of,
            point_ref,
            circle_of,
            arc_of,
            tolerance,
            pins: BTreeSet::new(),
            constraint_ref: BTreeMap::new(),
        };

        for (index, constraint) in sketch
            .constraints
            .iter()
            .filter(|c| !c.rule.is_reference())
            .enumerate()
        {
            let id = solver::ConstraintId(index as u64);
            if matches!(
                constraint.rule,
                ferritecad_document::SketchConstraintRule::Pattern { .. }
            ) {
                continue;
            }
            let stated = translation.constraint(constraint)?;
            translation.constraint_ref.insert(id, constraint.id);
            translation.stated.add_constraint(id, stated);
        }

        for curve in &sketch.curves {
            if let SketchGeometry::Ellipse { trim, .. } = curve.geometry
                && curve.projection.is_none()
            {
                use SketchPointSelector::*;
                let at = |s| translation.point_of[&SketchPointRef::new(curve.id, s)];
                let axes = [Center, AxisA, AxisB].map(at);
                let [o, u, v] = axes;
                let [p, q] = [OppositeA, OppositeB].map(at);
                let ends = trim.map(|_| [Start, End].map(at));
                translation.pin(solver::Constraint::DirectedAngle {
                    a: (o, u),
                    b: (o, v),
                    angle: std::f64::consts::FRAC_PI_2,
                });
                for segment in [(u, p), (v, q)] {
                    translation.pin(solver::Constraint::Midpoint { point: o, segment });
                }
                for point in ends.into_iter().flatten() {
                    translation.pin(solver::Constraint::PointOnEllipse { axes, point });
                }
            }
        }

        // These equations live only for this solve. Keep their tags separate
        // so reports name only actual rules in the document.
        for curve in sketch.curves.iter().filter(|c| c.projection.is_some()) {
            for selector in stored_points(&curve.geometry) {
                // The centre and start already give an arc its radius. A third
                // fixed point states that radius again, and with the rounding
                // of real coordinates the two can disagree.
                if let SketchGeometry::Arc {
                    start_angle,
                    end_angle,
                    ..
                } = curve.geometry
                    && selector == SketchPointSelector::End
                {
                    let ray = |to| {
                        let at = |s| translation.point_of[&SketchPointRef::new(curve.id, s)];
                        (at(SketchPointSelector::Center), at(to))
                    };
                    let (sin, cos) = (end_angle - start_angle).sin_cos();
                    let angle = sin.atan2(cos);
                    translation.pin(solver::Constraint::DirectedAngle {
                        a: ray(SketchPointSelector::Start),
                        b: ray(SketchPointSelector::End),
                        // Half a turn has one canonical sign.
                        angle: if angle <= -std::f64::consts::PI {
                            std::f64::consts::PI
                        } else {
                            angle
                        },
                    });
                    continue;
                }
                let at = stored_coordinate(&curve.geometry, selector)
                    .ok_or_else(|| CadError::constraint("The projected point is unavailable"))?;
                let point = translation.point_of[&SketchPointRef::new(curve.id, selector)];
                translation.pin(solver::Constraint::Fixed {
                    point,
                    x: at.x,
                    y: at.y,
                });
            }
            if let SketchGeometry::Circle { radius, .. } = curve.geometry {
                translation.pin(solver::Constraint::Radius {
                    circle: translation.circle_of[&curve.id],
                    radius,
                });
            }
        }

        Ok(translation)
    }

    fn pin(&mut self, rule: solver::Constraint) {
        // The indices of dependent patterns leave gaps in the equation IDs.
        let first = self
            .constraint_ref
            .keys()
            .next_back()
            .map_or(0, |id| id.0 + 1);
        let id = solver::ConstraintId(first + self.pins.len() as u64);
        self.pins.insert(id);
        self.stated.add_constraint(id, rule);
    }

    fn stated(&self) -> &solver::Sketch {
        &self.stated
    }

    /// One stored constraint in the solver's terms.
    ///
    /// Every reference the rule names is resolved first, and the enumeration
    /// of what it names comes from [`SketchConstraintRule::points`] and from
    /// nowhere else. The match below still has to place each reference in the
    /// field that means it — there is no way round that, and no way to derive
    /// which field is which — but it is not a second opinion about *which*
    /// references a family has: a family whose match arm forgot one would have
    /// had it resolved here anyway, and a family that grew one would be caught
    /// by the same loop.
    fn constraint(&self, constraint: &SketchConstraint) -> Result<solver::Constraint> {
        for reference in constraint.rule.points() {
            self.point(reference, constraint.id)?;
        }
        let point = |reference| self.point(reference, constraint.id);
        let segment = |segment: SketchSegmentRef| -> Result<(solver::PointId, solver::PointId)> {
            Ok((point(segment.from)?, point(segment.to)?))
        };

        use solver::CircularCurve::{Arc, Circle};
        let round = |id| {
            self.arc_of
                .get(&id)
                .copied()
                .map(Arc)
                .or_else(|| self.circle_of.get(&id).copied().map(Circle))
        };
        let ellipse = |id| {
            use SketchPointSelector::*;
            let at = |s| self.point_of.get(&SketchPointRef::new(id, s)).copied();
            Some([at(Center)?, at(AxisA)?, at(AxisB)?])
        };
        let line = |curve| {
            segment(SketchSegmentRef::new(
                SketchPointRef::new(curve, SketchPointSelector::Start),
                SketchPointRef::new(curve, SketchPointSelector::End),
            ))
        };

        // Directions and values cross unchanged. `from` stays `from`, `a`
        // stays `a`, and a distance in millimetres stays a distance in
        // millimetres on both sides.
        Ok(match constraint.rule.clone() {
            SketchConstraintRule::Radius { curve, radius } => match self.arc_of.get(&curve) {
                Some(&arc) => solver::Constraint::ArcRadius {
                    arc,
                    radius: radius.value(),
                },
                None => solver::Constraint::Radius {
                    circle: self.circle(curve, constraint.id)?,
                    radius: radius.value(),
                },
            },
            SketchConstraintRule::RadiusDifference {
                source,
                copy,
                side,
                distance,
            } => {
                let circular = |id| {
                    round(id).ok_or_else(|| {
                        CadError::constraint("radius difference needs arcs or circles")
                    })
                };
                solver::Constraint::RadiusDifference {
                    a: circular(source)?,
                    b: circular(copy)?,
                    signed_distance: side.signed(distance.value()),
                }
            }
            SketchConstraintRule::PointLineDistance {
                point: at,
                line: target,
                side,
                ref distance,
            } => solver::Constraint::PointLineDistance {
                point: point(at)?,
                line: line(target)?,
                signed_distance: match side {
                    ferritecad_document::LineSide::Left => distance.value(),
                    ferritecad_document::LineSide::Right => -distance.value(),
                },
            },
            SketchConstraintRule::PointOnCurve { point: at, curve } => {
                let point = point(at)?;
                if let Some(axes) = ellipse(curve) {
                    return Ok(solver::Constraint::PointOnEllipse { axes, point });
                }
                match round(curve) {
                    Some(curve) => solver::Constraint::PointOnCircle { point, curve },
                    None => solver::Constraint::PointOnLine {
                        point,
                        line: line(curve)?,
                    },
                }
            }
            SketchConstraintRule::Tangent(SketchTangency::Curves { curve_a, curve_b }) => {
                for (id, other) in [(curve_a, curve_b), (curve_b, curve_a)] {
                    if let Some(axes) = ellipse(id) {
                        return Ok(solver::Constraint::TangentEllipse {
                            axes,
                            line: line(other)?,
                        });
                    }
                }
                match (round(curve_a), round(curve_b)) {
                    (Some(a), Some(b)) => solver::Constraint::TangentCircles { a, b },
                    (Some(curve), None) => solver::Constraint::TangentLine {
                        line: line(curve_b)?,
                        curve,
                    },
                    (None, Some(curve)) => solver::Constraint::TangentLine {
                        line: line(curve_a)?,
                        curve,
                    },
                    (None, None) => {
                        return Err(CadError::constraint(format!(
                            "{}. Tangency requires at least one circle or arc",
                            self.names.constraint(constraint.id)
                        )));
                    }
                }
            }
            SketchConstraintRule::Tangent(SketchTangency::Ends { a, b }) => {
                use SketchPointSelector::{Center, End, Start};
                let arc = |p: SketchPointRef| self.arc_of.contains_key(&p.curve);
                let vector = |p: SketchPointRef| {
                    let other = if arc(p) {
                        Center
                    } else if p.at == Start {
                        End
                    } else {
                        Start
                    };
                    segment(SketchSegmentRef::new(
                        p,
                        SketchPointRef::new(p.curve, other),
                    ))
                };
                solver::Constraint::Joint {
                    a: vector(a)?,
                    b: vector(b)?,
                    perpendicular: arc(a) != arc(b),
                }
            }
            SketchConstraintRule::Symmetric { a, b, axis } => solver::Constraint::Symmetric {
                a: point(a)?,
                b: point(b)?,
                axis: segment(axis)?,
            },
            SketchConstraintRule::Midpoint {
                point: at,
                segment: line,
            } => solver::Constraint::Midpoint {
                point: point(at)?,
                segment: segment(line)?,
            },
            SketchConstraintRule::Tangent(SketchTangency::SplineEnd {
                spline: a,
                neighbour: b,
            })
            | SketchConstraintRule::Coincident { a, b } => solver::Constraint::Coincident {
                a: point(a)?,
                b: point(b)?,
            },
            SketchConstraintRule::Fixed { point: at, x, y } => solver::Constraint::Fixed {
                point: point(at)?,
                x: x.value(),
                y: y.value(),
            },
            SketchConstraintRule::Distance { a, b, distance } => solver::Constraint::Distance {
                a: point(a)?,
                b: point(b)?,
                distance: distance.value(),
            },
            SketchConstraintRule::Horizontal { a, b } => solver::Constraint::Horizontal {
                a: point(a)?,
                b: point(b)?,
            },
            SketchConstraintRule::Vertical { a, b } => solver::Constraint::Vertical {
                a: point(a)?,
                b: point(b)?,
            },
            SketchConstraintRule::EqualLength { a, b } => solver::Constraint::EqualLength {
                a: segment(a)?,
                b: segment(b)?,
            },
            SketchConstraintRule::Perpendicular { a, b } => solver::Constraint::Perpendicular {
                a: segment(a)?,
                b: segment(b)?,
            },
            SketchConstraintRule::Parallel { a, b } => solver::Constraint::Parallel {
                a: segment(a)?,
                b: segment(b)?,
            },
            // Both vectors keep the direction they were written in, and the
            // angle crosses in radians as stored: this is the one family where
            // `from` and `to` are the vector and not just which Line.
            SketchConstraintRule::DirectedAngle { a, b, angle } => {
                solver::Constraint::DirectedAngle {
                    a: segment(a)?,
                    b: segment(b)?,
                    angle: angle.value(),
                }
            }
            // Stated as the two segments it names, in the order stored. The
            // solver reads neither the direction nor the order of the ends:
            // what it holds is the line, and the offset to it.
            SketchConstraintRule::Collinear { a, b } => solver::Constraint::Collinear {
                a: segment(a)?,
                b: segment(b)?,
            },
            ref other => {
                return Err(CadError::unsupported(format!(
                    "constraint {} is a {} constraint, which this build stores but cannot state to \
                     a solver",
                    self.names.constraint(constraint.id),
                    rule_name(other)
                )));
            }
        })
    }

    /// The solver's name for one of the document's points.
    fn point(
        &self,
        reference: SketchPointRef,
        constraint: StableEntityId,
    ) -> Result<solver::PointId> {
        self.point_of.get(&reference).copied().ok_or_else(|| {
            CadError::constraint(format!(
                "{} names {}, which is not a stored point of this sketch",
                self.names.constraint(constraint),
                self.names.point(reference)
            ))
        })
    }

    /// The solver's word for one of this sketch's circles.
    fn circle(
        &self,
        curve: StableEntityId,
        constraint: StableEntityId,
    ) -> Result<solver::CircleId> {
        self.circle_of.get(&curve).copied().ok_or_else(|| {
            CadError::constraint(format!(
                "{} gives a radius to {}, which is not a stored circle of this sketch",
                self.names.constraint(constraint),
                self.names.curve(curve)
            ))
        })
    }

    /// What an outcome means for the sketch it came from.
    ///
    /// Split out from [`solved`] so that the three answers can be gated
    /// directly, in any build, without a library to produce them.
    fn interpret(
        &self,
        sketch: &Sketch,
        id: ObjectId,
        outcome: solver::Outcome,
    ) -> Result<(Sketch, SketchSolveReport)> {
        match outcome {
            // A solved sketch is built, whether or not it was fully
            // constrained. An under-constrained sketch has coordinates that
            // satisfy everything said about it and freedom left over, and a
            // redundant one says something twice; neither is a reason to
            // refuse to draw what the user drew. Nothing here calls such a
            // sketch fully constrained, because nothing here says so at all;
            // it says how much freedom is left, and lets a reader conclude it.
            solver::Outcome::Solved(solution) => {
                let report = SketchSolveReport {
                    degrees_of_freedom: solution.degrees_of_freedom(),
                    redundant: self.named_in_document_order(sketch, solution.redundant())?,
                };
                Ok((self.apply(sketch, &solution)?, report))
            }

            // The one answer that names constraints which cannot all hold.
            // Every number in it was minted by `read` from a constraint of
            // this sketch, so it can be said in the document's words; the
            // facts are built here, where the sketch and the answer are both
            // in hand, and travel with the refusal because there is no scene
            // for them to travel in. Nothing partial is built either way.
            solver::Outcome::Conflicting { constraints, .. } => {
                let named = self.named_in_document_order(sketch, &constraints)?;
                let conflict = SketchConflict {
                    name: None,
                    sketch: id,
                    constraints: conflicting_constraints(sketch, &named, &self.names)?,
                };
                Err(CadError::constraint_because(conflict.to_string(), conflict))
            }

            // No coordinates. The solver has some — it minimised an error
            // function and stopped somewhere — and publishing them is the one
            // failure that turns a solver problem into a wrong drawing,
            // because a half-moved sketch extrudes into a solid that looks
            // finished.
            solver::Outcome::DidNotConverge { .. } => Err(CadError::constraint(
                "the sketch solver could not satisfy this sketch's constraints; where it stopped \
                 is not a solution and is not built",
            )),

            // An answer this build has no reading of. Described rather than
            // printed: a future outcome could carry the solver's own
            // identifiers, and debug-printing one here would publish them by
            // accident in exactly the situation nobody is looking at.
            _ => Err(CadError::unsupported(
                "the sketch solver gave an answer this build has no reading of, so this sketch is \
                 not built",
            )),
        }
    }

    /// The solved sketch: a clone of the stored one with new coordinates.
    fn apply(&self, sketch: &Sketch, solution: &solver::Solution) -> Result<Sketch> {
        self.check_joints(solution)?;
        let mut solved = sketch.clone();
        for curve in &mut solved.curves {
            // Preserve exact model coordinates, including the arc parameterisation.
            if curve.projection.is_some() {
                continue;
            }
            if let SketchGeometry::Ellipse { trim, angle, .. } = curve.geometry {
                use SketchPointSelector::*;
                let read = |s| {
                    let id = self.point_of[&SketchPointRef::new(curve.id, s)];
                    let p = solution
                        .position(id)
                        .ok_or_else(|| CadError::constraint("Missing solved ellipse point."))?;
                    ferritecad_kernel::PlanarPoint::new(p.x, p.y)
                };
                let center = read(Center)?;
                let a = read(AxisA)?;
                let b = read(AxisB)?;
                let direction = (a.y - center.y).atan2(a.x - center.x);
                let delta = direction - angle;
                let mut e = ferritecad_kernel::Ellipse {
                    center,
                    a: (a.x - center.x).hypot(a.y - center.y),
                    b: (b.x - center.x).hypot(b.y - center.y),
                    angle: angle + delta.sin().atan2(delta.cos()),
                    trim: None,
                };
                if let Some([start, end]) = trim {
                    let t = e.parameter(read(Start)?);
                    let sign = (end - start).signum();
                    let sweep =
                        ((e.parameter(read(End)?) - t) * sign).rem_euclid(std::f64::consts::TAU);
                    e.trim = Some([t, t + sign * sweep]);
                }
                e.validate()?;
                curve.geometry = SketchGeometry::Ellipse {
                    center: Point2::new(center.x, center.y)?,
                    semi_a: e.a,
                    semi_b: e.b,
                    angle: e.angle,
                    trim: e.trim,
                };
                continue;
            }
            if let SketchGeometry::Arc {
                start_angle,
                end_angle,
                ..
            } = curve.geometry
            {
                let id = self.arc_of[&curve.id];
                let name = self.names.curve(curve.id);
                let arc = solution.arc(id).ok_or_else(|| {
                    CadError::constraint(format!("the solver returned no arc for {name}"))
                })?;
                let center = solution.position(arc.center).ok_or_else(|| {
                    CadError::constraint(format!("the solver returned no centre for {name}"))
                })?;
                curve.geometry = solved_arc(
                    name,
                    end_angle < start_angle,
                    arc,
                    Point2::new(center.x, center.y)?,
                    self.tolerance,
                )?;
                continue;
            }
            if let Some(&id) = self.circle_of.get(&curve.id) {
                let answered = solution.circle(id).ok_or_else(|| {
                    CadError::constraint(format!(
                        "the solver returned no radius for {}, which it was asked about",
                        self.names.curve(curve.id)
                    ))
                })?;
                let SketchGeometry::Circle { radius, .. } = &mut curve.geometry else {
                    return Err(CadError::constraint(format!(
                        "the solver answered for {}, which is no longer one",
                        self.names.curve(curve.id)
                    )));
                };
                if !answered.radius.is_finite() || answered.radius <= 0.0 {
                    return Err(CadError::constraint(format!(
                        "the solver answered {} for the radius of {}, which is not a circle",
                        answered.radius,
                        self.names.curve(curve.id)
                    )));
                }
                *radius = answered.radius;
            }
            for selector in stored_points(&curve.geometry) {
                let reference = SketchPointRef::new(curve.id, selector);
                let Some(&id) = self.point_of.get(&reference) else {
                    continue;
                };
                let position = solution.position(id).ok_or_else(|| {
                    CadError::constraint(format!(
                        "the solver returned no position for {}, which it was asked about",
                        self.names.point(reference)
                    ))
                })?;
                write_point(
                    &mut curve.geometry,
                    selector,
                    Point2::new(position.x, position.y)?,
                )?;
            }
        }
        Ok(solved)
    }

    /// The document's names for the constraints a solve blamed, whichever
    /// way it blamed them.
    ///
    /// Every number the solver hands back is looked up, and a lookup that
    /// fails is a refusal rather than a gap. A constraint this sketch was
    /// never asked about, or one blamed twice, means the answer is about some
    /// other system than the one that was stated, and reporting the part that
    /// did resolve would publish a partial account of a sketch as a complete
    /// one.
    ///
    /// The order is read off the document. The numbers this module minted
    /// follow storage order today and the solver returns them sorted, so
    /// walking the answer would give the same list — and would give somebody
    /// else's list the moment either of those changed. What is promised is the
    /// order a person reading their own drawing sees, so that is what is
    /// computed.
    fn named_in_document_order(
        &self,
        sketch: &Sketch,
        blamed: &[solver::ConstraintId],
    ) -> Result<Vec<StableEntityId>> {
        let mut named = BTreeSet::new();
        for id in blamed {
            if self.pins.contains(id) {
                continue;
            }
            let Some(&constraint) = self.constraint_ref.get(id) else {
                // Said without the number. It is the one this module minted a
                // moment ago, and a message carrying it would invite a reader
                // to look for it in a sketch that has no such word.
                return Err(CadError::constraint(
                    "the solver blamed a constraint that this sketch never stated, so there is \
                     nothing this drawing could be told about it",
                ));
            };
            if !named.insert(constraint) {
                return Err(CadError::constraint(format!(
                    "the solver blamed {} more than once",
                    self.names.constraint(constraint)
                )));
            }
        }

        let mut remaining = named;
        Ok(sketch
            .constraints
            .iter()
            .filter(|constraint| remaining.remove(&constraint.id))
            .map(|constraint| constraint.id)
            .collect())
    }

    /// Why the solver would not answer, said in the document's words.
    ///
    /// Deliberately not `error.to_string()`. Several of the solver's own
    /// messages name the identifiers it was given, which are the ones this
    /// module minted a moment ago and will not mint again.
    fn refusal(&self, error: &solver::SolverError) -> CadError {
        match error {
            // The one refusal that is about this build rather than this
            // sketch. Nothing may fall back to arithmetic of its own here: a
            // second solver would be a second answer, and the whole point of
            // storing constraints is that the answer does not depend on which
            // build opened the file.
            solver::SolverError::Unavailable(unavailable) => CadError::unsupported(format!(
                "this sketch carries {} constraint(s) and {unavailable}",
                self.constraint_ref.len()
            )),
            solver::SolverError::UnknownCircle { constraint, .. } => CadError::constraint(format!(
                "{}. The circle is missing from the solver input",
                self.name(*constraint)
            )),
            solver::SolverError::UnknownArc { constraint, .. } => CadError::constraint(format!(
                "{}. The arc is missing from the solver input",
                self.name(*constraint)
            )),
            solver::SolverError::UnknownPoint { constraint, point } => {
                CadError::constraint(format!(
                    "constraint {} names {}, which the solver was not told about",
                    self.name(*constraint),
                    self.point_name(*point)
                ))
            }
            solver::SolverError::DuplicatePoint(point) => CadError::constraint(format!(
                "{} was stated to the solver more than once",
                self.point_name(*point)
            )),
            solver::SolverError::DuplicateConstraint(constraint) => CadError::constraint(format!(
                "constraint {} was stated to the solver more than once",
                self.name(*constraint)
            )),
            solver::SolverError::NotFinite(solver::NotFinite::PointCoordinate(point)) => {
                CadError::constraint(format!(
                    "{} has a coordinate that is not a number",
                    self.point_name(*point)
                ))
            }
            solver::SolverError::NotFinite(solver::NotFinite::ConstraintParameter(constraint)) => {
                CadError::constraint(format!(
                    "constraint {} carries a value that is not a number",
                    self.name(*constraint)
                ))
            }
            solver::SolverError::AngleOutOfRange(constraint) => CadError::constraint(format!(
                "constraint {} asks for a directed angle outside (-180°, 180°]",
                self.name(*constraint)
            )),
            solver::SolverError::DegenerateVector(constraint) => CadError::constraint(format!(
                "{}. The selected vector has no length and cannot define a direction",
                self.name(*constraint)
            )),
            solver::SolverError::Native(failure) => {
                CadError::constraint(format!("this sketch was refused: {failure}"))
            }
            // A starting state is never supplied from here, so these two
            // cannot arise; and a variant added to the solver's error later
            // would arrive with words this file has not read. Neither is
            // restated by printing the error, which is the one thing that
            // could carry a transient identifier out.
            solver::SolverError::StateSize { .. } | solver::SolverError::UnknownPointInState(_) => {
                CadError::constraint(
                    "the sketch solver was given a starting state it could not use",
                )
            }
            _ => CadError::constraint(
                "the sketch solver refused this sketch, for a reason this build cannot restate",
            ),
        }
    }

    /// The document's name for a constraint the solver blamed.
    fn name(&self, constraint: solver::ConstraintId) -> String {
        match self.constraint_ref.get(&constraint) {
            Some(id) => self.names.constraint(*id).to_owned(),
            // Unreachable while every constraint in the system came from
            // `read`. Said in words rather than by falling back to the
            // solver's number, which would publish exactly what this module
            // exists to keep to itself.
            None if self.pins.contains(&constraint) => "the projected geometry".to_string(),
            None => "a constraint this sketch does not hold".to_string(),
        }
    }

    fn point_name(&self, point: solver::PointId) -> String {
        match self.point_ref.get(&point) {
            Some(reference) => self.names.point(*reference),
            None => "a point this sketch does not hold".to_string(),
        }
    }
}

/// Restore the stored order before judging the continuous sweep. Endpoint
/// directions alone lose whole turns and cannot distinguish complementary arcs.
fn solved_arc(
    name: &str,
    clockwise: bool,
    arc: solver::Arc,
    center: Point2,
    tolerance: Tolerance,
) -> Result<SketchGeometry> {
    let (start, end) = if clockwise {
        (arc.end_angle, arc.start_angle)
    } else {
        (arc.start_angle, arc.end_angle)
    };
    let sweep = end - start;
    let radius = arc.radius;
    let refuse = |reason: &str| CadError::constraint(format!("{name} {reason}"));
    if radius <= tolerance.linear() {
        return Err(refuse(
            "collapsed to a radius at or below the linear tolerance",
        ));
    }
    if sweep.abs() * radius <= tolerance.linear() {
        return Err(refuse(
            "collapsed to a length at or below the linear tolerance",
        ));
    }
    if sweep.is_sign_negative() != clockwise {
        return Err(refuse("changed sweep direction"));
    }
    if sweep.abs() >= std::f64::consts::TAU {
        return Err(refuse("reached or exceeded a full turn"));
    }
    let start_angle = normalize_f64(start)?;
    Ok(SketchGeometry::Arc {
        center,
        radius,
        start_angle,
        end_angle: normalize_f64(start_angle + sweep)?,
    })
}

/// Where a stored point is now.
fn stored_coordinate(geometry: &SketchGeometry, selector: SketchPointSelector) -> Option<Point2> {
    if geometry.ellipse().is_some() {
        return geometry.ellipse_point(selector);
    }
    match (selector, geometry) {
        (SketchPointSelector::SplinePoint(id), SketchGeometry::Spline { points, .. }) => {
            points.iter().find(|p| p.id == id).map(|p| p.at)
        }
        (
            SketchPointSelector::At,
            SketchGeometry::Point { at } | SketchGeometry::Text { at, .. },
        ) => Some(*at),
        (SketchPointSelector::Start, SketchGeometry::Bezier { poles }) => Some(poles[0]),
        (SketchPointSelector::End, SketchGeometry::Bezier { poles }) => Some(poles[3]),
        (SketchPointSelector::Start, SketchGeometry::Line { start, .. }) => Some(*start),
        (SketchPointSelector::End, SketchGeometry::Line { end, .. }) => Some(*end),
        (
            SketchPointSelector::Center,
            SketchGeometry::Circle { center, .. } | SketchGeometry::Arc { center, .. },
        ) => Some(*center),
        (
            SketchPointSelector::Start | SketchPointSelector::End,
            SketchGeometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            },
        ) => {
            let angle = if selector == SketchPointSelector::Start {
                start_angle
            } else {
                end_angle
            };
            let (sin, cos) = angle.sin_cos();
            Some(Point2 {
                x: center.x + radius * cos,
                y: center.y + radius * sin,
            })
        }
        _ => None,
    }
}

/// What to call a rule in a message about it.
fn rule_name(rule: &SketchConstraintRule) -> &'static str {
    match rule {
        SketchConstraintRule::Coincident { .. } => "coincident",
        SketchConstraintRule::Fixed { .. } => "fixed",
        SketchConstraintRule::RadiusDifference { .. } => "radius difference",
        SketchConstraintRule::PointLineDistance { .. } => "point-line distance",
        SketchConstraintRule::Distance { .. } => "distance",
        SketchConstraintRule::Horizontal { .. } => "horizontal",
        SketchConstraintRule::Vertical { .. } => "vertical",
        SketchConstraintRule::EqualLength { .. } => "equal length",
        SketchConstraintRule::Perpendicular { .. } => "perpendicular",
        SketchConstraintRule::Parallel { .. } => "parallel",
        SketchConstraintRule::DirectedAngle { .. } => "directed angle",
        SketchConstraintRule::Collinear { .. } => "collinear",
        SketchConstraintRule::Tangent(_) => "tangent",
        SketchConstraintRule::Symmetric { .. } => "symmetric",
        SketchConstraintRule::Midpoint { .. } => "midpoint",
        SketchConstraintRule::PointOnCurve { .. } => "point on curve",
        _ => "kind this build does not name",
    }
}

#[cfg(test)]
mod tests {
    // A test asserting the shape of a value has nowhere to return an error to.
    #![allow(clippy::panic)]

    use super::*;
    use ferritecad_document::{SketchCurve, SketchSegmentRef};
    use ferritecad_types::{ErrorKind, ObjectId};

    fn line(id: StableEntityId, start: (f64, f64), end: (f64, f64)) -> SketchCurve {
        SketchCurve {
            projection: None,
            id,
            construction: false,
            geometry: SketchGeometry::Line {
                start: Point2::new(start.0, start.1).expect("finite"),
                end: Point2::new(end.0, end.1).expect("finite"),
            },
        }
    }

    fn point(id: StableEntityId, at: (f64, f64)) -> SketchCurve {
        SketchCurve {
            projection: None,
            id,
            construction: false,
            geometry: SketchGeometry::Point {
                at: Point2::new(at.0, at.1).expect("finite"),
            },
        }
    }

    fn sketch(curves: Vec<SketchCurve>, constraints: Vec<SketchConstraint>) -> Sketch {
        Sketch {
            plane: ObjectId::new(),
            curves,
            constraints,
        }
    }

    fn at(curve: StableEntityId, selector: SketchPointSelector) -> SketchPointRef {
        SketchPointRef::new(curve, selector)
    }

    fn rule(rule: SketchConstraintRule) -> SketchConstraint {
        SketchConstraint {
            id: StableEntityId::new(),
            rule,
        }
    }

    #[test]
    fn ellipse_arc_keeps_concentricity_and_both_axis_contacts_after_a_resize() -> Result<()> {
        use ferritecad_document::{Expression, SketchConstraintRule as R, SketchPointSelector::*};
        if !crate::solver_available() {
            return Ok(());
        }
        let [id, circle, a, b] = [(); 4].map(|_| StableEntityId::new());
        let center = Point2::new(0., 0.)?;
        let arc = SketchCurve {
            id,
            projection: None,
            construction: false,
            geometry: SketchGeometry::Ellipse {
                center,
                semi_a: 7.,
                semi_b: 4.,
                angle: 0.,
                trim: Some([1., -0.7]),
            },
        };
        let ring = SketchCurve {
            id: circle,
            projection: None,
            construction: false,
            geometry: SketchGeometry::Circle { center, radius: 1. },
        };
        let mut s = sketch(
            vec![arc, ring, point(a, (7., 0.)), point(b, (0., -4.))],
            vec![],
        );
        let joins = [
            (Center, at(circle, Center)),
            (AxisA, at(a, At)),
            (OppositeB, at(b, At)),
        ];
        for (tip, b) in joins {
            s.constraints
                .push(rule(R::Coincident { a: at(id, tip), b }));
        }
        s.constraints.push(rule(R::Distance {
            a: at(id, Center),
            b: at(id, AxisA),
            distance: Expression::constant(5.)?,
        }));
        let (solved, _) = solved(&s, ObjectId::new())?.expect("rules");
        let g = &solved.curves[0].geometry;
        for ((tip, _), other) in joins.into_iter().zip(&solved.curves[1..]) {
            let p = g.ellipse_point(tip).expect("handle");
            let q = match other.geometry {
                SketchGeometry::Circle { center, .. } => center,
                SketchGeometry::Point { at } => at,
                _ => unreachable!(),
            };
            assert!((p.x - q.x).hypot(p.y - q.y) < 1e-7);
        }
        let e = g.ellipse().expect("arc");
        assert!((e.a - 5.).abs() < 1e-7);
        let [start, end] = e.trim.expect("trim");
        assert!(start > end && start - end < std::f64::consts::PI);
        Ok(())
    }

    #[test]
    fn ellipse_tangents_stay_on_the_drawn_side_after_resizing() -> Result<()> {
        use ferritecad_document::{Expression, SketchConstraintRule as R, SketchPointSelector::*};
        if !crate::solver_available() {
            return Ok(());
        }
        let mut seed = 1741u32;
        let mut random = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            f64::from(seed) / f64::from(u32::MAX)
        };
        for i in 0..200 {
            let (id, l) = (StableEntityId::new(), StableEntityId::new());
            let (a, b, angle, t) = (
                3. + 17. * random(),
                3. + 17. * random(),
                6. * random(),
                6. * random(),
            );
            let center = Point2::new(30. * random(), 30. * random())?;
            let geometry = SketchGeometry::Ellipse {
                center,
                semi_a: a,
                semi_b: b,
                angle,
                trim: None,
            };
            let e = geometry.ellipse().expect("ellipse");
            let p = e.point(t);
            let d = e.vector(t + std::f64::consts::FRAC_PI_2);
            let axes = [a * (0.8 + 0.4 * random()), b * (0.8 + 0.4 * random())];
            let mut s = sketch(
                vec![
                    SketchCurve {
                        id,
                        construction: false,
                        projection: None,
                        geometry,
                    },
                    line(l, (p.x - d.x, p.y - d.y), (p.x + d.x, p.y + d.y)),
                ],
                vec![rule(R::Tangent(SketchTangency::Curves {
                    curve_a: id,
                    curve_b: l,
                }))],
            );
            for (tip, value) in [AxisA, AxisB].into_iter().zip(axes) {
                s.constraints.push(rule(R::Distance {
                    a: at(id, Center),
                    b: at(id, tip),
                    distance: Expression::constant(value)?,
                }));
            }
            let (result, _) = solved(&s, ObjectId::new())?.expect("rules");
            let answer = result.curves[0].geometry.ellipse().expect("ellipse");
            assert!(
                (answer.a - axes[0]).abs() < 1e-7 && (answer.b - axes[1]).abs() < 1e-7,
                "case {i}"
            );
            let SketchGeometry::Line { start, end } = result.curves[1].geometry else {
                unreachable!()
            };
            let u = answer.local(ferritecad_kernel::PlanarPoint::new(start.x, start.y)?);
            let v = answer.local(ferritecad_kernel::PlanarPoint::new(end.x, end.y)?);
            let height = (u.x * v.y - u.y * v.x) / (v.x - u.x).hypot(v.y - u.y);
            assert!(
                (height - 1.).abs() < 1e-7,
                "case {i} has signed distance {height}"
            );
        }
        Ok(())
    }

    #[test]
    fn spline_rules_follow_the_same_internal_point_after_neighbour_edits() -> Result<()> {
        use SketchConstraintRule as R;
        use ferritecad_document::{Expression, SplinePoint};
        if !solver::is_available() {
            return Ok(());
        }
        let [id, edge] = std::array::from_fn(|_| StableEntityId::new());
        let make = |x, y| SplinePoint {
            id: StableEntityId::new(),
            at: Point2 { x, y },
        };
        let mut points = vec![make(0., -2.), make(3., 2.), make(8., 1.), make(12., 0.)];
        let reference = |p: SplinePoint| at(id, SketchPointSelector::SplinePoint(p.id));
        let a = reference(points[1]);
        let b = reference(points[2]);
        let end = at(edge, SketchPointSelector::End);
        let constraints = vec![
            rule(R::Fixed {
                point: a,
                x: Expression::constant(4.)?,
                y: Expression::constant(3.)?,
            }),
            rule(R::Horizontal { a, b }),
            rule(R::Distance {
                a,
                b,
                distance: Expression::constant(5.)?,
            }),
            rule(R::Coincident { a: b, b: end }),
        ];
        for i in 0..3 {
            match i {
                1 => points.insert(1, make(1., 0.)),
                2 => {
                    points.remove(1);
                }
                _ => {}
            }
            let spline = SketchCurve {
                projection: None,
                id,
                construction: false,
                geometry: SketchGeometry::Spline {
                    points: points.clone(),
                    closed: false,
                },
            };
            let drawing = sketch(
                vec![spline, line(edge, (10., 8.), (8., 2.))],
                constraints.clone(),
            );
            let (answer, report) = solved(&drawing, ObjectId::new())?.expect("constrained");
            assert!(report.redundant().is_empty());
            for (p, x, y) in [
                (a, 4., 3.),
                (b, 9., 3.),
                (end, 9., 3.),
                (reference(points[0]), 0., -2.),
            ] {
                let geometry = &answer
                    .curves
                    .iter()
                    .find(|c| c.id == p.curve)
                    .expect("curve")
                    .geometry;
                let q = stored_coordinate(geometry, p.at).expect("same point");
                assert!((q.x - x).hypot(q.y - y) < 1e-7, "{p} solved to {q:?}");
            }
        }
        Ok(())
    }

    #[test]
    fn display_numbers_follow_each_kind_and_keep_segment_direction() {
        let [a, p, b, c] = std::array::from_fn(|_| StableEntityId::new());
        let start = at(c, SketchPointSelector::Start);
        let end = at(c, SketchPointSelector::End);
        let s = sketch(
            vec![
                line(a, (0., 0.), (1., 0.)),
                point(p, (1., 2.)),
                line(b, (1., 0.), (1., 1.)),
                line(c, (1., 1.), (0., 1.)),
            ],
            vec![
                rule(SketchConstraintRule::Horizontal { a: start, b: end }),
                rule(SketchConstraintRule::Coincident {
                    a: at(p, SketchPointSelector::At),
                    b: start,
                }),
                rule(SketchConstraintRule::Parallel {
                    a: SketchSegmentRef::new(end, start),
                    b: SketchSegmentRef::new(
                        at(b, SketchPointSelector::Start),
                        at(b, SketchPointSelector::End),
                    ),
                }),
            ],
        );
        let names = Names::new(&s, SketchUnits::default());
        let labels: Vec<_> = s
            .constraints
            .iter()
            .map(|rule| names.constraint(rule.id))
            .collect();
        assert_eq!(
            labels,
            [
                "Horizontal on Line 3",
                "Coincident: Point 1, Line 3 start",
                "Parallel on Line 3 end to Line 3 start and Line 2"
            ]
        );
    }

    #[test]
    fn deleting_line_two_renumbers_the_third_without_retargeting_or_moving_it() {
        use SketchPointSelector::{End, Start};
        let [a, b, c, d] = std::array::from_fn(|_| StableEntityId::new());
        let mut drawing = sketch(
            vec![
                line(a, (0., 0.), (1., 0.)),
                line(b, (1., 0.), (1., 1.)),
                line(c, (1., 1.), (0., 2.)),
                line(d, (0., 1.), (0., 0.)),
            ],
            vec![rule(SketchConstraintRule::Horizontal {
                a: at(c, Start),
                b: at(c, End),
            })],
        );
        let original = drawing.clone();
        let constraint = drawing.constraints[0].id;
        assert_eq!(
            Names::new(&drawing, SketchUnits::default()).constraint(constraint),
            "Horizontal on Line 3"
        );
        drawing.curves.remove(1);
        assert_eq!(
            Names::new(&drawing, SketchUnits::default()).constraint(constraint),
            "Horizontal on Line 2"
        );
        assert_eq!(drawing.constraints, original.constraints);
        if solver::is_available() {
            let id = ObjectId::new();
            let solve = |s| solved(s, id).expect("solves").expect("constrained").0;
            let mut expected = solve(&original);
            assert_ne!(expected.curves[2], original.curves[2]);
            expected.curves.remove(1);
            assert_eq!(solve(&drawing), expected);
        }
    }

    #[test]
    fn dimensions_use_the_same_short_values_as_the_drawing() {
        let [a, b] = std::array::from_fn(|_| StableEntityId::new());
        let segment = |id| {
            SketchSegmentRef::new(
                at(id, SketchPointSelector::Start),
                at(id, SketchPointSelector::End),
            )
        };
        let drawing = sketch(
            vec![line(a, (0., 0.), (1., 0.)), line(b, (0., 0.), (1., 1.))],
            vec![],
        );
        let names = Names::new(&drawing, SketchUnits::default());
        assert_eq!(
            names.rule(&SketchConstraintRule::DirectedAngle {
                a: segment(a),
                b: segment(b),
                angle: ferritecad_document::Expression::constant(30_f64.to_radians())
                    .expect("angle")
            }),
            "Directed angle 30° from Line 1 to Line 2"
        );
        assert_eq!(
            names.rule(&SketchConstraintRule::Distance {
                a: segment(a).from,
                b: segment(a).to,
                distance: ferritecad_document::Expression::constant(0.1 + 0.2).expect("distance")
            }),
            "Distance 0.3 mm between Line 1 start and Line 1 end"
        );
    }

    #[test]
    fn tangency_refusals_name_the_circular_operand_without_solver_ids() {
        let [a, b, c] = std::array::from_fn(|_| StableEntityId::new());
        let circle = |id, x| SketchCurve {
            projection: None,
            id,
            construction: true,
            geometry: SketchGeometry::Circle {
                center: Point2::new(x, 2.).expect("finite"),
                radius: 2.,
            },
        };
        let arc = SketchCurve {
            projection: None,
            id: c,
            construction: true,
            geometry: SketchGeometry::Arc {
                center: Point2::new(3., 2.).expect("finite"),
                radius: 2.,
                start_angle: 0.,
                end_angle: std::f64::consts::PI,
            },
        };
        for (round, label, reason) in [
            (circle(c, 3.), "Circle 2", "The circle"),
            (arc, "Arc 1", "The arc"),
        ] {
            let is_arc = matches!(round.geometry, SketchGeometry::Arc { .. });
            let drawing = sketch(
                vec![circle(a, 0.), line(b, (0., 0.), (1., 0.)), round],
                vec![rule(SketchConstraintRule::Tangent(
                    SketchTangency::Curves {
                        curve_a: b,
                        curve_b: c,
                    },
                ))],
            );
            let translation = Translation::read(&drawing).expect("translates");
            let constraint = stated_at(&translation, 0);
            let error = if is_arc {
                solver::SolverError::UnknownArc {
                    constraint,
                    arc: solver::ArcId(42),
                }
            } else {
                solver::SolverError::UnknownCircle {
                    constraint,
                    circle: solver::CircleId(42),
                }
            };
            assert_eq!(
                translation.refusal(&error).to_string(),
                format!(
                    "constraint problem: Tangent: Line 1 and {label}. {reason} is missing from the solver input"
                )
            );
        }
    }

    /// The solver's name for a point, looked up the way the answer will be.
    fn named(translation: &Translation, reference: SketchPointRef) -> solver::PointId {
        *translation
            .point_of
            .get(&reference)
            .expect("the translation states every stored point")
    }

    fn only_constraint(translation: &Translation) -> solver::Constraint {
        let stated = translation.stated().constraints();
        assert_eq!(stated.len(), 1, "this fixture states one constraint");
        stated[0].1
    }

    // -----------------------------------------------------------------
    // Points
    // -----------------------------------------------------------------

    #[test]
    fn every_stored_point_of_every_curve_gets_an_identifier_of_its_own() {
        use SketchPointSelector::{At, End, Start};
        let (a, b, c) = (
            StableEntityId::new(),
            StableEntityId::new(),
            StableEntityId::new(),
        );
        let mut guide = line(c, (5.0, 5.0), (6.0, 6.0));
        guide.construction = true;

        let sketch = sketch(
            vec![line(a, (0.0, 0.0), (1.0, 2.0)), point(b, (3.0, 4.0)), guide],
            vec![rule(SketchConstraintRule::Coincident {
                a: at(a, Start),
                b: at(b, At),
            })],
        );
        let translation = Translation::read(&sketch).expect("translates");

        // Two for the line, one for the point, two for the construction line.
        assert_eq!(translation.stated().points().len(), 5);
        for reference in [
            at(a, Start),
            at(a, End),
            at(b, At),
            at(c, Start),
            at(c, End),
        ] {
            assert!(
                translation.point_of.contains_key(&reference),
                "{reference} was never stated to the solver"
            );
        }

        // Construction geometry is stated alongside model geometry. A sketch
        // is usually held together by its guides, and a solve that dropped
        // them would lose its skeleton while keeping its skin.
        assert!(translation.point_of.contains_key(&at(c, Start)));
    }

    #[test]
    fn the_stated_coordinate_is_the_one_the_document_stores() {
        use SketchPointSelector::{End, Start};
        let a = StableEntityId::new();
        let sketch = sketch(
            vec![line(a, (1.5, -2.5), (30.0, 40.0))],
            vec![rule(SketchConstraintRule::Horizontal {
                a: at(a, Start),
                b: at(a, End),
            })],
        );
        let translation = Translation::read(&sketch).expect("translates");

        let start = named(&translation, at(a, Start));
        let end = named(&translation, at(a, End));
        let position = |id| {
            *translation
                .stated()
                .points()
                .iter()
                .find(|p| p.point == id)
                .expect("stated")
        };
        assert_eq!((position(start).x, position(start).y), (1.5, -2.5));
        assert_eq!((position(end).x, position(end).y), (30.0, 40.0));
    }

    #[test]
    fn two_points_at_the_same_place_stay_two_points() {
        // The one thing a translation must never decide on the user's behalf.
        // Welding by coordinate would silently satisfy a coincidence nobody
        // stated, and would make a sketch whose corners happen to touch
        // unbreakable — the drag that pulls them apart could not be expressed.
        use SketchPointSelector::{End, Start};
        let (a, b) = (StableEntityId::new(), StableEntityId::new());
        let sketch = sketch(
            vec![
                line(a, (0.0, 0.0), (10.0, 0.0)),
                line(b, (10.0, 0.0), (10.0, 10.0)),
            ],
            vec![rule(SketchConstraintRule::Coincident {
                a: at(a, End),
                b: at(b, Start),
            })],
        );
        let translation = Translation::read(&sketch).expect("translates");

        assert_eq!(translation.stated().points().len(), 4);
        assert_ne!(
            named(&translation, at(a, End)),
            named(&translation, at(b, Start)),
            "two coincident corners were welded into one point"
        );
    }

    /// A circle states three unknowns: its centre as a point, its radius as a
    /// scalar of its own.
    #[test]
    fn a_circle_states_its_centre_as_a_point_and_its_radius_as_a_scalar() {
        let circle = StableEntityId::new();
        let sketch = sketch(
            vec![SketchCurve {
                projection: None,
                id: circle,
                construction: false,
                geometry: SketchGeometry::Circle {
                    center: Point2::new(1.0, 2.0).expect("finite"),
                    radius: 3.0,
                },
            }],
            Vec::new(),
        );
        let translation = Translation::read(&sketch).expect("translates");
        let stated = translation.stated();
        // One point, and it is the centre: a circle adds no invented rim point
        // to stand in for its radius.
        assert_eq!(stated.points().len(), 1);
        assert_eq!((stated.points()[0].x, stated.points()[0].y), (1.0, 2.0));
        assert_eq!(stated.circles().len(), 1);
        assert_eq!(stated.circles()[0].radius, 3.0);
        assert_eq!(stated.circles()[0].center, stated.points()[0].point);
        // And the centre is reachable by the word the document uses for it.
        let reference = SketchPointRef::new(circle, SketchPointSelector::Center);
        assert_eq!(
            translation.point(reference, StableEntityId::new()).ok(),
            Some(stated.points()[0].point)
        );
    }

    // -----------------------------------------------------------------
    // The eight families
    // -----------------------------------------------------------------

    #[test]
    fn every_family_becomes_the_constraint_that_means_it() {
        use SketchPointSelector::{At, End, Start};
        let (a, b) = (StableEntityId::new(), StableEntityId::new());
        let pin = StableEntityId::new();
        let curves = || {
            vec![
                line(a, (0.0, 0.0), (10.0, 0.0)),
                line(b, (10.0, 0.0), (10.0, 8.0)),
                point(pin, (2.0, 3.0)),
            ]
        };
        let seg = |edge| SketchSegmentRef::new(at(edge, Start), at(edge, End));

        // Each family, and what it must become. Written out rather than
        // generated: the whole risk here is that a family is translated into
        // the constraint next to it, and a table that built both sides from
        // one description could not tell.
        /// What one family is, and what it must have become.
        type Case = (
            SketchConstraintRule,
            Box<dyn Fn(&Translation) -> solver::Constraint>,
        );

        let cases: Vec<Case> = vec![
            (
                SketchConstraintRule::Coincident {
                    a: at(a, End),
                    b: at(b, Start),
                },
                Box::new(move |t: &Translation| solver::Constraint::Coincident {
                    a: named(t, at(a, End)),
                    b: named(t, at(b, Start)),
                }),
            ),
            (
                SketchConstraintRule::Fixed {
                    point: at(pin, At),
                    x: ferritecad_document::Expression::constant(4.5).expect("finite constant"),
                    y: ferritecad_document::Expression::constant(-6.25).expect("finite constant"),
                },
                Box::new(move |t: &Translation| solver::Constraint::Fixed {
                    point: named(t, at(pin, At)),
                    x: 4.5,
                    y: -6.25,
                }),
            ),
            (
                SketchConstraintRule::Distance {
                    a: at(a, Start),
                    b: at(a, End),
                    distance: ferritecad_document::Expression::constant(62.5)
                        .expect("finite constant"),
                },
                Box::new(move |t: &Translation| solver::Constraint::Distance {
                    a: named(t, at(a, Start)),
                    b: named(t, at(a, End)),
                    distance: 62.5,
                }),
            ),
            (
                SketchConstraintRule::Horizontal {
                    a: at(a, Start),
                    b: at(a, End),
                },
                Box::new(move |t: &Translation| solver::Constraint::Horizontal {
                    a: named(t, at(a, Start)),
                    b: named(t, at(a, End)),
                }),
            ),
            (
                SketchConstraintRule::Vertical {
                    a: at(b, Start),
                    b: at(b, End),
                },
                Box::new(move |t: &Translation| solver::Constraint::Vertical {
                    a: named(t, at(b, Start)),
                    b: named(t, at(b, End)),
                }),
            ),
            (
                SketchConstraintRule::EqualLength {
                    a: seg(a),
                    b: seg(b),
                },
                Box::new(move |t: &Translation| solver::Constraint::EqualLength {
                    a: (named(t, at(a, Start)), named(t, at(a, End))),
                    b: (named(t, at(b, Start)), named(t, at(b, End))),
                }),
            ),
            (
                SketchConstraintRule::Perpendicular {
                    a: seg(a),
                    b: seg(b),
                },
                Box::new(move |t: &Translation| solver::Constraint::Perpendicular {
                    a: (named(t, at(a, Start)), named(t, at(a, End))),
                    b: (named(t, at(b, Start)), named(t, at(b, End))),
                }),
            ),
            (
                SketchConstraintRule::Parallel {
                    a: seg(a),
                    b: seg(b),
                },
                Box::new(move |t: &Translation| solver::Constraint::Parallel {
                    a: (named(t, at(a, Start)), named(t, at(a, End))),
                    b: (named(t, at(b, Start)), named(t, at(b, End))),
                }),
            ),
        ];

        assert_eq!(cases.len(), 8, "there are eight families and no more");

        for (family, expected) in cases {
            let sketch = sketch(curves(), vec![rule(family.clone())]);
            let translation = Translation::read(&sketch).expect("translates");
            assert_eq!(
                only_constraint(&translation),
                expected(&translation),
                "{family:?} was not stated as itself"
            );
        }
    }

    #[test]
    fn a_segments_ends_are_not_exchanged() {
        // Perpendicularity and parallelism do not care which way a segment
        // runs, so an exchange here is invisible in those two families and
        // wrong in the answer's provenance. Stated against the one family
        // where the direction is checkable at all: what `a` and `b` are.
        use SketchPointSelector::{End, Start};
        let (a, b) = (StableEntityId::new(), StableEntityId::new());
        let sketch = sketch(
            vec![
                line(a, (0.0, 0.0), (10.0, 0.0)),
                line(b, (10.0, 0.0), (10.0, 8.0)),
            ],
            vec![rule(SketchConstraintRule::EqualLength {
                a: SketchSegmentRef::new(at(a, Start), at(a, End)),
                b: SketchSegmentRef::new(at(b, End), at(b, Start)),
            })],
        );
        let translation = Translation::read(&sketch).expect("translates");

        let solver::Constraint::EqualLength {
            a: first,
            b: second,
        } = only_constraint(&translation)
        else {
            panic!("equal length must become equal length");
        };
        assert_eq!(
            first,
            (
                named(&translation, at(a, Start)),
                named(&translation, at(a, End))
            )
        );
        assert_eq!(
            second,
            (
                named(&translation, at(b, End)),
                named(&translation, at(b, Start))
            ),
            "the second segment was stated the way round it was not written"
        );
    }

    /// §31F: both vectors cross in the direction they were written, the angle
    /// crosses in the radians stored, and neither is sorted away.
    #[test]
    fn a_directed_angle_keeps_both_directions_and_crosses_in_radians() {
        use SketchPointSelector::{End, Start};
        let (a, b) = (StableEntityId::new(), StableEntityId::new());
        let curves = || {
            vec![
                line(a, (0.0, 0.0), (10.0, 0.0)),
                line(b, (10.0, 0.0), (10.0, 8.0)),
            ]
        };
        let seg = |c, from, to| SketchSegmentRef::new(at(c, from), at(c, to));
        for (first, second, angle) in [
            (seg(a, Start, End), seg(b, Start, End), 0.5),
            (seg(a, End, Start), seg(b, Start, End), -2.5),
            (seg(b, Start, End), seg(a, Start, End), -0.5),
            (seg(a, Start, End), seg(b, End, Start), std::f64::consts::PI),
        ] {
            let translation = Translation::read(&sketch(
                curves(),
                vec![rule(SketchConstraintRule::DirectedAngle {
                    a: first,
                    b: second,
                    angle: ferritecad_document::Expression::constant(angle)
                        .expect("finite constant"),
                })],
            ))
            .expect("translates");
            let ends =
                |s: SketchSegmentRef| (named(&translation, s.from), named(&translation, s.to));
            assert_eq!(
                only_constraint(&translation),
                solver::Constraint::DirectedAngle {
                    a: ends(first),
                    b: ends(second),
                    angle,
                },
                "a directed angle was not stated as itself, in the way round it was written"
            );
        }
        // And the two new refusals are said about the document's own constraint.
        let (_, translation, _) = four_constraints();
        for (error, reason) in [
            (
                solver::SolverError::AngleOutOfRange(solver::ConstraintId(0)),
                "directed angle",
            ),
            (
                solver::SolverError::DegenerateVector(solver::ConstraintId(0)),
                "no length",
            ),
        ] {
            let refusal = translation.refusal(&error);
            let message = refusal.to_string();
            assert!(
                message.contains("Horizontal on Line 1") && message.contains(reason),
                "{message}"
            );
            assert!(SketchConflict::of(&refusal).is_none());
        }
    }

    /// §31G: a collinearity crosses as the two segments it names, in the order
    /// stored, and stays distinct from a Parallel on the same pair.
    #[test]
    fn a_collinear_is_stated_as_the_two_segments_it_names_and_not_as_a_parallel() {
        use SketchPointSelector::{End, Start};
        let (a, b) = (StableEntityId::new(), StableEntityId::new());
        let curves = || {
            vec![
                line(a, (0.0, 0.0), (10.0, 0.0)),
                line(b, (20.0, 5.0), (30.0, 5.0)),
            ]
        };
        let seg = |c, from, to| SketchSegmentRef::new(at(c, from), at(c, to));
        for (first, second) in [
            (seg(a, Start, End), seg(b, Start, End)),
            (seg(b, Start, End), seg(a, Start, End)),
            (seg(a, End, Start), seg(b, Start, End)),
            (seg(a, Start, End), seg(b, End, Start)),
        ] {
            let translation = Translation::read(&sketch(
                curves(),
                vec![rule(SketchConstraintRule::Collinear {
                    a: first,
                    b: second,
                })],
            ))
            .expect("translates");
            let ends =
                |s: SketchSegmentRef| (named(&translation, s.from), named(&translation, s.to));
            let expected = solver::Constraint::Collinear {
                a: ends(first),
                b: ends(second),
            };
            assert_eq!(only_constraint(&translation), expected);
            assert_ne!(
                only_constraint(&translation),
                solver::Constraint::Parallel {
                    a: ends(first),
                    b: ends(second),
                },
                "a collinearity was stated as a Parallel, which drops its offset"
            );
        }
    }

    #[test]
    fn a_fixed_pin_keeps_x_as_x() {
        let pin = StableEntityId::new();
        let sketch = sketch(
            vec![point(pin, (0.0, 0.0))],
            vec![rule(SketchConstraintRule::Fixed {
                point: at(pin, SketchPointSelector::At),
                x: ferritecad_document::Expression::constant(3.0).expect("finite constant"),
                y: ferritecad_document::Expression::constant(91.0).expect("finite constant"),
            })],
        );
        let translation = Translation::read(&sketch).expect("translates");
        let solver::Constraint::Fixed { x, y, .. } = only_constraint(&translation) else {
            panic!("a pin must become a pin");
        };
        assert_eq!((x, y), (3.0, 91.0), "the pin's coordinates were exchanged");
    }

    #[test]
    fn a_distance_crosses_in_the_units_it_was_written_in() {
        let a = StableEntityId::new();
        let sketch = sketch(
            vec![line(a, (0.0, 0.0), (1.0, 0.0))],
            vec![rule(SketchConstraintRule::Distance {
                a: at(a, SketchPointSelector::Start),
                b: at(a, SketchPointSelector::End),
                distance: ferritecad_document::Expression::constant(61.75)
                    .expect("finite constant"),
            })],
        );
        let translation = Translation::read(&sketch).expect("translates");
        let solver::Constraint::Distance { distance, .. } = only_constraint(&translation) else {
            panic!("a distance must become a distance");
        };
        assert_eq!(distance, 61.75);
    }

    // -----------------------------------------------------------------
    // Storage order means nothing
    // -----------------------------------------------------------------

    #[test]
    fn reordering_the_curves_moves_no_point() {
        use SketchPointSelector::{End, Start};
        let (a, b) = (StableEntityId::new(), StableEntityId::new());
        let curves = vec![
            line(a, (0.0, 0.0), (10.0, 0.0)),
            line(b, (10.0, 0.0), (10.0, 8.0)),
        ];
        let constraints = vec![rule(SketchConstraintRule::Coincident {
            a: at(a, End),
            b: at(b, Start),
        })];

        let forwards =
            Translation::read(&sketch(curves.clone(), constraints.clone())).expect("translates");
        let mut reversed_curves = curves;
        reversed_curves.reverse();
        let backwards =
            Translation::read(&sketch(reversed_curves, constraints)).expect("translates");

        // The numbers differ, because they follow storage order and are thrown
        // away. What each of them means does not.
        let coordinate = |t: &Translation, reference| {
            let id = named(t, reference);
            let position = t
                .stated()
                .points()
                .iter()
                .find(|p| p.point == id)
                .copied()
                .expect("stated");
            (position.x, position.y)
        };
        for reference in [at(a, Start), at(a, End), at(b, Start), at(b, End)] {
            assert_eq!(
                coordinate(&forwards, reference),
                coordinate(&backwards, reference),
                "{reference} moved when the storage order changed"
            );
        }
    }

    // -----------------------------------------------------------------
    // Writing an answer back
    // -----------------------------------------------------------------

    #[test]
    fn each_selector_writes_the_field_it_names() {
        let mut geometry = SketchGeometry::Line {
            start: Point2::ORIGIN,
            end: Point2::ORIGIN,
        };
        write_point(
            &mut geometry,
            SketchPointSelector::Start,
            Point2::new(1.0, 2.0).expect("finite"),
        )
        .expect("a line has a start");
        write_point(
            &mut geometry,
            SketchPointSelector::End,
            Point2::new(3.0, 4.0).expect("finite"),
        )
        .expect("a line has an end");

        let SketchGeometry::Line { start, end } = geometry else {
            panic!("a line stays a line");
        };
        assert_eq!(
            (start.x, start.y),
            (1.0, 2.0),
            "start took the end's answer"
        );
        assert_eq!((end.x, end.y), (3.0, 4.0), "end took the start's answer");

        let mut standalone = SketchGeometry::Point { at: Point2::ORIGIN };
        write_point(
            &mut standalone,
            SketchPointSelector::At,
            Point2::new(5.0, 6.0).expect("finite"),
        )
        .expect("a point has a position");
        let SketchGeometry::Point { at } = standalone else {
            panic!("a point stays a point");
        };
        assert_eq!((at.x, at.y), (5.0, 6.0));
    }

    #[test]
    fn a_selector_that_does_not_fit_its_geometry_is_refused() {
        let mut geometry = SketchGeometry::Point { at: Point2::ORIGIN };
        let error = write_point(
            &mut geometry,
            SketchPointSelector::Start,
            Point2::new(1.0, 1.0).expect("finite"),
        )
        .expect_err("a point has no start");
        assert_eq!(error.kind(), ErrorKind::Constraint);
    }

    // -----------------------------------------------------------------
    // The three answers
    // -----------------------------------------------------------------

    /// A plate with one constraint, and the translation of it.
    fn one_constraint() -> (Sketch, Translation, StableEntityId) {
        let a = StableEntityId::new();
        let sketch = sketch(
            vec![line(a, (0.0, 0.0), (10.0, 0.0))],
            vec![rule(SketchConstraintRule::Horizontal {
                a: at(a, SketchPointSelector::Start),
                b: at(a, SketchPointSelector::End),
            })],
        );
        let id = sketch.constraints[0].id;
        let translation = Translation::read(&sketch).expect("translates");
        (sketch, translation, id)
    }

    #[test]
    fn a_conflict_is_named_in_the_documents_own_words() {
        let (sketch, translation, id) = one_constraint();
        let blamed = translation
            .stated()
            .constraints()
            .first()
            .map(|(stated, _)| *stated)
            .expect("one constraint");

        let error = translation
            .interpret(
                &sketch,
                ObjectId::new(),
                solver::Outcome::Conflicting {
                    constraints: vec![blamed],
                    redundant: Vec::new(),
                },
            )
            .expect_err("a conflicting sketch is not built");

        assert_eq!(error.kind(), ErrorKind::Constraint);
        let message = error.to_string();
        assert!(
            message.contains("This sketch has constraints that disagree: Horizontal on Line 1")
                && !message.contains(&id.to_string()),
            "the conflict must name the rule and its operands: {message}"
        );
        for forbidden in ["ConstraintId", "PointId"] {
            assert!(!message.contains(forbidden), "{message}");
        }
    }

    #[test]
    fn a_conflict_used_as_the_cause_of_another_error_does_not_reclassify_it() {
        let (sketch, translation, _) = one_constraint();
        let blamed = translation
            .stated()
            .constraints()
            .first()
            .map(|(stated, _)| *stated)
            .expect("one constraint");
        let error = translation
            .interpret(
                &sketch,
                ObjectId::new(),
                solver::Outcome::Conflicting {
                    constraints: vec![blamed],
                    redundant: Vec::new(),
                },
            )
            .expect_err("a conflicting sketch is not built");
        let conflict = SketchConflict::of(&error)
            .expect("the direct constraint refusal carries its conflict")
            .clone();

        let generic = [
            CadError::input_because("reading the document failed", conflict.clone()),
            CadError::kernel_because("building the shape failed", conflict.clone()),
            CadError::rendering_because("drawing the frame failed", conflict.clone()),
            CadError::io("opening the file", conflict),
        ];
        for error in generic {
            assert!(
                SketchConflict::of(&error).is_none(),
                "a {} error was reclassified from its source: {error}",
                error.kind()
            );
        }
    }

    #[test]
    fn a_sketch_that_did_not_converge_publishes_no_coordinates() {
        let (sketch, translation, _) = one_constraint();
        let error = translation
            .interpret(
                &sketch,
                ObjectId::new(),
                solver::Outcome::DidNotConverge {
                    worst_residual: Some(4.2),
                },
            )
            .expect_err("where a solver stopped is not a solution");

        // The type is most of the claim: there is no sketch here to build
        // from, so nothing partial can be published however the caller reads
        // the answer.
        assert_eq!(error.kind(), ErrorKind::Constraint);
        let message = error.to_string();
        assert!(
            message.contains("not a solution"),
            "a refusal must say it is one: {message}"
        );
    }

    #[test]
    fn a_missing_solver_is_a_missing_component_and_not_a_wrong_sketch() {
        let (_, translation, _) = one_constraint();
        let error = translation.refusal(&solver::SolverError::Unavailable(
            solver::Unavailable::NotLinked,
        ));
        assert_eq!(
            error.kind(),
            ErrorKind::Unsupported,
            "no solver is this build's problem, not the drawing's"
        );
    }

    // -----------------------------------------------------------------
    // Nothing is asked when there is nothing to ask
    // -----------------------------------------------------------------

    #[test]
    fn a_sketch_with_no_constraints_is_not_translated_at_all() {
        let a = StableEntityId::new();
        let plain = sketch(vec![line(a, (0.0, 0.0), (10.0, 0.0))], Vec::new());
        assert!(
            solved(&plain, ObjectId::new())
                .expect("no constraints, no failure")
                .is_none(),
            "an unconstrained sketch must not be handed to a solver"
        );
    }

    #[test]
    fn a_reference_into_geometry_with_no_such_point_is_refused() {
        let circle = StableEntityId::new();
        let sketch = sketch(
            vec![SketchCurve {
                projection: None,
                id: circle,
                construction: false,
                geometry: SketchGeometry::Circle {
                    center: Point2::ORIGIN,
                    radius: 3.0,
                },
            }],
            vec![rule(SketchConstraintRule::Horizontal {
                a: at(circle, SketchPointSelector::Start),
                b: at(circle, SketchPointSelector::End),
            })],
        );
        let error = Translation::read(&sketch)
            .expect_err("a circle has no start, so there is nothing to solve for");
        assert_eq!(error.kind(), ErrorKind::Constraint);
    }

    // -----------------------------------------------------------------
    // What a solve reports, in the document's own order and words
    // -----------------------------------------------------------------

    /// Four constraints over one line, so an answer about them can be given
    /// in an order that is not the document's.
    ///
    /// Two horizontals and two verticals: nothing here is solvable and nothing
    /// here is asked to be. What is under test is the road back from a blamed
    /// constraint to the word the document uses for it, which is travelled
    /// whatever the geometry was.
    fn four_constraints() -> (Sketch, Translation, Vec<StableEntityId>) {
        let a = StableEntityId::new();
        let ends = || SketchConstraintRule::Horizontal {
            a: at(a, SketchPointSelector::Start),
            b: at(a, SketchPointSelector::End),
        };
        let upright = || SketchConstraintRule::Vertical {
            a: at(a, SketchPointSelector::Start),
            b: at(a, SketchPointSelector::End),
        };
        let sketch = sketch(
            vec![line(a, (0.0, 0.0), (10.0, 0.0))],
            vec![rule(ends()), rule(upright()), rule(ends()), rule(upright())],
        );
        let ids = sketch.constraints.iter().map(|one| one.id).collect();
        let translation = Translation::read(&sketch).expect("translates");
        (sketch, translation, ids)
    }

    /// The solver's name for the constraint the document stores at `index`.
    fn stated_at(translation: &Translation, index: usize) -> solver::ConstraintId {
        translation
            .stated()
            .constraints()
            .get(index)
            .map(|(id, _)| *id)
            .expect("the sketch stated this constraint")
    }

    // -----------------------------------------------------------------
    // Joining a blamed identifier to the rule the document stores under it
    //
    // Nothing here asks a solver anything. What a real planegcs answers for a
    // real conflicting document is measured in `tests/solve_conflict.rs`; what
    // is measured there is a set of identifiers it *can* produce, and these
    // are the answers it cannot. Today's solver crate sorts and deduplicates
    // its answer and refuses a tag outside the system it was given, so an
    // unknown, a repeated and a foreign identifier cannot arrive from it. Each
    // of those is one decision away from arriving, and the decision is not
    // this file's, which is why they are gated here rather than assumed.
    // -----------------------------------------------------------------

    #[test]
    fn every_blamed_identifier_carries_the_rule_stored_under_exactly_it() {
        let (sketch, _, ids) = four_constraints();
        let joined =
            conflicting_constraints(&sketch, &ids, &Names::new(&sketch, SketchUnits::default()))
                .expect("all four are stored here");

        assert_eq!(joined.len(), 4);
        for (entry, stored) in joined.iter().zip(&sketch.constraints) {
            assert_eq!(entry.id(), stored.id);
            assert_eq!(entry.rule(), &stored.rule);
        }
    }

    #[test]
    fn the_rule_follows_the_identifier_and_not_the_position() {
        let (sketch, _, ids) = four_constraints();
        // The second and the fourth, in that order. Their rules differ from
        // the ones stored first and third, so a join by index would answer
        // with the wrong two and still hand back a list of the right length.
        let asked = [ids[1], ids[3]];
        let joined = conflicting_constraints(
            &sketch,
            &asked,
            &Names::new(&sketch, SketchUnits::default()),
        )
        .expect("both are stored here");

        assert_eq!(joined.len(), 2);
        assert_eq!(joined[0].id(), ids[1]);
        assert_eq!(joined[0].rule(), &sketch.constraints[1].rule);
        assert_eq!(joined[1].id(), ids[3]);
        assert_eq!(joined[1].rule(), &sketch.constraints[3].rule);
        assert_ne!(
            joined[0].rule(),
            &sketch.constraints[0].rule,
            "the first stored rule answered for the second identifier"
        );
    }

    #[test]
    fn two_identical_rules_under_two_identifiers_stay_two_entries() {
        let (sketch, _, ids) = four_constraints();
        // The first and the third say exactly the same thing.
        assert_eq!(sketch.constraints[0].rule, sketch.constraints[2].rule);
        let joined = conflicting_constraints(
            &sketch,
            &[ids[0], ids[2]],
            &Names::new(&sketch, SketchUnits::default()),
        )
        .expect("both are stored here");

        assert_eq!(joined.len(), 2, "two constraints became one report");
        assert_eq!(joined[0].id(), ids[0]);
        assert_eq!(joined[1].id(), ids[2]);
        assert_ne!(joined[0].id(), joined[1].id());
        assert_eq!(joined[0].rule(), joined[1].rule());
    }

    #[test]
    fn an_identifier_this_sketch_does_not_store_is_refused() {
        let (sketch, _, ids) = four_constraints();
        let stranger = StableEntityId::new();
        let error = conflicting_constraints(
            &sketch,
            &[ids[0], stranger],
            &Names::new(&sketch, SketchUnits::default()),
        )
        .expect_err("a sketch cannot be told about a constraint it does not hold");

        assert_eq!(error.kind(), ErrorKind::Constraint);
        assert!(
            error.to_string().contains("missing from this sketch")
                && !error.to_string().contains(&stranger.to_string()),
            "the refusal must identify a missing constraint: {error}"
        );
    }

    #[test]
    fn an_identifier_belonging_to_the_sketch_next_door_is_refused() {
        let (sketch, _, _) = four_constraints();
        // A second sketch drawn over the same curve, so its first constraint
        // says word for word what this one's first constraint says and sits at
        // the same position. Only the identifier differs, and the identifier
        // is the whole of what may decide the answer.
        let neighbour = self::tests::sketch(
            sketch.curves.clone(),
            vec![rule(sketch.constraints[0].rule.clone())],
        );
        assert_eq!(
            sketch.constraints[0].rule, neighbour.constraints[0].rule,
            "this gate needs the neighbour to say the same thing"
        );
        assert_ne!(sketch.constraints[0].id, neighbour.constraints[0].id);

        let error = conflicting_constraints(
            &sketch,
            &[neighbour.constraints[0].id],
            &Names::new(&sketch, SketchUnits::default()),
        )
        .expect_err("a constraint of another sketch is not a constraint of this one");

        assert_eq!(error.kind(), ErrorKind::Constraint);
    }

    #[test]
    fn a_conflict_carries_the_rules_of_the_constraints_it_blamed() {
        let (sketch, translation, ids) = four_constraints();
        let sketch_id = ObjectId::new();
        let blamed = vec![stated_at(&translation, 2), stated_at(&translation, 0)];

        let error = translation
            .interpret(
                &sketch,
                sketch_id,
                solver::Outcome::Conflicting {
                    constraints: blamed,
                    redundant: Vec::new(),
                },
            )
            .expect_err("a conflicting sketch is not built");

        let conflict =
            SketchConflict::of(&error).expect("a conflict carries what a caller can act on");
        assert_eq!(conflict.sketch(), sketch_id);
        // Reported back to front, reported out in the document's order.
        assert_eq!(
            conflict
                .constraints()
                .iter()
                .map(ConflictingConstraint::id)
                .collect::<Vec<_>>(),
            vec![ids[0], ids[2]]
        );
        assert_eq!(
            conflict.constraints()[0].rule(),
            &sketch.constraints[0].rule
        );
        assert_eq!(
            conflict.constraints()[1].rule(),
            &sketch.constraints[2].rule
        );
    }

    #[test]
    fn a_blamed_identifier_this_translation_never_minted_is_refused() {
        let (sketch, translation, _) = four_constraints();
        let error = translation
            .interpret(
                &sketch,
                ObjectId::new(),
                solver::Outcome::Conflicting {
                    // One past the last this sketch stated.
                    constraints: vec![solver::ConstraintId(4)],
                    redundant: Vec::new(),
                },
            )
            .expect_err("a number this sketch never issued names nothing in it");

        assert_eq!(error.kind(), ErrorKind::Constraint);
        assert!(
            SketchConflict::of(&error).is_none(),
            "a refusal about an answer that could not be placed carried a report anyway: {error}"
        );
    }

    #[test]
    fn a_constraint_blamed_twice_for_a_conflict_is_refused() {
        let (sketch, translation, _) = four_constraints();
        let once = stated_at(&translation, 1);
        let error = translation
            .interpret(
                &sketch,
                ObjectId::new(),
                solver::Outcome::Conflicting {
                    constraints: vec![once, once],
                    redundant: Vec::new(),
                },
            )
            .expect_err("one constraint is one answer");

        assert_eq!(error.kind(), ErrorKind::Constraint);
        assert!(
            SketchConflict::of(&error).is_none(),
            "an answer that named one constraint twice was reported as a conflict: {error}"
        );
    }

    #[test]
    fn a_sketch_that_did_not_converge_carries_no_conflict() {
        let (sketch, translation, _) = four_constraints();
        let error = translation
            .interpret(
                &sketch,
                ObjectId::new(),
                solver::Outcome::DidNotConverge {
                    worst_residual: Some(0.5),
                },
            )
            .expect_err("where a solver stopped is not a solution");

        assert!(
            SketchConflict::of(&error).is_none(),
            "a sketch that would not converge was reported as one whose constraints disagree"
        );
    }

    #[test]
    fn a_solver_refusal_carries_no_conflict() {
        let (_, translation, _) = four_constraints();
        for refusal in [
            translation.refusal(&solver::SolverError::Unavailable(
                solver::Unavailable::NotLinked,
            )),
            translation.refusal(&solver::SolverError::DuplicateConstraint(
                solver::ConstraintId(0),
            )),
            translation.refusal(&solver::SolverError::UnknownPoint {
                constraint: solver::ConstraintId(0),
                point: solver::PointId(9),
            }),
        ] {
            assert!(
                SketchConflict::of(&refusal).is_none(),
                "a solver that would not answer was reported as a set of constraints that \
                 disagree: {refusal}"
            );
        }
    }

    #[test]
    fn what_repeated_is_reported_in_the_order_the_document_stores_it() {
        // The answer arrives back to front. What comes out follows the
        // document, which is the only order a person reading their own drawing
        // has ever seen.
        let (sketch, translation, ids) = four_constraints();
        let backwards: Vec<solver::ConstraintId> = (0..4)
            .rev()
            .map(|index| stated_at(&translation, index))
            .collect();

        let reported = translation
            .named_in_document_order(&sketch, &backwards)
            .expect("every one of these is a constraint of this sketch");

        assert_eq!(reported, ids, "the answer's own order reached the report");
    }

    #[test]
    fn a_report_names_a_subset_in_the_documents_order_and_not_a_position() {
        let (sketch, translation, ids) = four_constraints();
        let blamed = [stated_at(&translation, 3), stated_at(&translation, 1)];

        let reported = translation
            .named_in_document_order(&sketch, &blamed)
            .expect("both are constraints of this sketch");

        assert_eq!(reported, vec![ids[1], ids[3]]);
    }

    #[test]
    fn a_constraint_the_sketch_never_stated_is_refused_rather_than_dropped() {
        // The identifier of a fifth constraint, in a sketch that has four.
        // Silently reporting the three that did resolve would publish a
        // partial account of a sketch as the whole of it.
        let (sketch, translation, _) = four_constraints();
        let blamed = [
            stated_at(&translation, 0),
            solver::ConstraintId(4),
            stated_at(&translation, 2),
        ];

        let error = translation
            .named_in_document_order(&sketch, &blamed)
            .expect_err("an answer about a constraint this sketch does not hold is not an answer");

        assert_eq!(error.kind(), ErrorKind::Constraint);
        let message = error.to_string();
        assert!(
            message.contains("never stated"),
            "a refusal must say what it is: {message}"
        );
        for forbidden in ["ConstraintId", "PointId", "4"] {
            assert!(
                !message.contains(forbidden),
                "the refusal published {forbidden}, which lasts one solve: {message}"
            );
        }
    }

    #[test]
    fn a_constraint_blamed_twice_is_refused_rather_than_reported_twice() {
        let (sketch, translation, ids) = four_constraints();
        let once = stated_at(&translation, 2);
        let blamed = [once, stated_at(&translation, 0), once];

        let error = translation
            .named_in_document_order(&sketch, &blamed)
            .expect_err("one constraint cannot be two answers");

        assert_eq!(error.kind(), ErrorKind::Constraint);
        let message = error.to_string();
        assert!(
            message.contains("Horizontal on Line 1 more than once")
                && !message.contains(&ids[2].to_string()),
            "the refusal must name the constraint as the document does: {message}"
        );
        for forbidden in ["ConstraintId", "PointId"] {
            assert!(!message.contains(forbidden), "{message}");
        }
    }

    #[test]
    fn a_solve_that_blamed_nothing_reports_nothing() {
        let (sketch, translation, _) = four_constraints();
        assert!(
            translation
                .named_in_document_order(&sketch, &[])
                .expect("nothing to resolve")
                .is_empty()
        );
    }

    #[test]
    fn the_debug_of_a_report_publishes_no_transient_identifier() {
        let (sketch, translation, ids) = four_constraints();
        let report = SketchSolveReport {
            degrees_of_freedom: 3,
            redundant: translation
                .named_in_document_order(&sketch, &[stated_at(&translation, 1)])
                .expect("resolves"),
        };

        let printed = format!("{report:?}");
        for forbidden in ["PointId", "ConstraintId", "ordinal", "equation", "session"] {
            assert!(!printed.contains(forbidden), "{printed}");
        }
        assert!(printed.contains(&ids[1].to_string()), "{printed}");
    }

    #[test]
    fn under_constrained_is_read_from_the_freedom_and_not_stored_beside_it() {
        let none = SketchSolveReport {
            degrees_of_freedom: 0,
            redundant: Vec::new(),
        };
        let some = SketchSolveReport {
            degrees_of_freedom: 1,
            redundant: Vec::new(),
        };
        assert!(!none.is_under_constrained());
        assert!(some.is_under_constrained());
    }

    #[test]
    fn the_debug_of_a_translation_publishes_no_transient_identifier() {
        let (_, translation, _) = one_constraint();
        let printed = format!("{translation:?}");
        for forbidden in ["PointId", "ConstraintId"] {
            assert!(!printed.contains(forbidden), "{printed}");
        }
    }
}
