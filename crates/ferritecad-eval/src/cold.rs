// SPDX-License-Identifier: MIT
//! Rebuilding a whole document, one feature at a time.
//!
//! Two entry points share one loop. [`rebuild_cold`] consults no cache and
//! writes none: every feature is recomputed from the document, which is the
//! slowest path and the one that defines correctness. [`rebuild_cached`] may
//! restore a feature's geometry and names from a sidecar instead of computing
//! them. A rebuild with only misses computes the cold result exactly. Hits preserve
//! names, references, topology and rebuild status exactly. Restored geometry, and
//! geometry computed from it, agrees with the cold result within
//! [`ferritecad_kernel::ARCHIVE_RELATIVE_TOLERANCE`].
//!
//! The cold path's guarantee is structural rather than a promise: it has no
//! parameter through which a cache could reach it.
//!
//! # Both paths return the same result type
//!
//! [`RebuildResult`] is the single return type, and it reports nothing that
//! only a fresh computation could supply. An archive carries geometry and
//! names, not the history of the operation that made them, so a result that
//! exposed raw history would have to answer differently after a hit — and a
//! caller able to tell a warm rebuild from a cold one is a caller whose
//! correctness depends on which one it got.
//!
//! Sequential on purpose. [`RebuildPlan`](crate::RebuildPlan) already reports
//! levels that could run concurrently, but a kernel session is not shareable
//! and there is no scheduler yet; running the plan in order is the honest
//! implementation of what exists today.

use std::collections::BTreeMap;

mod along;
mod boss;
mod combine;
mod helix;
mod hole;
mod live;
mod pattern;
pub use along::CurveStation;
mod pipe;
pub use pipe::{PipeAxis, round_path};
mod rib;
mod sweep_path;
pub use live::LiveModel;
use live::Source;

use ferritecad_document::{
    CacheStore, Document, EndCondition, ObjectPayload, ObjectRecord, ShellDirection,
};
use ferritecad_kernel::{
    BooleanRequest, ChamferRequest, FilletRequest, GeometryKernel, OperationContext, Profile,
    ProgressSink, ShapeHandle, ShellRequest, SketchPlane,
};
use ferritecad_topology::{ModelNaming, archive_feature, restore_feature};
use ferritecad_types::{CadError, ContentHash, ObjectId, Result};

use crate::{
    DegradedBody, FailedFeature, RebuildRefusal, RebuildReport, RebuildStatus, SkippedFeature,
};

use crate::cache::{
    boolean_archive_key, edge_archive_key, extrude_archive_key, load_feature_archive,
    revolve_archive_key, store_feature_archive, through_all_profile_key,
};
use crate::convert::{extrude_request, profile_at, through_all_request};
use crate::document_graph::DocumentGraph;
use crate::presentation::SketchPresentation;
use crate::solve::SketchSolveReport;

/// What a rebuild produced.
///
/// # Handles are session-owned
///
/// The shapes named here live in the kernel session that built them. Call
/// [`RebuildResult::release_all`] when finished; dropping this value instead
/// leaves the kernel holding the geometry until the session ends. A failed
/// rebuild needs no such care — it releases everything it made before
/// returning the error.
///
/// This value is deliberately not cloneable. A copy could release the shapes
/// while the original continued handing out handles that were no longer live.
///
/// # What a face is called lives in one place
///
/// [`topology`][Self::topology] is the only account of what this rebuild
/// produced. Complete operation provenance is used while building that
/// account and then dropped: it describes an operation, and a feature restored
/// from a cache had no operation. Anything a
/// caller needs about a face it must ask for by name.
///
/// # What a solve found out is kept, and only for the sketch that was solved
///
/// A sketch that carries constraints is solved once, wherever this rebuild
/// reaches it, and [`SketchSolveReport`] is the other half of that one answer.
/// It is filed under the sketch's own [`ObjectId`], so a sketch two features
/// read is still one sketch with one report, and nothing that was not solved —
/// an unconstrained sketch, an extrude, a body, a datum, an import — has one
/// at all.
///
/// # What each sketch looked like is kept for every sketch
///
/// [`SketchPresentation`] is the third side of the same one evaluation, and
/// unlike a report every sketch this rebuild reached has one: an unconstrained
/// drawing is still a drawing, and asking no solver about it is not the same
/// as having nothing to show. Filed under the sketch's own [`ObjectId`] for
/// the same reason a report is, so two extrudes of one sketch are two
/// extrusions of one drawing.
#[derive(Debug, Default)]
pub struct RebuildResult {
    stations: BTreeMap<ObjectId, Vec<CurveStation>>,
    pipes: BTreeMap<ObjectId, PipeAxis>,
    pub(crate) cut_exterior: BTreeMap<ObjectId, bool>,
    statuses: BTreeMap<ObjectId, RebuildStatus>,
    degraded_bodies: Vec<DegradedBody>,
    consumed: std::collections::BTreeSet<ObjectId>,
    motions: BTreeMap<ObjectId, ferritecad_types::Transform>,
    shapes: BTreeMap<ObjectId, ShapeHandle>,
    profiles: BTreeMap<ObjectId, Profile>,
    profile_failures: BTreeMap<ObjectId, std::sync::Arc<CadError>>,
    axes: BTreeMap<ObjectId, (ferritecad_types::Point3, ferritecad_types::Vec3)>,
    points: BTreeMap<ObjectId, ferritecad_types::Point3>,
    planes: BTreeMap<ObjectId, SketchPlane>,
    solve_reports: BTreeMap<ObjectId, SketchSolveReport>,
    presentations: BTreeMap<ObjectId, SketchPresentation>,
    topology: ModelNaming,
    /// What each feature's result is addressed by in a cache.
    ///
    /// Kept because a boolean is keyed by its inputs' keys rather than by a
    /// request of its own: a cut's entry has to move when the solid it cuts
    /// moves, and the only honest name for "that solid" is the key the feature
    /// that built it was stored under.
    keys: BTreeMap<ObjectId, ferritecad_types::ContentHash>,
    order: Vec<ObjectId>,
    owned: Vec<ShapeHandle>,
    imports: Vec<ObjectId>,
    assembly: Option<crate::EvaluatedAssembly>,
}

impl RebuildResult {
    /// Solved centreline and developed length at this history position.
    pub fn pipe_axis(&self, id: ObjectId) -> Option<&PipeAxis> {
        self.pipes.get(&id)
    }

    /// Evaluated assembly placements, components, mates and degrees of freedom, when present.
    pub fn assembly(&self) -> Option<&crate::EvaluatedAssembly> {
        self.assembly.as_ref()
    }

    pub(crate) fn is_degraded_body(&self, body: ObjectId) -> bool {
        self.degraded_bodies.iter().any(|b| b.id == body)
    }

    pub(crate) fn own_shape(&mut self, shape: ShapeHandle) {
        self.owned.push(shape);
    }

    pub(crate) fn record_assembly_failure(&mut self, id: ObjectId, error: CadError) {
        if !self.order.contains(&id) {
            self.order.push(id);
        }
        self.statuses.insert(id, RebuildStatus::Failed { error });
    }

    /// Releases every owned shape except `keep` and returns this rebuild's naming graph.
    pub(crate) fn take_body_shape(
        mut self,
        keep: ShapeHandle,
        kernel: &mut (impl GeometryKernel + ?Sized),
    ) -> ModelNaming {
        for shape in self.owned.into_iter().rev() {
            if shape != keep {
                kernel.release(shape);
            }
        }
        std::mem::take(&mut self.topology)
    }

    /// Resolved line in model space, with a stable positive direction.
    pub fn datum_axis(
        &self,
        id: ObjectId,
    ) -> Option<(ferritecad_types::Point3, ferritecad_types::Vec3)> {
        self.axes.get(&id).copied()
    }
    pub fn datum_point(&self, id: ObjectId) -> Option<ferritecad_types::Point3> {
        self.points.get(&id).copied()
    }
    /// Resolve the placement without allocating a transformed solid.
    pub fn evaluate_motion(
        &self,
        object: ObjectId,
        input: ObjectId,
        motion: &ferritecad_document::Motion,
        kernel: &mut (impl GeometryKernel + ?Sized),
        context: &OperationContext,
    ) -> Result<ferritecad_types::Transform> {
        crate::datum::motion(self, object, input, motion, kernel, context)
    }
    /// Placement for annotations attached to earlier features.
    pub fn motion(&self, object: ObjectId) -> Option<ferritecad_types::Transform> {
        self.motions.get(&object).copied()
    }

    /// Translate typed input errors while their source chain is still present.
    /// Leave the stored report available for diagnostics and JSON.
    pub fn reference_labels(
        &self,
        objects: &[ObjectRecord],
        units: ferritecad_document::SketchUnits,
    ) -> ferritecad_document::ObjectLabels {
        use std::error::Error;
        let mut labels = self.topology.labels(objects);
        for object in objects {
            let Some(RebuildStatus::Failed { error }) = self.status(object.id) else {
                continue;
            };
            let Some(cause) = error.source() else {
                continue;
            };
            if matches!(object.payload, ObjectPayload::Parameter(_))
                && let Some(CadError::Input { message, .. }) = cause.downcast_ref::<CadError>()
                && !crate::status::contains_identifier(&message.to_string())
            {
                labels.mark_failure(object.id, message.to_string());
            }
            if let Some(reason) = cause.downcast_ref::<std::sync::Arc<CadError>>()
                && let Some(issue) = crate::ProfileIssue::of(reason)
                && let Some((&id, _)) = self
                    .profile_failures
                    .iter()
                    .find(|(_, saved)| std::sync::Arc::ptr_eq(reason, saved))
                && let Some(ObjectPayload::Sketch(sketch)) =
                    objects.iter().find(|o| o.id == id).map(|o| &o.payload)
            {
                labels.mark_failure(
                    object.id,
                    format!("{}: {}", labels.get(id), issue.message(sketch, units)),
                );
                labels.mark_profile(object.id, id, issue.curves.clone());
            }
        }
        labels
    }

    pub fn status(&self, id: ObjectId) -> Option<&RebuildStatus> {
        self.statuses.get(&id)
    }
    pub fn all_built(&self) -> bool {
        self.statuses.values().all(|s| match s {
            RebuildStatus::Built | RebuildStatus::Suppressed => true,
            RebuildStatus::Failed { .. } | RebuildStatus::Skipped { .. } => false,
        })
    }
    pub fn report(&self) -> RebuildReport {
        let mut report = RebuildReport {
            degraded_bodies: self.degraded_bodies.clone(),
            ..RebuildReport::default()
        };
        for id in &self.order {
            match self.statuses.get(id) {
                Some(RebuildStatus::Failed { error }) => report.failed.push(FailedFeature {
                    reason: match error {
                        CadError::Input { message, .. }
                            if message.has_quantity() || message.report().is_some() =>
                        {
                            Some(message.clone())
                        }
                        CadError::Context { message, .. }
                            if message.has_face() || message.has_quantity() =>
                        {
                            Some(message.clone())
                        }
                        _ => None,
                    },
                    id: *id,
                    kind: error.kind().as_str().into(),
                    message: error.to_string(),
                }),
                Some(RebuildStatus::Skipped { cause }) => report.skipped.push(SkippedFeature {
                    id: *id,
                    cause: *cause,
                }),
                Some(RebuildStatus::Suppressed) => report.suppressed.push(*id),
                Some(RebuildStatus::Built) | None => {}
            }
        }
        report
    }
    /// Reject a candidate only when it introduces an unbuilt object.
    pub fn require_no_new_failures(
        mut self,
        document: &Document,
        baseline: &std::collections::BTreeSet<ObjectId>,
        kernel: &mut (impl GeometryKernel + ?Sized),
    ) -> Result<Self> {
        let mut report = self.report();
        report
            .failed
            .retain(|failure| !baseline.contains(&failure.id));
        report
            .skipped
            .retain(|skipped| !baseline.contains(&skipped.id));
        if report.all_built() {
            return Ok(self);
        }
        let presentation = document.objects().ok().map(|objects| {
            let labels = self.reference_labels(&objects, document.meta().into());
            (objects, labels)
        });
        let errors = std::mem::take(&mut self.statuses)
            .into_iter()
            .filter_map(|(id, status)| match status {
                RebuildStatus::Failed { error } => (!baseline.contains(&id)).then_some((id, error)),
                RebuildStatus::Built
                | RebuildStatus::Suppressed
                | RebuildStatus::Skipped { .. } => None,
            })
            .collect();
        let refusal = RebuildRefusal::new(document, report, presentation, errors);
        self.release_all(kernel);
        let message = format!("edit would leave features unbuilt:\n{refusal}");
        let kind = refusal
            .errors
            .values()
            .next()
            .map(CadError::kind)
            .unwrap_or(ferritecad_types::ErrorKind::Topology);
        Err(CadError::Context {
            kind,
            message: message.into(),
            source: Box::new(refusal),
        })
    }

    /// The shape a feature or body resolved to.
    pub fn shape(&self, object: ObjectId) -> Option<ShapeHandle> {
        if self.consumed.contains(&object) {
            return None;
        }
        self.shapes.get(&object).copied()
    }

    /// The computed frame of a successfully evaluated datum.
    pub fn plane(&self, object: ObjectId) -> Option<SketchPlane> {
        self.planes.get(&object).copied()
    }

    /// Evaluate a newly requested plane against this history, before its
    /// first sketch has a stored drawing.
    pub fn evaluate_plane(
        &self,
        object: ObjectId,
        plane: &ferritecad_document::DatumPlane,
        kernel: &mut (impl GeometryKernel + ?Sized),
        context: &OperationContext,
    ) -> Result<SketchPlane> {
        crate::datum::evaluate(object, plane, self, kernel, context)
    }

    /// Resolve the directed half-spaces used by Split for its window preview.
    pub fn cutting_plane(
        &self,
        object: ObjectId,
        plane: ferritecad_document::DatumReference,
        kernel: &mut (impl GeometryKernel + ?Sized),
        context: &OperationContext,
    ) -> Result<SketchPlane> {
        crate::datum::cutting_plane(self, object, plane, kernel, context)
    }

    /// The profile a sketch converted to.
    pub fn profile(&self, object: ObjectId) -> Option<&Profile> {
        self.profiles.get(&object)
    }

    /// Why a built drawing has no profile; absent for a valid profile or a failed sketch.
    pub fn profile_failure(&self, sketch: ObjectId) -> Option<&CadError> {
        self.profile_failures
            .get(&sketch)
            .map(std::sync::Arc::as_ref)
    }

    /// What the solve of one sketch found out, if that sketch was solved.
    ///
    /// `None` for everything else, including a sketch that carries no
    /// constraints: nothing asked a solver about it, so there is nothing this
    /// could honestly say.
    pub fn solve_report(&self, sketch: ObjectId) -> Option<&SketchSolveReport> {
        self.solve_reports.get(&sketch)
    }

    /// What one sketch of this document looked like, at the coordinates this
    /// rebuild built its profile from.
    ///
    /// `None` for everything that is not a sketch. Present for every sketch,
    /// constrained or not: what a drawing looks like is not a thing only a
    /// solver could have said.
    pub fn sketch_presentation(&self, sketch: ObjectId) -> Option<&SketchPresentation> {
        self.presentations.get(&sketch)
    }

    /// Every sketch this rebuild solved, in the order it evaluated them.
    ///
    /// The order is [`order`][Self::order]'s, which is the plan's, which is a
    /// function of the document alone. Not the map's own iteration order:
    /// identifiers sort by when they were minted, which is close enough to
    /// document order to look right in a test and is not the same fact.
    pub fn solve_reports(&self) -> impl Iterator<Item = (ObjectId, &SketchSolveReport)> {
        self.order
            .iter()
            .filter_map(|id| Some((*id, self.solve_reports.get(id)?)))
    }

    /// What each feature's output is called, for this session only.
    ///
    /// Read-only: the mapping is built while the geometry is, and nothing
    /// outside may add to it. It holds kernel handles, which implement no
    /// serialisation, so it cannot reach a document even by accident.
    pub fn topology(&self) -> &ModelNaming {
        &self.topology
    }

    /// The objects that were evaluated, in the order they were evaluated.
    pub fn order(&self) -> &[ObjectId] {
        &self.order
    }

    /// The imported objects this rebuild found and did not build.
    ///
    /// Their geometry is stored rather than derived, so there is nothing here
    /// to recompute. Reported so that a caller which needs the whole document
    /// – an export, a viewport – can tell that this result is not all of it,
    /// instead of inferring completeness from the absence of an error.
    pub fn imports(&self) -> &[ObjectId] {
        &self.imports
    }

    /// How many shapes this rebuild created and still holds.
    pub fn shape_count(&self) -> usize {
        self.owned.len()
    }

    /// Release geometry while retaining the original per-object errors.
    pub fn into_statuses(
        mut self,
        kernel: &mut (impl GeometryKernel + ?Sized),
    ) -> BTreeMap<ObjectId, RebuildStatus> {
        let statuses = std::mem::take(&mut self.statuses);
        self.release_all(kernel);
        statuses
    }

    /// Hands every shape back to the kernel.
    pub fn release_all(self, kernel: &mut (impl GeometryKernel + ?Sized)) {
        // Later features may share storage with their inputs in a real kernel,
        // so unwind ownership in the opposite order from construction.
        for shape in self.owned.into_iter().rev() {
            kernel.release(shape);
        }
    }
}

/// Rebuilds every object in `document` from scratch.
///
/// Reports local failures and continues independent branches. Structural errors
/// and cancellation release all shapes and fail the operation.
///
/// Reads and writes no cache, and cannot be made to: there is no parameter
/// through which one could be supplied.
pub fn rebuild_cold<K: GeometryKernel + ?Sized>(
    document: &Document,
    kernel: &mut K,
    context: &OperationContext,
) -> Result<RebuildResult> {
    rebuild(document, kernel, Source::Cold, context).map(|(result, _)| result)
}

/// Rebuilds `document`, restoring from `cache` whatever it usefully holds.
///
/// Reports the cache outcome of each feature. A miss on fresh inputs computes the cold result.
/// On a hit, names, topology and other nongeometric results agree exactly with [`rebuild_cold`].
/// Restored geometry, and geometry computed from it, agrees within
/// [`ferritecad_kernel::ARCHIVE_RELATIVE_TOLERANCE`].
/// An empty, stale or damaged entry falls back to computing the feature. A failure
/// to store the result leaves the successful rebuild available to the caller.
pub fn rebuild_cached<K: GeometryKernel + ?Sized>(
    document: &Document,
    kernel: &mut K,
    cache: &mut CacheStore,
    context: &OperationContext,
) -> Result<(RebuildResult, Vec<CacheEvent>)> {
    rebuild(document, kernel, Source::Sidecar(cache), context)
}

fn rebuild<K: GeometryKernel + ?Sized>(
    document: &Document,
    kernel: &mut K,
    source: Source<'_>,
    context: &OperationContext,
) -> Result<(RebuildResult, Vec<CacheEvent>)> {
    // Do this before reading or validating the document. Besides avoiding
    // needless work, it makes cancellation observable for an empty document,
    // whose evaluation loop has no feature boundary at which to check it.
    context.check_cancelled()?;

    let mut state = RebuildResult::default();
    let mut events = Vec::new();

    match run(document, kernel, source, context, &mut state, &mut events) {
        Ok(()) => Ok((state, events)),
        Err(error) => {
            state.release_all(kernel);
            Err(error)
        }
    }
}

fn run<K: GeometryKernel + ?Sized>(
    document: &Document,
    kernel: &mut K,
    mut source: Source<'_>,
    context: &OperationContext,
    state: &mut RebuildResult,
    events: &mut Vec<CacheEvent>,
) -> Result<()> {
    ensure_rebuildable(document)?;

    let graph = DocumentGraph::read(document)?;
    let plan = graph.plan_full()?;

    let records = document.objects()?;
    let projection_labels = records
        .iter()
        .any(|o| matches!(&o.payload, ObjectPayload::Sketch(s) if s.has_projections()))
        .then(|| ferritecad_document::ObjectLabels::new(&records));
    state.consumed = ferritecad_document::consumed_bodies(&records);
    let objects: BTreeMap<ObjectId, ObjectRecord> = records
        .into_iter()
        .map(|object| (object.id, object))
        .collect();

    let repeated: std::collections::BTreeSet<_> = objects
        .values()
        .filter_map(|object| match &object.payload {
            ObjectPayload::Pattern(p) if !object.suppressed => Some(p.features()),
            _ => None,
        })
        .flatten()
        .copied()
        .collect();
    let mut definitions = BTreeMap::new();
    let mut tools = BTreeMap::new();
    state.topology.prepare(&objects)?;
    let mut parameters = ferritecad_document::ParameterValues::default();
    let total = plan.order().len();
    for (position, id) in plan.order().iter().enumerate() {
        // Checked between features rather than only inside the kernel: a
        // document of many cheap features must still stop promptly.
        context.check_cancelled()?;

        // What the kernel says about this one feature, on the scale of the
        // whole document. See `within`.
        let scoped = within(context, position, total);

        let object = objects.get(id).ok_or_else(|| {
            CadError::input(format!(
                "the plan names {id}, which the document does not hold"
            ))
        })?;

        state.order.push(*id);
        let selection = match &object.payload {
            ObjectPayload::Extrude(e) => Some((e.profile, &e.regions)),
            ObjectPayload::Revolve(r) => Some((r.profile, &r.regions)),
            ObjectPayload::KeepSolids(_) => None,
            _ => None,
        };
        if !object.suppressed
            && let Some((sketch_id, selected)) = selection
            && let Some(ObjectPayload::Sketch(sketch)) = objects.get(&sketch_id).map(|o| &o.payload)
            && let Some(curve) = selected.iter().find(|id| {
                !sketch
                    .curves
                    .iter()
                    .any(|c| c.id == **id && !c.construction)
            })
        {
            state.statuses.insert(
                *id,
                RebuildStatus::Failed {
                    error: CadError::input(format!(
                        "region curve {curve} is missing or is construction geometry"
                    )),
                },
            );
            continue;
        }
        if !object.suppressed
            && let ObjectPayload::Draft(d) = &object.payload
            && !state.planes.contains_key(&d.plane)
        {
            let error =
                CadError::topology(format!("Draft {id} neutral plane {} is not built", d.plane));
            state.statuses.insert(*id, RebuildStatus::Failed { error });
            continue;
        }
        if !object.suppressed
            && let ObjectPayload::Hole(h) = &object.payload
            && !state.presentations.contains_key(&h.sketch)
        {
            let error = CadError::topology(format!(
                "Hole {id} sketch {} or its plane is not built",
                h.sketch
            ));
            state.statuses.insert(*id, RebuildStatus::Failed { error });
            continue;
        }
        if !object.suppressed
            && let ObjectPayload::Pattern(p) = &object.payload
            && let Some(missing) = p
                .features()
                .iter()
                .find(|feature| !matches!(state.status(**feature), Some(RebuildStatus::Built)))
        {
            let error = CadError::topology(format!("Pattern {id} source {missing} is not built"));
            state.statuses.insert(*id, RebuildStatus::Failed { error });
            continue;
        }
        let pair;
        let sections = match &object.payload {
            ObjectPayload::Loft(l) => Some(("Loft", l.profiles.as_slice())),
            ObjectPayload::Sweep(s) => {
                pair = [s.profile, s.path];
                Some(("Sweep", pair.as_slice()))
            }
            ObjectPayload::Helix(h) => Some(("Helix", std::slice::from_ref(&h.profile))),
            _ => None,
        };
        if !object.suppressed
            && let Some((kind, profiles)) = sections
        {
            let missing = profiles
                .iter()
                .find(|p| !state.presentations.contains_key(p))
                .map(|p| format!("sketch {p}"))
                .or_else(|| {
                    object
                        .payload
                        .previous_feature()
                        .filter(|p| state.shape(*p).is_none())
                        .map(|p| format!("predecessor {p}"))
                });
            if let Some(missing) = missing {
                let error = CadError::topology(format!("{kind} {id} {missing} is not built"));
                state.statuses.insert(*id, RebuildStatus::Failed { error });
                continue;
            }
        }
        let cause = graph
            .dependencies()
            .iter()
            .filter(|d| {
                d.dependent == *id
                    && (!object.suppressed
                        || d.role == ferritecad_document::DependencyRole::Predecessor)
            })
            .find_map(|d| {
                state
                    .status(d.dependency)
                    .and_then(|s| s.root_failure(d.dependency))
                    .map(|cause| (d, cause))
            });
        if let Some((edge, cause)) = cause {
            if edge.role == ferritecad_document::DependencyRole::Parameter
                && let ObjectPayload::Parameter(p) = &objects[&edge.dependency].payload
            {
                let error =
                    CadError::input(format!("depends on parameter {}, which failed", p.name));
                state.statuses.insert(*id, RebuildStatus::Failed { error });
                continue;
            }
            state.statuses.insert(*id, RebuildStatus::Skipped { cause });
            if let ObjectPayload::Body(body) = &object.payload {
                let mut current = body.shown_feature();
                let mut fallback = None;
                while let Some(feature) = current {
                    if matches!(
                        state.status(feature),
                        Some(RebuildStatus::Built | RebuildStatus::Suppressed)
                    ) && state.shape(feature).is_some()
                    {
                        fallback = Some(feature);
                        break;
                    }
                    current = objects
                        .get(&feature)
                        .and_then(|o| o.payload.previous_feature());
                }
                if let Some(shape) = fallback.and_then(|f| state.shape(f)) {
                    state.shapes.insert(*id, shape);
                }
                state.degraded_bodies.push(DegradedBody {
                    id: *id,
                    rolled_back_to: fallback,
                    cause,
                });
            }
            continue;
        }
        let mut owned_before = state.owned.len();
        let outcome = (|| -> Result<()> {
            if object.suppressed {
                let mut h = ferritecad_types::CanonicalHasher::new("eval.suppressed");
                source.identity(kernel).feed(&mut h);
                h.bytes(&id.to_bytes())
                    .bool(true)
                    .hash(&object.evaluated_payload_hash()?);
                if let Some(previous) = object.payload.previous_feature() {
                    h.hash(&state.keys[&previous]);
                    if let Some(shape) = state.shape(previous) {
                        state.topology.inherit_result(*id, previous)?;
                        state.shapes.insert(*id, shape);
                    }
                }
                state.keys.insert(*id, h.finish());
                return Ok(());
            }
            parameters.verify(*id, &object.payload)?;
            if let Some(previous) = object.payload.previous_feature()
                && state.shape(previous).is_none()
            {
                if let ObjectPayload::Combine(c) = &object.payload {
                    return Err(CadError::input(format!(
                        "{} has an empty target Body",
                        combine::label(*id, c, &objects)
                    )));
                }
                return Err(CadError::input(format!(
                    "feature {id} consumes {previous}, which has no solid result"
                )));
            }
            if let Source::Live(accepted, identity) = &source
                && matches!(
                    object.payload,
                    ObjectPayload::Sketch(_)
                        | ObjectPayload::DatumPlane(_)
                        | ObjectPayload::DatumAxis(_)
                        | ObjectPayload::DatumPoint(_)
                        | ObjectPayload::Body(_)
                        | ObjectPayload::Parameter(_)
                )
            {
                let key = live::node_key(object, &graph, state, identity, &scoped)?;
                state.keys.insert(*id, key);
                if let Some(old) = accepted
                    && old.keys.get(id) == Some(&key)
                {
                    state.reuse_node(*id, old);
                    if let ObjectPayload::Parameter(p) = &object.payload {
                        parameters.bind(p)?;
                    }
                    return Ok(());
                }
            }
            match &object.payload {
                ObjectPayload::DatumAxis(axis) => {
                    let value = crate::datum::axis(state, *id, axis, kernel, &scoped)?;
                    state.axes.insert(*id, value);
                }
                ObjectPayload::DatumPoint(point) => {
                    let value = crate::datum::position(state, *id, point, kernel, &scoped)?;
                    state.points.insert(*id, value);
                }
                ObjectPayload::DatumPlane(datum) => {
                    let plane = state.evaluate_plane(*id, datum, kernel, &scoped)?;
                    state.planes.insert(*id, plane);
                }

                ObjectPayload::Sketch(sketch) => {
                    let plane = state.planes.get(&sketch.plane).copied().ok_or_else(|| {
                        CadError::input(format!(
                            "sketch {id} is placed on {}, which is not a datum plane",
                            sketch.plane
                        ))
                    })?;
                    let projected;
                    let sketch = if let Some(labels) = &projection_labels
                        && sketch.has_projections()
                    {
                        projected = state.projected_drawing(
                            kernel,
                            *id,
                            plane,
                            sketch,
                            labels,
                            scoped.tolerance(),
                        )?;
                        &projected
                    } else {
                        sketch
                    };
                    // One solve supplies the drawing and the strict profile reading.
                    // A missing profile belongs to its consumer, not to the drawing.
                    let evaluated = profile_at(
                        sketch,
                        *id,
                        plane,
                        scoped.tolerance(),
                        document.meta().into(),
                    )
                    .map_err(|error| {
                        crate::SketchConflict::in_sketch(
                            error,
                            object.name.as_deref().unwrap_or("Unnamed sketch"),
                        )
                    })?;
                    match evaluated.profile {
                        Ok(profile) => {
                            state.profiles.insert(*id, profile);
                        }
                        Err(error) => {
                            state
                                .profile_failures
                                .insert(*id, std::sync::Arc::new(error));
                        }
                    }
                    // Filed for every sketch, however it was arrived at. The
                    // profile above and this were built from one set of
                    // coordinates, so nothing downstream has to choose between
                    // them or ask for them again.
                    state.presentations.insert(*id, evaluated.presentation);
                    // Filed only when there was a solve to report. Absent is the
                    // honest answer for a sketch nobody constrained, and an empty
                    // report would read as one that was solved and found rigid.
                    if let Some(report) = evaluated.report {
                        state.solve_reports.insert(*id, report);
                    }
                }

                ObjectPayload::Extrude(_)
                | ObjectPayload::Revolve(_)
                | ObjectPayload::Loft(_)
                | ObjectPayload::Pipe(_)
                | ObjectPayload::Sweep(_)
                | ObjectPayload::Helix(_) => {
                    let previous = object.payload.previous_feature();
                    let target = previous
                        .map(|p| {
                            state.shapes.get(&p).copied().ok_or_else(|| {
                                CadError::input(format!(
                                    "feature {id} modifies {p}, which produced no result"
                                ))
                            })
                        })
                        .transpose()?;
                    let (request, operation, through_all) = if let ObjectPayload::Loft(loft) =
                        &object.payload
                    {
                        let request = loft_request(*id, loft, &objects, state, scoped.tolerance())?;
                        (SweepRequest::Loft(request), loft.operation, false)
                    } else if let ObjectPayload::Pipe(p) = &object.payload {
                        let (request, axis) =
                            pipe::request(*id, p, &objects, state, kernel, &scoped)?;
                        state.topology.pipe_roots(*id, &request);
                        state.pipes.insert(*id, axis);
                        (SweepRequest::Pipe(request), p.operation, false)
                    } else if let ObjectPayload::Sweep(s) = &object.payload {
                        let request = sweep_path::request(
                            s,
                            &objects,
                            state,
                            scoped.tolerance(),
                            document.meta().into(),
                        )?;
                        (SweepRequest::Path(request), s.operation, false)
                    } else if let ObjectPayload::Helix(h) = &object.payload {
                        let profile = section_profile("Helix", *id, h.profile, state)?;
                        let drawing = &state.presentations[&h.profile];
                        let request =
                            helix::request(*id, h, profile, drawing, scoped.tolerance(), state)?;
                        (SweepRequest::Helix(request), h.operation, false)
                    } else {
                        let (profile_id, selected, operation, through_all) = match &object.payload {
                            ObjectPayload::Extrude(e) => (
                                e.profile,
                                &e.regions,
                                e.operation,
                                matches!(e.end_condition, EndCondition::ThroughAll),
                            ),
                            ObjectPayload::Revolve(r) => {
                                (r.profile, &r.regions, r.operation, false)
                            }
                            _ => unreachable!("single-profile sweep"),
                        };
                        let profile = state.profiles.get(&profile_id).ok_or_else(|| {
                            if let Some(reason) = state.profile_failures.get(&profile_id) {
                                CadError::input_because(
                                    format!("sketch {profile_id} gives no profile: {reason}"),
                                    std::sync::Arc::clone(reason),
                                )
                            } else {
                                CadError::input(format!(
                                    "feature {id} reads {profile_id}, which produced no profile"
                                ))
                            }
                        })?;
                        let profile = profile.select(selected)?;
                        state.topology.select_profile(*id, &profile)?;
                        let request = match &object.payload {
                            ObjectPayload::Extrude(e)
                                if e.end_condition == EndCondition::UpToNext =>
                            {
                                let previous = previous
                                    .ok_or_else(|| CadError::input("up to next needs a target"))?;
                                SweepRequest::UpTo {
                                    profile,
                                    reversed: e.reversed,
                                    end: SurfaceEnd::Next(target.ok_or_else(|| {
                                        CadError::input("up to next needs a target")
                                    })?),
                                    support_key: state.keys[&previous],
                                    payload_key: e.cache_key(scoped.tolerance()),
                                }
                            }
                            ObjectPayload::Extrude(e) if through_all => SweepRequest::ThroughAll {
                                profile,
                                reversed: e.reversed,
                                target: target.ok_or_else(|| {
                                    CadError::input("ThroughAll has no target to go through")
                                })?,
                            },
                            ObjectPayload::Extrude(e) if e.end_condition.support().is_some() => {
                                let (result, reference) = match &e.end_condition {
                                    EndCondition::UpToFace { result, face, .. } => (*result, face),
                                    EndCondition::UpToVertex { result, vertex } => {
                                        (*result, vertex)
                                    }
                                    _ => unreachable!("supported end condition"),
                                };
                                let kind = match &e.end_condition {
                                    EndCondition::UpToFace { .. } => {
                                        ferritecad_document::EntityKind::Face
                                    }
                                    _ => ferritecad_document::EntityKind::Vertex,
                                };
                                let entities =
                                    state.topology.resolve(kind, *id, result, &[*reference])?;
                                let end = match &e.end_condition {
                                    EndCondition::UpToFace { offset_mm, .. } => SurfaceEnd::Face {
                                        faces: entities,
                                        offset: offset_mm.value(),
                                    },
                                    _ => SurfaceEnd::Vertex(entities[0]),
                                };
                                SweepRequest::UpTo {
                                    profile,
                                    reversed: e.reversed,
                                    end,
                                    support_key: state.keys[&result],
                                    payload_key: e.cache_key(scoped.tolerance()),
                                }
                            }
                            ObjectPayload::Extrude(e) => {
                                SweepRequest::Extrude(extrude_request(e, profile, None)?)
                            }
                            ObjectPayload::Revolve(r) => {
                                SweepRequest::Revolve(crate::convert::resolved_revolve(
                                    Some((state, scoped.tolerance())),
                                    r,
                                    profile,
                                    &state.presentations[&profile_id],
                                )?)
                            }
                            _ => unreachable!("sweep branch"),
                        };
                        (request, operation, through_all)
                    };
                    let tool_key = request.key(source.identity(kernel), &scoped);
                    let key = if let Some(previous) = previous {
                        boolean_archive_key(
                            source.identity(kernel),
                            boolean_kind(operation)?,
                            previous,
                            &state.keys[&previous],
                            &tool_key,
                            through_all,
                            &scoped,
                        )
                    } else {
                        tool_key
                    };
                    let key = state.topology.cache_key(*id, key);
                    let restored = source.feature(kernel, &scoped, key, *id, state, events)?;
                    if restored && repeated.contains(id) {
                        tools.insert(
                            *id,
                            (
                                tool_key,
                                boolean_kind(operation)?,
                                pattern::Tool::Pending(request),
                            ),
                        );
                    } else if !restored {
                        let tool = request.build(kernel, &scoped, target.is_some())?;
                        state.owned.push(tool.shape);
                        context.check_cancelled()?;
                        let tool_names =
                            state
                                .topology
                                .name_operation(*id, tool.shape, &[], kernel)?;
                        let (shape, names) = match (previous, target) {
                            (Some(previous), Some(target)) => {
                                let request = BooleanRequest::new(
                                    boolean_kind(operation)?,
                                    target,
                                    tool.shape,
                                )?;
                                let result = kernel.boolean(&request, &scoped)?;
                                state.owned.push(result.shape);
                                context.check_cancelled()?;
                                let previous_names =
                                    state.topology.feature(previous).ok_or_else(|| {
                                        CadError::topology(format!(
                                            "feature {id} modifies {previous}, which named nothing"
                                        ))
                                    })?;
                                let names = state.topology.name_operation(
                                    *id,
                                    result.shape,
                                    &[previous_names, &tool_names],
                                    kernel,
                                )?;
                                if repeated.contains(id) {
                                    tools.insert(
                                        *id,
                                        (
                                            tool_key,
                                            boolean_kind(operation)?,
                                            pattern::Tool::Built(tool_names),
                                        ),
                                    );
                                }
                                (result.shape, names)
                            }
                            _ => (tool.shape, tool_names),
                        };
                        state.topology.insert_feature(*id, names)?;
                        state.shapes.insert(*id, shape);
                        if let Source::Sidecar(cache) = &mut source {
                            store(kernel, cache, key, *id, state, events);
                        }
                    }
                    if operation == ferritecad_document::SolidOperation::Cut
                        && let Some(previous) = previous
                    {
                        if let Source::Live(Some(accepted), _) = &source
                            && restored
                            && let Some(open) = accepted.cut_exterior.get(id)
                        {
                            state.cut_exterior.insert(*id, *open);
                            state.keys.insert(*id, key);
                            return Ok(());
                        }
                        // Only the tool's faces decide whether this cut opens to the outside.
                        // Exclude every surviving descendant of a target face, including splits.
                        let names = &state.topology.features[id];
                        let inherited = state.topology.features[&previous]
                            .entities
                            .values()
                            .filter_map(|name| names.ancestry.get(name))
                            .flatten()
                            .copied()
                            .collect::<std::collections::BTreeSet<_>>();
                        let faces = names
                            .entities
                            .keys()
                            .filter(|f| {
                                f.kind() == ferritecad_kernel::SubShapeKind::Face
                                    && !inherited.contains(f)
                            })
                            .copied()
                            .collect::<Vec<_>>();
                        if !faces.is_empty()
                            && let Some(open) = kernel.on_exterior(&faces, &scoped)?
                        {
                            state.cut_exterior.insert(*id, open);
                        }
                    }
                    state.keys.insert(*id, key);
                }

                ObjectPayload::StepBody(part) => {
                    let ObjectPayload::ImportedStep(import) = &objects[&part.import].payload else {
                        return Err(CadError::input("missing STEP import"));
                    };
                    let (leaf, placement) = import.part(part.occurrence)?;
                    let mut h = ferritecad_types::CanonicalHasher::new("eval.step.named");
                    h.algorithm_version(1)
                        .hash(&import.source_hash)
                        .str(&leaf.definition);
                    placement.feed(&mut h);
                    source.identity(kernel).feed(&mut h);
                    scoped.tolerance().feed(&mut h);
                    for (no, (hash, original)) in &part.retained {
                        h.u64(u64::from(*no)).hash(hash).u64(u64::from(*original));
                    }
                    let key = state.topology.cache_key(*id, h.finish());
                    if !source.feature(kernel, &scoped, key, *id, state, events)? {
                        let entry = definitions.entry(part.import);
                        let parts = match entry {
                            std::collections::btree_map::Entry::Occupied(v) => v.into_mut(),
                            std::collections::btree_map::Entry::Vacant(v) => {
                                let stored = document
                                    .step_import(part.import)?
                                    .ok_or_else(|| CadError::input("missing STEP source"))?;
                                let shapes =
                                    stored.imported.scene.read_parts(kernel, &stored.source)?;
                                // Other occurrences may need this transfer even when this
                                // particular part fails validation below.
                                state.owned.extend(shapes.values().copied());
                                owned_before = state.owned.len();
                                v.insert(shapes)
                            }
                        };
                        let local = *parts
                            .get(&leaf.definition)
                            .ok_or_else(|| CadError::input("missing STEP definition"))?;
                        let labels = kernel.step_faces(local).map_err(|e| {
                            let reason = e.to_string();
                            let reason = reason.strip_prefix("invalid input: ").unwrap_or(&reason);
                            CadError::Context {
                                kind: e.kind(),
                                message: format!(
                                    "STEP part ‘{}’: {reason}.",
                                    import.part_name(leaf)
                                )
                                .into(),
                                source: Box::new(e),
                            }
                        })?;
                        let placed = kernel.transform(local, &placement, &scoped)?.shape;
                        state.owned.push(placed);
                        let names = state
                            .topology
                            .name_part(*id, local, placed, &labels, kernel)?;
                        state.topology.insert_feature(*id, names)?;
                        state.shapes.insert(*id, placed);
                        if let Source::Sidecar(cache) = &mut source {
                            store(kernel, cache, key, *id, state, events);
                        }
                    }
                    state.keys.insert(*id, key);
                }
                ObjectPayload::SplitBody(split) => {
                    use ferritecad_document::SplitSide;
                    use ferritecad_kernel::SplitSide as Side;
                    let plane = state.cutting_plane(*id, split.plane, kernel, &scoped)?;
                    let (side, tag) = match split.side {
                        SplitSide::Both => (Side::Both, 0),
                        SplitSide::Positive => (Side::Positive, 1),
                        SplitSide::Negative => (Side::Negative, 2),
                    };
                    let mut h = ferritecad_types::CanonicalHasher::new("eval.split.named");
                    h.algorithm_version(1)
                        .hash(&state.keys[&split.previous])
                        .u64(tag);
                    let p = plane.origin();
                    let n = plane.normal();
                    for value in [p.x, p.y, p.z, n.x, n.y, n.z] {
                        h.f64(value)?;
                    }
                    source.identity(kernel).feed(&mut h);
                    scoped.tolerance().feed(&mut h);
                    let key = state.topology.cache_key(*id, h.finish());
                    if !source.feature(kernel, &scoped, key, *id, state, events)? {
                        let result =
                            kernel.split(state.shapes[&split.previous], &plane, side, &scoped)?;
                        state.owned.push(result.shape);
                        let names = state.topology.name_operation(
                            *id,
                            result.shape,
                            &[&state.topology.features[&split.previous]],
                            kernel,
                        )?;
                        state.topology.insert_feature(*id, names)?;
                        state.shapes.insert(*id, result.shape);
                        if let Source::Sidecar(cache) = &mut source {
                            store(kernel, cache, key, *id, state, events);
                        }
                    }
                    state.keys.insert(*id, key);
                }
                ObjectPayload::MoveBody(ferritecad_document::MoveBody { motion, .. })
                | ObjectPayload::CopyBody(ferritecad_document::CopyBody { motion, .. }) => {
                    let input = match &object.payload {
                        ObjectPayload::CopyBody(copy) => {
                            let result = copy.source.result(&objects);
                            result
                                .filter(|id| state.shape(*id).is_some())
                                .ok_or_else(|| {
                                    CadError::input(format!(
                                        "the source ‘{}’ has no built result",
                                        objects[&copy.source.id()]
                                            .name
                                            .as_deref()
                                            .unwrap_or("Body")
                                    ))
                                })?
                        }
                        _ => object
                            .payload
                            .previous_feature()
                            .expect("Move has a predecessor"),
                    };
                    let transform = state.evaluate_motion(*id, input, motion, kernel, &scoped)?;
                    state.motions.insert(*id, transform);

                    let mut h = ferritecad_types::CanonicalHasher::new("eval.motion.named");
                    h.algorithm_version(1)
                        .str(object.payload.type_name())
                        .bytes(&input.to_bytes())
                        .hash(&state.keys[&input]);
                    source.identity(kernel).feed(&mut h);
                    scoped.tolerance().feed(&mut h);
                    transform.feed(&mut h);
                    let key = state.topology.cache_key(*id, h.finish());
                    if !source.feature(kernel, &scoped, key, *id, state, events)? {
                        let shape = state.shapes[&input];
                        let result = if matches!(motion, ferritecad_document::Motion::Scale { .. })
                        {
                            kernel.scale(shape, &transform, &scoped)?
                        } else {
                            kernel.transform(shape, &transform, &scoped)?
                        };
                        state.owned.push(result.shape);
                        let names = state.topology.name_operation(
                            *id,
                            result.shape,
                            &[&state.topology.features[&input]],
                            kernel,
                        )?;
                        state.topology.insert_feature(*id, names)?;
                        state.shapes.insert(*id, result.shape);
                        if let Source::Sidecar(cache) = &mut source {
                            store(kernel, cache, key, *id, state, events);
                        }
                    }
                    state.keys.insert(*id, key);
                }
                ObjectPayload::Grid(g) => {
                    use ferritecad_document::CellShape;
                    let faces = state.topology.resolve(
                        ferritecad_document::EntityKind::Face,
                        *id,
                        g.previous,
                        &g.faces,
                    )?;
                    let [face] = faces.as_slice() else {
                        return Err(CadError::input("Select one planar face."));
                    };
                    let payload = g.cache_key(scoped.tolerance());
                    let key = edge_archive_key(
                        source.identity(kernel),
                        &state.keys[&g.previous],
                        payload,
                    );
                    let key = state.topology.cache_key(*id, key);
                    if !source.feature(kernel, &scoped, key, *id, state, events)? {
                        let [size, wall, margin, depth] = g.dimensions.values();
                        let sides = match g.cell {
                            CellShape::Circle => 0,
                            CellShape::Triangle => 3,
                            CellShape::Square => 4,
                            CellShape::Hexagon => 6,
                        };
                        let result = kernel.grid(
                            &ferritecad_kernel::GridRequest {
                                face: *face,
                                sides,
                                size,
                                wall,
                                margin,
                                depth: (!g.through).then_some(depth),
                            },
                            &scoped,
                        )?;
                        state.owned.push(result.shape);
                        let inputs = [&state.topology.features[&g.previous]];
                        let names =
                            state
                                .topology
                                .name_operation(*id, result.shape, &inputs, kernel)?;
                        state.topology.insert_feature(*id, names)?;
                        state.shapes.insert(*id, result.shape);
                        if let Source::Sidecar(cache) = &mut source {
                            store(kernel, cache, key, *id, state, events);
                        }
                    }
                    state.keys.insert(*id, key);
                }
                ObjectPayload::Lip(_) | ObjectPayload::Groove(_) => {
                    let (lip_id, lip, mate) = match &object.payload {
                        ObjectPayload::Lip(l) => (*id, l, None),
                        ObjectPayload::Groove(g) => {
                            let Some(ObjectRecord {
                                payload: ObjectPayload::Lip(l),
                                suppressed: false,
                                ..
                            }) = objects.get(&g.lip)
                            else {
                                return Err(CadError::input(
                                    "Select an active lip for the groove.",
                                ));
                            };
                            (g.lip, l, Some(g))
                        }
                        _ => unreachable!(),
                    };
                    let previous = mate.map_or(lip.previous, |g| g.previous);
                    let face = |owner, at, faces: &[ferritecad_document::EntityReference]| {
                        let resolved = state.topology.resolve(
                            ferritecad_document::EntityKind::Face,
                            owner,
                            at,
                            faces,
                        )?;
                        match resolved.as_slice() {
                            [face] => Ok(*face),
                            _ => Err(CadError::input("Select one planar rim face.")),
                        }
                    };
                    let rim = face(lip_id, lip.previous, &lip.faces)?;
                    let lid = mate.map(|g| face(*id, previous, &g.faces)).transpose()?;
                    let payload =
                        lip.cache_key(scoped.tolerance(), mate.map(|g| (g, state.keys[&g.lip])));
                    let key =
                        edge_archive_key(source.identity(kernel), &state.keys[&previous], payload);
                    let key = state.topology.cache_key(*id, key);
                    if !source.feature(kernel, &scoped, key, *id, state, events)? {
                        let [height, thickness, clearance, draft, fillet] = lip.dimensions.values();
                        let result = kernel.lip(
                            &ferritecad_kernel::LipRequest {
                                rim,
                                lid,
                                height,
                                thickness,
                                clearance,
                                draft,
                                fillet,
                            },
                            &scoped,
                        )?;
                        state.owned.push(result.shape);
                        let mut inputs = vec![&state.topology.features[&previous]];
                        if mate.is_some() {
                            inputs.push(&state.topology.features[&lip.previous]);
                        }
                        let names =
                            state
                                .topology
                                .name_operation(*id, result.shape, &inputs, kernel)?;
                        state.topology.insert_feature(*id, names)?;
                        state.shapes.insert(*id, result.shape);
                        if let Source::Sidecar(cache) = &mut source {
                            store(kernel, cache, key, *id, state, events);
                        }
                    }
                    state.keys.insert(*id, key);
                }
                ObjectPayload::Hook(_) | ObjectPayload::Catch(_) => {
                    let (hook_id, hook, mate) = match &object.payload {
                        ObjectPayload::Hook(l) => (*id, l, None),
                        ObjectPayload::Catch(g) => {
                            let Some(ObjectRecord {
                                payload: ObjectPayload::Hook(l),
                                suppressed: false,
                                ..
                            }) = objects.get(&g.hook)
                            else {
                                return Err(CadError::input(
                                    "Select an active hook for the catch.",
                                ));
                            };
                            (g.hook, l, Some(g))
                        }
                        _ => unreachable!(),
                    };
                    let previous = mate.map_or(hook.previous, |g| g.previous);
                    let face = |owner, at, faces: &[ferritecad_document::EntityReference]| {
                        let resolved = state.topology.resolve(
                            ferritecad_document::EntityKind::Face,
                            owner,
                            at,
                            faces,
                        )?;
                        match resolved.as_slice() {
                            [face] => Ok(*face),
                            _ => Err(CadError::input("Select one planar mounting face.")),
                        }
                    };
                    let base = face(hook_id, hook.previous, &hook.faces)?;
                    let wall = mate.map(|g| face(*id, previous, &g.faces)).transpose()?;
                    let payload =
                        hook.cache_key(scoped.tolerance(), mate.map(|g| (g, state.keys[&g.hook])));
                    let key =
                        edge_archive_key(source.identity(kernel), &state.keys[&previous], payload);
                    let key = state.topology.cache_key(*id, key);
                    if !source.feature(kernel, &scoped, key, *id, state, events)? {
                        let result = kernel.snap(
                            &ferritecad_kernel::SnapRequest {
                                base,
                                wall,
                                ledge: hook.style == ferritecad_document::SnapStyle::Ledge,
                                dimensions: hook.dimensions.values(),
                            },
                            &scoped,
                        )?;
                        state.owned.push(result.shape);
                        let mut inputs = vec![&state.topology.features[&previous]];
                        if mate.is_some() {
                            inputs.push(&state.topology.features[&hook.previous]);
                        }
                        let names =
                            state
                                .topology
                                .name_operation(*id, result.shape, &inputs, kernel)?;
                        state.topology.insert_feature(*id, names)?;
                        state.shapes.insert(*id, result.shape);
                        if let Source::Sidecar(cache) = &mut source {
                            store(kernel, cache, key, *id, state, events);
                        }
                    }
                    state.keys.insert(*id, key);
                }
                ObjectPayload::Fingers(_) | ObjectPayload::Sockets(_) => {
                    let (fingers_id, fingers, mate) = match &object.payload {
                        ObjectPayload::Fingers(l) => (*id, l, None),
                        ObjectPayload::Sockets(g) => {
                            let Some(ObjectRecord {
                                payload: ObjectPayload::Fingers(l),
                                suppressed: false,
                                ..
                            }) = objects.get(&g.fingers)
                            else {
                                return Err(CadError::input(
                                    "Select active fingers for the sockets.",
                                ));
                            };
                            (g.fingers, l, Some(g))
                        }
                        _ => unreachable!(),
                    };
                    let previous = mate.map_or(fingers.previous, |g| g.previous);
                    let face = |owner, at, faces: &[ferritecad_document::EntityReference]| {
                        let resolved = state.topology.resolve(
                            ferritecad_document::EntityKind::Face,
                            owner,
                            at,
                            faces,
                        )?;
                        match resolved.as_slice() {
                            [face] => Ok(*face),
                            _ => Err(CadError::input("Select one planar mounting face.")),
                        }
                    };
                    let base = face(fingers_id, fingers.previous, &fingers.faces)?;
                    let wall = mate.map(|g| face(*id, previous, &g.faces)).transpose()?;
                    let payload = fingers.cache_key(
                        scoped.tolerance(),
                        mate.map(|g| (g, state.keys[&g.fingers])),
                    );
                    let key =
                        edge_archive_key(source.identity(kernel), &state.keys[&previous], payload);
                    let key = state.topology.cache_key(*id, key);
                    if !source.feature(kernel, &scoped, key, *id, state, events)? {
                        let result = kernel.joint(
                            &ferritecad_kernel::JointRequest {
                                base,
                                wall,
                                dimensions: fingers.dimensions.values(),
                            },
                            &scoped,
                        )?;
                        state.owned.push(result.shape);
                        let mut inputs = vec![&state.topology.features[&previous]];
                        if mate.is_some() {
                            inputs.push(&state.topology.features[&fingers.previous]);
                        }
                        let names =
                            state
                                .topology
                                .name_operation(*id, result.shape, &inputs, kernel)?;
                        state.topology.insert_feature(*id, names)?;
                        state.shapes.insert(*id, result.shape);
                        if let Source::Sidecar(cache) = &mut source {
                            store(kernel, cache, key, *id, state, events);
                        }
                    }
                    state.keys.insert(*id, key);
                }
                ObjectPayload::Combine(c) => {
                    let inputs = combine::Inputs::resolve(
                        *id,
                        c,
                        &objects,
                        state,
                        source.identity(kernel),
                        &scoped,
                    )?;
                    let key = inputs.key;
                    if !source.feature(kernel, &scoped, key, *id, state, events)? {
                        inputs.apply(*id, c, &objects, state, kernel, &scoped)?;
                        if let Source::Sidecar(cache) = &mut source {
                            store(kernel, cache, key, *id, state, events);
                        }
                    }
                    state.keys.insert(*id, key);
                }
                ObjectPayload::KeepSolids(keep) => {
                    let witnesses = match &keep.selection {
                        ferritecad_document::KeepSelection::All => Vec::new(),
                        ferritecad_document::KeepSelection::ContainingFaces(faces) => {
                            // Report every unresolved reference before testing native membership.
                            state.topology.resolve(
                                ferritecad_document::EntityKind::Face,
                                *id,
                                keep.previous,
                                faces,
                            )?;
                            faces
                                .iter()
                                .map(|face| {
                                    Ok(ferritecad_kernel::SolidWitness {
                                        reference: face.id,
                                        faces: state.topology.resolve(
                                            ferritecad_document::EntityKind::Face,
                                            *id,
                                            keep.previous,
                                            &[*face],
                                        )?,
                                    })
                                })
                                .collect::<Result<Vec<_>>>()?
                        }
                    };
                    let key = crate::cache::keep_archive_key(
                        source.identity(kernel),
                        &state.keys[&keep.previous],
                        keep.cache_key(),
                    );
                    let key = state.topology.cache_key(*id, key);
                    let restored = source.feature(kernel, &scoped, key, *id, state, events)?;
                    if !restored {
                        let previous = &state.topology.features[&keep.previous];
                        let target = state.shapes[&keep.previous];
                        let result =
                            kernel
                                .keep_solids(target, &witnesses, &scoped)
                                .map_err(|error| CadError::Context {
                                    kind: error.kind(),
                                    message: format!("KeepSolids {id}: {error}").into(),
                                    source: Box::new(error),
                                })?;
                        state.owned.push(result.shape);
                        let names = state.topology.name_operation(
                            *id,
                            result.shape,
                            &[previous],
                            kernel,
                        )?;
                        state.topology.insert_feature(*id, names)?;
                        state.shapes.insert(*id, result.shape);
                        if let Source::Sidecar(cache) = &mut source {
                            store(kernel, cache, key, *id, state, events);
                        }
                    }
                    state.keys.insert(*id, key);
                }

                ObjectPayload::Body(body) => {
                    // A Body aliases its shown feature result without truncating evaluation.
                    // It creates nothing, so it owns nothing to release.
                    if let Some(shown) = body.shown_feature() {
                        if matches!(state.status(shown), Some(RebuildStatus::Suppressed))
                            && state.shape(shown).is_none()
                        {
                            return Ok(());
                        }
                        let shape = state.shapes.get(&shown).copied().ok_or_else(|| {
                            CadError::input(format!(
                                "body {id} shows feature {shown}, which produced no shape"
                            ))
                        })?;
                        state.shapes.insert(*id, shape);
                    }
                }

                // Parameters carry no geometry. Expressions arrive with their own
                // stage; evaluating one here would be inventing a semantics.
                ObjectPayload::Parameter(p) => parameters.bind(p)?,

                // Unclaimed occurrences still belong to the imported scene.
                ObjectPayload::ImportedStep(_) => {
                    state.imports.push(*id);
                }

                ObjectPayload::Rib(_) | ObjectPayload::Boss(_) => {
                    let (request, key) = match &object.payload {
                        ObjectPayload::Rib(r) => {
                            let (request, key) = rib::resolve(*id, r, state, &scoped)?;
                            (pattern::Reinforcement::Rib(r.previous, request), key)
                        }
                        ObjectPayload::Boss(b) => {
                            let (request, key) = boss::resolve(*id, b, state, &scoped, kernel)?;
                            (pattern::Reinforcement::Boss(b.previous, request), key)
                        }
                        _ => unreachable!(),
                    };
                    let keep = repeated.contains(id);
                    let mut tool = None;
                    if !source.feature(kernel, &scoped, key, *id, state, events)? {
                        let result = request.build(kernel, keep, &scoped)?;
                        let shape = result.shape;
                        tool = result.tool;
                        state.owned.push(shape);
                        state.owned.extend(tool);
                        context.check_cancelled()?;
                        let previous = &state.topology.features[&request.previous()];
                        let names =
                            state
                                .topology
                                .name_operation(*id, shape, &[previous], kernel)?;
                        state.topology.insert_feature(*id, names)?;
                        state.shapes.insert(*id, shape);
                        if let Source::Sidecar(cache) = &mut source {
                            store(kernel, cache, key, *id, state, events);
                        }
                    }
                    if keep {
                        tools.insert(
                            *id,
                            (
                                key,
                                ferritecad_kernel::BooleanKind::Fuse,
                                pattern::Tool::Reinforcement(request, tool),
                            ),
                        );
                    }
                    state.keys.insert(*id, key);
                }
                ObjectPayload::Hole(h) => {
                    let (mut request, key) = hole::resolve(*id, h, state, &scoped)?;
                    let restored = source.feature(kernel, &scoped, key, *id, state, events)?;
                    if !restored || repeated.contains(id) {
                        hole::profile(h, &mut request, kernel)?;
                    }
                    if !restored {
                        hole::cut(*id, h, &mut request, state, &scoped, kernel)?;
                        if let Source::Sidecar(cache) = &mut source {
                            store(kernel, cache, key, *id, state, events);
                        }
                    }
                    if repeated.contains(id) {
                        tools.insert(
                            *id,
                            (
                                key,
                                ferritecad_kernel::BooleanKind::Cut,
                                pattern::Tool::Hole(request),
                            ),
                        );
                    }
                    state.keys.insert(*id, key);
                }
                ObjectPayload::Pattern(p) => {
                    let (layout, key) = pattern::resolve(*id, p, &tools, state, &scoped, kernel)?;
                    if !source.feature(kernel, &scoped, key, *id, state, events)? {
                        let names = pattern::apply(*id, p, layout, &tools, state, &scoped, kernel)?;
                        let shape = names.shape().expect("named pattern result");
                        state.topology.insert_feature(*id, names)?;
                        state.shapes.insert(*id, shape);
                        if let Source::Sidecar(cache) = &mut source {
                            store(kernel, cache, key, *id, state, events);
                        }
                    }
                    state.keys.insert(*id, key);
                }
                ObjectPayload::Fillet(_)
                | ObjectPayload::Chamfer(_)
                | ObjectPayload::Shell(_)
                | ObjectPayload::Thread(_)
                | ObjectPayload::MoveFaces(_)
                | ObjectPayload::DeleteFaces(_)
                | ObjectPayload::Draft(_) => {
                    let (previous, references, kind, payload_key) = match &object.payload {
                        ObjectPayload::Fillet(f) => (
                            f.previous,
                            &f.edges,
                            ferritecad_document::EntityKind::Edge,
                            f.cache_key(scoped.tolerance()),
                        ),
                        ObjectPayload::Chamfer(c) => (
                            c.previous,
                            &c.edges,
                            ferritecad_document::EntityKind::Edge,
                            c.cache_key(scoped.tolerance()),
                        ),
                        ObjectPayload::Thread(d) => (
                            d.previous,
                            &d.faces,
                            ferritecad_document::EntityKind::Face,
                            d.cache_key(scoped.tolerance()),
                        ),
                        ObjectPayload::MoveFaces(d) => (
                            d.previous,
                            &d.faces,
                            ferritecad_document::EntityKind::Face,
                            d.cache_key(scoped.tolerance()),
                        ),
                        ObjectPayload::DeleteFaces(d) => (
                            d.previous,
                            &d.faces,
                            ferritecad_document::EntityKind::Face,
                            d.cache_key(scoped.tolerance()),
                        ),
                        ObjectPayload::Draft(d) => (
                            d.previous,
                            &d.faces,
                            ferritecad_document::EntityKind::Face,
                            d.cache_key(scoped.tolerance(), &state.planes[&d.plane]),
                        ),
                        ObjectPayload::Shell(s) => (
                            s.previous,
                            &s.faces,
                            ferritecad_document::EntityKind::Face,
                            s.cache_key(scoped.tolerance()),
                        ),
                        _ => unreachable!("named selection operation"),
                    };
                    let target_key = state.keys.get(&previous).ok_or_else(|| {
                        CadError::topology(format!(
                            "feature {id} consumes an unavailable result {previous}"
                        ))
                    })?;
                    let selected = if matches!(&object.payload, ObjectPayload::Shell(_))
                        && references.is_empty()
                    {
                        Vec::new()
                    } else {
                        state.topology.resolve(kind, *id, previous, references)?
                    };
                    let variable = if let ObjectPayload::Fillet(fillet) = &object.payload
                        && let Some(variable) = &fillet.variable
                    {
                        let vertices = state.topology.resolve(
                            ferritecad_document::EntityKind::Vertex,
                            *id,
                            previous,
                            std::slice::from_ref(&variable.start),
                        )?;
                        Some((vertices[0], variable.end_radius_mm.value()))
                    } else {
                        None
                    };
                    let key = edge_archive_key(source.identity(kernel), target_key, payload_key);
                    let key = state.topology.cache_key(*id, key);
                    let restored = source.feature(kernel, &scoped, key, *id, state, events)?;
                    if !restored {
                        let previous_names = &state.topology.features[&previous];
                        let target = previous_names.shape().ok_or_else(|| {
                            CadError::topology(format!("feature {previous} has no shape"))
                        })?;
                        let result = match &object.payload {
                            ObjectPayload::Chamfer(c) => kernel.chamfer_edges(
                                &ChamferRequest::new(target, &selected, c.distance_mm.value())?,
                                &scoped,
                            )?,
                            ObjectPayload::Fillet(f) => {
                                let mut request =
                                    FilletRequest::new(target, &selected, f.radius_mm.value())?;
                                if let Some((start, end_radius)) = variable {
                                    request = request.with_end_radius(start, end_radius)?;
                                }
                                kernel.fillet_edges(&request, &scoped)?
                            }
                            ObjectPayload::DeleteFaces(_) => {
                                kernel.delete_faces(target, &selected, &scoped)?
                            }
                            ObjectPayload::Thread(t) => {
                                let [face] = selected.as_slice() else {
                                    return Err(CadError::input(
                                        "Thread needs exactly one cylindrical wall.",
                                    ));
                                };
                                let c = kernel.thread_cylinder(*face)?;
                                let s = t.spec;
                                let drill = ferritecad_document::MetricSize::get(s.size)?
                                    .tap_drill(s.pitch)?;
                                let required = if c.internal { drill } else { s.size };
                                if (c.diameter - required).abs() > scoped.tolerance().linear()
                                    && !(c.internal
                                        && (c.diameter - 2. * s.minor_radius()).abs()
                                            <= scoped.tolerance().linear())
                                {
                                    return Err(CadError::input(format!(
                                        "Thread {s} needs a {required} mm {}. The selected diameter is {} mm.",
                                        if c.internal { "pilot hole" } else { "shaft" },
                                        c.diameter
                                    )));
                                }
                                let length = s.length_mm.unwrap_or(c.length);
                                if length > c.length + scoped.tolerance().linear() {
                                    return Err(CadError::input(format!(
                                        "Thread length {length} mm exceeds the cylindrical wall length of {} mm.",
                                        c.length
                                    )));
                                }
                                kernel.thread(
                                    &ferritecad_kernel::ThreadRequest {
                                        face: *face,
                                        size: s.size,
                                        pitch: s.pitch,
                                        length: length.min(c.length),
                                        gap: s.clearance_mm,
                                        left: s.left_handed,
                                        reverse: s.reversed,
                                        chamfer: s.chamfer,
                                        cosmetic: s.cosmetic,
                                    },
                                    &scoped,
                                )?
                            }
                            ObjectPayload::MoveFaces(m) => kernel.move_faces(
                                &ferritecad_kernel::MoveFacesRequest {
                                    target,
                                    faces: &selected,
                                    distance_mm: m.distance_mm.value(),
                                    face_name: &|face| {
                                        let name = previous_names.entities.get(&face)?;
                                        let producer = state.topology.producer(&name.digest)?;
                                        let labels =
                                            state.topology.labels(&document.objects().ok()?);
                                        labels
                                            .geometry(
                                                producer,
                                                ferritecad_document::EntityKind::Face,
                                                name.digest,
                                            )
                                            .map(str::to_owned)
                                    },
                                },
                                &scoped,
                            )?,
                            ObjectPayload::Draft(d) => kernel
                                .draft_faces(
                                    &ferritecad_kernel::DraftRequest {
                                        target,
                                        faces: &selected,
                                        plane: state.planes[&d.plane],
                                        reversed: d.reversed,
                                        angle: d.angle.value(),
                                        face_name: &|face| {
                                            previous_names.entities.get(&face).map(|n| n.digest)
                                        },
                                    },
                                    &scoped,
                                )
                                .map_err(|error| {
                                    if error.kind() != ferritecad_types::ErrorKind::Kernel {
                                        return error;
                                    }
                                    CadError::Context {
                                        kind: error.kind(),
                                        message: format!("Draft {id}: {error}").into(),
                                        source: Box::new(error),
                                    }
                                })?,
                            ObjectPayload::Shell(shell) => kernel
                                .shell_faces(
                                    &ShellRequest::new(
                                        target,
                                        &selected,
                                        shell.thickness_mm.value(),
                                    )?
                                    .with_outward(shell.direction == ShellDirection::Outward),
                                    &scoped,
                                )
                                .map_err(|error| {
                                    if error.kind() != ferritecad_types::ErrorKind::Kernel {
                                        return error;
                                    }
                                    let unit = document.meta().display_length_unit;
                                    let amount = shell.thickness_mm.value();
                                    let thickness = amount / unit.per_base_unit();
                                    CadError::kernel_because(
                                        format!(
                                            "Shell {id} at wall thickness {thickness} {}: {error}",
                                            unit.symbol()
                                        ),
                                        error,
                                    )
                                })?,
                            _ => unreachable!("named selection operation"),
                        };
                        state.owned.push(result.shape);
                        context.check_cancelled()?;
                        let names = state.topology.name_operation(
                            *id,
                            result.shape,
                            &[previous_names],
                            kernel,
                        )?;
                        state.topology.insert_feature(*id, names)?;
                        state.shapes.insert(*id, result.shape);
                        if let Source::Sidecar(cache) = &mut source {
                            store(kernel, cache, key, *id, state, events);
                        }
                    }
                    state.keys.insert(*id, key);
                }

                other => {
                    return Err(CadError::unsupported(format!(
                        "object {id} has payload {}, which the cold evaluator does not implement",
                        other.type_name()
                    )));
                }
            }

            Ok(())
        })();
        match outcome {
            Ok(()) => {
                if matches!(source, Source::Live(..)) {
                    // Retain source tools until the last pattern has run. They never
                    // become accepted feature results of their own.
                    let published = state.shape(*id);
                    let mut i = owned_before;
                    while i < state.owned.len() {
                        if Some(state.owned[i]) == published
                            || tools
                                .get(id)
                                .is_some_and(|(_, _, t)| t.shape() == Some(state.owned[i]))
                        {
                            i += 1;
                        } else {
                            kernel.release(state.owned.remove(i));
                        }
                    }
                }
                state.statuses.insert(
                    *id,
                    if object.suppressed {
                        RebuildStatus::Suppressed
                    } else {
                        RebuildStatus::Built
                    },
                );
            }
            Err(error) if error.kind() == ferritecad_types::ErrorKind::Cancellation => {
                return Err(error);
            }
            Err(error) => {
                for shape in state.owned.drain(owned_before..).rev() {
                    kernel.release(shape);
                }
                state.shapes.remove(id);
                state.profiles.remove(id);
                state.profile_failures.remove(id);
                state.keys.remove(id);
                state.topology.remove_feature(*id);
                let error = if let Some((kind, _)) = sections
                    && error.kind() == ferritecad_types::ErrorKind::Kernel
                {
                    CadError::Context {
                        kind: error.kind(),
                        message: format!("{kind} {id}: {error}").into(),
                        source: Box::new(error),
                    }
                } else {
                    error
                };
                state.statuses.insert(*id, RebuildStatus::Failed { error });
            }
        }
    }
    if !definitions.is_empty() {
        let local: std::collections::BTreeSet<_> = definitions
            .into_values()
            .flat_map(|m| m.into_values())
            .collect();
        state.owned.retain(|s| !local.contains(s));
        for shape in local {
            kernel.release(shape);
        }
    }
    for (_, _, tool) in tools.into_values() {
        if let Some(shape) = tool.shape()
            && let Some(i) = state.owned.iter().position(|s| *s == shape)
        {
            kernel.release(state.owned.swap_remove(i));
        }
    }
    if let Some(assembly) = document.assembly()? {
        let old_assembly = match &source {
            Source::Live(Some(old), _) => old.assembly.as_ref(),
            _ => None,
        };
        let identity = source.identity(kernel).clone();
        let evaluated = crate::assembly::evaluate_assembly(
            document,
            &assembly,
            &objects,
            kernel,
            old_assembly,
            &identity,
            context,
            state,
        )?;
        state.assembly = Some(evaluated);
    }
    // Covers a cancellation concurrent with the final non-kernel feature.
    context.check_cancelled()?;
    Ok(())
}

/// What the cache did about one feature.
///
/// A feature can produce more than one of these: a miss is followed by a
/// failed write when the rebuilt result could not be stored.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CacheEvent {
    pub feature: ObjectId,
    pub outcome: CacheOutcome,
    /// Why, when the outcome is a refusal or a failure.
    pub detail: Option<String>,
}

/// The four things that can happen to one feature's cache entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum CacheOutcome {
    /// The stored archive was used, and the kernel did not build this feature.
    Hit,
    /// Nothing usable was stored.
    ///
    /// Includes damage the sidecar detected itself: [`CacheStore`] verifies
    /// its own content hashes and reports a corrupt payload as absent, which
    /// is indistinguishable from never having been written and needs the same
    /// response.
    Miss,
    /// Intact bytes that are not a usable archive.
    ///
    /// Narrower than a miss on purpose: something was stored, it survived
    /// storage, and it was still refused — by the codec, or by a kernel that
    /// could not decode the B-Rep inside it. That is a defect worth surfacing,
    /// where a miss is ordinary.
    Rejected,
    /// The feature was rebuilt and its archive could not be kept.
    ///
    /// The rebuild is unaffected; the next run will simply be cold again.
    WriteFailed,
}

impl CacheEvent {
    fn new(feature: ObjectId, outcome: CacheOutcome, detail: Option<String>) -> Self {
        Self {
            feature,
            outcome,
            detail,
        }
    }
}

/// Tries to restore one feature instead of computing it.
///
/// `Ok(true)` means the shape is built, named and owned by `state`. `Ok(false)`
/// means the caller must extrude, and says why in `events`. An error is a
/// genuine failure of the rebuild — cancellation, or a kernel that restored a
/// shape it will not then describe — never a disappointing cache.
fn restore<K: GeometryKernel + ?Sized>(
    kernel: &mut K,
    cache: &CacheStore,
    context: &OperationContext,
    key: ferritecad_types::ContentHash,
    id: ObjectId,
    state: &mut RebuildResult,
    events: &mut Vec<CacheEvent>,
) -> Result<bool> {
    let archived = match load_feature_archive(cache, kernel.identity(), key, id) {
        Ok(Some(archived)) => archived,
        Ok(None) => {
            events.push(CacheEvent::new(id, CacheOutcome::Miss, None));
            return Ok(false);
        }
        Err(error) => {
            events.push(CacheEvent::new(
                id,
                CacheOutcome::Rejected,
                Some(error.to_string()),
            ));
            return Ok(false);
        }
    };

    // A blob this kernel will not decode is still only a cache problem. The
    // map is left untouched by a failure here, so the fresh build below
    // records this feature over nothing rather than over a half-restore.
    if let Err(error) = restore_feature(kernel, &archived, &mut state.topology) {
        if error.kind() == ferritecad_types::ErrorKind::Cancellation {
            return Err(error);
        }
        events.push(CacheEvent::new(
            id,
            CacheOutcome::Rejected,
            Some(error.to_string()),
        ));
        return Ok(false);
    }

    let shape = state
        .topology
        .feature(id)
        .and_then(|names| names.shape())
        .ok_or_else(|| {
            CadError::kernel(format!(
                "restoring feature {id} produced names without a shape to hang them on"
            ))
        })?;

    // Ownership first, and before the cancellation check: the shape exists in
    // the session from the moment it was decoded, and anything that unwinds
    // from here must be able to hand it back.
    state.owned.push(shape);
    state.shapes.insert(id, shape);
    events.push(CacheEvent::new(id, CacheOutcome::Hit, None));

    context.check_cancelled()?;
    Ok(true)
}

/// Keeps a freshly built feature for next time, or reports why it could not.
///
/// Deliberately infallible. The geometry is already correct and already in
/// hand; turning a storage problem into a failed rebuild would trade a slow
/// next run for no result at all.
fn store<K: GeometryKernel + ?Sized>(
    kernel: &mut K,
    cache: &mut CacheStore,
    key: ferritecad_types::ContentHash,
    id: ObjectId,
    state: &RebuildResult,
    events: &mut Vec<CacheEvent>,
) {
    let identity = kernel.identity().clone();
    let stored = archive_feature(kernel, &state.topology, id)
        .and_then(|archived| store_feature_archive(cache, &identity, key, &archived));

    if let Err(error) = stored {
        events.push(CacheEvent::new(
            id,
            CacheOutcome::WriteFailed,
            Some(error.to_string()),
        ));
    }
}

/// One feature's slice of the whole rebuild's progress.
///
/// A kernel reports how far it is through the operation it was given; someone
/// watching a rebuild wants to know how far it is through the document. This
/// wraps the caller's sink so a kernel's `0.0` and `1.0` for feature `done` of
/// `total` arrive as the fractions of the document they actually are.
///
/// Wrapping rather than forwarding is what keeps one meaning on one channel: a
/// sink that saw the kernel's numbers unchanged would watch the count sweep to
/// completion once per feature, with no way to tell that from being finished.
///
/// Only what a kernel reports moves the count. A plan item that asks no
/// kernel anything – a datum, a sketch, a stored import – passes in silence,
/// because a progress report has always meant that geometry was worked on and
/// broadening it here would let a callback cancel a rebuild earlier than the
/// work it was watching.
///
/// Everything else about the context travels unchanged, the cancel token
/// included: it is the same token, so a progress callback can still stop the
/// rebuild it is watching.
fn within(context: &OperationContext, done: usize, total: usize) -> OperationContext {
    let outer = context.progress().clone();
    let (done, total) = (done as f64, total.max(1) as f64);

    OperationContext::new(context.tolerance())
        .with_cancel(context.cancel().clone())
        .with_progress(ProgressSink::new(move |fraction| {
            outer.report((done + fraction) / total);
        }))
}

fn ensure_rebuildable(document: &Document) -> Result<()> {
    let report = document.validate()?;
    let structural: Vec<_> = report
        .errors()
        .map(|diagnostic| format!("{}: {}", diagnostic.code, diagnostic.message))
        .collect();
    if !structural.is_empty() {
        return Err(CadError::input(format!(
            "document validation failed before cold rebuild: {}",
            structural.join("; ")
        )));
    }
    // A missing solver limits this build, as an unsupported capability does.
    // As a sketch's own failure it would be in every baseline, so an edit
    // nothing could check would pass as one that adds no failure.
    if let Err(unavailable) = ferritecad_sketch_solver::availability() {
        for object in document.objects()? {
            if let ObjectPayload::Sketch(sketch) = &object.payload
                && sketch.has_driving_constraints()
            {
                return Err(CadError::unsupported(format!(
                    "Sketch {:?} carries {} constraint(s) and {unavailable}",
                    object.name.as_deref().unwrap_or("Unnamed sketch"),
                    sketch.constraints.len()
                )));
            }
        }
    }
    Ok(())
}

fn section_profile<'a>(
    kind: &str,
    id: ObjectId,
    sketch: ObjectId,
    state: &'a RebuildResult,
) -> Result<&'a Profile> {
    let profile = state.profile(sketch).ok_or_else(|| {
        let message = format!("{kind} {id} sketch {sketch} gives no profile");
        if let Some(reason) = state.profile_failures.get(&sketch) {
            CadError::input_because(
                format!("{message}: {reason}"),
                std::sync::Arc::clone(reason),
            )
        } else {
            CadError::input(message)
        }
    })?;
    if profile.regions().len() != 1 {
        return Err(CadError::input(format!(
            "{kind} {id} sketch {sketch} has multiple regions; \
             each {kind} profile needs its own sketch"
        )));
    }
    Ok(profile)
}

fn loft_request(
    id: ObjectId,
    loft: &ferritecad_document::Loft,
    objects: &BTreeMap<ObjectId, ObjectRecord>,
    state: &RebuildResult,
    tolerance: ferritecad_types::Tolerance,
) -> Result<ferritecad_kernel::LoftRequest> {
    let mut profiles = Vec::with_capacity(loft.profiles.len());
    let mut centres = Vec::with_capacity(loft.profiles.len());
    let mut holes = None;
    let mut previous: Option<(ObjectId, SketchPlane)> = None;
    for &sketch in &loft.profiles {
        let ObjectPayload::Sketch(drawing) = &objects[&sketch].payload else {
            return Err(CadError::input(format!(
                "Loft {id} requires a sketch, got {sketch}"
            )));
        };
        let profile = section_profile("Loft", id, sketch, state)?;
        let count = profile.inner().len();
        let first = *holes.get_or_insert(count);
        if first != count {
            use ferritecad_types::{Refusal, Spelling};
            let counts = |prefix: Refusal| {
                prefix
                    .then(" has ")
                    .number(count as f64, Spelling::Scalar)
                    .then(if count == 1 {
                        " inner contour, the first section has "
                    } else {
                        " inner contours, the first section has "
                    })
                    .number(first as f64, Spelling::Scalar)
            };
            let section = Refusal::new("").object(sketch, None);
            return Err(CadError::invalid(
                counts(
                    Refusal::new("Loft ")
                        .object(id, None)
                        .then(" sketch ")
                        .object(sketch, None),
                )
                .in_report(counts(section)),
            ));
        }
        let plane = *profile.plane();
        if let Some((other, from)) = previous {
            let a = from.origin();
            let b = plane.origin();
            let delta = ferritecad_types::Vec3::new(b.x - a.x, b.y - a.y, b.z - a.z)?;
            if from.normal().cross(plane.normal())?.length() <= tolerance.angular()
                && from.normal().dot(delta).abs() <= tolerance.linear()
            {
                return Err(CadError::input(format!(
                    "Loft {id} adjacent sketches {other} and {sketch} lie in the same plane"
                )));
            }
        }
        previous = Some((sketch, plane));
        centres.push(section_centre(profile)?);
        profiles.push((drawing.plane, profile.clone()));
    }
    // OCCT builds a sequence that turns back into a self-intersecting solid
    // that passes the analyzer with cancelling volume, so refuse it here.
    for i in 1..profiles.len().saturating_sub(1) {
        let plane = profiles[i].1.plane();
        let side = |p: ferritecad_types::Point3| -> Result<f64> {
            let o = plane.origin();
            Ok(plane.normal().dot(ferritecad_types::Vec3::new(
                p.x - o.x,
                p.y - o.y,
                p.z - o.z,
            )?))
        };
        let (before, after) = (side(centres[i - 1])?, side(centres[i + 1])?);
        if before.abs() <= tolerance.linear()
            || after.abs() <= tolerance.linear()
            || (before > 0.) == (after > 0.)
        {
            use ferritecad_types::Refusal;
            let turn = loft.profiles[i];
            return Err(CadError::invalid(
                Refusal::new("Loft ")
                    .object(id, None)
                    .then(" turns back at sketch ")
                    .object(turn, None)
                    .then(": sketches ")
                    .object(loft.profiles[i - 1], None)
                    .then(" and ")
                    .object(loft.profiles[i + 1], None)
                    .then(" are not on opposite sides of its plane")
                    .in_report(
                        Refusal::new("the path turns back at ")
                            .object(turn, None)
                            .then(" – check the section order"),
                    ),
            ));
        }
    }
    Ok(ferritecad_kernel::LoftRequest {
        profiles,
        ruled: loft.ruled,
    })
}

/// The mean of an outer loop's corners, or a circle's centre, in model space.
fn section_centre(profile: &ferritecad_kernel::Profile) -> Result<ferritecad_types::Point3> {
    let segments = profile.outer().segments();
    let mut sum = [0.; 3];
    for segment in segments {
        let point = match segment.geometry {
            ferritecad_kernel::SegmentGeometry::Circle { center, .. } => center,
            ferritecad_kernel::SegmentGeometry::Spline(_) => {
                return Err(CadError::unsupported(
                    "Loft does not yet support spline sections",
                ));
            }
            ref geometry => geometry.start()?,
        };
        let p = profile.plane().to_model(point)?;
        sum = [sum[0] + p.x, sum[1] + p.y, sum[2] + p.z];
    }
    let n = segments.len() as f64;
    ferritecad_types::Point3::new(sum[0] / n, sum[1] / n, sum[2] / n)
}

fn boolean_kind(
    operation: ferritecad_document::SolidOperation,
) -> Result<ferritecad_kernel::BooleanKind> {
    use ferritecad_document::SolidOperation as S;
    use ferritecad_kernel::BooleanKind as B;
    match operation {
        S::Add => Ok(B::Fuse),
        S::Cut => Ok(B::Cut),
        S::Intersect => Ok(B::Common),
        _ => Err(CadError::input(
            "a boolean feature must specify Add, Cut or Intersect",
        )),
    }
}

#[derive(Clone)]
enum SurfaceEnd {
    Next(ShapeHandle),
    Face {
        faces: Vec<ferritecad_kernel::SubShapeHandle>,
        offset: f64,
    },
    Vertex(ferritecad_kernel::SubShapeHandle),
}

#[derive(Clone)]
enum SweepRequest {
    UpTo {
        profile: Profile,
        reversed: bool,
        end: SurfaceEnd,
        support_key: ContentHash,
        payload_key: ContentHash,
    },
    ThroughAll {
        profile: Profile,
        reversed: bool,
        target: ShapeHandle,
    },
    Extrude(ferritecad_kernel::ExtrudeRequest),
    Revolve(ferritecad_kernel::RevolveRequest),
    Loft(ferritecad_kernel::LoftRequest),
    Pipe(ferritecad_kernel::PipeRequest),
    Path(ferritecad_kernel::SweepPathRequest),
    Helix(ferritecad_kernel::HelixRequest),
}
impl SweepRequest {
    fn key(
        &self,
        kernel: &ferritecad_kernel::KernelIdentity,
        context: &OperationContext,
    ) -> ContentHash {
        match self {
            Self::UpTo {
                profile,
                support_key,
                payload_key,
                ..
            } => {
                let mut h = ferritecad_types::CanonicalHasher::new("eval.extrude.up-to");
                h.algorithm_version(1);
                kernel.feed(&mut h);
                context.tolerance().feed(&mut h);
                profile.feed(&mut h);
                h.hash(support_key).hash(payload_key);
                h.finish()
            }
            Self::ThroughAll {
                profile, reversed, ..
            } => through_all_profile_key(profile, *reversed),
            Self::Extrude(r) => extrude_archive_key(kernel, r, context),
            Self::Pipe(request) => {
                let mut h = ferritecad_types::CanonicalHasher::new("feature.pipe");
                h.algorithm_version(1);
                kernel.feed(&mut h);
                context.tolerance().feed(&mut h);
                request.feed(&mut h);
                h.finish()
            }
            Self::Path(request) => {
                let mut h = ferritecad_types::CanonicalHasher::new("feature.sweep");
                h.algorithm_version(1);
                kernel.feed(&mut h);
                context.tolerance().feed(&mut h);
                request.feed(&mut h);
                h.finish()
            }
            Self::Helix(request) => {
                let mut h = ferritecad_types::CanonicalHasher::new("feature.helix");
                h.algorithm_version(1);
                kernel.feed(&mut h);
                context.tolerance().feed(&mut h);
                request.feed(&mut h);
                h.finish()
            }
            Self::Loft(request) => {
                // A bare tool starts a Body. The common boolean key supplies
                // the operation and predecessor for Add, Cut and Intersect.
                let mut h = ferritecad_types::CanonicalHasher::new("feature.loft");
                h.algorithm_version(1);
                kernel.feed(&mut h);
                context.tolerance().feed(&mut h);
                h.u64(request.profiles.len() as u64);
                for (_, profile) in &request.profiles {
                    profile.feed(&mut h);
                }
                h.bool(request.ruled);
                h.finish()
            }
            Self::Revolve(r) => revolve_archive_key(kernel, r, context),
        }
    }
    fn build(
        self,
        kernel: &mut (impl GeometryKernel + ?Sized),
        context: &OperationContext,
        boolean_tool: bool,
    ) -> Result<ferritecad_kernel::OperationResult> {
        let request = match self {
            Self::UpTo {
                profile,
                reversed,
                end,
                ..
            } => match end {
                SurfaceEnd::Next(target) => {
                    return kernel.extrude_to_next(&profile, reversed, target, context);
                }
                SurfaceEnd::Face { faces, offset } => {
                    return kernel.extrude_to_face(&profile, reversed, &faces, offset, context);
                }
                SurfaceEnd::Vertex(vertex) => {
                    let extent = crate::convert::vertex_extent(
                        *profile.plane(),
                        reversed,
                        kernel.vertex_point(vertex)?,
                    )?;
                    ferritecad_kernel::ExtrudeRequest::new(profile, extent, reversed)
                }
            },
            Self::ThroughAll {
                profile,
                reversed,
                target,
            } => {
                let n = profile.plane().normal();
                let sign = if reversed { -1. } else { 1. };
                let direction = ferritecad_types::Vec3::new(n.x * sign, n.y * sign, n.z * sign)?;
                let bounds = kernel.projected_bounds(target, direction)?;
                through_all_request(profile, reversed, bounds)?
            }
            Self::Extrude(r) => r,
            Self::Pipe(r) => return kernel.pipe(&r, context),
            Self::Path(r) => return kernel.sweep_path(&r, context),
            Self::Helix(r) => return kernel.helix(&r, context),
            Self::Loft(r) => return kernel.loft(&r, context),
            Self::Revolve(r) => return kernel.revolve(&r, context),
        };
        let request = if boolean_tool {
            request.for_boolean_tool()
        } else {
            request
        };
        kernel.extrude(&request, context)
    }
}
