// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{Hole, HoleExtent, HoleHead, HoleTip, SketchGeometry};
use ferritecad_kernel::{HoleRequest, HoleSection as S, PlanarPoint};
use ferritecad_types::{CanonicalHasher, ErrorKind, Vec3};

pub(super) fn resolve(
    id: ObjectId,
    hole: &Hole,
    state: &RebuildResult,
    context: &OperationContext,
) -> Result<(HoleRequest, ContentHash)> {
    let drawing = &state.presentations[&hole.sketch];
    let plane = drawing.plane();
    let mut centres = Vec::new();
    for curve in drawing.curves() {
        if !curve.is_construction()
            && let SketchGeometry::Point { at } = curve.geometry()
        {
            centres.push((curve.id(), PlanarPoint::new(at.x, at.y)?));
        }
    }
    if !(1..=1000).contains(&centres.len()) {
        return Err(CadError::input(format!(
            "Hole {id} needs 1 to 1000 main sketch points, found {}",
            centres.len()
        )));
    }
    centres.sort_unstable_by_key(|c| c.0);
    let mut h = CanonicalHasher::new("feature.hole");
    h.algorithm_version(1);
    context.tolerance().feed(&mut h);
    h.hash(&state.keys[&hole.previous]);
    plane.feed(&mut h);
    h.u64(centres.len() as u64);
    for (point, p) in &centres {
        h.bytes(&point.to_bytes()).f64(p.x)?.f64(p.y)?;
    }
    h.bool(hole.reversed).f64(hole.diameter.value())?;
    match &hole.extent {
        HoleExtent::ThroughAll => {
            h.str("through_all");
        }
        HoleExtent::Blind { depth, tip } => {
            h.str("blind").f64(depth.value())?;
            match tip {
                HoleTip::Flat => {
                    h.str("flat");
                }
                HoleTip::Drill { angle } => {
                    h.str("drill").f64(angle.value())?;
                }
            }
        }
    }
    match &hole.head {
        HoleHead::Simple => {
            h.str("simple");
        }
        HoleHead::Counterbore { diameter, depth } => {
            h.str("counterbore")
                .f64(diameter.value())?
                .f64(depth.value())?;
        }
        HoleHead::Countersink { diameter, angle } => {
            h.str("countersink")
                .f64(diameter.value())?
                .f64(angle.value())?;
        }
    }
    Ok((
        HoleRequest {
            pattern: None,
            plane,
            centres,
            target: state.shapes[&hole.previous],
            reversed: hole.reversed,
            profile: vec![],
        },
        state.topology.cache_key(id, h.finish()),
    ))
}

pub(super) fn profile(
    hole: &Hole,
    request: &mut HoleRequest,
    kernel: &mut (impl GeometryKernel + ?Sized),
) -> Result<()> {
    let r = hole.diameter.value() / 2.;
    let head = hole.head_depth();
    let path = &mut request.profile;
    match &hole.head {
        HoleHead::Simple => path.push((S::Entry, r, 0.)),
        HoleHead::Counterbore { diameter, .. } => {
            let outer = diameter.value() / 2.;
            path.extend([
                (S::Entry, outer, 0.),
                (S::Counterbore, outer, head),
                (S::Floor, r, head),
            ]);
        }
        HoleHead::Countersink { diameter, .. } => path.extend([
            (S::Entry, diameter.value() / 2., 0.),
            (S::Countersink, r, head),
        ]),
    }
    let depth = match &hole.extent {
        HoleExtent::Blind { depth, .. } => depth.value(),
        HoleExtent::ThroughAll => {
            let n = request.plane.normal();
            let o = request.plane.origin();
            let s = if hole.reversed { 1. } else { -1. };
            let d = Vec3::new(s * n.x, s * n.y, s * n.z)?;
            let ahead = kernel.projected_bounds(request.target, d)?[1]
                - (d.x * o.x + d.y * o.y + d.z * o.z);
            // A tool pointing away must still report the exact missing point.
            ahead.max(head) + crate::convert::THROUGH_ALL_MARGIN_MM
        }
    };
    path.push((S::Wall, r, depth));
    if let HoleExtent::Blind {
        tip: HoleTip::Drill { angle },
        ..
    } = &hole.extent
    {
        path.push((S::Tip, 0., depth + r / (angle.value() / 2.).tan()));
    } else {
        path.push((S::Bottom, 0., depth));
    }
    Ok(())
}

pub(super) fn cut(
    id: ObjectId,
    hole: &Hole,
    request: &mut HoleRequest,
    state: &mut RebuildResult,
    context: &OperationContext,
    kernel: &mut (impl GeometryKernel + ?Sized),
) -> Result<()> {
    let shape = kernel
        .hole(request, context)
        .map_err(|error| {
            if error.kind() == ErrorKind::Kernel {
                CadError::Context {
                    kind: ErrorKind::Kernel,
                    message: format!("Hole {id}: {error}").into(),
                    source: Box::new(error),
                }
            } else {
                error
            }
        })?
        .shape;
    state.owned.push(shape);
    context.check_cancelled()?;
    let previous = &state.topology.features[&hole.previous];
    let names = state
        .topology
        .name_operation(id, shape, &[previous], kernel)?;
    state.topology.insert_feature(id, names)?;
    state.shapes.insert(id, shape);
    Ok(())
}
