// SPDX-License-Identifier: MIT
use crate::{RebuildArgs, json, rebuild};
use ferritecad_eval::MeasureTarget;
use ferritecad_kernel::{OperationContext, Relation, SubShapeKind};
use ferritecad_occt::OcctKernel;
use ferritecad_scene::ElementRef;
use ferritecad_types::{CadError, Result};
use serde::Serialize;
use std::{path::PathBuf, process::ExitCode};

#[derive(Debug, clap::Args)]
pub(crate) struct Args {
    path: PathBuf,
    /// point:ID, axis:ID, body:ID, KIND:BODY:FEATURE:DIGEST or step:OCCURRENCE[:KIND:NUMBER].
    first: String,
    /// Another reference, in the same document.
    second: String,
    #[arg(long)]
    json: bool,
}

pub(super) fn reference(text: &str) -> Result<ElementRef> {
    let invalid = || {
        CadError::input(format!(
            "invalid element reference '{text}' – use a reference from rebuild --cold --json"
        ))
    };
    let kind = |s: &str| match s {
        "face" => Ok(SubShapeKind::Face),
        "edge" => Ok(SubShapeKind::Edge),
        "vertex" => Ok(SubShapeKind::Vertex),
        _ => Err(invalid()),
    };
    Ok(match text.split(':').collect::<Vec<_>>().as_slice() {
        ["step", id, rest @ ..] => ElementRef::Step {
            occurrence: id.parse().map_err(|_| invalid())?,
            part: match rest {
                [] => None,
                [k, n] => Some((
                    kind(k)?,
                    n.parse::<usize>()
                        .ok()
                        .and_then(|v| v.checked_sub(1))
                        .ok_or_else(invalid)?,
                )),
                _ => return Err(invalid()),
            },
        },
        [kind @ ("axis" | "point"), id] => ElementRef::Datum {
            object: id.parse().map_err(|_| invalid())?,
            axis: *kind == "axis",
        },
        ["body", body] => ElementRef::Native(MeasureTarget {
            body: body.parse().map_err(|_| invalid())?,
            entity: None,
        }),
        [k, body, id, digest] => ElementRef::Native(MeasureTarget {
            body: body.parse().map_err(|_| invalid())?,
            entity: Some((
                id.parse().map_err(|_| invalid())?,
                kind(k)?,
                digest.parse().map_err(|_| invalid())?,
            )),
        }),
        _ => return Err(invalid()),
    })
}

#[derive(Serialize)]
struct Primary {
    kind: &'static str,
    value: f64,
    unit: &'static str,
}

#[derive(Serialize)]
struct Report {
    length_unit: &'static str,
    minimum: f64,
    points: [[f64; 3]; 2],
    delta: [f64; 3],
    primary: Option<Primary>,
}

fn measure(args: Args) -> Result<Report> {
    if args.json {
        json::require_utf8_path(&args.path)?;
    }
    let targets = [reference(&args.first)?, reference(&args.second)?];
    let (document, mut kernel, built) = rebuild::evaluate(&RebuildArgs {
        path: args.path,
        cold: true,
        json: args.json,
    })?;
    let built = built.require_no_new_failures(&document, &Default::default(), &mut kernel)?;
    let result = ferritecad_scene::measure_between(
        &document,
        &built,
        &mut kernel,
        OcctKernel::import_step,
        targets,
        &Default::default(),
        &OperationContext::default(),
    );
    built.release_all(&mut kernel);
    let between = result?;
    let length = document.meta().display_length_unit;
    let angle = document.meta().display_angle_unit;
    let convert = |p: [f64; 3]| p.map(|x| x / length.per_base_unit());
    let primary = between.relation.map(|relation| {
        let (kind, value, unit) = match relation {
            Relation::ParallelPlanes(x) => ("parallel_planes", x, length),
            Relation::ParallelLines(x) => ("parallel_lines", x, length),
            Relation::AxisPlane(x) => ("axis_plane", x, length),
            Relation::AxisLine(x) => ("axis_line", x, length),
            Relation::Axes(x) => ("axes", x, length),
            Relation::Angle { radians, .. } => ("angle", radians, angle),
        };
        Primary {
            kind,
            value: if unit == ferritecad_types::Unit::Degree {
                ferritecad_types::display_degrees(value)
            } else {
                value / unit.per_base_unit()
            },
            unit: unit.symbol(),
        }
    });
    Ok(Report {
        length_unit: length.symbol(),
        minimum: between.distance / length.per_base_unit(),
        points: between.points.map(convert),
        delta: convert(between.delta()),
        primary,
    })
}

pub(crate) fn run(args: Args) -> Result<ExitCode> {
    if args.json {
        return Ok(json::emit(json::Operation::Measure, measure(args)));
    }
    let report = measure(args)?;
    if let Some(p) = report.primary {
        println!("{}: {} {}", p.kind.replace('_', " "), p.value, p.unit);
    }
    println!("Minimum: {} {}", report.minimum, report.length_unit);
    for (label, [x, y, z]) in [
        ("First", report.points[0]),
        ("Second", report.points[1]),
        ("Delta", report.delta),
    ] {
        println!("{label} (X, Y, Z): {x}, {y}, {z} {}", report.length_unit);
    }
    Ok(ExitCode::SUCCESS)
}
