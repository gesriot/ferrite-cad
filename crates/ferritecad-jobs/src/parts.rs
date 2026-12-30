// SPDX-License-Identifier: MIT
//! Prepare an ordinary edit from one reading of a supplier file.

use ferritecad_document::{
    Document, EditChange, FeatureAddition, ImportedStep, ImporterIdentity, ObjectPayload,
    StoredStepImport,
};
use ferritecad_exchange::{Diagnostic, Import, Scene};
use ferritecad_kernel::{GeometryKernel, OperationContext, ShapeHandle};
use ferritecad_types::{
    CadError, ContentHash, ErrorKind, ImportedSourceId, ObjectId, OccurrenceId, Result,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// One occurrence left in the original scene by a bulk conversion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartRefusal {
    /// The particular placement, even if several parts share a name.
    pub occurrence: OccurrenceId,
    /// Display name of the part.
    pub name: String,
    /// Reason returned by the same kernel check as a single conversion.
    pub reason: String,
}

/// Submit the changes as one request. Findings describe only the parts left behind.
#[derive(Default, Debug)]
pub struct PartEdits {
    /// Optional import followed by one Body per eligible occurrence.
    pub changes: Vec<EditChange>,
    /// Refusals in assembly order.
    pub remaining: Vec<PartRefusal>,
}

/// The caller owns all returned shapes, even if cancellation arrives during transfer.
pub(crate) fn read(
    file: &Path,
    kernel: &mut (impl GeometryKernel + ?Sized),
    context: &OperationContext,
) -> Result<(Vec<u8>, Scene, Vec<Diagnostic>)> {
    context.check_cancelled()?;
    let bytes =
        std::fs::read(file).map_err(|e| CadError::io(format!("reading {}", file.display()), e))?;
    context.progress().report(0.1);
    context.check_cancelled()?;
    let (wire, session) = kernel.transfer_step(&bytes)?;
    match ferritecad_exchange::decode(&wire, session)? {
        Import::Imported { scene, diagnostics } => Ok((bytes, scene, diagnostics)),
        Import::Rejected { diagnostics } => {
            let reasons = diagnostics
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            Err(CadError::input(format!(
                "Cannot read STEP file ‘{}’: {}",
                file.display(),
                reasons.join(", ")
            )))
        }
    }
}

/// Capture the bytes now. Applying this edit never reopens the external file.
pub fn add_step(
    object: ObjectId,
    name: Option<String>,
    file: &Path,
    as_bodies: bool,
    kernel: &mut (impl GeometryKernel + ?Sized),
    context: &OperationContext,
) -> Result<PartEdits> {
    let (bytes, scene, diagnostics) = read(file, kernel, context)?;
    let result = (|| {
        context.progress().report(0.7);
        context.check_cancelled()?;
        let imported = ImportedStep {
            // The transaction resolves the final ID against existing source rows.
            source: ImportedSourceId::new(),
            source_hash: ContentHash::of_bytes(&bytes),
            source_byte_len: bytes.len() as u64,
            source_name: file.file_name().map(|s| s.to_string_lossy().into_owned()),
            scene: scene.persist()?,
            imported_by: ImporterIdentity::of(kernel.identity()),
            diagnostics_at_import: diagnostics,
        };
        let mut edits = if as_bodies {
            let parts = scene
                .definitions
                .iter()
                .map(|d| (d.key.as_str(), d.shape))
                .collect();
            plan(object, &imported, &parts, &BTreeSet::new(), kernel, context)?
        } else {
            PartEdits::default()
        };
        let name = name.or_else(|| file.file_stem().map(|s| s.to_string_lossy().into_owned()));
        edits.changes.insert(
            0,
            EditChange::AddStep {
                object,
                name,
                reading: Box::new(StoredStepImport {
                    imported,
                    source: bytes,
                }),
            },
        );
        context.check_cancelled()?;
        Ok(edits)
    })();
    for shape in scene.shapes() {
        kernel.release(shape);
    }
    result
}

/// Prepare a single Body. Normal rebuild supplies an individual refusal if it cannot build.
pub fn part_body(import: ObjectId, occurrence: OccurrenceId) -> EditChange {
    EditChange::AddBody {
        object: ObjectId::new(),
        name: None,
        feature_object: ObjectId::new(),
        feature_name: Some("STEP part".to_owned()),
        feature: FeatureAddition::StepBody { import, occurrence },
    }
}

/// Claim only still available occurrences. A suppressed root keeps its claim.
pub fn make_step_bodies(
    document: &Document,
    object: ObjectId,
    kernel: &mut (impl GeometryKernel + ?Sized),
    context: &OperationContext,
) -> Result<PartEdits> {
    context.check_cancelled()?;
    let stored = document
        .step_import(object)?
        .ok_or_else(|| CadError::input("missing STEP import"))?;
    let claimed = document
        .objects()?
        .into_iter()
        .filter_map(|row| {
            if let ObjectPayload::StepBody(p) = row.payload
                && p.import == object
            {
                Some(p.occurrence)
            } else {
                None
            }
        })
        .collect();
    let parts = stored.imported.scene.read_parts(kernel, &stored.source)?;
    let shapes = parts.iter().map(|(key, h)| (key.as_str(), *h)).collect();
    let result = plan(object, &stored.imported, &shapes, &claimed, kernel, context);
    for shape in parts.into_values() {
        kernel.release(shape);
    }
    result
}

fn plan(
    object: ObjectId,
    step: &ImportedStep,
    parts: &BTreeMap<&str, ShapeHandle>,
    claimed: &BTreeSet<OccurrenceId>,
    kernel: &mut (impl GeometryKernel + ?Sized),
    context: &OperationContext,
) -> Result<PartEdits> {
    let mut edits = PartEdits::default();
    let mut checks = BTreeMap::new();
    for leaf in step
        .leaves()
        .filter(|leaf| !claimed.contains(&leaf.occurrence))
    {
        context.check_cancelled()?;
        let shape = parts
            .get(leaf.definition.as_str())
            .ok_or_else(|| CadError::input("missing STEP definition"))?;
        if let std::collections::btree_map::Entry::Vacant(slot) = checks.entry(*shape) {
            slot.insert(match kernel.step_faces(*shape) {
                Ok(_) => None,
                Err(e) if e.kind() == ErrorKind::Input => {
                    // The reason follows the name of a part, not a request.
                    let text = e.to_string();
                    let reason = text.strip_prefix("invalid input: ").unwrap_or(&text);
                    Some(reason.to_owned())
                }
                Err(e) => return Err(e),
            });
        }
        if let Some(reason) = &checks[shape] {
            edits.remaining.push(PartRefusal {
                occurrence: leaf.occurrence,
                name: step.part_name(leaf).to_owned(),
                reason: reason.clone(),
            });
        } else {
            edits.changes.push(part_body(object, leaf.occurrence));
        }
    }
    context.check_cancelled()?;
    Ok(edits)
}
