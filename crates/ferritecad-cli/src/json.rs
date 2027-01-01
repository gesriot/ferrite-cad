// SPDX-License-Identifier: MIT
//! Opt-in CLI wire v1. Presentation only: document/jobs own the facts and edit.
//!
//! This schema is independent of .fcad versions and content-version hashing.
//! Keep its DTOs explicit rather than serializing an evolving domain object.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ferritecad_document::{Document, ExtrudeEditSource};
use ferritecad_types::{CadError, ContentHash, DocumentId, ObjectId, Result, StableEntityId};
use serde::{Deserialize, Serialize};

mod checkpoint;
pub(crate) mod constraints;
mod fbx;
mod import;
mod recovery;
#[cfg(test)]
mod tests;
mod validate;
pub use checkpoint::{CheckpointCopied, CheckpointList};
pub use fbx::ExportedFbx;
pub use import::emit_import;
pub use recovery::{RecoveryList, emit_recovery_extract};
pub use validate::Validated;

const SCHEMA_VERSION: u32 = 1;
/// Delivery failed. An operation may have published; never retry it here.
const EXIT_REPORT_DELIVERY: u8 = 7;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Operation {
    Sizes,
    Rebuild,
    Measure,
    Inspect,
    Edit,
    Create,
    CreateShape,
    CreateSketchExtrude,
    CreateSketchRevolve,
    CreateCircleExtrude,
    CreateAnnularExtrude,
    ExportStl,
    #[serde(rename = "export-3mf")]
    Export3mf,
    ExportFbx,
    ExportStep,
    ExportDxf,
    ExportDrawing,
    ImportStep,
    ImportOutline,
    Validate,
    ListRecovery,
    ExtractRecovery,
    ListCheckpoints,
    CreateCheckpoint,
    DeleteCheckpoint,
    ExtractCheckpoint,
}

#[derive(Serialize)]
struct Response<T> {
    schema_version: u32,
    operation: Operation,
    #[serde(flatten)]
    outcome: Outcome<T>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Outcome<T> {
    Success { ok: bool, result: T },
    Failure { ok: bool, error: Box<Failure> },
}

#[derive(Serialize)]
struct Failure {
    #[serde(skip_serializing_if = "Option::is_none")]
    rebuild: Option<ferritecad_eval::RebuildReport>,
    kind: &'static str,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<String>,
    causes: Vec<String>,
    #[serde(flatten)]
    rejection: Option<import::ReaderRejection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    constraint_conflict: Option<constraints::Conflict>,
    /// §30M: why a recovery record was refused (`active`, `damaged`, …).
    #[serde(skip_serializing_if = "Option::is_none")]
    recovery_refusal: Option<&'static str>,
}

impl From<&CadError> for Failure {
    fn from(error: &CadError) -> Self {
        let mut causes = Vec::new();
        let mut source = std::error::Error::source(error);
        while let Some(cause) = source {
            if !cause.is::<ferritecad_eval::ProfileIssue>() {
                causes.push(cause.to_string());
            }
            source = cause.source();
        }
        Self {
            rebuild: ferritecad_eval::RebuildRefusal::from_error(error).map(|r| r.report.clone()),
            kind: error.kind().as_str(),
            message: ferritecad_eval::RebuildRefusal::diagnostic(error),
            details: ferritecad_eval::RebuildRefusal::details(error),
            causes,
            rejection: None,
            constraint_conflict: None,
            recovery_refusal: None,
        }
    }
}

#[derive(Serialize)]
pub struct Inspection {
    rebuild: Option<ferritecad_eval::RebuildReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rebuild_error: Option<Failure>,
    document_id: DocumentId,
    content_version: ContentHash,
    display_units: DisplayUnits,
    distance_unit: &'static str,
    parameters: Vec<serde_json::Value>,
    expression_slots: Vec<Slot>,
    features: Vec<Feature>,
    bodies: Vec<Body>,
    sketches: Vec<Sketch>,
    /// Every saved Revolve (§27A), additive. Not a feature entry: `features`
    /// keeps listing Extrudes only, so no consumer of that array can take a
    /// Revolve for one.
    revolves: Vec<RevolveDiscovery>,
    /// Saved Fillet identity, edge and expression facts.
    fillets: Vec<serde_json::Value>,
    /// Saved Chamfer identity, edge and expression facts.
    chamfers: Vec<serde_json::Value>,
    /// Face sets selected for removal.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    delete_faces: Vec<serde_json::Value>,
    /// Signed offsets on named faces.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    move_faces: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    threads: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    rims: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    snaps: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    joints: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    grids: Vec<serde_json::Value>,
    /// Named faces, neutral datum, pull direction and angle.
    drafts: Vec<serde_json::Value>,
    lofts: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    step_parts: Vec<serde_json::Value>,
    splits: Vec<serde_json::Value>,
    motions: Vec<serde_json::Value>,
    combines: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pipes: Vec<serde_json::Value>,
    sweeps: Vec<serde_json::Value>,
    helices: Vec<serde_json::Value>,
    /// Point counts and common hole dimensions.
    holes: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ribs: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    bosses: Vec<serde_json::Value>,
    /// Source tools, placement, expressions and values in display units.
    patterns: Vec<serde_json::Value>,
    /// Saved Shell openings, direction and wall thickness.
    shells: Vec<serde_json::Value>,
    /// Saved datum definitions with their computed frames, when built.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    datum_axes: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    datum_points: Vec<serde_json::Value>,
    datum_planes: Vec<serde_json::Value>,
    /// Saved KeepSolids selections with their face references.
    keep_solids: Vec<serde_json::Value>,
    /// The solid count of every built feature result.
    feature_results: Vec<serde_json::Value>,
    /// Optional document assembly tree, sources, solved placements and remaining DOF.
    #[serde(skip_serializing_if = "Option::is_none")]
    assembly: Option<serde_json::Value>,
}

fn datum_input(input: ferritecad_document::DatumReference) -> serde_json::Value {
    if let ferritecad_document::DatumReference::Model { result, entity } = input {
        serde_json::json!({"kind":"model","result":result,"entity":reference_json(&entity)})
    } else {
        serde_json::json!(input)
    }
}

fn reference_json(reference: &ferritecad_document::EntityReference) -> serde_json::Value {
    serde_json::json!({
        "id": reference.id, "producer": reference.meaning.producer,
        "kind": reference.meaning.kind, "digest": reference.meaning.digest.to_string(),
        "selection": reference.meaning.selection,
    })
}

pub(crate) fn assembly_json<K: ferritecad_kernel::GeometryKernel + ?Sized>(
    document: &Document,
    assembly: &ferritecad_document::Assembly,
    evaluated: Option<&ferritecad_eval::EvaluatedAssembly>,
    mut kernel: Option<&mut K>,
) -> Result<serde_json::Value> {
    use ferritecad_document::ComponentSource;
    let tree = assembly.analyze_tree().ok();
    let mut components = Vec::with_capacity(assembly.components.len());
    for comp in &assembly.components {
        let eval_comp = evaluated.and_then(|e| e.component(comp.id));
        let solid_count = match (eval_comp.and_then(|c| c.shape), kernel.as_deref_mut()) {
            (Some(shape), Some(k)) => Some(k.solid_count(shape)?),
            _ => None,
        };
        let source = match &comp.source {
            ComponentSource::LocalBody { body } => serde_json::json!({
                "kind": "local_body",
                "body": body,
            }),
            ComponentSource::StepDefinition {
                import,
                definition_key,
                ..
            } => serde_json::json!({
                "kind": "step_definition",
                "import": import,
                "definition_key": definition_key,
            }),
            ComponentSource::ExternalPart {
                source,
                source_hash,
                source_byte_len,
                source_name,
                body,
            } => {
                let status = document.external_source_status(source_name.as_deref(), *source_hash);
                serde_json::json!({
                    "kind": "external_part",
                    "source": source,
                    "source_hash": source_hash,
                    "source_byte_len": source_byte_len,
                    "source_name": source_name,
                    "body": body,
                    "disk_status": status.as_str(),
                })
            }
        };
        let mut row = serde_json::json!({
            "id": comp.id,
            "name": comp.name,
            "source": source,
        });
        if let Some(count) = solid_count {
            row["solid_count"] = serde_json::json!(count);
        }
        if let Some(err) = eval_comp.and_then(|c| c.error.as_deref()) {
            row["error"] = serde_json::json!(err);
        }
        if let Some(eval_c) = eval_comp
            && let Some(naming) = &eval_c.external_naming
            && let Some(shown) = eval_c.shown_feature
            && let Some(feature_names) = naming.feature(shown)
        {
            let mut entities = Vec::new();
            for (name, handles) in &feature_names.bindings {
                if handles.len() == 1
                    && let Some(producer) = naming.producer(&name.digest)
                {
                    let description = naming.describe(shown, *name).unwrap_or_default();
                    entities.push(serde_json::json!({
                        "producer": producer,
                        "kind": name.kind.to_string(),
                        "digest": name.digest.to_string(),
                        "description": description,
                    }));
                }
            }
            row["entities"] = serde_json::json!(entities);
        }
        components.push(row);
    }

    let instances: Vec<serde_json::Value> = assembly
        .instances
        .iter()
        .map(|inst| {
            let eval_inst = evaluated.and_then(|e| e.instance(inst.id));
            let node = tree.as_ref().and_then(|t| t.node(inst.id));
            let parent = eval_inst
                .map(|e| e.parent)
                .unwrap_or_else(|| node.and_then(|n| n.parent));
            let parent_mate = eval_inst
                .map(|e| e.parent_mate)
                .unwrap_or_else(|| node.and_then(|n| n.parent_mate));
            let world = eval_inst.map(|e| e.world).unwrap_or(inst.placement);
            let remaining_dof = eval_inst
                .map(|e| e.remaining_dof)
                .unwrap_or_else(|| node.map_or(6, |n| n.structural_dof));
            let grounded_tree = eval_inst
                .map(|e| e.grounded_tree)
                .unwrap_or_else(|| node.is_some_and(|n| n.grounded_tree));
            serde_json::json!({
                "id": inst.id,
                "component": inst.component,
                "name": inst.name,
                "grounded": inst.grounded,
                "visible": inst.visible,
                "parent": parent,
                "parent_mate": parent_mate,
                "stored_placement": inst.placement.rows(),
                "world_placement": world.rows(),
                "grounded_tree": grounded_tree,
                "remaining_dof": remaining_dof,
            })
        })
        .collect();

    let mates: Vec<serde_json::Value> = assembly
        .mates
        .iter()
        .map(|mate| {
            let eval_mate = evaluated.and_then(|e| e.mates.get(&mate.id));
            let mut row = serde_json::json!({
                "id": mate.id,
                "name": mate.name,
                "kind": mate.kind,
                "first": {
                    "instance": mate.first.instance,
                    "anchor": {
                        "kind": mate.first.anchor.kind_name(),
                        "entity": reference_json(&mate.first.anchor.entity()),
                    },
                },
                "second": {
                    "instance": mate.second.instance,
                    "anchor": {
                        "kind": mate.second.anchor.kind_name(),
                        "entity": reference_json(&mate.second.anchor.entity()),
                    },
                },
                "offset_mm": mate.offset_mm,
                "slide_x_mm": mate.slide_x_mm,
                "slide_y_mm": mate.slide_y_mm,
                "angle_rad": mate.angle_rad,
                "angle_deg": ferritecad_types::display_degrees(mate.angle_rad),
                "flipped": mate.flipped,
                "linear_limits_mm": mate.linear_limits.map(|l| serde_json::json!({"min": l.min, "max": l.max})),
                "angular_limits_deg": mate.angular_limits.map(|l| serde_json::json!({
                    "min": ferritecad_types::display_degrees(l.min),
                    "max": ferritecad_types::display_degrees(l.max),
                })),
            });
            if let Some(err) = eval_mate.and_then(|m| m.error.as_deref()) {
                row["error"] = serde_json::json!(err);
            }
            row
        })
        .collect();

    Ok(serde_json::json!({
        "id": assembly.id,
        "name": assembly.name,
        "components": components,
        "instances": instances,
        "mates": mates,
    }))
}

pub(super) fn display_value(base: f64, unit: ferritecad_types::Unit) -> f64 {
    if unit == ferritecad_types::Unit::Degree {
        ferritecad_types::display_degrees(base)
    } else {
        base / unit.per_base_unit()
    }
}

#[derive(Serialize)]
struct Slot {
    object: ObjectId,
    name: Option<String>,
    slot: ferritecad_document::ExpressionSlot,
    expression: ferritecad_document::Expression,
    dimension: ferritecad_types::Dimension,
    display_value: f64,
    display_unit: &'static str,
    refusal: Option<String>,
}

/// One saved Revolve, as the pinned reading found it. Its profile's
/// coordinates are edited through `edit` (§27B); whether that is
/// allowed is the Sketch row's `editable`, not `profile.available`. Its angle
/// is addressed by the `revolve_angle` expression slot.
#[derive(Serialize)]
struct RevolveDiscovery {
    feature_id: ObjectId,
    name: Option<String>,
    body_id: Option<ObjectId>,
    profile_sketch_id: ObjectId,
    regions: Vec<StableEntityId>,
    plane_id: Option<ObjectId>,
    axis: &'static str,
    extent: &'static str,
    operation: &'static str,
    profile: RevolveProfile,
    /// A chosen axis Line, including construction geometry; null for a sketch axis.
    axis_curve_id: Option<StableEntityId>,
    /// §27D, additive: the stored angle of a partial turn, in degrees
    /// (`extent` is then `"partial_turn"`); null for a full turn.
    angle_deg: Option<f64>,
}

#[derive(Serialize)]
struct RevolveProfile {
    /// Whether the stored profile can be read for inspection.
    available: bool,
    refusal: Option<String>,
    /// The Lines in stored order, with their saved identities; `null` when the
    /// profile holds anything else.
    segments: Option<Vec<RevolveSegment>>,
}

#[derive(Serialize)]
struct RevolveSegment {
    curve_id: StableEntityId,
    start_mm: [f64; 2],
    end_mm: [f64; 2],
}

impl RevolveDiscovery {
    fn new(r: ferritecad_document::RevolveChoice) -> Self {
        Self {
            feature_id: r.feature,
            name: r.name,
            body_id: r.body,
            profile_sketch_id: r.profile_sketch,
            regions: r.regions,
            plane_id: r.plane,
            axis: match r.axis {
                ferritecad_document::RevolveAxis::SketchY => "sketch_y",
                ferritecad_document::RevolveAxis::SketchX => "sketch_x",
                ferritecad_document::RevolveAxis::Datum(_) => "datum",
                ferritecad_document::RevolveAxis::Line(_) => "line",
                _ => "unknown",
            },
            extent: match r.extent {
                ref extent if extent.is_full_turn() => "full_turn",
                ferritecad_document::RevolveExtent::Partial { .. }
                | ferritecad_document::RevolveExtent::ByAngle { .. } => "partial_turn",
                _ => "unknown",
            },
            angle_deg: match r.extent {
                ferritecad_document::RevolveExtent::Partial { angle }
                | ferritecad_document::RevolveExtent::ByAngle { angle } => {
                    Some(ferritecad_types::display_degrees(angle.value()))
                }
                _ => None,
            },
            operation: match r.operation {
                ferritecad_document::SolidOperation::NewBody => "new_body",
                ferritecad_document::SolidOperation::Add => "add",
                ferritecad_document::SolidOperation::Cut => "cut",
                ferritecad_document::SolidOperation::Intersect => "intersect",
                _ => "unknown",
            },
            axis_curve_id: match r.axis {
                ferritecad_document::RevolveAxis::Line(id) => Some(id),
                _ => None,
            },
            profile: RevolveProfile {
                available: r.profile_refusal.is_none(),
                refusal: r.profile_refusal,
                segments: r.segments.map(|lines| {
                    lines
                        .into_iter()
                        .map(|l| RevolveSegment {
                            curve_id: l.curve_id,
                            start_mm: l.start_mm,
                            end_mm: l.end_mm,
                        })
                        .collect()
                }),
            },
        }
    }
}

#[derive(Serialize)]
struct Sketch {
    sketch_id: ObjectId,
    plane_id: ObjectId,
    name: Option<String>,
    curves: Vec<constraints::Curve>,
    constraints: Vec<constraints::Constraint>,
}

#[derive(Serialize)]
struct Body {
    #[serde(skip_serializing_if = "Option::is_none")]
    material: Option<ferritecad_types::Material>,
    body_id: ObjectId,
    name: Option<String>,
    history: Vec<ObjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rollback: Option<ObjectId>,
}

pub(crate) fn request_version(bytes: &[u8], what: &str) -> Result<u32> {
    #[derive(Deserialize)]
    struct Declared {
        request_version: u32,
    }
    serde_json::from_slice::<Declared>(bytes)
        .map(|d| d.request_version)
        .map_err(|e| CadError::input(format!("invalid {what} JSON: {e}")))
}

#[derive(Serialize)]
pub struct ExportedStl {
    #[serde(skip_serializing_if = "Option::is_none")]
    bodies: Option<Vec<StlBody>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    files: Option<Vec<PathBuf>>,
    complete: bool,
    omissions: Vec<StlBody>,
    rebuild: ferritecad_eval::RebuildReport,
    destination: PathBuf,
    body_id: ObjectId,
    body_name: Option<String>,
    triangles: usize,
    bytes: usize,
    length_unit: &'static str,
}

#[derive(Serialize)]
struct StlBody {
    body_id: ObjectId,
    body_name: Option<String>,
}

impl From<ferritecad_jobs::StlExport> for ExportedStl {
    fn from(exported: ferritecad_jobs::StlExport) -> Self {
        let multiple = exported.bodies.len() > 1
            || exported
                .files
                .first()
                .is_some_and(|path| path != &exported.destination);
        Self {
            files: multiple.then_some(exported.files),
            bodies: multiple.then(|| {
                exported
                    .bodies
                    .into_iter()
                    .map(|b| StlBody {
                        body_id: b.id,
                        body_name: b.name,
                    })
                    .collect()
            }),
            destination: exported.destination,
            complete: exported.complete,
            omissions: exported
                .omissions
                .into_iter()
                .map(|b| StlBody {
                    body_id: b.id,
                    body_name: b.name,
                })
                .collect(),
            rebuild: exported.rebuild,
            body_id: exported.body.id,
            body_name: exported.body.name,
            triangles: exported.triangles,
            bytes: exported.bytes,
            length_unit: "mm",
        }
    }
}

#[derive(Serialize)]
struct DisplayUnits {
    length: &'static str,
    angle: &'static str,
}

#[derive(Serialize)]
struct Feature {
    feature_id: ObjectId,
    name: Option<String>,
    operation: ferritecad_document::SolidOperation,
    profile_sketch_id: ObjectId,
    regions: Vec<StableEntityId>,
    previous_feature_id: Option<ObjectId>,
    end_condition: serde_json::Value,
    reversed: bool,
}

#[derive(Serialize)]
struct RemovedConstraint {
    constraint_id: StableEntityId,
    label: String,
}

#[derive(Serialize)]
struct WrittenCurve {
    curve_id: StableEntityId,
    label: String,
}

#[derive(Serialize)]
struct CurveEdit {
    sketch_id: ObjectId,
    sketch_name: String,
    curve_id: StableEntityId,
    curve_label: String,
    removed_constraints: Vec<RemovedConstraint>,
    written_curves: Vec<WrittenCurve>,
    degrees_of_freedom_before: usize,
    degrees_of_freedom_after: usize,
}

impl From<ferritecad_document::CurveEditReport> for CurveEdit {
    fn from(report: ferritecad_document::CurveEditReport) -> Self {
        Self {
            sketch_id: report.sketch_id,
            curve_id: report.curve_id,
            sketch_name: report.sketch_name,
            curve_label: report.curve_label,
            removed_constraints: report
                .removed_constraints
                .into_iter()
                .map(|item| RemovedConstraint {
                    constraint_id: item.id,
                    label: item.label,
                })
                .collect(),
            written_curves: report
                .written_curves
                .into_iter()
                .map(|item| WrittenCurve {
                    curve_id: item.id,
                    label: item.label,
                })
                .collect(),
            degrees_of_freedom_before: report.degrees_of_freedom_before,
            degrees_of_freedom_after: report.degrees_of_freedom_after,
        }
    }
}

#[derive(Serialize)]
pub struct Edited {
    #[serde(skip_serializing_if = "Option::is_none")]
    edited_size: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    closed_cuts: Vec<ferritecad_types::ObjectId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    remaining_parts: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    step_diagnostics: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    curve_edits: Vec<CurveEdit>,
    rebuild: ferritecad_eval::RebuildReport,
    destination: PathBuf,
    document_id: DocumentId,
    content_version: ContentHash,
}
impl From<crate::edit::Completed> for Edited {
    fn from((edited, issues): crate::edit::Completed) -> Self {
        Self {
            edited_size: issues.edited_size,
            closed_cuts: edited.closed_cuts.into_iter().collect(),
            remaining_parts: import::remaining(issues.remaining),
            step_diagnostics: issues.readings,
            curve_edits: edited
                .curve_edits
                .into_iter()
                .map(CurveEdit::from)
                .collect(),
            rebuild: edited.rebuild,
            destination: edited.destination,
            document_id: edited.version.document_id,
            content_version: edited.version.content,
        }
    }
}

#[derive(Serialize)]
pub struct Created {
    rebuild: Option<ferritecad_eval::RebuildReport>,
    destination: PathBuf,
    document_id: DocumentId,
}

impl From<ferritecad_jobs::CreatedDocument> for Created {
    fn from(created: ferritecad_jobs::CreatedDocument) -> Self {
        Self {
            rebuild: created.rebuild().cloned(),
            destination: created.destination().to_path_buf(),
            document_id: created.document_id(),
        }
    }
}

/// What `create-annular-extrude` published, named object by object.
///
/// Every identifier comes from the creation itself rather than from a second
/// reading of the file, so nothing here is matched by name, by object order or
/// by which circle happens to be bigger. Both circles are named, because a
/// reader of this report has to be able to address the outer wall and the bore
/// separately and neither is findable from the other.
#[derive(Serialize)]
pub struct CreatedAnnulus {
    pub rebuild: Option<ferritecad_eval::RebuildReport>,
    pub destination: PathBuf,
    pub document_id: DocumentId,
    pub sketch_id: ObjectId,
    pub extrude_id: ObjectId,
    pub body_id: ObjectId,
    pub outer_curve_id: ferritecad_types::StableEntityId,
    pub inner_curve_id: ferritecad_types::StableEntityId,
}

impl TryFrom<ferritecad_jobs::CreatedDocument> for CreatedAnnulus {
    type Error = CadError;

    /// Fallible because the creation reports identities only for the content
    /// that has them. A missing set means this command was handed a creation of
    /// some other kind, which is a defect here rather than something to paper
    /// over with a placeholder UUID.
    fn try_from(created: ferritecad_jobs::CreatedDocument) -> Result<Self> {
        let annulus = created.annulus().ok_or_else(|| {
            CadError::kernel("the creation published no annular identities to report")
        })?;
        Ok(Self {
            rebuild: created.rebuild().cloned(),
            destination: created.destination().to_path_buf(),
            document_id: created.document_id(),
            sketch_id: annulus.sketch,
            extrude_id: annulus.extrude,
            body_id: annulus.body,
            outer_curve_id: annulus.outer_curve,
            inner_curve_id: annulus.inner_curve,
        })
    }
}

pub fn require_utf8_path(path: &Path) -> Result<()> {
    if path.to_str().is_none() {
        return Err(CadError::input(
            "JSON v1 requires UTF-8 source and output paths",
        ));
    }
    Ok(())
}

pub fn inspect(path: &Path) -> Result<Inspection> {
    require_utf8_path(path)?;
    let document = Document::open_read_only(path)?;
    // One pinned read, one catalog and one content hash. In particular, do not
    // call read_extrude_source(path) or the text renderer beside this reading.
    let source = ExtrudeEditSource::read(&document)?;
    let objects = document.objects()?;
    let mut measured = std::collections::BTreeMap::new();
    let mut computed = std::collections::BTreeMap::new();
    let mut stations = std::collections::BTreeMap::new();
    let mut planes = std::collections::BTreeMap::new();
    let mut feature_results = Vec::new();
    let mut assembly_eval: Option<serde_json::Value> = None;
    let stored_assembly = document.assembly()?;
    let (rebuild, rebuild_error) = if ferritecad_occt::is_available() {
        let evaluated = (|| -> Result<_> {
            let mut kernel = ferritecad_occt::OcctKernel::new()?;
            let built = ferritecad_eval::rebuild_cold(
                &document,
                &mut kernel,
                &ferritecad_kernel::OperationContext::default(),
            )?;
            for id in built.order() {
                if let Some((p, v)) = built.datum_axis(*id) {
                    computed.insert(*id, serde_json::json!({"origin":p,"direction":v}));
                }
                if let Some(p) = built.datum_point(*id) {
                    computed.insert(*id, serde_json::json!(p));
                }
                if let Some(curve) = built.curve_stations(*id) {
                    stations.insert(*id,curve.iter().map(|s|serde_json::json!({"index":s.index,"distance_mm":s.distance,"point":s.point,"tangent":s.tangent,"skipped":s.skipped})).collect::<Vec<_>>());
                }

                if let Some(plane) = built.plane(*id) {
                    planes.insert(*id, plane);
                }
            }
            for (id, names) in &built.topology().features {
                if let Some(shape) = names.shape() {
                    feature_results.push(serde_json::json!({
                        "feature_id": id, "solid_count":
                        ferritecad_kernel::GeometryKernel::solid_count(&mut kernel, shape)?,
                    }));
                }
            }
            for o in &objects {
                if let ferritecad_document::ObjectPayload::Sketch(s) = &o.payload
                    && s.constraints.iter().any(|c| c.rule.is_reference())
                    && let Some(curves) = crate::render::measurement_curves(s, o.id, Some(&built))
                {
                    measured.insert(o.id, curves);
                }
            }
            if let Some(asm) = &stored_assembly {
                assembly_eval = Some(assembly_json(
                    &document,
                    asm,
                    built.assembly(),
                    Some(&mut kernel),
                )?);
            }
            let report = built.report();
            built.release_all(&mut kernel);
            Ok(report)
        })();
        match evaluated {
            Ok(report) => (Some(report), None),
            Err(error) => (None, Some(Failure::from(&error))),
        }
    } else {
        (None, None)
    };
    let assembly = match (assembly_eval, &stored_assembly) {
        (Some(evaluated), _) => Some(evaluated),
        (None, Some(asm)) => Some(assembly_json::<ferritecad_occt::OcctKernel>(
            &document, asm, None, None,
        )?),
        (None, None) => None,
    };
    let revolves = source
        .revolves
        .into_iter()
        .map(RevolveDiscovery::new)
        .collect();
    let mut chamfers = Vec::new();
    let mut patterns = Vec::new();
    for object in &source.objects {
        use ferritecad_document::ObjectPayload;
        let unit = document.meta().display_length_unit;
        match &object.payload {
            ObjectPayload::Chamfer(c) => {
                chamfers.push(serde_json::json!({
                    "feature_id":object.id, "name":object.name, "previous_feature_id":c.previous,
                    "edges":c.edges.iter().map(reference_json).collect::<Vec<_>>(),
                    "display_value":display_value(c.distance_mm.value(),unit),
                    "display_unit":unit.symbol(), "expression":c.distance_mm,
                }));
            }
            ObjectPayload::Pattern(p) => {
                use ferritecad_document::PatternTransform as T;
                let mut transform = serde_json::json!(p.transform);
                if let Some(edge) = p.edge() {
                    let slot = if matches!(p.transform, T::Linear { .. }) {
                        "direction"
                    } else {
                        "axis"
                    };
                    transform[slot]["reference"] = reference_json(edge);
                }
                let mut row = serde_json::json!({
                    "feature_id":object.id,"name":object.name,"previous_feature_id":p.previous,
                    "source":p.source,"transform":transform,"instances":p.count(),
                });
                if let Some((_, value, unit)) = crate::render::pattern_measure(p, document.meta()) {
                    row["display_value"] = value.into();
                    row["display_unit"] = unit.into();
                }
                if let T::AlongCurve(c) = &p.transform {
                    row["transform"]["path"] = datum_input(c.path);
                    let solved = stations.get(&object.id);
                    row["instances"] = serde_json::json!(
                        solved.map(|v| v.iter().filter(|s| s["skipped"] == false).count())
                    );
                    row["stations"] = serde_json::json!(solved);
                }
                patterns.push(row);
            }
            _ => continue,
        }
    }
    let datum_planes = document
        .objects()?
        .into_iter()
        .filter_map(|object| {
            use ferritecad_document::DatumPlane as D;
            let ferritecad_document::ObjectPayload::DatumPlane(datum) = object.payload else {
                return None;
            };
            let definition = match datum {
                D::Tangent { surface, base, angle } => serde_json::json!({
                    "kind":"tangent", "surface":datum_input(surface), "base":datum_input(base), "angle":angle
                }),
                D::Angle { base, line, angle } => {
                    serde_json::json!({
                        "kind": "angle", "base": datum_input(base),
                        "line": datum_input(line), "angle": angle,
                    })
                }
                D::Points { points } => {
                    serde_json::json!({"kind":"points","points":points.map(datum_input)})
                }
                D::Midplane { first, second } => {
                    serde_json::json!({
                        "kind": "midplane", "first": datum_input(first),
                        "second": datum_input(second),
                    })
                }
                D::Normal { curve, end } => {
                    serde_json::json!({"kind":"normal","curve":datum_input(curve),"end":end})
                }
                D::Fixed { placement } => {
                    serde_json::json!({"kind": "fixed", "placement": placement})
                }
                D::Offset { from, distance_mm } => serde_json::json!({
                    "kind": "offset", "from": from, "distance_mm": distance_mm,
                }),
                D::Face {
                    result,
                    face,
                    offset_mm,
                } => serde_json::json!({
                    "kind": "face", "result": result, "face": reference_json(&face),
                    "offset_mm": offset_mm,
                }),
            };
            let computed = planes.get(&object.id).map(|plane| {
                serde_json::json!({
                    "origin": plane.origin(), "x_axis": plane.x_axis(), "normal": plane.normal(),
                })
            });
            Some(serde_json::json!({
                "object": object.id, "name": object.name,
                "definition": definition, "computed": computed,
            }))
        })
        .collect();
    let edges = document.dependencies()?;
    let parameters = source
        .objects
        .iter()
        .filter_map(|o| {
            let ferritecad_document::ObjectPayload::Parameter(p) = &o.payload else {
                return None;
            };
            let dependents: Vec<_> = edges
                .iter()
                .filter(|e| {
                    e.dependency == o.id && e.role == ferritecad_document::DependencyRole::Parameter
                })
                .map(|e| e.dependent)
                .collect();
            Some(serde_json::json!({
                "object":o.id, "name":p.name, "dimension":p.dimension, "source":p.expression.source,
                "value":p.expression.value(), "dependents":dependents
            }))
        })
        .collect();
    let consumed = ferritecad_document::consumed_bodies(&source.objects);
    let result = Inspection {
        parameters,
        rebuild,
        rebuild_error,
        document_id: source.version.document_id,
        content_version: source.version.content,
        display_units: DisplayUnits {
            length: document.meta().display_length_unit.symbol(),
            angle: document.meta().display_angle_unit.symbol(),
        },
        distance_unit: "mm",
        expression_slots: source
            .expression_slots
            .into_iter()
            .map(|s| {
                let angle = s.dimension == ferritecad_types::Dimension::Angle;
                Slot {
                    object: s.object,
                    name: s.name,
                    slot: s.slot,
                    dimension: s.dimension,
                    display_value: if angle {
                        ferritecad_types::display_degrees(s.expression.value())
                    } else {
                        s.expression.value()
                    },
                    display_unit: if angle {
                        "deg"
                    } else if s.dimension == ferritecad_types::Dimension::Scalar {
                        ""
                    } else {
                        "mm"
                    },
                    expression: s.expression,
                    refusal: source.refusal.clone().or(s.refusal),
                }
            })
            .collect(),
        sketches: objects
            .into_iter()
            .filter_map(|object| {
                let ferritecad_document::ObjectPayload::Sketch(sketch) = object.payload else {
                    return None;
                };
                let labels = ferritecad_document::SketchLabels::new(&sketch, source.sketch_units);
                let shown = measured
                    .remove(&object.id)
                    .or_else(|| crate::render::measurement_curves(&sketch, object.id, None));
                Some(Sketch {
                    sketch_id: object.id,
                    plane_id: sketch.plane,
                    name: object.name,
                    curves: sketch
                        .curves
                        .iter()
                        .map(|c| constraints::Curve::display(c, labels.curve(c.id)))
                        .collect(),
                    constraints: sketch
                        .constraints
                        .iter()
                        .map(|c| {
                            constraints::Constraint::display(
                                c,
                                shown.as_deref(),
                                labels.constraint(c.id),
                                document.meta().display_length_unit,
                                document.meta().display_angle_unit,
                            )
                        })
                        .collect(),
                })
            })
            .collect(),
        features: source
            .objects
            .iter()
            .filter_map(|o| {
                let ferritecad_document::ObjectPayload::Extrude(e) = &o.payload else {
                    return None;
                };
                let distance = |value: f64| {
                    let unit = document.meta().display_length_unit;
                    serde_json::json!({
                        "value": display_value(value, unit),
                        "unit": unit.symbol(),
                    })
                };
                let end_condition = match &e.end_condition {
                    ferritecad_document::EndCondition::Blind { distance: d } => {
                        serde_json::json!({"kind":"blind", "distance":distance(d.value())})
                    }
                    ferritecad_document::EndCondition::Symmetric { distance: d } => {
                        serde_json::json!({"kind":"symmetric", "distance":distance(d.value())})
                    }
                    ferritecad_document::EndCondition::UpToNext => {
                        serde_json::json!({"kind":"up_to_next"})
                    }
                    ferritecad_document::EndCondition::ThroughAll => {
                        serde_json::json!({"kind":"through_all"})
                    }
                    ferritecad_document::EndCondition::UpToFace {
                        result,
                        face,
                        offset_mm,
                    } => {
                        serde_json::json!({
                            "kind": "up_to_face", "result": result, "face": reference_json(face),
                            "offset": distance(offset_mm.value()),
                        })
                    }
                    ferritecad_document::EndCondition::UpToVertex { result, vertex } => {
                        serde_json::json!({
                            "kind": "up_to_vertex", "result": result,
                            "vertex": reference_json(vertex),
                        })
                    }
                    _ => serde_json::json!({ "kind": "unsupported" }),
                };
                Some(Feature {
                    feature_id: o.id,
                    name: o.name.clone(),
                    operation: e.operation,
                    profile_sketch_id: e.profile,
                    regions: e.regions.clone(),
                    previous_feature_id: e.previous,
                    end_condition,
                    reversed: e.reversed,
                })
            })
            .collect(),
        bodies: source
            .objects
            .iter()
            .filter(|o| !consumed.contains(&o.id))
            .filter(|o| matches!(o.payload, ferritecad_document::ObjectPayload::Body(_)))
            .map(|o| Body {
                material: match &o.payload {
                    ferritecad_document::ObjectPayload::Body(body) => body.material.clone(),
                    _ => None,
                },
                body_id: o.id,
                name: o.name.clone(),
                rollback: match &o.payload {
                    ferritecad_document::ObjectPayload::Body(body) => body.rollback,
                    _ => unreachable!("Body rows"),
                },
                history: source
                    .model_tree
                    .rows
                    .iter()
                    .filter(|r| r.id.1 == Some(o.id) && r.id.2.is_none())
                    .map(|r| r.id.0)
                    .collect(),
            })
            .collect(),
        revolves,
        fillets: fillet_rows(&document, &source.objects),
        chamfers,
        threads: thread_rows(&source.objects),
        rims: rim_rows(&source.objects),
        snaps: snap_rows(&source.objects),
        joints: joint_rows(&source.objects),
        grids: grid_rows(&source.objects),
        move_faces: offset_face_rows(&source.objects),
        delete_faces: deletion_rows(&source.objects),
        drafts: draft_rows(&document, &source.objects),
        step_parts: step_parts(&source.objects),
        splits: split_rows(&source.objects),
        motions: motion_rows(&source.objects),
        combines: combine_rows(&source.objects),
        pipes: pipe_rows(&source.objects, None),
        sweeps: sweep_rows(&source.objects),
        helices: helix_rows(&document, &source.objects),
        lofts: loft_rows(&source.objects),
        holes: hole_rows(&document, &source.objects),
        ribs: source
            .objects
            .iter()
            .filter_map(|obj| {
                if let ferritecad_document::ObjectPayload::Rib(feature) = &obj.payload {
                    Some(serde_json::json!({"object":obj.id,"definition":feature}))
                } else {
                    None
                }
            })
            .collect(),
        bosses: source
            .objects
            .iter()
            .filter_map(|obj| {
                if let ferritecad_document::ObjectPayload::Boss(feature) = &obj.payload {
                    Some(serde_json::json!({"object":obj.id,"definition":feature}))
                } else {
                    None
                }
            })
            .collect(),
        patterns,
        shells: shell_rows(&document, &source.objects),
        datum_axes: source.objects.iter().filter_map(|r|{
            let ferritecad_document::ObjectPayload::DatumAxis(definition)=&r.payload else{return None;};
            Some(serde_json::json!({
                "object":r.id, "name":r.name, "definition":definition, "computed":computed.get(&r.id)
            }))
        }).collect(),
        datum_points: source.objects.iter().filter_map(|r|{
            let ferritecad_document::ObjectPayload::DatumPoint(definition)=&r.payload else{return None;};
            Some(serde_json::json!({
                "object":r.id, "name":r.name, "definition":definition, "computed":computed.get(&r.id)
            }))
        }).collect(),
        datum_planes,
        feature_results,
        assembly,
        keep_solids: document
            .objects()?
            .into_iter()
            .filter_map(|o| {
                let ferritecad_document::ObjectPayload::KeepSolids(keep) = o.payload else {
                    return None;
                };
                let selection = match &keep.selection {
                    ferritecad_document::KeepSelection::All => serde_json::json!({"kind": "all"}),
                    ferritecad_document::KeepSelection::ContainingFaces(faces) => {
                        let faces: Vec<_> = faces.iter().map(reference_json).collect();
                        serde_json::json!({"kind": "containing_faces", "faces": faces})
                    }
                };
                Some(serde_json::json!({
                    "feature_id": o.id, "name": o.name,
                    "previous_feature_id": keep.previous, "selection": selection,
                }))
            })
            .collect(),
    };
    document.close()?;
    Ok(result)
}

/// Runs after the operation has completed, even when stdout is already closed.
/// Serializing or delivering its report cannot undo publication or rerun work.
pub fn emit<T: Serialize>(operation: Operation, result: Result<T>) -> ExitCode {
    emit_with_exit(operation, result.map(|result| (result, 0)))
}

/// A noticed import (4) or a partial FBX or STEP file (6) is successful. Delivery failure
/// still takes precedence, through exactly the same envelope and fallible I/O.
pub fn emit_with_exit<T: Serialize>(operation: Operation, result: Result<(T, u8)>) -> ExitCode {
    let (outcome, exit) = match result {
        Ok((result, exit)) => (Outcome::Success { ok: true, result }, ExitCode::from(exit)),
        Err(error) => {
            // Diagnostics are best-effort. A closed stderr must not prevent
            // the operation error from reaching a still-readable JSON stdout.
            let _ = crate::report(&error);
            (
                Outcome::Failure {
                    ok: false,
                    error: {
                        let mut failure = Failure::from(&error);
                        if matches!(operation, Operation::Edit) {
                            failure.constraint_conflict =
                                ferritecad_eval::SketchConflict::of(&error)
                                    .map(constraints::Conflict::from);
                        }
                        Box::new(failure)
                    },
                },
                ExitCode::from(crate::EXIT_FAILED),
            )
        }
    };
    emit_outcome(operation, outcome, exit)
}

// The single serialization/delivery path also serves a typed reader rejection.
fn emit_outcome<T: Serialize>(
    operation: Operation,
    outcome: Outcome<T>,
    exit: ExitCode,
) -> ExitCode {
    let response = Response {
        schema_version: SCHEMA_VERSION,
        operation,
        outcome,
    };
    let delivered = (|| -> std::result::Result<(), Box<dyn std::error::Error>> {
        let mut bytes = serde_json::to_vec(&response)?;
        bytes.push(b'\n');
        let mut stdout = io::stdout().lock();
        stdout.write_all(&bytes)?;
        stdout.flush()?;
        Ok(())
    })();
    if let Err(error) = delivered {
        // Use fallible I/O here too: losing the diagnostic pipe must not panic.
        let _ = writeln!(
            io::stderr().lock(),
            "error [io]: JSON report delivery failed: {error}; the operation has already completed; a file may have been published"
        );
        return ExitCode::from(EXIT_REPORT_DELIVERY);
    }
    exit
}

pub(super) fn combine_rows(
    objects: &[ferritecad_document::ObjectRecord],
) -> Vec<serde_json::Value> {
    objects
        .iter()
        .filter_map(|o| {
            let ferritecad_document::ObjectPayload::Combine(c) = &o.payload else {
                return None;
            };
            Some(serde_json::json!({
                "feature_id": o.id,
                "name": o.name,
                "previous_feature_id": c.previous,
                "tools": c.tools,
                "operation": c.operation,
                "keep_tools": c.keep_tools
            }))
        })
        .collect()
}

pub(super) fn pipe_rows(
    objects: &[ferritecad_document::ObjectRecord],
    state: Option<&ferritecad_eval::RebuildResult>,
) -> Vec<serde_json::Value> {
    objects
        .iter()
        .filter_map(|o| {
            let ferritecad_document::ObjectPayload::Pipe(p) = &o.payload else {
                return None;
            };
            let mut row = serde_json::json!({
                "feature_id": o.id, "name": o.name, "previous_feature_id": p.previous,
                "operation": p.operation, "section": p.section, "path": p.path,
            });
            if let Some(axis) = state.and_then(|s| s.pipe_axis(o.id)) {
                let length = axis.length();
                row["axis_length_mm"] = length.into();
                if axis.diameter.is_some() {
                    row["developed_length_mm"] = length.into();
                }
            }
            Some(row)
        })
        .collect()
}

pub(super) fn sweep_rows(objects: &[ferritecad_document::ObjectRecord]) -> Vec<serde_json::Value> {
    objects
        .iter()
        .filter_map(|obj| {
            let ferritecad_document::ObjectPayload::Sweep(s) = &obj.payload else {
                return None;
            };
            Some(serde_json::json!({
                "feature_id":obj.id, "name":obj.name, "previous_feature_id":s.previous,
                "profile":s.profile, "path":s.path, "operation":s.operation, "reversed":s.reversed,
            }))
        })
        .collect()
}

pub(super) fn helix_rows(
    document: &Document,
    objects: &[ferritecad_document::ObjectRecord],
) -> Vec<serde_json::Value> {
    let unit = document.meta().display_length_unit;
    objects
        .iter()
        .filter_map(|obj| {
            let ferritecad_document::ObjectPayload::Helix(h) = &obj.payload else {
                return None;
            };
            Some(serde_json::json!({
                "feature_id":obj.id, "name":obj.name, "previous_feature_id":h.previous,
                "profile":h.profile,"axis":h.axis,"operation":h.operation,
                "left_handed":h.left_handed,"reversed":h.reversed,
                "pitch":{"expression":h.pitch,"display_value":display_value(h.pitch.value(),unit),
                         "display_unit":unit.symbol()},
                "turns":{"expression":h.turns,"display_value":h.turns.value(),"display_unit":""},
            }))
        })
        .collect()
}

pub(super) fn loft_rows(objects: &[ferritecad_document::ObjectRecord]) -> Vec<serde_json::Value> {
    objects
        .iter()
        .filter_map(|obj| {
            let ferritecad_document::ObjectPayload::Loft(loft) = &obj.payload else {
                return None;
            };
            Some(serde_json::json!({
                "feature_id":obj.id, "name":obj.name, "previous_feature_id":loft.previous,
                "profiles":loft.profiles, "ruled":loft.ruled, "operation":loft.operation,
            }))
        })
        .collect()
}

pub(super) fn fillet_rows(
    document: &Document,
    objects: &[ferritecad_document::ObjectRecord],
) -> Vec<serde_json::Value> {
    let unit = document.meta().display_length_unit;
    objects
        .iter()
        .filter_map(|object| {
            let ferritecad_document::ObjectPayload::Fillet(f) = &object.payload else {
                return None;
            };
            let length = |radius: &ferritecad_document::Expression| {
                serde_json::json!({
                    "expression":radius,
                    "display_value":display_value(radius.value(),unit),
                    "display_unit":unit.symbol(),
                })
            };
            let mut row = length(&f.radius_mm);
            row["feature_id"] = serde_json::json!(object.id);
            row["name"] = serde_json::json!(object.name);
            row["previous_feature_id"] = serde_json::json!(f.previous);
            row["edges"] = f.edges.iter().map(reference_json).collect();
            row["start"] = f.variable.as_ref().map(|v| reference_json(&v.start)).into();
            row["end_radius"] = f.variable.as_ref().map(|v| length(&v.end_radius_mm)).into();
            Some(row)
        })
        .collect()
}

pub(super) fn shell_rows(
    document: &Document,
    objects: &[ferritecad_document::ObjectRecord],
) -> Vec<serde_json::Value> {
    let unit = document.meta().display_length_unit;
    objects.iter().filter_map(|obj|{
        let ferritecad_document::ObjectPayload::Shell(s) = &obj.payload else {
            return None;
        };
        Some(serde_json::json!({
            "feature_id":obj.id, "name":obj.name, "previous_feature_id":s.previous,
            "direction":s.direction, "faces":s.faces.iter().map(reference_json).collect::<Vec<_>>(),
            "expression":s.thickness_mm,"display_value":display_value(s.thickness_mm.value(),unit),
            "display_unit":unit.symbol(),
        }))
    }).collect()
}

pub(super) fn deletion_rows(
    objects: &[ferritecad_document::ObjectRecord],
) -> Vec<serde_json::Value> {
    objects
        .iter()
        .filter_map(|obj| {
            let ferritecad_document::ObjectPayload::DeleteFaces(d) = &obj.payload else {
                return None;
            };
            Some(serde_json::json!({
                "feature_id":obj.id, "name":obj.name, "previous_feature_id":d.previous,
                "faces":d.faces.iter().map(reference_json).collect::<Vec<_>>(),
            }))
        })
        .collect()
}

pub(super) fn offset_face_rows(
    objects: &[ferritecad_document::ObjectRecord],
) -> Vec<serde_json::Value> {
    objects
        .iter()
        .filter_map(|obj| {
            let ferritecad_document::ObjectPayload::MoveFaces(d) = &obj.payload else {
                return None;
            };
            Some(serde_json::json!({
                "distance":d.distance_mm,
                "feature_id":obj.id, "name":obj.name, "previous_feature_id":d.previous,
                "faces":d.faces.iter().map(reference_json).collect::<Vec<_>>(),
            }))
        })
        .collect()
}

pub(super) fn draft_rows(
    document: &Document,
    objects: &[ferritecad_document::ObjectRecord],
) -> Vec<serde_json::Value> {
    let unit = document.meta().display_angle_unit;
    objects
        .iter()
        .filter_map(|obj| {
            let ferritecad_document::ObjectPayload::Draft(d) = &obj.payload else {
                return None;
            };
            Some(serde_json::json!({
                "feature_id":obj.id, "name":obj.name, "previous_feature_id":d.previous,
                "plane":d.plane, "reversed":d.reversed, "face_count":d.faces.len(),
                "faces":d.faces.iter().map(reference_json).collect::<Vec<_>>(),
                "expression":d.angle,"display_value":display_value(d.angle.value(),unit),
                "display_unit":unit.symbol(),
            }))
        })
        .collect()
}

pub(super) fn hole_rows(
    document: &Document,
    objects: &[ferritecad_document::ObjectRecord],
) -> Vec<serde_json::Value> {
    use ferritecad_document::{Expression, HoleExtent, HoleHead, HoleTip, ObjectPayload};
    use serde_json::json;
    let length = document.meta().display_length_unit;
    let angle_unit = document.meta().display_angle_unit;
    let measure = |expr: &Expression, unit: ferritecad_types::Unit| {
        json!({
            "expression":expr.source,"value":expr.value(),
            "display_value":display_value(expr.value(),unit),"display_unit":unit.symbol()
        })
    };
    objects
        .iter()
        .filter_map(|obj| {
            let ObjectPayload::Hole(h) = &obj.payload else {
                return None;
            };
            let extent = match &h.extent {
                HoleExtent::ThroughAll => json!({"kind":"through_all"}),
                HoleExtent::Blind { depth, tip } => {
                    let tip = match tip {
                        HoleTip::Flat => json!({"kind":"flat"}),
                        HoleTip::Drill { angle } => {
                            json!({"kind":"drill","angle":measure(angle,angle_unit)})
                        }
                    };
                    json!({"kind":"blind","depth":measure(depth,length),"tip":tip})
                }
            };
            let head = match &h.head {
                HoleHead::Simple => json!({"kind":"simple"}),
                HoleHead::Counterbore { diameter, depth } => json!({"kind":"counterbore",
                "diameter":measure(diameter,length),"depth":measure(depth,length)}),
                HoleHead::Countersink { diameter, angle } => json!({"kind":"countersink",
                "diameter":measure(diameter,length),"angle":measure(angle,angle_unit)}),
            };
            let mut row=json!({"feature_id":obj.id,"name":obj.name,"previous_feature_id":h.previous,
            "sketch":h.sketch,"points":crate::render::hole_count(objects,h.sketch),
            "reversed":h.reversed,
            "diameter":measure(&h.diameter,length),"extent":extent,"head":head});
            if let Some(screw)=h.screw {row["screw"]=json!(screw);}
            Some(row)
        })
        .collect()
}

fn step_parts(objects: &[ferritecad_document::ObjectRecord]) -> Vec<serde_json::Value> {
    use ferritecad_document::ObjectPayload;
    let roots: std::collections::BTreeMap<_, _> = objects
        .iter()
        .filter_map(|object| {
            if let ObjectPayload::StepBody(part) = &object.payload {
                Some(((part.import, part.occurrence), object.id))
            } else {
                None
            }
        })
        .collect();
    let mut rows = Vec::new();
    for object in objects {
        if let ObjectPayload::ImportedStep(step) = &object.payload {
            for leaf in step.leaves() {
                rows.push(serde_json::json!({
                    "import": object.id,
                    "occurrence": leaf.occurrence,
                    "name": step.part_name(leaf),
                    "definition": leaf.definition,
                    "feature_id": roots.get(&(object.id,leaf.occurrence))
                }));
            }
        }
    }
    rows
}

pub(super) fn split_rows(objects: &[ferritecad_document::ObjectRecord]) -> Vec<serde_json::Value> {
    objects
        .iter()
        .filter_map(|row| {
            let ferritecad_document::ObjectPayload::SplitBody(s) = &row.payload else {
                return None;
            };
            Some(serde_json::json!({
                "feature_id": row.id,
                "name": row.name,
                "previous_feature_id": s.previous,
                "plane": datum_input(s.plane),
                "side": s.side
            }))
        })
        .collect()
}

pub(super) fn split_label(side: ferritecad_document::SplitSide) -> &'static str {
    use ferritecad_document::SplitSide;
    match side {
        SplitSide::Both => "split, both sides",
        SplitSide::Positive => "split, positive side",
        SplitSide::Negative => "split, negative side",
    }
}

pub(super) fn motion_rows(objects: &[ferritecad_document::ObjectRecord]) -> Vec<serde_json::Value> {
    use ferritecad_document::ObjectPayload as P;
    objects
        .iter()
        .filter_map(|row| {
            let (motion, source) = match &row.payload {
                P::MoveBody(m) => (&m.motion, None),
                P::CopyBody(c) => (&c.motion, Some(c.source)),
                _ => return None,
            };
            use ferritecad_document::Motion;
            let motion = match motion {
                Motion::Scale { factors, .. } => {
                    let mut data = serde_json::json!(motion);
                    if let Motion::Scale {
                        center: ferritecad_document::ScaleCenter::Point { point },
                        ..
                    } = motion
                    {
                        data["center"]["point"] = datum_input(*point);
                    }
                    if factors.windows(2).any(|w| w[0].value() != w[1].value()) {
                        data["warning"] = "Circles can become ellipses.".into();
                    }
                    data
                }
                Motion::Translate { .. } => serde_json::json!(motion),
                Motion::Rotate { axis, angle } => serde_json::json!({
                    "kind":"rotate","axis":datum_input(*axis),"angle":angle
                }),
                Motion::Align { from, to } => serde_json::json!({
                    "kind":"align","from":datum_input(*from),"to":datum_input(*to)
                }),
            };
            Some(serde_json::json!({"feature_id":row.id,"name":row.name,
            "kind":row.payload.type_name(),"previous_feature_id":row.payload.previous_feature(),
            "source":source,"motion":motion}))
        })
        .collect()
}

pub(super) fn grid_rows(objects: &[ferritecad_document::ObjectRecord]) -> Vec<serde_json::Value> {
    objects
        .iter()
        .filter_map(|o| {
            let ferritecad_document::ObjectPayload::Grid(g) = &o.payload else {
                return None;
            };
            Some(
                serde_json::json!({"feature_id":o.id,"previous_feature_id":g.previous,
            "cell":g.cell,"through":g.through,"dimensions":g.dimensions,
            "faces":g.faces.iter().map(reference_json).collect::<Vec<_>>()}),
            )
        })
        .collect()
}

pub(super) fn rim_rows(objects: &[ferritecad_document::ObjectRecord]) -> Vec<serde_json::Value> {
    use ferritecad_document::ObjectPayload;
    objects
        .iter()
        .filter_map(|o| {
            let (previous, faces, mut row) = match &o.payload {
                ObjectPayload::Lip(l) => (
                    l.previous,
                    &l.faces,
                    serde_json::json!({"kind":"lip","dimensions":l.dimensions}),
                ),
                ObjectPayload::Groove(g) => (
                    g.previous,
                    &g.faces,
                    serde_json::json!({"kind":"groove","lip":g.lip}),
                ),
                _ => return None,
            };
            row["feature_id"] = serde_json::json!(o.id);
            row["previous_feature_id"] = serde_json::json!(previous);
            row["faces"] = faces.iter().map(reference_json).collect();
            Some(row)
        })
        .collect()
}

pub(super) fn snap_rows(objects: &[ferritecad_document::ObjectRecord]) -> Vec<serde_json::Value> {
    use ferritecad_document::ObjectPayload;
    objects
        .iter()
        .filter_map(|o| {
            let (previous, faces, mut row) = match &o.payload {
                ObjectPayload::Hook(l) => (
                    l.previous,
                    &l.faces,
                    serde_json::json!({"kind":"hook","dimensions":l.dimensions,"style":l.style,"root_strain":l.dimensions.strain(),"advice":l.dimensions.strain_note(l.material(objects))}),
                ),
                ObjectPayload::Catch(g) => (
                    g.previous,
                    &g.faces,
                    serde_json::json!({"kind":"catch","hook":g.hook}),
                ),
                _ => return None,
            };
            row["feature_id"] = serde_json::json!(o.id);
            row["previous_feature_id"] = serde_json::json!(previous);
            row["faces"] = faces.iter().map(reference_json).collect();
            Some(row)
        })
        .collect()
}

pub(super) fn joint_rows(objects: &[ferritecad_document::ObjectRecord]) -> Vec<serde_json::Value> {
    use ferritecad_document::ObjectPayload;
    objects
        .iter()
        .filter_map(|o| {
            let (previous, faces, mut row) = match &o.payload {
                ObjectPayload::Fingers(l) => (
                    l.previous,
                    &l.faces,
                    serde_json::json!({"kind":"fingers","dimensions":l.dimensions}),
                ),
                ObjectPayload::Sockets(g) => (
                    g.previous,
                    &g.faces,
                    serde_json::json!({"kind":"sockets","fingers":g.fingers}),
                ),
                _ => return None,
            };
            row["feature_id"] = serde_json::json!(o.id);
            row["previous_feature_id"] = serde_json::json!(previous);
            row["faces"] = faces.iter().map(reference_json).collect();
            Some(row)
        })
        .collect()
}

pub(super) fn thread_rows(objects: &[ferritecad_document::ObjectRecord]) -> Vec<serde_json::Value> {
    objects
        .iter()
        .filter_map(|obj| {
            let ferritecad_document::ObjectPayload::Thread(t) = &obj.payload else {
                return None;
            };
            Some(serde_json::json!({
                "feature_id": obj.id,
                "name": obj.name,
                "previous_feature_id": t.previous,
                "spec": t.spec,
                "designation": t.spec.to_string(),
                "faces": t.faces.iter().map(reference_json).collect::<Vec<_>>(),
            }))
        })
        .collect()
}
