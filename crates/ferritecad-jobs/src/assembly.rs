// SPDX-License-Identifier: MIT
//! Reading and refreshing external `.fcad` part snapshots for assembly components.

use std::path::{Path, PathBuf};

use ferritecad_document::{
    ComponentSource, Document, ExternalPartInput, ObjectPayload, consumed_bodies,
    sanitize_source_name,
};
use ferritecad_types::{CadError, ContentHash, ObjectId, Result};

/// Reads an external `.fcad` part file from disk and validates the selected Body.
///
/// When `body` is `None`, the external file must contain exactly one unconsumed Body.
pub fn prepare_external_part(file: &Path, body: Option<ObjectId>) -> Result<ExternalPartInput> {
    let bytes = std::fs::read(file)
        .map_err(|e| CadError::io(format!("reading external part {}", file.display()), e))?;
    if bytes.is_empty() {
        return Err(CadError::input(format!(
            "external part '{}' is empty",
            file.display()
        )));
    }
    let embedded = ferritecad_document::open_bytes_read_only(&bytes).map_err(|e| {
        CadError::input(format!(
            "external part '{}' is not a valid FerriteCAD document: {e}",
            file.display()
        ))
    })?;
    let objects = embedded.objects()?;
    let consumed = consumed_bodies(&objects);
    let bodies: Vec<_> = objects
        .iter()
        .filter(|o| !consumed.contains(&o.id) && matches!(o.payload, ObjectPayload::Body(_)))
        .collect();

    let chosen = match body {
        Some(wanted) => bodies
            .iter()
            .copied()
            .find(|o| o.id == wanted)
            .ok_or_else(|| {
                CadError::input(format!(
                    "external part '{}' has no body with id {wanted}",
                    file.display()
                ))
            })?,
        None => match bodies.as_slice() {
            [one] => *one,
            [] => {
                return Err(CadError::input(format!(
                    "external part '{}' contains no bodies",
                    file.display()
                )));
            }
            many => {
                let list = many
                    .iter()
                    .map(|b| format!("{} ({})", b.name.as_deref().unwrap_or("Body"), b.id))
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(CadError::input(format!(
                    "external part '{}' contains {} bodies; specify body id ({list})",
                    file.display(),
                    many.len()
                )));
            }
        },
    };

    let source_name = sanitize_source_name(
        file.file_name()
            .and_then(|s| s.to_str())
            .or_else(|| file.to_str()),
    )?;
    let default_name = chosen
        .name
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            file.file_stem()
                .and_then(|s| s.to_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        })
        .unwrap_or_else(|| "Part".to_owned());
    let source_hash = ContentHash::of_bytes(&bytes);
    let chosen_id = chosen.id;
    drop(embedded);

    Ok(ExternalPartInput {
        bytes,
        source_hash,
        source_name,
        body: chosen_id,
        default_name,
    })
}

/// Reads a fresh snapshot for an existing external assembly component.
///
/// When `file` is `None`, resolves the recorded `source_name` beside `document.path()`.
pub fn update_external_part(
    document: &Document,
    component: ObjectId,
    file: Option<&Path>,
    body: Option<ObjectId>,
) -> Result<ExternalPartInput> {
    let assembly = document
        .assembly()?
        .ok_or_else(|| CadError::input("document has no assembly"))?;
    let comp = assembly
        .component(component)
        .ok_or_else(|| CadError::input(format!("unknown assembly component {component}")))?;
    let ComponentSource::ExternalPart {
        source_name,
        body: existing_body,
        ..
    } = &comp.source
    else {
        return Err(CadError::input(format!(
            "component '{}' is not backed by an external .fcad part",
            comp.name
        )));
    };
    let resolved: PathBuf = match file {
        Some(path) => path.to_path_buf(),
        None => {
            let name = source_name.as_deref().ok_or_else(|| {
                CadError::input(format!(
                    "component '{}' has no recorded source file name; pass --file explicitly",
                    comp.name
                ))
            })?;
            document
                .path()
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(name)
        }
    };
    if !resolved.is_file() {
        return Err(CadError::input(format!(
            "external part file '{}' for component '{}' was not found on disk",
            resolved.display(),
            comp.name
        )));
    }
    prepare_external_part(&resolved, Some(body.unwrap_or(*existing_body)))
}
