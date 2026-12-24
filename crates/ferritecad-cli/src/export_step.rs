// SPDX-License-Identifier: MIT
use crate::{EXIT_PARTIAL, ModelExportArgs, json, replacing};
use ferritecad_jobs::export_document_as_step;
use ferritecad_kernel::OperationContext;
use ferritecad_occt::OcctKernel;
use ferritecad_types::Result;
use std::process::ExitCode;

pub fn run(args: ModelExportArgs) -> Result<ExitCode> {
    let result = (|| {
        if args.json {
            json::require_utf8_path(&args.path)?;
            json::require_utf8_path(&args.output)?;
        }
        export_document_as_step(
            &args.path,
            &args.output,
            replacing(args.force),
            OcctKernel::new,
            &OperationContext::default(),
        )
    })()
    .map(|report| {
        let exit = if report.omissions.is_empty() {
            0
        } else {
            EXIT_PARTIAL
        };
        (report, exit)
    });
    if args.json {
        return Ok(json::emit_with_exit(
            json::Operation::ExportStep,
            result.map(|(r, exit)| {
                let omissions: Vec<_> = r
                    .omissions
                    .iter()
                    .map(|o| {
                        serde_json::json!({
                            "id":o.id, "name":o.name, "reason":o.reason
                        })
                    })
                    .collect();
                (
                    serde_json::json!({
                        "destination":r.destination, "bodies":r.bodies, "imports":r.imports,
                        "unit":r.unit.symbol(), "bytes":r.bytes, "complete":omissions.is_empty(),
                        "omissions":omissions, "rebuild":r.rebuild
                    }),
                    exit,
                )
            }),
        ));
    }
    let (report, exit) = result?;
    println!(
        "Wrote STEP to {} ({} bytes, {}).",
        report.destination.display(),
        report.bytes,
        report.unit.symbol()
    );
    for o in report.omissions {
        eprintln!("Omitted body {} ({}): {}", o.name, o.id, o.reason);
    }
    Ok(ExitCode::from(exit))
}
