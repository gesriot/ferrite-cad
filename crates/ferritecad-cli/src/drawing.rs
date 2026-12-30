// SPDX-License-Identifier: MIT
use ferritecad_document::{
    DimensionKind, Document, DocumentVersion, DrawingTarget, EditChange, SheetDimension,
};
use ferritecad_jobs::{
    EditRequest,
    drawing::{self, Options, Paper, Sheet, View},
    edit_copy,
};
use ferritecad_kernel::OperationContext;
use ferritecad_occt::OcctKernel;
use ferritecad_types::{CadError, ObjectId, Result};
use std::{path::PathBuf, process::ExitCode};

#[derive(Debug, clap::Args)]
pub struct Args {
    #[command(subcommand)]
    action: Action,
}
#[derive(Debug, clap::Subcommand)]
enum Action {
    /// Write a new native copy with a drawing.
    Create {
        path: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        title: Option<String>,
        #[arg(long, default_value = "1:1")]
        scale: String,
        #[arg(long, default_value = "A4")]
        sheet: String,
        #[arg(
            long,
            value_delimiter = ',',
            default_value = "front,top,right,isometric"
        )]
        view: Vec<String>,
        #[arg(long)]
        body: Vec<ObjectId>,
        /// Dimension the overall sizes and holes.
        #[arg(long)]
        auto: bool,
    },
    /// Add a dimension in a new native copy.
    Add {
        path: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        view: String,
        /// length, distance, radius, diameter, angle or hole.
        #[arg(long)]
        kind: String,
        /// Label location in paper millimetres from the upper left.
        #[arg(long,num_args=2,value_names=["X","Y"])]
        at: Vec<f64>,
        /// Edge or face references from rebuild --cold --json.
        #[arg(required = true)]
        references: Vec<String>,
    },
    /// Write the saved drawing at actual sheet size.
    Export {
        path: PathBuf,
        /// Destination PDF or SVG.
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        force: bool,
    },
}

fn view(s: &str) -> Result<View> {
    Ok(match s.to_ascii_lowercase().as_str() {
        "front" => View::Front,
        "top" => View::Top,
        "right" => View::Right,
        "isometric" => View::Isometric,
        _ => return Err(CadError::input("Choose front, top, right or isometric.")),
    })
}

fn target(sheet: &Sheet, view: View, text: &str) -> Result<DrawingTarget> {
    let ferritecad_scene::ElementRef::Native(t) = crate::measure::reference(text)? else {
        return Err(CadError::input("A dimension needs a named body element."));
    };
    if let Some((result, kind, digest)) = t.entity
        && sheet.result(t.body) == Some(result)
        && let Some(p) = sheet.picks.values().find(|p| {
            p.view == view
                && p.target.body == t.body
                && p.target.name.kind.as_str() == kind.as_str()
                && p.target.name.digest == digest
        })
    {
        return Ok(p.target);
    }
    Err(CadError::input(
        "Choose a unique edge or cylindrical face on the displayed result in this view.",
    ))
}

pub fn run(args: Args) -> Result<ExitCode> {
    let ctx = OperationContext::default();
    let (path, output) = match &args.action {
        Action::Create { path, output, .. }
        | Action::Add { path, output, .. }
        | Action::Export { path, output, .. } => (path.clone(), output.clone()),
    };
    let doc = Document::open_read_only(&path)?;
    let saved = doc.drawing_sheet()?.is_some();
    let mut options = Options::default();
    if let Action::Create {
        scale,
        sheet,
        view: views,
        body,
        ..
    } = &args.action
    {
        if saved {
            return Err(CadError::input("The document already has a drawing."));
        }
        options.scale = drawing::scale(scale)?;
        options.views = views.iter().map(|s| view(s)).collect::<Result<_>>()?;
        options.bodies = body.iter().copied().collect();
        options.paper = match sheet.to_ascii_uppercase().as_str() {
            "A4" => Paper::A4,
            "A3" => Paper::A3,
            "A2" => Paper::A2,
            _ => return Err(CadError::input("Choose A4, A3 or A2.")),
        };
    } else if !saved {
        return Err(CadError::input("Create a drawing first."));
    }
    let mut sheet = Sheet::read(&doc, &options, OcctKernel::new, &ctx)?;
    match args.action {
        Action::Create { title, auto, .. } => {
            if let Some(title) = title {
                sheet.plan.title = title;
            }
            if auto {
                sheet.auto()?
            }
        }
        Action::Add {
            view: v,
            kind,
            at,
            references,
            ..
        } => {
            let view = view(&v)?;
            let kind = match kind.as_str() {
                "length" => DimensionKind::Length,
                "distance" => DimensionKind::Distance,
                "diameter" => DimensionKind::Diameter,
                "radius" => DimensionKind::Radius,
                "hole" => DimensionKind::Hole,
                "angle" => DimensionKind::Angle,
                _ => {
                    return Err(CadError::input(
                        "Choose length, distance, radius, diameter, angle or hole.",
                    ));
                }
            };
            let targets = references
                .iter()
                .map(|r| target(&sheet, view, r))
                .collect::<Result<_>>()?;
            let dim = SheetDimension {
                kind,
                targets,
                at: [at[0], at[1]],
                view,
                automatic: false,
            };
            if sheet.measure(&dim).is_none() {
                return Err(CadError::input(
                    "Cannot measure these supports in this view.",
                ));
            }
            sheet.plan.dimensions.push(dim);
        }
        Action::Export { force, .. } => {
            let page = sheet.page();
            let bytes = page.publish(&path, &output, crate::replacing(force), &ctx)?;
            let missing = page.dimensions.iter().filter(|d| d.label.missing).count();
            println!(
                "Wrote {} ({} bytes, {} missing dimensions).",
                output.display(),
                bytes,
                missing
            );
            return Ok(if missing == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(crate::EXIT_PARTIAL)
            });
        }
    }
    sheet.plan.validate()?;
    let expected = DocumentVersion {
        document_id: doc.meta().document_id,
        content: doc.content_version()?,
    };
    doc.close()?;
    let count = sheet.plan.dimensions.len();
    let request = EditRequest {
        source: path,
        destination: output.clone(),
        expected,
        changes: vec![EditChange::SetDrawing(Box::new(sheet.plan))],
    };
    edit_copy(&request, &mut OcctKernel::new()?, &ctx)?;
    println!("Saved {count} dimensions in {}.", output.display());
    Ok(ExitCode::SUCCESS)
}
