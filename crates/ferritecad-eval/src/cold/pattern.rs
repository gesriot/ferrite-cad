// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{
    EntityKind, Pattern, PatternAxis, PatternDirection, PatternPlane, PatternTransform,
};
use ferritecad_kernel::{BooleanKind, PatternLayout};
use ferritecad_topology::generative::FeatureNaming;
use ferritecad_types::{CanonicalHasher, ErrorKind, Vec3};

pub(super) enum Reinforcement {
    Rib(ObjectId, ferritecad_kernel::RibRequest),
    Boss(ObjectId, ferritecad_kernel::BossRequest),
}

impl Reinforcement {
    pub(super) fn previous(&self) -> ObjectId {
        match self {
            Self::Rib(previous, _) | Self::Boss(previous, _) => *previous,
        }
    }

    pub(super) fn build(
        &self,
        kernel: &mut (impl GeometryKernel + ?Sized),
        keep_tool: bool,
        context: &OperationContext,
    ) -> Result<ferritecad_kernel::ReinforcementResult> {
        match self {
            Self::Rib(_, request) => kernel.rib(request, keep_tool, context),
            Self::Boss(_, request) => kernel.boss(request, keep_tool, context),
        }
    }
}

/// A restored feature has no unpublished tool. Keep its original request
/// so only a pattern cache miss has to reconstruct it, against the original supports.
pub(super) enum Tool {
    Pending(SweepRequest),
    Hole(ferritecad_kernel::HoleRequest),
    Reinforcement(Reinforcement, Option<ShapeHandle>),
    Built(FeatureNaming),
}

impl Tool {
    pub(super) fn shape(&self) -> Option<ShapeHandle> {
        match self {
            Self::Built(names) => names.shape(),
            Self::Reinforcement(_, tool) => *tool,
            Self::Pending(_) | Self::Hole(_) => None,
        }
    }
}

type Tools = BTreeMap<ObjectId, (ContentHash, BooleanKind, Tool)>;

pub(super) fn resolve(
    id: ObjectId,
    p: &Pattern,
    tools: &Tools,
    state: &RebuildResult,
    context: &OperationContext,
    kernel: &mut (impl GeometryKernel + ?Sized),
) -> Result<(PatternLayout, ContentHash)> {
    let mut h = CanonicalHasher::new("feature.pattern");
    h.algorithm_version(1);
    context.tolerance().feed(&mut h);
    h.hash(&state.keys[&p.previous])
        .u64(p.features().len() as u64);
    for source in p.features() {
        let (key, kind, _) = &tools[source];
        h.bytes(&source.to_bytes())
            .hash(key)
            .bytes(&[kind.naming_operation().tag()]);
    }
    let count = p.count() as u16;
    h.u64(count.into());
    let mut selected = |reference, rotation| {
        let edges = state
            .topology
            .resolve(EntityKind::Edge, id, p.previous, &[reference])?;
        let [edge] = edges.as_slice() else {
            return Err(CadError::topology(format!(
                "Pattern {id} requires exactly one edge, found {}",
                edges.len()
            )));
        };
        kernel.pattern_axis(*edge, rotation)
    };
    let layout = match &p.transform {
        PatternTransform::Linear {
            direction,
            reversed,
            spacing_mm,
            ..
        } => {
            let direction = match *direction {
                PatternDirection::Vector { x, y, z } => Vec3::new(x, y, z)?,
                PatternDirection::Edge { reference } => selected(reference, false)?.1,
            }
            .normalized()?;
            h.str("linear")
                .bool(*reversed)
                .f64(spacing_mm.value())?
                .f64(direction.x)?
                .f64(direction.y)?
                .f64(direction.z)?;
            let pitch = if *reversed {
                -spacing_mm.value()
            } else {
                spacing_mm.value()
            };
            if let Some(rows) = p.rows() {
                let v = rows.direction.normalized()?;
                if direction.cross(v)?.length() < 1e-12 {
                    return Err(CadError::input("choose two nonparallel pattern directions"));
                }
                let step = rows.spacing_mm.value() * if rows.reversed { -1. } else { 1. };
                let row_step = Vec3::new(v.x * step, v.y * step, v.z * step)?;
                let columns = p.columns() as u16;
                h.str("rows")
                    .u64(columns.into())
                    .f64(row_step.x)?
                    .f64(row_step.y)?
                    .f64(row_step.z)?;
                PatternLayout::Grid {
                    direction,
                    pitch,
                    columns,
                    count,
                    row_step,
                }
            } else {
                PatternLayout::Linear {
                    direction,
                    count,
                    pitch,
                }
            }
        }
        PatternTransform::Circular {
            axis,
            reversed,
            angle,
            ..
        } => {
            let (origin, direction) = match *axis {
                PatternAxis::Axis { origin, direction } => (origin, direction),
                PatternAxis::Edge { reference } => selected(reference, true)?,
            };
            let direction = direction.normalized()?;
            h.str("circular")
                .bool(*reversed)
                .f64(angle.value())?
                .f64(origin.x)?
                .f64(origin.y)?
                .f64(origin.z)?
                .f64(direction.x)?
                .f64(direction.y)?
                .f64(direction.z)?;
            PatternLayout::Circular {
                origin,
                direction,
                count,
                span: if *reversed {
                    -angle.value()
                } else {
                    angle.value()
                },
            }
        }
        PatternTransform::Mirror {
            plane: PatternPlane::Datum { object },
        } => {
            let plane = state.planes[object];
            let o = plane.origin();
            h.str("mirror").f64(o.x)?.f64(o.y)?.f64(o.z)?;
            for v in [plane.normal(), plane.x_axis()] {
                h.f64(v.x)?.f64(v.y)?.f64(v.z)?;
            }
            PatternLayout::Mirror(plane)
        }
    };
    Ok((layout, state.topology.cache_key(id, h.finish())))
}

pub(super) fn apply(
    id: ObjectId,
    p: &Pattern,
    layout: PatternLayout,
    tools: &Tools,
    state: &mut RebuildResult,
    context: &OperationContext,
    kernel: &mut (impl GeometryKernel + ?Sized),
) -> Result<FeatureNaming> {
    let previous = &state.topology.features[&p.previous];
    let mut running = None;
    for source in p
        .features()
        .iter()
        .copied()
        .map(Some)
        .chain(p.features().is_empty().then_some(None))
    {
        context.check_cancelled()?;
        let target = running.as_ref().unwrap_or(previous);
        let rebuilt;
        let (kind, tool) = if let Some(source) = source {
            let (_, kind, tool) = &tools[&source];
            let names = match tool {
                Tool::Hole(seed) => {
                    let mut request = seed.clone();
                    request.target = target.shape().expect("named target");
                    request.pattern = Some((source, layout));
                    let result = kernel.hole(&request, context)?;
                    state.owned.push(result.shape);
                    context.check_cancelled()?;
                    running = Some(state.topology.name_operation(
                        id,
                        result.shape,
                        &[target],
                        kernel,
                    )?);
                    continue;
                }
                Tool::Reinforcement(request, handle) => {
                    let shape = match handle {
                        Some(shape) => *shape,
                        None => {
                            let result = request.build(kernel, true, context)?;
                            kernel.release(result.shape);
                            let shape = result
                                .tool
                                .ok_or_else(|| CadError::kernel("missing reinforcement tool"))?;
                            state.owned.push(shape);
                            shape
                        }
                    };
                    let support = &state.topology.features[&request.previous()];
                    let inputs = match request {
                        Reinforcement::Rib(..) => std::slice::from_ref(&support),
                        Reinforcement::Boss(..) => &[],
                    };
                    rebuilt = state
                        .topology
                        .name_operation(source, shape, inputs, kernel)?;
                    &rebuilt
                }
                Tool::Built(names) => names,
                Tool::Pending(request) => {
                    let result = request.clone().build(kernel, context, true)?;
                    state.owned.push(result.shape);
                    rebuilt = state
                        .topology
                        .name_operation(source, result.shape, &[], kernel)?;
                    &rebuilt
                }
            };
            (*kind, names)
        } else {
            (BooleanKind::Fuse, previous)
        };
        let request = BooleanRequest::new(
            kind,
            target.shape().expect("named previous result"),
            tool.shape().expect("named source tool"),
        )?;
        let result = kernel.pattern(&request, layout, context).map_err(|error| {
            if error.kind() == ErrorKind::Kernel {
                CadError::Context {
                    kind: ErrorKind::Kernel,
                    message: format!("Pattern {id}: {error}").into(),
                    source: Box::new(error),
                }
            } else {
                error
            }
        })?;
        state.owned.push(result.shape);
        context.check_cancelled()?;
        running = Some(
            state
                .topology
                .name_operation(id, result.shape, &[target, tool], kernel)?,
        );
    }
    running.ok_or_else(|| CadError::input("a pattern needs a source"))
}
