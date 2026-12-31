// SPDX-License-Identifier: MIT
use crate::json;
use ferritecad_document::{DatumPlane, Document, EditChange, Point2, Sketch};
use ferritecad_jobs::{
    EditRequest, Existing, Temporary, edit_copy,
    outline::{Outline, Placement, Report},
    read_extrude_source,
};
use ferritecad_types::{ObjectId, Result, Transform};
use std::{path::PathBuf, process::ExitCode};

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Text DXF or SVG drawing.
    drawing: PathBuf,
    /// Make a copy of this document instead of starting an empty one.
    #[arg(long)]
    document: Option<PathBuf>,
    /// Append to this sketch in --document. Otherwise create an XY sketch.
    #[arg(long, requires = "document")]
    sketch: Option<ObjectId>,
    /// Only read this layer (SVG group label or id).
    #[arg(long)]
    layer: Option<String>,
    #[arg(long, default_value_t = 1.)]
    scale: f64,
    /// Join free ends up to this distance in sketch mm after scaling (0 keeps numerical snap only).
    #[arg(long, value_name = "MM")]
    join_mm: Option<f64>,
    /// Counterclockwise rotation about the file origin, in degrees.
    #[arg(long, allow_negative_numbers = true, default_value_t = 0.)]
    rotate: f64,
    /// Place the file origin here, in sketch millimetres.
    #[arg(long,num_args=2,allow_negative_numbers=true,value_names=["X","Y"])]
    at: Vec<f64>,
    /// New native document. Existing files are kept.
    #[arg(short, long)]
    output: PathBuf,
    #[arg(long)]
    json: bool,
}

fn import(args: &Args) -> Result<(ObjectId, usize, Report)> {
    if args.json {
        json::require_utf8_path(&args.drawing)?;
        json::require_utf8_path(&args.output)?;
        if let Some(path) = &args.document {
            json::require_utf8_path(path)?;
        }
    }
    let cancel = Default::default();
    let outline = Outline::read(&args.drawing, args.layer.as_deref(), &cancel)?;
    let (curves, report) = outline.place_with_join(
        Placement {
            scale: args.scale,
            radians: args.rotate.to_radians(),
            at: if args.at.is_empty() {
                Point2::ORIGIN
            } else {
                Point2::new(args.at[0], args.at[1])?
            },
            ..Default::default()
        },
        args.join_mm
            .unwrap_or_else(|| outline.default_join_mm(args.scale)),
        &cancel,
    )?;
    let count = curves.len();
    let id = args.sketch.unwrap_or_else(ObjectId::new);
    let changes = if args.sketch.is_some() {
        curves
            .into_iter()
            .map(|curve| EditChange::AddCurve { sketch: id, curve })
            .collect()
    } else {
        let plane = ObjectId::new();
        vec![
            EditChange::AddDatumPlane {
                object: plane,
                name: None,
                plane: DatumPlane::Fixed {
                    placement: Transform::IDENTITY,
                },
            },
            EditChange::AddSketch {
                object: id,
                name: None,
                sketch: Sketch {
                    plane,
                    curves,
                    constraints: vec![],
                },
            },
        ]
    };
    if let Some(source) = &args.document {
        let expected = read_extrude_source(source)?.version;
        let request = EditRequest {
            source: source.clone(),
            destination: args.output.clone(),
            expected,
            changes,
        };
        edit_copy(
            &request,
            &mut ferritecad_occt::OcctKernel::new()?,
            &Default::default(),
        )?;
    } else {
        let scratch = Temporary::beside(&args.output)?;
        let mut doc = Document::create(scratch.path())?;
        doc.write_changes(&changes)?;
        doc.close()?;
        scratch.publish(
            &args.output,
            Existing::Keep {
                advice: crate::CREATE_TAKEN_ADVICE,
            },
        )?;
    }
    Ok((id, count, report))
}
pub fn run(args: Args) -> Result<ExitCode> {
    let answer = import(&args);
    if args.json {
        let result = answer.map(|(id, count, report)| {
            serde_json::json!({
                "destination": args.output,
                "sketch": id,
                "curves": count,
                "join_mm": report.join_mm,
                "joined_ends": report.joined_ends,
                "largest_gap_mm": report.largest_gap_mm,
                "open_ends": report.open_ends.len(),
                "layers": report.layers,
                "notices": report.notices
            })
        });
        return Ok(json::emit(json::Operation::ImportOutline, result));
    }
    let (id, count, report) = answer?;
    println!(
        "Sketch {id} in {} · {}",
        args.output.display(),
        report.summary(count)
    );
    Ok(ExitCode::SUCCESS)
}
