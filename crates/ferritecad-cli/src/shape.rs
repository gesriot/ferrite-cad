// SPDX-License-Identifier: MIT
//! Create a standalone editable solid with the same profile as the window.
use ferritecad_document::{
    Document, DocumentVersion, Expression, ParameterValues, Point2, SolidOperation,
};
use ferritecad_jobs::{
    EditRequest, Temporary,
    basic_shapes::{Plan, Shape, Support},
    edit_copy,
};
use ferritecad_types::{CadError, Dimension, Quantity, Result, Unit};
use std::{path::PathBuf, process::ExitCode};

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Make a new copy of this model instead of starting from an empty document.
    #[arg(long, requires = "expect_version", conflicts_with = "unit")]
    source: Option<PathBuf>,
    #[arg(long, requires = "source")]
    expect_version: Option<ferritecad_types::ContentHash>,
    /// Datum plane in the source model, by object ID.
    #[arg(long, requires = "source", conflicts_with = "face")]
    plane: Option<ferritecad_types::ObjectId>,
    /// Planar face reference from rebuild --cold --json.
    #[arg(long, requires = "source")]
    face: Option<String>,
    /// Add and cut require a face.
    #[arg(long,default_value="new",value_parser=["new","add","cut"])]
    operation: String,
    /// Emit JSON v1.
    #[arg(long)]
    json: bool,
    /// Shape to create.
    #[arg(value_parser=["box","cylinder","sphere","cone","torus"])]
    shape: String,
    /// Length, width, height (box), radius and height (cylinder or cone),
    /// radius (sphere), or major and tube radii (torus).
    #[arg(required=true,num_args=1..=3)]
    sizes: Vec<String>,
    /// Display unit and unit for plain numbers.
    #[arg(long, default_value = "mm")]
    unit: Unit,
    /// Base corner for a box, centre for round shapes.
    #[arg(long, default_value_t = 0., allow_negative_numbers = true)]
    x: f64,
    #[arg(long, default_value_t = 0., allow_negative_numbers = true)]
    y: f64,
    /// New document. An existing file is never replaced.
    #[arg(short, long)]
    output: PathBuf,
}

fn support(doc: &Document, args: &Args) -> Result<Support> {
    use ferritecad_document::{EntityKind, EntityReference, ReferenceMeaning, Selection};
    use ferritecad_kernel::SubShapeKind;
    let Some(face) = &args.face else {
        return Ok(args.plane.map_or(Support::XY, Support::Plane));
    };
    let ferritecad_scene::ElementRef::Native(target) = crate::measure::reference(face)? else {
        return Err(CadError::input("Choose a native planar face."));
    };
    let Some((result, SubShapeKind::Face, digest)) = target.entity else {
        return Err(CadError::input("Choose a face reference."));
    };
    let mut kernel = ferritecad_occt::OcctKernel::new()?;
    let built = ferritecad_eval::rebuild_cold(doc, &mut kernel, &Default::default())?;
    let producer = built.locate(target).and_then(|_| {
        built
            .topology()
            .producer(&digest)
            .ok_or_else(|| CadError::input("Face has no producer."))
    });
    built.release_all(&mut kernel);
    Ok(Support::Face {
        body: target.body,
        result,
        face: EntityReference::new(ReferenceMeaning {
            producer: producer?,
            kind: EntityKind::Face,
            digest,
            selection: Selection::One,
        }),
    })
}

fn create(args: Args) -> Result<ferritecad_jobs::EditedDocument> {
    if args.json {
        crate::json::require_utf8_path(&args.output)?;
        if let Some(path) = &args.source {
            crate::json::require_utf8_path(path)?;
        }
    }
    let shape = match args.shape.as_str() {
        "box" => Shape::Box,
        "cylinder" => Shape::Cylinder,
        "sphere" => Shape::Sphere,
        "cone" => Shape::Cone,
        "torus" => Shape::Torus,
        _ => return Err(CadError::input("Unknown shape.")),
    };
    if args.unit.dimension() != Dimension::Length {
        return Err(CadError::input("Choose a length unit."));
    }
    let temp;
    let doc = if let Some(path) = &args.source {
        Document::open_read_only(path)?
    } else {
        temp = Temporary::beside(&args.output)?;
        Document::create_with(temp.path(), args.unit, Unit::Degree)?
    };
    let expected = DocumentVersion {
        document_id: doc.meta().document_id,
        content: doc.content_version()?,
    };
    if args.expect_version.is_some_and(|v| v != expected.content) {
        return Err(CadError::input("The source document has changed."));
    }
    let mut parameters = ParameterValues::default();
    for row in doc.objects()? {
        if let ferritecad_document::ObjectPayload::Parameter(parameter) = row.payload {
            parameters.bind(&parameter)?;
        }
    }
    let unit = doc.meta().display_length_unit;
    let operation = match args.operation.as_str() {
        "add" => SolidOperation::Add,
        "cut" => SolidOperation::Cut,
        _ => SolidOperation::NewBody,
    };
    let mm = |x| Quantity::new(x, unit).map(|v| v.base_value());
    let at = Point2::new(mm(args.x)?, mm(args.y)?)?;
    let lengths = args
        .sizes
        .iter()
        .map(|value| match value.parse::<f64>() {
            Ok(x) => Expression::constant(mm(x)?),
            Err(_) => parameters.expression(value, Dimension::Length),
        })
        .collect::<Result<Vec<_>>>()?;
    let changes = Plan::new(shape, support(&doc, &args)?).changes(at, &lengths, operation)?;
    let source = doc.path().into();
    doc.close()?;
    let request = EditRequest {
        source,
        expected,
        changes,
        destination: args.output,
    };
    edit_copy(
        &request,
        &mut ferritecad_occt::OcctKernel::new()?,
        &Default::default(),
    )
}

pub fn run(args: Args) -> Result<ExitCode> {
    if args.json {
        return Ok(crate::json::emit(
            crate::json::Operation::CreateShape,
            create(args).map(|result| crate::json::Edited::from((result, Default::default()))),
        ));
    }
    let result = create(args)?;
    println!("Created {}", result.destination.display());
    Ok(ExitCode::SUCCESS)
}
