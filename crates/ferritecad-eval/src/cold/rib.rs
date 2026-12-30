// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{Rib, RibSide, SketchGeometry};
use ferritecad_kernel::{PlanarPoint, ProfileSegment, RibRequest, SegmentGeometry};
use ferritecad_types::CanonicalHasher;

pub(super) fn resolve(
    id: ObjectId,
    rib: &Rib,
    state: &RebuildResult,
    context: &OperationContext,
) -> Result<(RibRequest, ContentHash)> {
    let drawing = state
        .presentations
        .get(&rib.sketch)
        .ok_or_else(|| CadError::input("the rib sketch is not built"))?;
    let plane = drawing.plane();
    let mut edges = Vec::new();
    for c in drawing.curves().iter().filter(|c| !c.is_construction()) {
        let SketchGeometry::Line { start, end } = c.geometry() else {
            return Err(CadError::input(
                "use only lines in the rib sketch or mark other curves as construction",
            ));
        };
        edges.push((c.id(), [*start, *end]));
    }
    let bad = || CadError::input("a rib needs one open line or a connected, unbranched polyline");
    if edges.is_empty() {
        return Err(bad());
    }
    let eps = context.tolerance().linear();
    let near = |a: ferritecad_document::Point2, b: ferritecad_document::Point2| {
        (a.x - b.x).hypot(a.y - b.y) <= eps
    };
    // Find both free ends independently of the stored line order and direction.
    let mut ends = Vec::new();
    for (i, (_, pair)) in edges.iter().enumerate() {
        context.check_cancelled()?;
        if near(pair[0], pair[1]) {
            return Err(bad());
        }
        for &p in pair {
            let degree = edges
                .iter()
                .flat_map(|(_, points)| points)
                .filter(|&&q| near(p, q))
                .count();
            match degree {
                1 => ends.push((i, p)),
                2 => {}
                _ => return Err(bad()),
            }
        }
    }
    if ends.len() != 2 {
        return Err(bad());
    }
    let mut at = ends[0].1;
    let mut lines = Vec::new();
    let mut h = CanonicalHasher::new("feature.rib");
    h.algorithm_version(1).hash(&state.keys[&rib.previous]);
    context.tolerance().feed(&mut h);
    plane.feed(&mut h);
    h.u64(edges.len() as u64);
    while !edges.is_empty() {
        context.check_cancelled()?;
        let index = edges
            .iter()
            .position(|(_, pair)| pair.iter().any(|&p| near(p, at)))
            .ok_or_else(bad)?;
        let (label, [a, b]) = edges.remove(index);
        let next = if near(a, at) { b } else { a };
        h.bytes(&label.to_bytes())
            .f64(at.x)?
            .f64(at.y)?
            .f64(next.x)?
            .f64(next.y)?;
        lines.push(ProfileSegment::new(
            label,
            SegmentGeometry::line(
                PlanarPoint::new(at.x, at.y)?,
                PlanarPoint::new(next.x, next.y)?,
            )?,
        ));
        at = next;
    }
    let t = rib.thickness.value();
    let offsets = match rib.side {
        RibSide::Both => [t / 2., t / 2.],
        RibSide::Positive => [0., t],
        RibSide::Negative => [t, 0.],
    };
    let draft = rib.draft.value();
    h.f64(offsets[0])?.f64(offsets[1])?.f64(draft)?;
    Ok((
        RibRequest {
            target: state.shapes[&rib.previous],
            plane,
            lines,
            offsets,
            draft,
        },
        state.topology.cache_key(id, h.finish()),
    ))
}
