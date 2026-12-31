// SPDX-License-Identifier: MIT
//! Deciding what to rebuild, and in what order.
//!
//! The core of this crate answers two questions: given that some objects
//! changed, *which* objects are now stale, and *in what order* may they be
//! recomputed. Those parts spawn no threads and know nothing about any
//! kernel — they are pure functions over identifiers and edges, which is what
//! makes them testable without a document on disk and without Open CASCADE
//! present at all. Around them sit the two things that need a kernel to mean
//! anything: [`rebuild_cold`], which runs a plan, and
//! [`store_extrude_archive`], which writes one feature's result somewhere it
//! can be found again. Neither owns a kernel session or a cache sidecar; both
//! are handed one.
//!
//! # Determinism
//!
//! Every result is fully determined by the graph's content, never by the order
//! it was handed over or by a hash seed. Two machines given the same document
//! produce the same plan, level for level. That is not tidiness: comparing
//! rebuild results across platforms is impossible if the schedule itself can
//! differ, and a non-deterministic schedule turns an intermittent kernel bug
//! into one nobody can reproduce.
//!
//! # What "dirty" means here
//!
//! Dirtiness travels along dependency edges in one direction only: if an object
//! changed, everything that reads it is stale too, transitively. A dependency
//! that did *not* change stays clean, and a stale object is allowed to depend on
//! it — that clean result is exactly what a cache is for. Independent branches
//! of the graph are untouched.

mod assembly;
mod cache;
pub use assembly::{
    AnchorFrame, EvaluatedAssembly, EvaluatedComponent, EvaluatedInstance, EvaluatedMate,
    mate_relative_transform, solve_child_placement, spatial_dof_rank,
};
mod cold;
mod convert;
mod profile_issue;
mod profile_mark;
pub use profile_issue::ProfileIssue;
pub use profile_mark::ProfileMark;
mod datum;
mod projection;
mod regions;
pub use regions::intersects_except_joints;
mod text;
pub use text::text_segments;

mod dirty;
mod document_graph;
mod mass;
mod measurement;
pub use mass::{BodyMass, MassProperties, MassReport};
mod plan;
pub use measurement::{MeasureTarget, Measured};
mod presentation;
mod solve;

pub use cache::{
    boolean_archive_key, extrude_archive_key, load_extrude_archive, load_feature_archive,
    revolve_archive_key, store_extrude_archive, store_feature_archive,
};
pub use cold::{
    CacheEvent, CacheOutcome, CurveStation, LiveModel, PipeAxis, RebuildResult, rebuild_cached,
    rebuild_cold, round_path,
};
pub use convert::{
    SketchEvaluation, extrude_request, fitted_spline_geometry, plane_from_datum,
    profile_from_sketch, revolve_request, segment_geometry, spline_geometry,
};
pub use dirty::{DependentIndex, dirty_set};
pub use document_graph::DocumentGraph;
pub use plan::{RebuildPlan, plan_full_rebuild, plan_rebuild};
pub use presentation::{PresentedCurve, SketchPresentation};
pub use solve::solve_cancellable as solve_sketch_cancellable;
pub use solve::solved_at as solve_sketch_at;
pub use solve::{ConflictingConstraint, SketchConflict, SketchDrag, SketchSolveReport};

/// Solve a draft with the same translation and diagnostics as a rebuild.
/// A drawing without constraints needs no solve and returns `Ok(None)`.
pub fn solve_sketch(
    sketch: &ferritecad_document::Sketch,
    id: ferritecad_types::ObjectId,
) -> ferritecad_types::Result<Option<(ferritecad_document::Sketch, SketchSolveReport)>> {
    solve::solved(sketch, id)
}

/// Solve a draft using its document's display units for diagnostics.
pub fn solve_sketch_with_units(
    sketch: &ferritecad_document::Sketch,
    id: ferritecad_types::ObjectId,
    units: ferritecad_document::SketchUnits,
) -> ferritecad_types::Result<Option<(ferritecad_document::Sketch, SketchSolveReport)>> {
    solve::solved_at(sketch, id, ferritecad_types::Tolerance::default(), units)
}

/// Whether this build can solve a constrained sketch at all.
///
/// Forwarded rather than re-derived, so a caller that depends on the evaluator
/// asks the crate that owns the library instead of guessing from a feature
/// flag. A sketch with no constraints never needs an answer to this.
pub fn solver_available() -> bool {
    ferritecad_sketch_solver::is_available()
}

mod status;
pub use status::*;

mod facts;
pub use facts::RebuildFacts;
