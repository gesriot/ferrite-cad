// SPDX-License-Identifier: MIT
//! The CLI's arguments and words over the same STL operation as the viewer.

use ferritecad_jobs::{BodySelection, StlExport, StlExportRequest, export_selected_stl};
use ferritecad_kernel::{OperationContext, TessellationParams};
use ferritecad_occt::OcctKernel;
use ferritecad_types::Result;
use std::process::ExitCode;

use crate::{ExportStlArgs, replacing};

pub fn export_stl(args: ExportStlArgs) -> Result<ExitCode> {
    let linear = args.linear_deflection;
    let angular = args.angular_deflection;
    let exported = export_stl_result(args)?;
    if !exported.complete {
        eprintln!(
            "partial STL export; omitted {}; no file written",
            exported
                .omissions
                .iter()
                .map(|body| body.label())
                .collect::<Vec<_>>()
                .join(", ")
        );
        return Ok(ExitCode::from(crate::EXIT_PARTIAL));
    }
    println!(
        "wrote {} ({} triangles, {} bytes) from {}",
        exported.destination.display(),
        exported.triangles,
        exported.bytes,
        exported
            .bodies
            .iter()
            .map(|body| body.label())
            .collect::<Vec<_>>()
            .join(", ")
    );
    if exported.files.len() > 1 {
        for file in &exported.files {
            println!("  {}", file.display());
        }
    }
    println!("  deflection: {linear} mm linear, {angular} rad angular");
    Ok(ExitCode::SUCCESS)
}

pub fn export_stl_result(args: ExportStlArgs) -> Result<StlExport> {
    if args.json {
        crate::json::require_utf8_path(&args.path)?;
        crate::json::require_utf8_path(&args.output)?;
    }
    let params = TessellationParams::new(args.linear_deflection, args.angular_deflection, false)?;
    if args.solid.len() > 1 && !args.separate && !args.combined {
        return Err(ferritecad_types::CadError::input(
            "Choose --separate or --combined for several bodies.",
        ));
    }
    let additional: Vec<_> = args
        .solid
        .iter()
        .skip(1)
        .map(|s| BodySelection::NameOrId(s))
        .collect();
    export_selected_stl(
        StlExportRequest {
            document: &args.path,
            destination: &args.output,
            body: args
                .solid
                .first()
                .map(String::as_str)
                .map(BodySelection::NameOrId)
                .unwrap_or(BodySelection::Only {
                    advice: "name one with --solid",
                }),
            params,
            existing: replacing(args.force),
        },
        &additional,
        args.separate,
        OcctKernel::new,
        &OperationContext::default(),
    )
}
