// SPDX-License-Identifier: MIT
use std::{io::Read, path::PathBuf, process::ExitCode};

use clap::Args;
use ferritecad_document::{Document, DocumentVersion};
use ferritecad_jobs::{EditRequest, EditedDocument};
use ferritecad_kernel::OperationContext;
use ferritecad_types::{CadError, ContentHash, Result};
use serde::Deserialize;

#[derive(Debug, Args)]
pub struct EditArgs {
    /// Source document, read without modification.
    source: PathBuf,
    /// Complete content_version from inspect --json.
    #[arg(long)]
    expect_version: ContentHash,
    /// JSON object with request_version: 1 and changes, including remove_object/set_suppressed.
    #[arg(long)]
    request: PathBuf,
    /// New destination; existing files are refused.
    #[arg(short, long)]
    output: PathBuf,
    #[arg(long)]
    json: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    request_version: u32,
    changes: Vec<Change>,
}

use crate::edit_input::Change;

#[derive(Default)]
pub(super) struct Notices {
    pub edited_size: Option<String>,
    pub remaining: Vec<ferritecad_jobs::PartRefusal>,
    pub readings: Vec<String>,
}

pub(super) type Completed = (EditedDocument, Notices);

fn result(args: &EditArgs) -> Result<Completed> {
    if args.json {
        for path in [&args.source, &args.request, &args.output] {
            crate::json::require_utf8_path(path)?;
        }
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&args.request)?
        .take(1_048_577)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 1_048_576 {
        return Err(CadError::input("edit request exceeds 1048576 bytes"));
    }
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(CadError::input("edit request must be a JSON object"));
    }
    let input: Input = serde_json::from_slice(&bytes)
        .map_err(|e| CadError::input_because("invalid edit request JSON", e))?;
    if input.request_version != 1 {
        return Err(CadError::input("edit request_version must be 1"));
    }
    let context = OperationContext::default();
    let document = Document::open_read_only(&args.source)?;
    let expected = DocumentVersion {
        document_id: document.meta().document_id,
        content: args.expect_version,
    };
    let needs_model = input.changes.iter().any(|change| {
        matches!(
            change,
            Change::AddProjection { .. }
                | Change::ReplaceProjection { .. }
                | Change::AddStep { .. }
                | Change::MakeStepBodies { .. }
                | Change::ReplaceStep { .. }
        )
    });
    let mut issues = Notices::default();
    let (changes, mut kernel) = if needs_model {
        let mut kernel = ferritecad_occt::OcctKernel::new()?;
        (
            resolved_changes(input.changes, &document, &mut kernel, &context, &mut issues)?,
            kernel,
        )
    } else {
        let mut changes = Vec::new();
        for change in input.changes {
            changes.extend(change.into_edits(&document, |_, _| {
                Err(CadError::input("Projection requires a built model"))
            })?);
        }
        (changes, ferritecad_occt::OcctKernel::new()?)
    };
    let saved = document.sizes()?;
    let mut table = saved.as_ref();
    for change in &changes {
        use ferritecad_document::EditChange;
        match change {
            EditChange::SetSizes(t) => table = Some(t),
            EditChange::RemoveSizes { .. } => table = None,
            EditChange::SetParameter { object, .. } | EditChange::SetSuppressed { object, .. } => {
                if let Some(t) = table.filter(|t| t.column(*object).is_some()) {
                    issues.edited_size = Some(t.active.clone());
                }
            }
            _ => {}
        }
    }
    document.close()?;
    let edited = ferritecad_jobs::edit_copy(
        &EditRequest {
            source: args.source.clone(),
            expected,
            changes,
            destination: args.output.clone(),
        },
        &mut kernel,
        &context,
    )?;
    Ok((edited, issues))
}

// Read the selected occurrence from the input file. The candidate
// rebuild resolves it independently, including edits in the same request.
fn resolved_changes(
    changes: Vec<Change>,
    document: &Document,
    kernel: &mut ferritecad_occt::OcctKernel,
    context: &OperationContext,
    issues: &mut Notices,
) -> Result<Vec<ferritecad_document::EditChange>> {
    use ferritecad_document::{EditChange, ObjectLabels, ObjectPayload as P};
    let objects = document.objects()?;
    let additions = changes
        .iter()
        .filter_map(|change| match change {
            Change::AddSketch {
                object,
                name,
                plane,
                ..
            } => Some((
                *object,
                name.clone(),
                P::Sketch(ferritecad_document::Sketch {
                    plane: *plane,
                    curves: vec![],
                    constraints: vec![],
                }),
            )),
            _ => None,
        })
        .collect::<Vec<_>>();
    let rows = || {
        objects
            .iter()
            .map(|o| (o.id, o.name.as_deref(), &o.payload))
            .chain(
                additions
                    .iter()
                    .map(|(id, name, p)| (*id, name.as_deref(), p)),
            )
    };
    let labels = ObjectLabels::diagnostic_rows(rows());
    let object = |id| rows().find(|(key, _, _)| *key == id).map(|(_, _, p)| p);
    let built = ferritecad_eval::rebuild_cold(document, kernel, context)?;
    let result = (|| {
        let mut out = Vec::new();
        for change in changes {
            if let Change::AddStep {
                object,
                name,
                file,
                as_bodies,
            } = change
            {
                let batch =
                    ferritecad_jobs::add_step(object, name, &file, as_bodies, kernel, context)?;
                issues.remaining.extend(batch.remaining);
                out.extend(batch.changes);
                continue;
            }
            if let Change::MakeStepBodies { object } = change {
                let batch = ferritecad_jobs::make_step_bodies(document, object, kernel, context)?;
                issues.remaining.extend(batch.remaining);
                out.extend(batch.changes);
                continue;
            }
            if let Change::ReplaceStep { object, file } = change {
                out.push(ferritecad_jobs::replace_step(
                    document, object, &file, kernel, context,
                )?);
                continue;
            }
            let edits = change.into_edits(document, |sketch, source| {
                let Some(P::Sketch(target)) = object(sketch) else {
                    return Err(CadError::input("Choose a sketch for the projection"));
                };
                let name = labels.get(sketch);
                let operation = labels.get(source.result);
                if matches!(object(source.result), Some(P::ImportedStep(_))) {
                    return Err(CadError::input(format!(
                        "Sketch ‘{name}’ cannot project from ‘{operation}’ because STEP imports \
                         have no named operation"
                    )));
                }
                let added = out.iter().find_map(|change| match change {
                    EditChange::AddDatumPlane { object, plane, .. } if *object == target.plane => {
                        Some(plane)
                    }
                    _ => None,
                });
                let plane = match added {
                    Some(datum) => built.evaluate_plane(target.plane, datum, kernel, context)?,
                    None => built.plane(target.plane).ok_or_else(|| {
                        CadError::input(format!(
                            "Sketch ‘{name}’ needs a built plane to project from ‘{operation}’"
                        ))
                    })?,
                };
                built.project_curve(kernel, sketch, plane, source, &labels, context.tolerance())
            })?;
            out.extend(edits);
        }
        for edit in &out {
            let findings = match edit {
                EditChange::AddStep { reading, .. } => &reading.imported.diagnostics_at_import,
                EditChange::ReplaceStep { replacement, .. } => {
                    &replacement.reading.diagnostics_at_import
                }
                _ => continue,
            };
            issues
                .readings
                .extend(findings.iter().map(ToString::to_string));
        }
        if out.is_empty() && !issues.remaining.is_empty() {
            return Err(CadError::input(
                issues
                    .remaining
                    .iter()
                    .map(|r| format!("{} ({}): {}", r.name, r.occurrence, r.reason))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ));
        }
        Ok(out)
    })();
    built.release_all(kernel);
    result
}

pub fn run(args: EditArgs) -> Result<ExitCode> {
    let result = result(&args);
    if args.json {
        Ok(crate::json::emit(
            crate::json::Operation::Edit,
            result.map(crate::json::Edited::from),
        ))
    } else {
        let (edited, issues) = result?;
        if let Some(size) = issues.edited_size {
            println!("Updated size ‘{size}’ in the table.");
        }
        for message in issues.readings {
            println!("{message}");
        }
        for r in issues.remaining {
            println!(
                "Left in the scene: {} ({}): {}",
                r.name, r.occurrence, r.reason
            );
        }
        println!(
            "saved {} ({}, version {})",
            edited.destination.display(),
            edited.version.document_id,
            edited.version.content
        );
        for id in &edited.closed_cuts {
            println!(
                "Warning – Cut {id} no longer opens to the outside. It now forms a closed cavity."
            );
        }
        for report in &edited.curve_edits {
            println!(
                "Sketch {:?}, {} changed degrees of freedom from {} to {}",
                report.sketch_name,
                report.curve_label,
                report.degrees_of_freedom_before,
                report.degrees_of_freedom_after
            );
            for item in &report.removed_constraints {
                println!("removed constraint {} ({})", item.label, item.id);
            }
            for item in &report.written_curves {
                println!("wrote displayed geometry for {} ({})", item.label, item.id);
            }
        }
        for id in &edited.rebuild.suppressed {
            println!("{id}: suppressed");
        }
        Ok(ExitCode::SUCCESS)
    }
}
