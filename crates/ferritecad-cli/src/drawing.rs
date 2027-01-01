// SPDX-License-Identifier: MIT
use ferritecad_document::{
    DimensionKind, Document, DocumentVersion, DrawingNote, DrawingTarget, EditChange,
    ProjectionAngle, SectionView, SheetDimension, SheetView, Tolerance,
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
        #[command(flatten)]
        setup: Setup,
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
    /// Change a sheet, add a view or annotate an existing dimension.
    Revise {
        path: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[command(flatten)]
        setup: Setup,
        #[arg(long)]
        add_view: Option<String>,
        /// Dimension number, starting at one in the export listing.
        #[arg(long)]
        dimension: Option<usize>,
        /// ±0.1, +0.2/-0.1 or H7. Pass an empty string to remove.
        #[arg(long, requires = "dimension")]
        tolerance: Option<String>,
        #[arg(long, requires = "dimension")]
        text: Option<String>,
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

#[derive(Debug, clap::Args)]
struct Setup {
    /// A4, A3, A2 or auto.
    #[arg(long)]
    sheet: Option<String>,
    /// An explicit ratio or auto.
    #[arg(long)]
    scale: Option<String>,
    /// First angle (E) or third angle (A).
    #[arg(long)]
    projection: Option<String>,
    /// Source, cut direction and model coordinate in mm, e.g. top:v:15.
    #[arg(long)]
    section: Option<String>,
    /// General tolerances and surface finish.
    #[arg(long)]
    conditions: Option<String>,
    /// Leader text. Give its tip and label position in paper mm.
    #[arg(long, requires = "leader")]
    note: Option<String>,
    #[arg(long,requires="note",num_args=4,value_names=["TIP_X","TIP_Y","X","Y"])]
    leader: Vec<f64>,
}

fn paper(name: &str) -> Result<Paper> {
    match name.to_ascii_uppercase().as_str() {
        "A4" => Ok(Paper::A4),
        "A3" => Ok(Paper::A3),
        "A2" => Ok(Paper::A2),
        _ => Err(CadError::input("Choose A4, A3, A2 or auto.")),
    }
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
        | Action::Revise { path, output, .. }
        | Action::Add { path, output, .. }
        | Action::Export { path, output, .. } => (path.clone(), output.clone()),
    };
    let doc = Document::open_read_only(&path)?;
    let mut plan = doc.drawing_sheet()?;
    let mut options = Options::default();
    let mut defaults = Sheet::defaults(&doc);
    if let Action::Create {
        body,
        view: views,
        setup,
        ..
    } = &args.action
    {
        if plan.is_some() {
            return Err(CadError::input("The document already has a drawing."));
        }
        options.views = views.iter().map(|s| view(s)).collect::<Result<_>>()?;
        options.bodies = body.iter().copied().collect();
        if let Some(s) = setup.scale.as_deref().filter(|s| *s != "auto") {
            options.scale = drawing::scale(s)?;
            defaults.auto_scale = false;
        }
        if let Some(s) = setup.sheet.as_deref().filter(|s| *s != "auto") {
            options.paper = paper(s)?;
            defaults.auto_paper = false;
        }
    } else if plan.is_none() {
        return Err(CadError::input("Create a drawing first."));
    }
    if let Action::Revise {
        setup,
        add_view,
        dimension,
        text,
        tolerance,
        ..
    } = &args.action
    {
        let p = plan.as_mut().expect("saved sheet");
        if let Some(name) = add_view {
            p.views.push(SheetView {
                view: view(name)?,
                ..p.views[0]
            });
        }
        if add_view.is_some()
            || setup.section.is_some()
            || setup.projection.is_some()
            || setup.scale.is_some()
            || setup.sheet.is_some()
        {
            let l = p.layout.get_or_insert(ferritecad_document::SheetLayout {
                projection: ProjectionAngle::Third,
                auto_scale: false,
                auto_paper: false,
                positioned: true,
            });
            l.positioned = false;
            if let Some(s) = &setup.scale {
                l.auto_scale = s == "auto";
                if !l.auto_scale {
                    p.views[0].scale = drawing::scale(s)?;
                }
            }
            if let Some(s) = &setup.sheet {
                l.auto_paper = s == "auto";
                if !l.auto_paper {
                    p.size = paper(s)?.size();
                }
            }
        }
        if let Some(n) = dimension {
            let d = n
                .checked_sub(1)
                .and_then(|i| p.dimensions.get_mut(i))
                .ok_or_else(|| CadError::input("Choose a listed dimension number."))?;
            if let Some(s) = text {
                d.style.text = s.clone();
            }
            if let Some(s) = tolerance {
                d.style.tolerance = Tolerance::parse(s)?;
            }
        }
    }
    let mut sheet = Sheet::compose(&doc, &options, plan, defaults, OcctKernel::new, &ctx)?;
    if let Action::Create {
        title: Some(title), ..
    } = &args.action
    {
        sheet.plan.title = title.clone();
    }
    match args.action {
        Action::Create { auto, setup, .. } | Action::Revise { auto, setup, .. } => {
            if let Some(s) = setup.conditions {
                sheet.plan.conditions = s;
            }
            if let Some(s) = setup.note {
                let v = setup.leader;
                sheet.plan.notes.push(DrawingNote {
                    text: s,
                    tip: [v[0], v[1]],
                    at: [v[2], v[3]],
                });
            }
            if setup.section.is_some() || setup.projection.is_some() {
                if let Some(s) = setup.projection {
                    sheet
                        .plan
                        .layout
                        .as_mut()
                        .expect("arranged sheet")
                        .projection = match s.to_lowercase().as_str() {
                        "e" | "first" => ProjectionAngle::First,
                        "a" | "third" => ProjectionAngle::Third,
                        _ => return Err(CadError::input("Choose E or A.")),
                    };
                }
                if let Some(s) = setup.section {
                    let error = || CadError::input("Use a section such as front:v:10 or top:h:15.");
                    let parts: Vec<_> = s.split(':').collect();
                    sheet.plan.section = match parts.as_slice() {
                        ["none"] => None,
                        [source, dir, offset] => Some(SectionView {
                            source: view(source)?,
                            offset: offset.parse().map_err(|_| error())?,
                            vertical: match *dir {
                                "v" => true,
                                "h" => false,
                                _ => return Err(error()),
                            },
                            center: [0.; 2],
                        }),
                        _ => return Err(error()),
                    };
                }
                sheet = Sheet::compose(
                    &doc,
                    &options,
                    Some(sheet.plan),
                    defaults,
                    OcctKernel::new,
                    &ctx,
                )?;
            }
            if auto {
                let before = (sheet.plan.size, sheet.plan.views[0].scale);
                sheet.auto()?;
                let plan = &sheet.plan;
                if before != (plan.size, plan.views[0].scale) {
                    println!(
                        "Auto fitted {:.0} × {:.0} mm at {}.",
                        plan.size[0],
                        plan.size[1],
                        ferritecad_jobs::drawing::ratio(plan.views[0].scale)
                    );
                }
                for issue in sheet.omissions() {
                    eprintln!("{}", issue.text);
                }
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
                style: Default::default(),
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
            for (i, d) in page.dimensions.iter().enumerate() {
                println!("{}  {}", i + 1, d.label.text);
            }
            if sheet.plan.section.is_some() {
                println!("Section area {:.7} mm²", sheet.section_area());
            }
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
