// SPDX-License-Identifier: MIT
use crate::{json, replacing};
use ferritecad_jobs::{DxfSource, export_document_as_dxf};
use ferritecad_types::{CadError, ContentHash, ObjectId, Result};
use std::process::ExitCode;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Saved document.
    path: std::path::PathBuf,
    /// Sketch ID from inspect.
    #[arg(long,conflicts_with_all=["feature","face"])]
    sketch: Option<ObjectId>,
    /// Feature whose result contains the face.
    #[arg(long, requires = "face")]
    feature: Option<ObjectId>,
    /// Unique face digest under that feature in print-topology.
    #[arg(long, requires = "feature")]
    face: Option<ContentHash>,
    /// Destination DXF file.
    #[arg(short, long)]
    output: std::path::PathBuf,
    /// Replace an existing output.
    #[arg(long)]
    force: bool,
    #[arg(long)]
    json: bool,
}

pub fn run(args: Args) -> Result<ExitCode> {
    let answer = (|| {
        if args.json {
            json::require_utf8_path(&args.path)?;
            json::require_utf8_path(&args.output)?;
        }
        let selection = match (args.sketch, args.feature, args.face) {
            (Some(id), None, None) => DxfSource::Sketch(id),
            (None, Some(feature), Some(digest)) => DxfSource::Face { feature, digest },
            _ => {
                return Err(CadError::input(
                    "choose --sketch or both --feature and --face",
                ));
            }
        };
        export_document_as_dxf(
            &args.path,
            &args.output,
            replacing(args.force),
            selection,
            ferritecad_occt::OcctKernel::new,
            &Default::default(),
        )
    })();
    if args.json {
        return Ok(json::emit(json::Operation::ExportDxf,answer.map(|file|serde_json::json!({"destination":file.destination,"paths":file.paths,"bytes":file.bytes,"unit":file.unit.symbol()}))));
    }
    let file = answer?;
    println!(
        "Wrote DXF to {} ({} paths, {} bytes, {}).",
        file.destination.display(),
        file.paths,
        file.bytes,
        file.unit.symbol()
    );
    Ok(ExitCode::SUCCESS)
}
