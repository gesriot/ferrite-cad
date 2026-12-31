// SPDX-License-Identifier: MIT
//! Cold STEP export shared by the window and the CLI.

use ferritecad_document::{Document, ObjectPayload};
use ferritecad_eval::{RebuildReport, rebuild_cold};
use ferritecad_kernel::{GeometryKernel, OperationContext, ProgressSink, StepModel, StepProduct};
use ferritecad_types::{CadError, Dimension, ObjectId, Result, Unit};
use std::path::{Path, PathBuf};

use crate::publish::{Existing, check_export_paths, publish_bytes};

/// Refusal shared by both destination choosers and the job.
pub const STEP_EXPORT_SOURCE_IS_DESTINATION: &str =
    "the native document cannot also be the STEP output";

/// A Body excluded from a published STEP file.
#[derive(Debug)]
pub struct StepOmission {
    /// Stable identity even when several bodies have the same name.
    pub id: ObjectId,
    /// Display name used in the report.
    pub name: String,
    /// What kept this Body out of the file.
    pub reason: String,
}

/// Facts about an atomic publication. Imported products keep their own tree.
#[derive(Debug)]
pub struct StepExport {
    /// Path delivered to the caller.
    pub destination: PathBuf,
    /// Whole native Bodies written, including compounds.
    pub bodies: usize,
    /// Stored STEP sources transferred.
    pub imports: usize,
    /// Units used for the geometry in the file.
    pub unit: Unit,
    /// Actual file length.
    pub bytes: usize,
    /// Excluded bodies in document order.
    pub omissions: Vec<StepOmission>,
    /// Feature failures and the shown result of each Body.
    pub rebuild: RebuildReport,
}

/// Export every visible result of this saved version into one STEP file.
pub fn export_document_as_step<K: GeometryKernel>(
    source: &Path,
    destination: &Path,
    existing: Existing<'_>,
    open_kernel: impl FnOnce() -> Result<K>,
    context: &OperationContext,
) -> Result<StepExport> {
    context.check_cancelled()?;
    check_export_paths(
        source,
        destination,
        existing,
        STEP_EXPORT_SOURCE_IS_DESTINATION,
    )?;
    let doc = Document::open_read_only(source)?;
    let mut kernel = open_kernel()?;
    let progress = context.progress().clone();
    let building = context
        .clone()
        .with_progress(ProgressSink::new(move |f| progress.report(f * 0.7)));
    let built = rebuild_cold(&doc, &mut kernel, &building)?;
    let rebuild = built.report();
    let mut unit = doc.meta().display_length_unit;
    let mut omissions = Vec::new();
    let mut additional = Vec::new();
    let encoded = (|| -> Result<_> {
        let objects = doc.objects()?;
        let assembly = doc.assembly()?;
        let claimed_bodies = assembly
            .as_ref()
            .map(ferritecad_document::Assembly::claimed_bodies)
            .unwrap_or_default();
        let claimed_steps = assembly
            .as_ref()
            .map(ferritecad_document::Assembly::claimed_step_imports)
            .unwrap_or_default();
        let consumed = ferritecad_document::consumed_bodies(&objects);
        let usage = ferritecad_document::StepUse::of(&objects, |id| built.shape(id).is_some())?;
        // A standalone import has no native dimensions. Preserve the
        // source unit instead of inheriting the new document's default.
        if assembly.is_none()
            && let [object] = objects.as_slice()
            && let ObjectPayload::ImportedStep(part) = &object.payload
            && let Ok(parsed) = part.scene.source_unit.parse::<Unit>()
            && parsed.dimension() == Dimension::Length
        {
            unit = parsed;
        }
        let mut model = StepModel {
            products: Vec::new(),
            sources: Vec::new(),
            unit,
            modified_at: &doc.meta().modified_at,
        };
        let (mut bodies, mut imports) = (0, 0);
        for object in &objects {
            context.check_cancelled()?;
            match &object.payload {
                // Its geometry belongs to the Body that used it or the assembly.
                ObjectPayload::Body(_)
                    if consumed.contains(&object.id) || claimed_bodies.contains(&object.id) => {}
                ObjectPayload::Body(body) => {
                    let name = object.name.clone().unwrap_or_else(|| "Body".to_owned());
                    // The shape of a degraded Body is a repair preview. Only
                    // an explicit history rollback selects an earlier result.
                    let reason = if let Some(d) =
                        rebuild.degraded_bodies.iter().find(|d| d.id == object.id)
                    {
                        rebuild
                            .failed
                            .iter()
                            .find(|f| f.id == d.cause)
                            .map(|f| f.message.clone())
                            .unwrap_or_else(|| format!("depends on failed feature {}", d.cause))
                    } else if let Some(shape) = built.shape(object.id) {
                        bodies += 1;
                        model.products.push(StepProduct {
                            material: body.material.clone(),
                            shape: Some(shape),
                            name,
                            instance: String::new(),
                            parent: None,
                            placement: [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.],
                            colour: usage.colour(object.id),
                        });
                        continue;
                    } else if body
                        .shown_feature()
                        .is_some_and(|id| rebuild.suppressed.contains(&id))
                    {
                        "the shown feature is suppressed".to_owned()
                    } else {
                        "the body is empty".to_owned()
                    };
                    omissions.push(StepOmission {
                        id: object.id,
                        name,
                        reason,
                    });
                }
                ObjectPayload::ImportedStep(_) if claimed_steps.contains(&object.id) => {}
                ObjectPayload::ImportedStep(source) => {
                    let stored = doc
                        .step_import(object.id)?
                        .ok_or_else(|| CadError::input("missing STEP source"))?;
                    if let Some(scene) = usage.remaining(object.id, source) {
                        if scene.instances.is_empty() {
                            continue;
                        }
                        let shapes = stored
                            .imported
                            .scene
                            .read_parts(&mut kernel, &stored.source)?;
                        additional.extend(shapes.values().copied());
                        let base = model.products.len();
                        let parents: std::collections::BTreeSet<_> =
                            scene.instances.iter().filter_map(|n| n.parent).collect();
                        for (i, node) in scene.instances.iter().enumerate() {
                            let shape = if parents.contains(&(i as u32)) {
                                None
                            } else {
                                Some(
                                    *shapes
                                        .get(&node.definition)
                                        .ok_or_else(|| CadError::input("missing STEP part"))?,
                                )
                            };
                            let colour = (node.colour_source
                                != ferritecad_exchange::ColourSource::None)
                                .then_some(node.colour);
                            model.products.push(StepProduct {
                                shape,
                                material: source
                                    .scene
                                    .definitions
                                    .iter()
                                    .find(|d| d.key == node.definition)
                                    .and_then(|d| d.material.clone()),
                                name: source.part_name(node).into(),
                                instance: node.name.clone(),
                                parent: node.parent.map(|p| base + p as usize),
                                placement: node.placement,
                                colour,
                            });
                        }
                    } else {
                        model.sources.push(stored.source);
                    }
                    imports += 1;
                }
                _ => {}
            }
        }
        if let (Some(asm), Some(eval_asm)) = (&assembly, built.assembly()) {
            let visible_instances: Vec<_> = eval_asm
                .instance_order
                .iter()
                .filter_map(|id| eval_asm.instances.get(id))
                .filter(|inst| inst.visible)
                .collect();
            if !visible_instances.is_empty() {
                let root_idx = model.products.len();
                model.products.push(StepProduct {
                    shape: None,
                    name: asm.name.clone(),
                    instance: String::new(),
                    parent: None,
                    placement: [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.],
                    material: None,
                    colour: None,
                });
                let mut omitted_components = std::collections::BTreeSet::new();
                for inst in visible_instances {
                    context.check_cancelled()?;
                    let Some(comp) = asm.component(inst.component) else {
                        continue;
                    };
                    let Some(eval_comp) = eval_asm.component(inst.component) else {
                        continue;
                    };
                    if let Some(shape) = eval_comp.shape
                        && eval_comp.error.is_none()
                    {
                        let r = inst.world.rows();
                        let placement = [
                            r[0][0], r[0][1], r[0][2], r[0][3], r[1][0], r[1][1], r[1][2], r[1][3],
                            r[2][0], r[2][1], r[2][2], r[2][3],
                        ];
                        let colour = match comp.source {
                            ferritecad_document::ComponentSource::LocalBody { body } => {
                                usage.colour(body)
                            }
                            _ => eval_comp.colour,
                        };
                        model.products.push(StepProduct {
                            shape: Some(shape),
                            name: comp.name.clone(),
                            instance: inst.name.clone(),
                            parent: Some(root_idx),
                            placement,
                            material: eval_comp.material.clone(),
                            colour,
                        });
                        bodies += 1;
                    } else if omitted_components.insert(comp.id) {
                        omissions.push(StepOmission {
                            id: comp.id,
                            name: comp.name.clone(),
                            reason: eval_comp
                                .error
                                .clone()
                                .unwrap_or_else(|| "the component has no built solid".to_owned()),
                        });
                    }
                }
            }
        }
        context.check_cancelled()?;
        let bytes = kernel.write_step(&model)?;
        Ok((bytes, bodies, imports))
    })();
    for shape in additional {
        kernel.release(shape);
    }
    built.release_all(&mut kernel);
    let (bytes, bodies, imports) = encoded?;
    doc.close()?;
    publish_bytes(
        source,
        destination,
        existing,
        STEP_EXPORT_SOURCE_IS_DESTINATION,
        &bytes,
        context,
    )?;
    Ok(StepExport {
        destination: destination.to_path_buf(),
        bodies,
        imports,
        unit,
        bytes: bytes.len(),
        omissions,
        rebuild,
    })
}
