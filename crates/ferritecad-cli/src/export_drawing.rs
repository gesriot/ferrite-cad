// SPDX-License-Identifier: MIT
use crate::{json, replacing};
use ferritecad_jobs::drawing::{self, Options, Paper, View};
use ferritecad_kernel::OperationContext;
use ferritecad_occt::OcctKernel;
use ferritecad_types::{CadError, ObjectId, Result};
use std::{path::PathBuf, process::ExitCode};

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Document to read.
    path: PathBuf,
    /// Destination SVG.
    #[arg(short, long)]
    output: PathBuf,
    /// Select a Body or STEP import by ID. Repeat to combine selections.
    #[arg(long)]
    body: Vec<ObjectId>,
    /// Front, top, right or isometric. Repeat or separate with commas.
    #[arg(
        long,
        value_delimiter = ',',
        default_value = "front,top,right,isometric"
    )]
    view: Vec<String>,
    /// Paper length to model length, for example 1:2.
    #[arg(long, default_value = "1:1")]
    scale: String,
    /// Landscape sheet size.
    #[arg(long, default_value = "A4")]
    sheet: String,
    /// Omit hidden edges.
    #[arg(long)]
    no_hidden: bool,
    /// Omit tangent edges between smooth surfaces.
    #[arg(long)]
    no_smooth: bool,
    /// Replace an existing output.
    #[arg(long)]
    force: bool,
    /// Emit the versioned JSON report.
    #[arg(long)]
    json: bool,
}

pub fn run(args: Args) -> Result<ExitCode> {
    let result = (|| {
        if args.json {
            json::require_utf8_path(&args.path)?;
            json::require_utf8_path(&args.output)?;
        }
        let options = Options {
            bodies: args.body.into_iter().collect(),
            scale: drawing::scale(&args.scale)?,
            views: args
                .view
                .iter()
                .map(|view| match view.to_ascii_lowercase().as_str() {
                    "front" => Ok(View::Front),
                    "top" => Ok(View::Top),
                    "right" => Ok(View::Right),
                    "isometric" => Ok(View::Isometric),
                    _ => Err(CadError::input("Choose front, top, right or isometric.")),
                })
                .collect::<Result<_>>()?,
            hidden: !args.no_hidden,
            smooth: !args.no_smooth,
            paper: match args.sheet.to_ascii_uppercase().as_str() {
                "A4" => Paper::A4,
                "A3" => Paper::A3,
                "A2" => Paper::A2,
                _ => return Err(CadError::input("Choose sheet A4, A3 or A2.")),
            },
        };
        let report = drawing::export(
            &args.path,
            &args.output,
            replacing(args.force),
            &options,
            OcctKernel::new,
            &OperationContext::default(),
        )?;
        Ok((report, options))
    })();
    if args.json {
        let json_result =
            result.map(|(report, options)| {
                let complete = report.omissions.is_empty();
                let omissions = report.omissions.iter().map(|(id, key, name)| {
                serde_json::json!({
                    "id": id, "definition": key, "name": name, "reason": "incomplete face mesh"
                })
            }).collect::<Vec<_>>();
                let value = serde_json::json!({
                    "destination": args.output,
                    "bytes": report.bytes,
                    "sheet_mm": options.paper.size(),
                    "scale": options.scale,
                    "views": options.views.len(),
                    "complete": complete,
                    "omissions": omissions
                });
                (value, if complete { 0 } else { crate::EXIT_PARTIAL })
            });
        return Ok(json::emit_with_exit(
            json::Operation::ExportDrawing,
            json_result,
        ));
    }
    let (report, options) = result?;
    println!(
        "Wrote {} views to {} ({} bytes).",
        options.views.len(),
        args.output.display(),
        report.bytes
    );
    for (_, key, name) in &report.omissions {
        eprintln!("Omitted {name} ({key}): incomplete face mesh.");
    }
    Ok(if report.omissions.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(crate::EXIT_PARTIAL)
    })
}
