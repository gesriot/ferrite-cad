// SPDX-License-Identifier: MIT
//! Project the solved boundary in its own plane before sweeping.

use ferritecad_document::Helix;
use ferritecad_kernel::{HelixRequest, PlanarPoint, Profile, RevolveAxis, SegmentGeometry};
use ferritecad_types::{CadError, ObjectId, Result, Tolerance};

use crate::presentation::SketchPresentation;

pub(super) fn request(
    id: ObjectId,
    h: &Helix,
    profile: &Profile,
    drawing: &SketchPresentation,
    tolerance: Tolerance,
    state: &crate::RebuildResult,
) -> Result<HelixRequest> {
    let axis =
        crate::convert::sweep_axis(h.axis, drawing, Some((state, tolerance))).map_err(|error| {
            CadError::Context {
                kind: error.kind(),
                message: format!("Helix {id}: {error}").into(),
                source: Box::new(error),
            }
        })?;
    let (origin, dx, dy) = match axis {
        RevolveAxis::PlaneX => (PlanarPoint::ORIGIN, 1., 0.),
        RevolveAxis::PlaneY => (PlanarPoint::ORIGIN, 0., 1.),
        RevolveAxis::Line { start, end } => {
            let (x, y) = (end.x - start.x, end.y - start.y);
            let length = x.hypot(y);
            if length == 0. {
                return Err(CadError::input(format!("Helix {id} axis has no length")));
            }
            (start, x / length, y / length)
        }
        _ => return Err(CadError::unsupported("unknown Helix axis")),
    };
    let (low, high) = range(profile, origin, dx, dy)?;
    let (near, far) = range(profile, origin, dy, -dx)?;
    // Within the linear tolerance, a profile touches the axis or the next turn.
    let gap = tolerance.linear();
    if near <= gap && far >= -gap {
        return Err(CadError::input(format!(
            "Helix {id} profile touches or crosses the axis"
        )));
    }
    let pitch = h.pitch.value();
    if high - low >= pitch - gap {
        return Err(CadError::input(format!(
            "Helix {id} profile must span less than one pitch along the axis"
        )));
    }
    let along = low.midpoint(high);
    let radial = near.midpoint(far);
    let spine_start = PlanarPoint::new(
        origin.x + along * dx + radial * dy,
        origin.y + along * dy - radial * dx,
    )?;
    Ok(HelixRequest {
        profile: profile.clone(),
        axis,
        spine_start,
        pitch,
        turns: h.turns.value(),
        left_handed: h.left_handed,
        reversed: h.reversed,
    })
}

// Endpoints suffice for lines. Include a circular extremum only if its
// angle is on the actual arc, even for a clockwise traversal across zero.
fn range(profile: &Profile, origin: PlanarPoint, x: f64, y: f64) -> Result<(f64, f64)> {
    use std::f64::consts::{PI, TAU};
    let project = |p: PlanarPoint| (p.x - origin.x) * x + (p.y - origin.y) * y;
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    let mut include = |v: f64| {
        low = low.min(v);
        high = high.max(v);
    };
    for s in profile.segments() {
        match s.geometry {
            SegmentGeometry::Circle { center, radius } => {
                include(project(center) - radius);
                include(project(center) + radius);
            }
            SegmentGeometry::Line { start, end } => {
                include(project(start));
                include(project(end));
            }
            SegmentGeometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => {
                include(project(s.geometry.start()?));
                include(project(s.geometry.end()?));
                let from = start_angle.min(end_angle);
                let span = (end_angle - start_angle).abs();
                let angle = y.atan2(x);
                for (a, offset) in [(angle, radius), (angle + PI, -radius)] {
                    if (a - from).rem_euclid(TAU) <= span {
                        include(project(center) + offset);
                    }
                }
            }
            SegmentGeometry::Spline(_) => {
                return Err(CadError::unsupported(
                    "Helix does not yet support a spline profile",
                ));
            }
            _ => return Err(CadError::unsupported("unknown Helix segment")),
        }
    }
    Ok((low, high))
}
