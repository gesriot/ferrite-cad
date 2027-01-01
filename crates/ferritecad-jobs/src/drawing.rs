// SPDX-License-Identifier: MIT
//! Orthographic sheets. A preview owns exactly the geometry sent to the writer.
use crate::publish::{Existing, check_export_paths, publish_bytes};
use ferritecad_document::{Document, ObjectPayload, StepUse, consumed_bodies};
use ferritecad_kernel::{DrawingPart, GeometryKernel, OperationContext, ProgressSink};
pub use ferritecad_kernel::{DrawingView as View, LineKind};
use ferritecad_types::{CadError, ObjectId, Result};
use std::{collections::BTreeSet, path::Path};
mod dimensions;
mod lettering;
mod print;
mod sheet;
mod supports;
pub use dimensions::{Annotation, DimensionOmission, Ink, Label, Page, Sheet, ratio};
pub use sheet::{Drawing, Projection, Stroke};
pub use supports::Pick;

const SAME: &str = "the native document cannot also be the SVG output";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paper {
    A4,
    A3,
    A2,
}
impl Paper {
    pub fn size(self) -> [f64; 2] {
        match self {
            Self::A4 => [297., 210.],
            Self::A3 => [420., 297.],
            Self::A2 => [594., 420.],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Empty selects all available bodies and unconsumed imports.
    pub bodies: BTreeSet<ObjectId>,
    pub views: BTreeSet<View>,
    pub scale: f64,
    pub paper: Paper,
    pub hidden: bool,
    pub smooth: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            bodies: BTreeSet::new(),
            views: [View::Front, View::Top, View::Right, View::Isometric].into(),
            scale: 1.,
            paper: Paper::A4,
            hidden: true,
            smooth: true,
        }
    }
}

pub fn scale(input: &str) -> Result<f64> {
    let parse = |s: &str| {
        s.trim()
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.)
    };
    let (a, b) = input.split_once(':').unwrap_or((input, "1"));
    parse(a)
        .zip(parse(b))
        .map(|(a, b)| a / b)
        .filter(|s| s.is_finite() && *s > 0.)
        .ok_or_else(|| CadError::input("Use a positive scale such as 1:2."))
}

pub fn prepare<K: GeometryKernel>(
    source: &Path,
    options: &Options,
    open_kernel: impl FnOnce() -> Result<K>,
    context: &OperationContext,
) -> Result<Drawing> {
    let doc = Document::open_read_only(source)?;
    project_document(&doc, options, open_kernel, context, None)
}

fn project_document<K: GeometryKernel>(
    doc: &Document,
    options: &Options,
    open_kernel: impl FnOnce() -> Result<K>,
    context: &OperationContext,
    sheet: Option<(&mut supports::Model, &ferritecad_document::DrawingSheet)>,
) -> Result<Drawing> {
    context.check_cancelled()?;
    if options.views.is_empty() || !options.scale.is_finite() || options.scale <= 0. {
        return Err(CadError::input("Choose a view and a positive scale."));
    }
    let mut kernel = open_kernel()?;
    let progress = context.progress().clone();
    let building = context
        .clone()
        .with_progress(ProgressSink::new(move |f| progress.report(0.25 * f)));
    let built = ferritecad_eval::rebuild_cold(doc, &mut kernel, &building)?;
    let result = project_built(doc, options, &built, &mut kernel, context, sheet);
    built.release_all(&mut kernel);
    result
}

fn project_built(
    doc: &Document,
    options: &Options,
    built: &ferritecad_eval::RebuildResult,
    kernel: &mut dyn GeometryKernel,
    context: &OperationContext,
    sheet: Option<(&mut supports::Model, &ferritecad_document::DrawingSheet)>,
) -> Result<Drawing> {
    let (mut model, plan) = sheet.unzip();
    let mut extra = Vec::new();
    let result = (|| {
        // Its parts drawn where they were modelled would look like the assembly.
        if options.bodies.is_empty() && doc.assembly()?.is_some() {
            return Err(CadError::unsupported(
                "A drawing of an assembly is not available yet. Choose the bodies to draw.",
            ));
        }
        let objects = doc.objects()?;
        let consumed = consumed_bodies(&objects);
        let usage = StepUse::of(&objects, |id| built.shape(id).is_some())?;
        let report = built.report();
        let mut requested = options.bodies.clone();
        let mut shapes = Vec::new();
        let mut marked = Vec::new();
        let features = if objects
            .iter()
            .any(|o| matches!(o.payload, ObjectPayload::Thread(_) | ObjectPayload::Pipe(_)))
        {
            objects
                .iter()
                .map(|o| (o.id, o))
                .collect::<std::collections::BTreeMap<_, _>>()
        } else {
            Default::default()
        };
        let mut imports = std::collections::BTreeMap::new();
        for object in &objects {
            context.check_cancelled()?;
            if !options.bodies.is_empty() && !requested.contains(&object.id) {
                continue;
            }
            match &object.payload {
                ObjectPayload::Body(body) if !consumed.contains(&object.id) => {
                    if report.degraded_bodies.iter().any(|b| b.id == object.id) {
                        return Err(CadError::input(
                            "Repair the failed body or select other bodies to draw.",
                        ));
                    }
                    if let Some(shape) = built.shape(object.id) {
                        if let Some(model) = model.as_deref_mut() {
                            model.collect(object, &objects, built, kernel, context)?;
                        }
                        let mut at = body.shown_feature();
                        let mut placement = ferritecad_types::Transform::IDENTITY;
                        while let Some(feature) = at.and_then(|id| features.get(&id)) {
                            if let Some(motion) = built.motion(feature.id) {
                                placement = motion.then(&placement)?;
                            }
                            if !feature.suppressed
                                && let Some(model) = model.as_deref_mut()
                                && let Some(axis) = built.pipe_axis(feature.id)
                                && let Some(diameter) = axis.diameter
                            {
                                let mut spans = Vec::new();
                                for run in &axis.runs {
                                    let n = run
                                        .bend
                                        .map_or(1, |b| (b.angle * 32.).ceil().max(2.) as u32);
                                    let mut points = Vec::new();
                                    for i in 0..=n {
                                        let p = placement
                                            .apply_to_point(run.at(f64::from(i) / f64::from(n))?)?;
                                        points.push([p.x, p.y, p.z]);
                                    }
                                    spans.push(points);
                                }
                                model.pipes.push(supports::Pipe {
                                    diameter,
                                    spans,
                                    leader: None,
                                });
                            }
                            if let ObjectPayload::Thread(t) = &feature.payload
                                && !feature.suppressed
                                && built.shape(feature.id).is_some()
                            {
                                let refs = built.topology().resolve(
                                    ferritecad_document::EntityKind::Face,
                                    feature.id,
                                    t.previous,
                                    &t.faces,
                                )?;
                                let mut wall = kernel.thread_cylinder(refs[0])?;
                                let [x, y, z] = wall.origin;
                                let origin = placement
                                    .apply_to_point(ferritecad_types::Point3::new(x, y, z)?)?;
                                wall.origin = [origin.x, origin.y, origin.z];
                                let [x, y, z] = wall.axis;
                                let axis = placement
                                    .apply_to_vector(ferritecad_types::Vec3::new(x, y, z)?)?;
                                wall.axis = [axis.x, axis.y, axis.z];
                                if let Some(model) = model.as_deref_mut() {
                                    model.thread(object.id, t, wall);
                                }
                                marked.push((t.spec, wall));
                            }
                            at = feature.payload.previous_feature();
                        }
                        shapes.push(DrawingPart {
                            shape,
                            placement: ferritecad_types::Transform::IDENTITY,
                        });
                        requested.remove(&object.id);
                    }
                }
                ObjectPayload::ImportedStep(part) => {
                    let remaining = usage.remaining(object.id, part);
                    let scene = remaining.as_ref().unwrap_or(&part.scene);
                    if scene.instances.is_empty() {
                        continue;
                    }
                    if let Some(model) = model.as_deref_mut() {
                        model.mass = None;
                    }
                    let stored = doc
                        .step_import(object.id)?
                        .ok_or_else(|| CadError::input("missing STEP source"))?;
                    let parts = stored.imported.scene.read_parts(kernel, &stored.source)?;
                    extra.extend(parts.values().copied());
                    let world = ferritecad_scene::world_placements(scene)?;
                    let parents: BTreeSet<_> =
                        scene.instances.iter().filter_map(|n| n.parent).collect();
                    for (i, node) in scene.instances.iter().enumerate() {
                        context.check_cancelled()?;
                        if parents.contains(&(i as u32)) {
                            continue;
                        }
                        let handle = *parts
                            .get(&node.definition)
                            .ok_or_else(|| CadError::input("missing STEP part"))?;
                        imports.insert(
                            shapes.len(),
                            (
                                object.id,
                                node.definition.clone(),
                                part.part_name(node).to_owned(),
                            ),
                        );
                        shapes.push(DrawingPart {
                            shape: handle,
                            placement: world[i],
                        });
                    }
                    requested.remove(&object.id);
                }
                _ => {}
            }
        }
        if !requested.is_empty() || shapes.is_empty() {
            return Err(CadError::input(
                "Select available bodies or STEP imports to draw.",
            ));
        }
        let views = options.views.iter().copied().collect::<Vec<_>>();
        if let Some(model) = model.as_deref_mut()
            && let Some(cut) = model.cut
        {
            let axis = cut
                .axis()
                .ok_or_else(|| CadError::input("Cut an orthographic view."))?;
            for part in &shapes {
                model
                    .profiles
                    .push(kernel.drawing_section(part, axis, cut.offset, context)?);
            }
            if model.profiles.iter().all(|p| p.segments.is_empty()) {
                return Err(CadError::input(
                    "The section misses all material. Move the cutting plane.",
                ));
            }
        }
        let progress = context.progress().clone();
        let projecting = context.clone().with_progress(ProgressSink::new(move |f| {
            progress.report(0.3 + 0.5 * f);
        }));
        context.progress().report(0.3);
        let scale = if let (Some(plan), Some(model)) = (plan, &model) {
            dimensions::layout::mesh_scale(plan, model, &shapes, kernel, context)?
        } else {
            options.scale
        };
        let walls = shapes
            .iter()
            .flat_map(|part| built.topology().grid_faces(part.shape))
            .collect::<Vec<_>>();
        let mut lines = kernel.drawing_with_grids(
            &shapes,
            &views,
            scale,
            model.is_some(),
            &walls,
            &projecting,
        )?;
        context.check_cancelled()?;
        if lines.views.len() != views.len() {
            return Err(CadError::kernel("drawing is missing a view"));
        }
        context.progress().report(0.8);
        let mut omissions = BTreeSet::new();
        for index in lines.omitted {
            let Some(entry) = imports.remove(&index) else {
                return Err(CadError::kernel(
                    "A selected body has an incomplete face mesh.",
                ));
            };
            omissions.insert(entry);
        }
        for (&view, segments) in views.iter().zip(&mut lines.views) {
            for &(spec, wall) in &marked {
                thread_lines(view, spec, wall, segments);
            }
        }
        let mut drawing = Drawing::layout(
            options,
            views.into_iter().zip(lines.views).collect(),
            model.is_some(),
            context,
        )?;
        drawing.omissions = omissions.into_iter().collect();
        context.progress().report(0.95);
        Ok(drawing)
    })();
    for shape in extra.into_iter().rev() {
        kernel.release(shape);
    }
    result
}

pub type Omission = (ObjectId, String, String);
#[derive(Debug)]
pub struct Publication {
    pub bytes: usize,
    pub omissions: Vec<Omission>,
}
pub fn export<K: GeometryKernel>(
    source: &Path,
    destination: &Path,
    existing: Existing<'_>,
    options: &Options,
    open_kernel: impl FnOnce() -> Result<K>,
    context: &OperationContext,
) -> Result<Publication> {
    check_export_paths(source, destination, existing, SAME)?;
    let drawing = prepare(source, options, open_kernel, context)?;
    let bytes = drawing.publish(source, destination, existing, context)?;
    Ok(Publication {
        bytes,
        omissions: drawing.omissions,
    })
}

impl Drawing {
    pub fn publish(
        &self,
        source: &Path,
        destination: &Path,
        existing: Existing<'_>,
        context: &OperationContext,
    ) -> Result<usize> {
        check_export_paths(source, destination, existing, SAME)?;
        let svg = self.svg(context)?;
        publish_bytes(source, destination, existing, SAME, svg.as_bytes(), context)?;
        Ok(svg.len())
    }
}

// Same orthonormal frames as the kernel's orthographic projector.
// Show the minor diameter in side views and a three-quarter arc end on.
fn thread_lines(
    view: View,
    spec: ferritecad_document::ThreadSpec,
    wall: ferritecad_kernel::ThreadCylinder,
    out: &mut Vec<ferritecad_kernel::DrawingLine>,
) {
    let project = |p| project(view, p);
    let [x, y] = project(wall.origin);
    let [a, b] = project(wall.axis);
    let norm = a.hypot(b);
    if norm > 1e-8 {
        out.push(ferritecad_kernel::DrawingLine {
            start: [x, y],
            end: [x + a * wall.length, y + b * wall.length],
            kind: LineKind::Center,
        });
    }
    let mut draw = |start, end| {
        out.push(ferritecad_kernel::DrawingLine {
            start,
            end,
            kind: LineKind::Thread,
        })
    };
    let r = spec.minor_radius();
    if norm < 1e-8 {
        let arc = |i: f64| {
            let t = std::f64::consts::TAU * i / 96.;
            [x + r * t.cos(), y + r * t.sin()]
        };
        for i in 0..72 {
            draw(arc(f64::from(i)), arc(f64::from(i + 1)));
        }
    } else {
        for side in [-r, r] {
            let at = |d| {
                let h = if spec.reversed { wall.length - d } else { d };
                [x + a * h - b * side / norm, y + b * h + a * side / norm]
            };
            draw(at(0.), at(spec.length_mm.unwrap_or(wall.length)));
        }
    }
}

fn project(view: View, [x, y, z]: [f64; 3]) -> [f64; 2] {
    match view {
        View::Front => [x, z],
        View::Right => [y, z],
        View::Top => [x, y],
        View::Isometric => [(x + y) / 2_f64.sqrt(), (2. * z - x + y) / 6_f64.sqrt()],
    }
}
