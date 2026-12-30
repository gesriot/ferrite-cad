// SPDX-License-Identifier: MIT
//! A print never silently drops a selected body.

use ferritecad_exchange::Import;
use ferritecad_export::{ExportScene, ExportSource, three_mf};
use ferritecad_kernel::{GeometryKernel, OperationContext, ProgressSink, TessellationParams};
use ferritecad_types::{CadError, Result};
use std::path::Path;

use crate::{Existing, publish};

pub const SAME: &str = "the native document cannot also be the 3MF output";

#[derive(Debug, Clone, Copy)]
pub enum Selection<'a> {
    /// An empty CLI list means every solid in the document.
    Names(&'a [String]),
    /// Window selections are durable identifiers, never display labels.
    Sources(&'a [ExportSource]),
}

fn selected(scene: &ExportScene, selection: Selection<'_>) -> Result<Vec<ExportSource>> {
    let names = match selection {
        Selection::Names(names) => names,
        Selection::Sources(ids) => return Ok(ids.to_owned()),
    };
    let solids = || {
        scene
            .definitions()
            .iter()
            .filter(|d| !d.geometry.is_structural())
    };
    if names.is_empty() {
        return Ok(solids().map(|d| d.source.clone()).collect());
    }
    names
        .iter()
        .map(|name| {
            let key = |source: &ExportSource| match source {
                ExportSource::Body { object } => object.to_string(),
                ExportSource::Imported { source, definition_key } => format!("{source}/{definition_key}"),
            };
            let by_key = |source: &ExportSource| {
                key(source) == *name || matches!(source, ExportSource::Imported { definition_key, .. } if definition_key == name)
            };
            let by_id = solids().any(|d| by_key(&d.source));
            let matches = solids()
                .filter(|d| {
                    if by_id {
                        by_key(&d.source)
                    } else {
                        d.display_name.as_ref() == Some(name)
                    }
                })
                .collect::<Vec<_>>();
            match matches.as_slice() {
                [one] => Ok(one.source.clone()),
                [] => Err(CadError::input(format!("No printable body named {name}."))),
                many => Err(CadError::input(format!(
                    "Several bodies are named {name}. Choose an identifier from {}.",
                    many.iter()
                        .map(|d| key(&d.source))
                        .collect::<Vec<_>>()
                        .join(", ")
                ))),
            }
        })
        .collect()
}

#[derive(Debug)]
pub struct Report {
    pub meshes: usize,
    pub instances: usize,
    pub triangles: usize,
    pub bytes: usize,
}

#[derive(Debug)]
pub struct Request<'a> {
    pub document: &'a Path,
    pub destination: &'a Path,
    pub existing: Existing<'a>,
    pub selection: Selection<'a>,
    pub params: TessellationParams,
}

pub fn export<K: GeometryKernel>(
    request: Request<'_>,
    kernel: &mut K,
    read_step: impl FnMut(&mut K, &[u8]) -> Result<Import>,
    context: &OperationContext,
) -> Result<Report> {
    let Request {
        document,
        destination,
        existing,
        selection,
        params,
    } = request;
    context.check_cancelled()?;
    publish::check_export_paths(document, destination, existing, SAME)?;
    let progress = context.progress().clone();
    let building = context
        .clone()
        .with_progress(ProgressSink::new(move |f| progress.report(0.8 * f)));
    let scene = ferritecad_scene::print_scene(document, kernel, read_step, &params, &building)?;
    context.check_cancelled()?;
    let file = three_mf(&scene, &selected(&scene, selection)?)?;
    publish::publish_bytes(document, destination, existing, SAME, &file.bytes, context)?;
    Ok(Report {
        meshes: file.meshes,
        instances: file.instances,
        triangles: file.triangles,
        bytes: file.bytes.len(),
    })
}
