// SPDX-License-Identifier: MIT
use ferritecad_document::{Point2, SketchText};
use ferritecad_kernel::{PlanarPoint as P, ProfileSegment, SegmentGeometry as G, SplineGeometry};
use ferritecad_types::{CadError, Result, StableEntityId as Id};

pub fn text_segments(curve: Id, text: &SketchText, at: Point2) -> Result<Vec<ProfileSegment>> {
    text.boundaries(curve, at)?
        .into_iter()
        .map(|(label, s)| {
            let span = s.map(|p| P { x: p.x, y: p.y });
            let geometry = if span[0] == span[1] && span[2] == span[3] {
                G::line(span[0], span[3])?
            } else {
                let spline = SplineGeometry {
                    closed: span[0] == span[3],
                    poles: span.to_vec(),
                    knots: vec![0., 1.],
                    spans: vec![span],
                };
                if crate::regions::cubic::self_intersects(&spline) {
                    return Err(CadError::input("A text curve folds back on itself."));
                }
                G::Spline(Box::new(spline))
            };
            Ok(ProfileSegment::new(label, geometry))
        })
        .collect()
}
