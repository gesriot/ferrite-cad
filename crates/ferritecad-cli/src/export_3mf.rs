// SPDX-License-Identifier: MIT
use crate::{json, replacing};
use ferritecad_jobs::three_mf::{self, Selection};
use ferritecad_kernel::TessellationParams;
use ferritecad_types::Result;
use std::{path::PathBuf, process::ExitCode};

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Native document, including any stored STEP assemblies.
    path: PathBuf,
    /// Destination 3MF package.
    #[arg(long, short)]
    output: PathBuf,
    /// Body name, ID or STEP definition key. Repeat to select several. Defaults to all.
    #[arg(long)]
    solid: Vec<String>,
    /// Maximum linear deflection in millimetres.
    #[arg(long, default_value_t = TessellationParams::DEFAULT_LINEAR)]
    linear_deflection: f64,
    /// Angular deflection in radians.
    #[arg(long, default_value_t = TessellationParams::DEFAULT_ANGULAR)]
    angular_deflection: f64,
    /// Replace an existing output.
    #[arg(long)]
    force: bool,
    #[arg(long)]
    json: bool,
}

pub fn run(args: Args) -> Result<ExitCode> {
    let result = (|| {
        if args.json {
            json::require_utf8_path(&args.path)?;
            json::require_utf8_path(&args.output)?;
        }
        let params =
            TessellationParams::new(args.linear_deflection, args.angular_deflection, false)?;
        three_mf::export(
            three_mf::Request {
                document: &args.path,
                destination: &args.output,
                existing: replacing(args.force),
                selection: Selection::Names(&args.solid),
                params,
            },
            &mut ferritecad_occt::OcctKernel::new()?,
            |k, b| k.import_step(b),
            &Default::default(),
        )
    })();
    if args.json {
        let payload = result.map(|report| {
            serde_json::json!({
                "destination": args.output,
                "unit": "millimeter",
                "meshes": report.meshes,
                "instances": report.instances,
                "triangles": report.triangles,
                "bytes": report.bytes
            })
        });
        return Ok(json::emit(json::Operation::Export3mf, payload));
    }
    let report = result?;
    println!(
        "Wrote 3MF to {} ({} meshes, {} instances, {} triangles, {} bytes).",
        args.output.display(),
        report.meshes,
        report.instances,
        report.triangles,
        report.bytes
    );
    Ok(ExitCode::SUCCESS)
}
