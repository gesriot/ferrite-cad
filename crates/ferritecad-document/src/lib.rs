// SPDX-License-Identifier: MIT
//! The FerriteCAD native document.
//!
//! A document is a single SQLite file with the extension `.fcad`. It holds
//! everything the model means and nothing that can be recomputed: the feature
//! graph, sketches, parameters, expressions and consumed feature inputs.
//!
//! # Source of truth and cache are different files
//!
//! Anything derived — B-Rep, tessellation, entity mappings, previews — lives in
//! a separate `.fcad-cache` sidecar written by [`CacheStore`]. Deleting the
//! sidecar can only cost time, never meaning, and the separation is enforced by
//! the filesystem rather than by discipline. The two files also want different
//! durability settings: the document is journalled conservatively so that it
//! stays a single portable file, while the sidecar uses WAL for speed.
//!
//! # An imported file is source of truth too
//!
//! A STEP file brought into a document is stored whole, byte for byte, in
//! `imported_sources`. It is not a cache and not a convenience: the scene
//! stored beside it is one kernel's reading of those bytes, and a reading can
//! be redone in a new session, but only while the bytes are still here. An
//! external path would make the document depend on a file it does not own; a
//! chunked or linked mode is deferred until measured sizes justify one.
//!
//! Nothing here calls a kernel. [`Document::reopen_step_import`] is handed the
//! importer and checks the bytes against their stored length and hash before
//! that importer sees them, then compares the whole scene it produced with the
//! one stored, and only then lets a caller near the new handles.
//!
//! Imported definitions bind by their source keys and placements retain their
//! stored occurrence identities. Every object has one CBOR payload layout.
//! Unknown types and corrupt payloads fail opening the document.

mod assembly;
mod cache;
pub use assembly::{
    Assembly, AssemblyComponent, AssemblyEdit, AssemblyInstance, AssemblyMate, ComponentSource,
    ExternalPartInput, ExternalSourceStatus, LIMIT_TOLERANCE, MAX_ASSEMBLY_PAYLOAD_BYTES,
    MAX_EXTERNAL_SOURCE_BYTES, MateAnchor, MateEnd, MateKind, MateLimits, MateTreeAnalysis,
    MateTreeNode, RIGID_TOLERANCE, invert_rigid, orthonormalize_rigid, sanitize_source_name,
    validate_rigid,
};
mod text;
pub use text::{FontData, SketchText, TextAlign, TextFont, TextSpan};
mod spline;
pub use spline::CubicSpline;
mod curve_edit;
pub use curve_edit::{CurveEditItem, CurveEditReport, OffsetChain, OffsetSide};
mod clock;
pub use clock::{local_date, local_offset_ms};
mod document;
pub use document::drawing::{
    DimensionKind, DimensionStyle, DrawingNote, DrawingSheet, DrawingTarget, ProjectionAngle,
    SectionView, SheetDimension, SheetLayout, SheetView, Tolerance,
};
pub use document::sizes::{SizeRow, SizeTable};
mod edit;
mod expression_edit;
mod reference_dimension;
pub use reference_dimension::ReferenceDimension;
mod sketch_labels;
mod sketch_pattern;
mod sketch_profile;
pub use sketch_pattern::{ExpandedSketch, PatternCopies, SketchPattern};
pub use sketch_profile::{SketchProfile, SketchRectangle};
mod sketch_units;
pub use expression_edit::{EditChange, ExpressionSlot, ExpressionSlotValue, FeatureAddition};
mod height_edit;
mod history;
mod polygon;
mod revolve;
mod sketch_changes;
pub use polygon::{AnnularExtrusion, CircleExtrusion, FullTurnRevolution, PolygonExtrusion};
pub use revolve::{RevolveChoice, RevolveSegment, revolve_choices};
pub use sketch_changes::{SketchVertex, move_sketch_vertices, validate_sketch_changes};

mod pipe;
pub use pipe::{PathPoint, Pipe, PipeSection, SpacePath};
mod datum;
pub use datum::{DatumAxis, DatumEnd, DatumPoint, DatumReference};
mod entity_reference;
pub use entity_reference::{EntityKind, EntityReference, ReferenceMeaning, Selection};
mod candidate;
mod envelope;
mod formula;
mod parameters;
pub use parameters::ParameterValues;
mod dependent_closure;
mod graph;
mod hole;
mod screws;
pub use hole::{Hole, HoleExtent, HoleHead, HoleTip};
pub use screws::{Fit, METRIC, MetricSize, Recess, Screw};
mod rib;
pub use rib::{Rib, RibSide};
mod boss;
pub use boss::{Boss, BossExtent};
mod pattern;
pub use pattern::{
    CurvePattern, Pattern, PatternAxis, PatternDirection, PatternGeometry, PatternPlane,
    PatternRows, PatternSource, PatternTransform,
};
mod model;
mod model_tree;
mod schema;
mod validate;

pub use cache::{CacheEntry, CacheStore};
pub use document::{
    Access, CheckpointEntry, Document, DocumentMeta, DocumentWriter, EmbeddedPartDocument,
    MAX_CHECKPOINT_BYTES, MAX_CHECKPOINT_NAME_CHARS, MAX_CHECKPOINTS, ObjectRecord,
    ReopenedStepImport, StepImportRequest, StepImporter, StoredStepImport, checkpoint_name,
    open_bytes_read_only,
};
pub use edit::{DocumentVersion, ExtrudeEditSource, ParameterConsumer};
pub use envelope::Envelope;
pub use ferritecad_types::Material;
pub use graph::{Dependency, DependencyRole, evaluation_order};
pub use model::{
    Body, Catch, CellShape, Chamfer, DatumPlane, DeleteFaces, Draft, EndCondition, Expression,
    Extrude, Fillet, Fingers, Grid, GridDimensions, Groove, Helix, Hook, ImportedDefinitionRef,
    ImportedStep, ImporterIdentity, JointDimensions, LineSide, Lip, LipDimensions, Loft, MoveFaces,
    ObjectKind, ObjectPayload, Parameter, Point2, Projection, RadiusSide, Revolve, RevolveAngle,
    RevolveAxis, RevolveExtent, STEP_SOURCE_FORMAT, Shell, ShellDirection, Sketch,
    SketchConstraint, SketchConstraintRule, SketchCurve, SketchGeometry, SketchPointRef,
    SketchPointSelector, SketchSegmentRef, SketchTangency, SnapDimensions, SnapStyle, Sockets,
    SolidOperation, SplinePoint, Sweep, Thread, ThreadSpec, VariableFillet,
};
pub use schema::{CACHE_EXTENSION, DOCUMENT_EXTENSION};
pub use sketch_labels::SketchLabels;
pub use sketch_units::{SketchUnits, editable_degrees};
pub use validate::{Diagnostic, Severity, ValidationReport};

mod sketch_constraints;
pub use sketch_constraints::{
    AddLineConstraint, AddSketchConstraint, CircleConstraintKind, CircleRadiusMm, DirectedAngle,
    DirectedLine, LineConstraintKind, LineEndpoint, LineLengthMm, LineRelation,
    SketchConstraintEdits, SketchCoordinateMm, constraint_circle_roles, sketch_constraint_changes,
};

pub use height_edit::validate_extrude_distance;

pub use model_tree::{ModelRowId, ModelTree, ModelTreeRow, ObjectLabels, ReferenceLabels};

#[cfg(test)]
mod test_changes;

mod split;
mod step_body;
pub use split::{SplitBody, SplitSide};
pub use step_body::{StepBody, StepReplacement, StepUse};
mod motion;
pub use motion::{CopyBody, CopySource, Motion, MoveBody, ScaleCenter, scale_factor};
mod combine;
pub use combine::{Combine, consumed_bodies};
mod keep_solids;
pub use keep_solids::{KeepSelection, KeepSolids};
