// SPDX-License-Identifier: MIT
//! Orthographic sheets. A preview owns exactly the geometry sent to the writer.
use crate::publish::{Existing, check_export_paths, publish_bytes};
use ferritecad_document::{Document, ObjectPayload, StepUse, consumed_bodies};
use ferritecad_kernel::{DrawingPart, GeometryKernel, OperationContext, ProgressSink};
pub use ferritecad_kernel::{DrawingView as View, LineKind};
use ferritecad_types::{CadError, ObjectId, Result};
use std::{collections::BTreeSet, path::Path};
mod sheet;
pub use sheet::{Drawing, Projection, Stroke};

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
    context.check_cancelled()?;
    if options.views.is_empty() || !options.scale.is_finite() || options.scale <= 0. {
        return Err(CadError::input("Choose a view and a positive scale."));
    }
    let doc = Document::open_read_only(source)?;
    let mut kernel = open_kernel()?;
    let progress = context.progress().clone();
    let building = context
        .clone()
        .with_progress(ProgressSink::new(move |f| progress.report(0.25 * f)));
    let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &building)?;
    let mut extra = Vec::new();
    let result = (|| {
        let objects = doc.objects()?;
        let consumed = consumed_bodies(&objects);
        let usage = StepUse::of(&objects, |id| built.shape(id).is_some())?;
        let report = built.report();
        let mut requested = options.bodies.clone();
        let mut shapes = Vec::new();
        let mut imports = std::collections::BTreeMap::new();
        for object in &objects {
            context.check_cancelled()?;
            if !options.bodies.is_empty() && !requested.contains(&object.id) {
                continue;
            }
            match &object.payload {
                ObjectPayload::Body(_) if !consumed.contains(&object.id) => {
                    if report.degraded_bodies.iter().any(|b| b.id == object.id) {
                        return Err(CadError::input(
                            "Repair the failed body or select other bodies to draw.",
                        ));
                    }
                    if let Some(shape) = built.shape(object.id) {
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
                    let stored = doc
                        .step_import(object.id)?
                        .ok_or_else(|| CadError::input("missing STEP source"))?;
                    let parts = stored
                        .imported
                        .scene
                        .read_parts(&mut kernel, &stored.source)?;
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
        context.progress().report(0.3);
        let lines = kernel.drawing(&shapes, &views, options.scale, context)?;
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
        let mut drawing = Drawing::layout(
            options,
            views.into_iter().zip(lines.views).collect(),
            context,
        )?;
        drawing.omissions = omissions.into_iter().collect();
        Ok(drawing)
    })();
    for shape in extra.into_iter().rev() {
        kernel.release(shape);
    }
    built.release_all(&mut kernel);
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
