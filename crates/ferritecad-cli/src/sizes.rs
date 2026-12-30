// SPDX-License-Identifier: MIT
use crate::json;
use clap::{Subcommand, ValueEnum};
use ferritecad_document::{Document, DocumentVersion, EditChange, SizeTable};
use ferritecad_jobs::{EditRequest, edit_copy, sizes};
use ferritecad_kernel::{OperationContext, ProgressSink};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{CadError, Result};
use serde_json::{Value, json};
use std::{path::PathBuf, process::ExitCode};

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Native document. All operations leave this file untouched.
    path: PathBuf,
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    action: Action,
}

#[derive(Debug, Subcommand)]
enum Action {
    /// Show active size, parameter names, original inputs and overrides.
    List,
    /// Start a table with all current parameters.
    Create {
        name: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Replace the table from UTF-8 CSV and save a new document.
    Import {
        csv: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        active: Option<String>,
    },
    /// Write a new UTF-8 spreadsheet.
    Csv {
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        semicolon: bool,
    },
    /// Keep the active inputs in a new document without a size table.
    Remove {
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Activate a size in a new document.
    Select {
        name: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Rebuild every size and measure the resulting bodies.
    Check,
    /// Publish all sizes or repeat --size to choose rows.
    Export {
        #[arg(value_enum)]
        format: Format,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        size: Vec<String>,
        /// Creating this file cancels the batch between files.
        #[arg(long)]
        cancel_file: Option<PathBuf>,
    },
}
#[derive(Debug, Clone, Copy, ValueEnum)]
enum Format {
    Stl,
    #[value(name = "3mf")]
    ThreeMf,
    Step,
    Pdf,
}

pub fn run(args: Args) -> Result<ExitCode> {
    let machine = args.json;
    let result = execute(args);
    if machine {
        return Ok(json::emit_with_exit(
            json::Operation::Sizes,
            result.map(|(data, _, code)| (data, code)),
        ));
    }
    let (_, text, code) = result?;
    println!("{text}");
    Ok(ExitCode::from(code))
}

fn execute(args: Args) -> Result<(Value, String, u8)> {
    let source = args.path;
    let doc = Document::open_read_only(&source)?;
    let table = || {
        doc.sizes()?
            .ok_or_else(|| CadError::input("Create a size table first."))
    };
    let mut ctx = OperationContext::default();
    let destination = match &args.action {
        Action::Select { output, .. }
        | Action::Remove { output }
        | Action::Create { output, .. }
        | Action::Import { output, .. }
        | Action::Csv { output, .. }
        | Action::Export { output, .. } => Some(output),
        _ => None,
    };
    if args.json {
        json::require_utf8_path(&source)?;
        if let Some(output) = destination {
            json::require_utf8_path(output)?;
        }
    }
    let (change, output) = match args.action {
        Action::List => {
            let t = table()?;
            let csv = t.to_csv(&doc.objects()?, false)?;
            return Ok((
                json!({"table":t,"csv":csv}),
                format!("Active size: {}\n{}", t.active, csv.trim_end()),
                0,
            ));
        }
        Action::Create { name, output } => {
            if doc.sizes()?.is_some() {
                return Err(CadError::input("This part already has sizes."));
            }
            (
                EditChange::SetSizes(Box::new(SizeTable::from_parameters(&doc.objects()?, &name))),
                output,
            )
        }
        Action::Import {
            csv,
            output,
            active,
        } => {
            let mut t = sizes::read_csv(&doc, &csv)?;
            if let Some(name) = active {
                t.active = name;
            }
            (EditChange::SetSizes(Box::new(t)), output)
        }
        Action::Remove { output } => (
            EditChange::RemoveSizes {
                object: table()?.id,
            },
            output,
        ),
        Action::Select { name, output } => (table()?.selected(&name)?, output),
        Action::Csv { output, semicolon } => {
            sizes::export_csv(&source, &output, semicolon, &ctx)?;
            return Ok((
                json!({"destination":output}),
                format!("Saved {}", output.display()),
                0,
            ));
        }
        Action::Check => {
            let checks = sizes::check(&source, &mut OcctKernel::new()?, &ctx)?;
            let mut code = 0;
            let mut lines = vec![];
            let mut rows = vec![];
            for row in checks {
                match row.result {
                    Ok(f) => {
                        let [x, y, z] = f.bounds_mm.map(|[lo, hi]| hi - lo);
                        lines.push(format!(
                            "{}  {} mm³  {x} × {y} × {z} mm",
                            row.name, f.volume_mm3
                        ));
                        rows.push(json!({"name":row.name,"built":true,"volume_mm3":f.volume_mm3,"bounds_mm":f.bounds_mm}));
                    }
                    Err(reason) => {
                        code = crate::EXIT_INVALID;
                        lines.push(format!("{}  {reason}", row.name));
                        rows.push(json!({"name":row.name,"built":false,"reason":reason}));
                    }
                }
            }
            return Ok((json!({"rows":rows}), lines.join("\n"), code));
        }
        Action::Export {
            format,
            output,
            size,
            cancel_file,
        } => {
            let format = match format {
                Format::Stl => sizes::Format::Stl,
                Format::ThreeMf => sizes::Format::ThreeMf,
                Format::Step => sizes::Format::Step,
                Format::Pdf => sizes::Format::Pdf,
            };
            if let Some(path) = cancel_file {
                let cancel = ctx.cancel().clone();
                if path.exists() {
                    cancel.cancel();
                }
                ctx = ctx.with_progress(ProgressSink::new(move |_| {
                    if path.exists() {
                        cancel.cancel();
                    }
                }));
            }
            let report = sizes::export(&source, &output, &size, format, OcctKernel::new, &ctx)?;
            let mut lines: Vec<_> = report
                .files
                .iter()
                .map(|p| p.display().to_string())
                .collect();
            let mut failures = vec![];
            for (name, reason) in report.failures {
                lines.push(format!("{name}  {reason}"));
                failures.push(json!({"name":name,"reason":reason}));
            }
            let code = if failures.is_empty() {
                0
            } else {
                crate::EXIT_INVALID
            };
            return Ok((
                json!({"files":report.files,"failures":failures}),
                lines.join(
                    "
",
                ),
                code,
            ));
        }
    };
    let expected = DocumentVersion {
        document_id: doc.meta().document_id,
        content: doc.content_version()?,
    };
    doc.close()?;
    let request = EditRequest {
        source,
        expected,
        changes: vec![change],
        destination: output.clone(),
    };
    let edited = edit_copy(&request, &mut OcctKernel::new()?, &ctx)?;
    let saved = Document::open_read_only(&output)?.sizes()?;
    Ok((
        json!({"table":saved,"destination":output,"content_version":edited.version.content}),
        match saved {
            Some(t) => format!("Saved {} with active size {}", output.display(), t.active),
            None => format!("Saved {} without a size table", output.display()),
        },
        0,
    ))
}
