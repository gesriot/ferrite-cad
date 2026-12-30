// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{Boss, BossExtent, EntityKind, SketchGeometry};
use ferritecad_kernel::{BossRequest, FacePlane, PlanarPoint};
use ferritecad_types::CanonicalHasher;

pub(super) fn resolve(
    id: ObjectId,
    boss: &Boss,
    state: &RebuildResult,
    context: &OperationContext,
    kernel: &mut (impl GeometryKernel + ?Sized),
) -> Result<(BossRequest, ContentHash)> {
    let drawing = &state.presentations[&boss.sketch];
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
            "Boss {id} needs 1 to 1000 main sketch points, found {}",
            centres.len()
        )));
    }
    let mut h = CanonicalHasher::new("feature.boss");
    h.algorithm_version(1);
    context.tolerance().feed(&mut h);
    h.hash(&state.keys[&boss.previous]);
    plane.feed(&mut h);
    h.u64(centres.len() as u64);
    for (point, p) in &centres {
        h.bytes(&point.to_bytes()).f64(p.x)?.f64(p.y)?;
    }
    let reversed = boss.reversed;
    let diameter = boss.diameter.value();
    let bore = boss.bore.value();
    let draft = boss.draft.value();
    let fillet = boss.fillet.value();
    h.bool(reversed)
        .f64(diameter)?
        .f64(bore)?
        .f64(draft)?
        .f64(fillet)?;
    let limit = match &boss.extent {
        BossExtent::Height { height } => {
            let z = if reversed {
                -height.value()
            } else {
                height.value()
            };
            h.str("height").f64(z)?;
            FacePlane::new(plane.offset_by(z)?.origin(), plane.normal())?
        }
        BossExtent::UpToFace { result, face } => {
            let faces = state
                .topology()
                .resolve(EntityKind::Face, id, *result, &[*face])?;
            let limit = kernel.support_plane(&faces, context)?;
            let p = limit.point();
            let n = limit.normal();
            h.str("face")
                .hash(&state.keys[result])
                .f64(p.x)?
                .f64(p.y)?
                .f64(p.z)?
                .f64(n.x)?
                .f64(n.y)?
                .f64(n.z)?;
            limit
        }
    };
    Ok((
        BossRequest {
            target: state.shapes[&boss.previous],
            plane,
            centres,
            reversed,
            diameter,
            bore,
            draft,
            fillet,
            limit,
        },
        state.topology.cache_key(id, h.finish()),
    ))
}
