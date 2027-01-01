// SPDX-License-Identifier: MIT
//! Projection, hit distances and exact snapping without window state.
use ferritecad_document::{Point2, SketchCurve, SketchGeometry};
use ferritecad_kernel::SketchPlane;
use ferritecad_types::StableEntityId;
use ferritecad_viewport::Camera;

pub(super) const PICK_PIXELS: f64 = 8.0;
pub(super) const SNAP_PIXELS: f64 = 10.0;
#[cfg(test)]
pub(super) const EDGE_ON: &str = "The view is edge-on to the sketch plane.";

pub(crate) fn point_on_plane(
    camera: &Camera,
    pixel: [f64; 2],
    plane: SketchPlane,
) -> Option<Point2> {
    let (eye, ray) = camera.pixel_ray(pixel)?;
    let origin = plane.origin();
    let normal = plane.normal();
    let n = [normal.x, normal.y, normal.z];
    let delta = [origin.x - eye[0], origin.y - eye[1], origin.z - eye[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
    let denominator = dot(ray, n);
    if denominator.abs() < 1e-8 {
        return None;
    }
    let t = dot(delta, n) / denominator;
    if t < 0.0 {
        return None;
    }
    let local = std::array::from_fn(|i| ray[i] * t - delta[i]);
    let x = plane.x_axis();
    let y = plane.y_axis();
    Point2::new(dot(local, [x.x, x.y, x.z]), dot(local, [y.x, y.y, y.z])).ok()
}

pub(crate) fn screen(camera: &Camera, plane: SketchPlane, point: Point2) -> Option<[f64; 2]> {
    let origin = plane.origin();
    let x = plane.x_axis();
    let y = plane.y_axis();
    camera.project_point([
        origin.x + x.x * point.x + y.x * point.y,
        origin.y + x.y * point.x + y.y * point.y,
        origin.z + x.z * point.x + y.z * point.y,
    ])
}

pub(super) fn projected_curve(
    camera: &Camera,
    plane: SketchPlane,
    state: &super::draft::State,
    curve: &SketchCurve,
) -> Vec<[f64; 2]> {
    samples(state, curve)
        .into_iter()
        .filter_map(|p| screen(camera, plane, p))
        .collect()
}

pub(super) fn samples(state: &super::draft::State, curve: &SketchCurve) -> Vec<Point2> {
    if let SketchGeometry::Text { at, text } = &curve.geometry {
        return text
            .strokes(curve.id, *at)
            .unwrap_or_default()
            .into_iter()
            .flatten()
            .collect();
    }
    if matches!(
        curve.geometry,
        SketchGeometry::Spline { .. } | SketchGeometry::Bezier { .. }
    ) {
        return curve
            .fit_spline(
                &state.curves,
                &state.constraints,
                ferritecad_types::Tolerance::DEFAULT_LINEAR,
            )
            .map(|fit| fit.polyline())
            .unwrap_or_default();
    }
    trace(&curve.geometry)
}

/// The same screen polyline is painted and measured for selection.
pub(crate) fn projected(
    camera: &Camera,
    plane: SketchPlane,
    geometry: &SketchGeometry,
) -> Vec<[f64; 2]> {
    trace(geometry)
        .into_iter()
        .filter_map(|p| screen(camera, plane, p))
        .collect()
}

pub(crate) fn trace(geometry: &SketchGeometry) -> Vec<Point2> {
    match geometry {
        SketchGeometry::Point { at } => vec![*at],
        SketchGeometry::Line { start, end } => vec![*start, *end],
        SketchGeometry::Ellipse { .. } => {
            let e = geometry.ellipse().expect("ellipse");
            let [a, b] = e.span();
            (0..=256)
                .map(|i| {
                    let p = e.point(a + (b - a) * f64::from(i) / 256.);
                    Point2 { x: p.x, y: p.y }
                })
                .collect()
        }
        SketchGeometry::Circle { center, radius } => {
            arc(*center, *radius, 0.0, std::f64::consts::TAU)
        }
        SketchGeometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => arc(*center, *radius, *start_angle, *end_angle),
        _ => Vec::new(),
    }
}

fn arc(center: Point2, radius: f64, start: f64, end: f64) -> Vec<Point2> {
    let count = ((end - start).abs() / std::f64::consts::TAU * 256.0)
        .ceil()
        .clamp(1.0, 256.0) as usize;
    (0..=count)
        .map(|i| {
            polar(
                center,
                radius,
                start + (end - start) * i as f64 / count as f64,
            )
        })
        .collect()
}

pub(super) fn polar(center: Point2, radius: f64, angle: f64) -> Point2 {
    Point2 {
        x: center.x + radius * angle.cos(),
        y: center.y + radius * angle.sin(),
    }
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub(crate) fn curve_distance(points: &[[f64; 2]], at: [f64; 2]) -> f64 {
    if let [point] = points {
        return distance(*point, at);
    }
    points
        .windows(2)
        .map(|pair| {
            let [a, b] = [pair[0], pair[1]];
            let d = [b[0] - a[0], b[1] - a[1]];
            let length = d[0] * d[0] + d[1] * d[1];
            let t = if length == 0.0 {
                0.0
            } else {
                (((at[0] - a[0]) * d[0] + (at[1] - a[1]) * d[1]) / length).clamp(0.0, 1.0)
            };
            distance(at, [a[0] + t * d[0], a[1] + t * d[1]])
        })
        .fold(f64::INFINITY, f64::min)
}

pub(super) fn pick(
    state: &super::draft::State,
    camera: &Camera,
    plane: SketchPlane,
    at: [f64; 2],
) -> Option<StableEntityId> {
    state
        .curves
        .iter()
        .map(|c| {
            let distance = if let SketchGeometry::Text { at: anchor, text } = &c.geometry {
                text.strokes(c.id, *anchor)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|stroke| {
                        curve_distance(
                            &stroke
                                .into_iter()
                                .filter_map(|p| screen(camera, plane, p))
                                .collect::<Vec<_>>(),
                            at,
                        )
                    })
                    .fold(f64::INFINITY, f64::min)
            } else {
                curve_distance(&projected_curve(camera, plane, state, c), at)
            };
            (c.id, distance)
        })
        .filter(|(_, d)| *d <= PICK_PIXELS)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

/// The one catalogue of exact sketch-coordinate snap targets, in curve order.
pub(super) fn targets(curves: &[SketchCurve]) -> impl Iterator<Item = Point2> + '_ {
    targets_except(curves, &[])
}

/// The same catalogue without the named points, which a drag carries along.
pub(super) fn targets_except<'a>(
    curves: &'a [SketchCurve],
    exclude: &'a [ferritecad_document::SketchPointRef],
) -> impl Iterator<Item = Point2> + 'a {
    curves.iter().flat_map(move |curve| {
        super::rules::handles(curve)
            .into_iter()
            .filter(|(handle, _)| !exclude.contains(handle))
            .map(|(_, at)| at)
    })
}

pub(super) fn snap(
    targets: impl Iterator<Item = Point2>,
    camera: &Camera,
    plane: SketchPlane,
    at: [f64; 2],
) -> Option<Point2> {
    targets
        .filter_map(|point| Some((point, distance(screen(camera, plane, point)?, at))))
        .filter(|(_, d)| *d <= SNAP_PIXELS)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(point, _)| point)
}

/// Select what is painted. Among coincident handles, Shift can reach the other curve's end.
pub(super) fn selection(
    state: &super::draft::State,
    camera: &Camera,
    plane: SketchPlane,
    at: [f64; 2],
    extend: bool,
    labels: &[(StableEntityId, [[f64; 2]; 2])],
) -> Option<super::Selection> {
    use super::Selection;
    if let Some((id, _)) = labels
        .iter()
        .rev()
        .find(|(_, [a, b])| a[0] <= at[0] && at[0] <= b[0] && a[1] <= at[1] && at[1] <= b[1])
    {
        return Some(Selection::Constraint(*id));
    }
    let mut points: Vec<_> = state
        .curves
        .iter()
        .flat_map(super::rules::handles)
        .filter_map(|(p, pos)| {
            let d = distance(screen(camera, plane, pos)?, at);
            (d <= PICK_PIXELS).then_some((p, d))
        })
        .collect();
    points.sort_by(|a, b| a.1.total_cmp(&b.1));
    if let Some(&(first, d)) = points.first() {
        let choice = points
            .iter()
            // Evaluating an arc end with sin/cos can move a shared point by a
            // fraction of a pixel even when both ends solve to the same place.
            .take_while(|(_, dist)| *dist - d < 0.01)
            .find(|(p, _)| extend && !state.selected.contains(&Selection::Point(*p)))
            .map_or(first, |(p, _)| *p);
        return Some(Selection::Point(choice));
    }
    pick(state, camera, plane, at).map(Selection::Curve)
}
