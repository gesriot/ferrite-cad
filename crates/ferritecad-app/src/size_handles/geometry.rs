// SPDX-License-Identifier: MIT
//! Locate dimensions on the accepted input, even while the preview is stale.
use super::Anchor;
use crate::workspace::Scene;
use ferritecad_document::SketchGeometry;
use ferritecad_viewport::{Camera, FacePickId, RenderSnapshot, VERTEX_FLOATS, Visibility};

type Point = [f64; 3];

pub(super) fn shifted(p: Point, v: Point, d: f64) -> Point {
    std::array::from_fn(|i| p[i] + d * v[i])
}

pub(super) fn middle((lo, hi): ([f32; 3], [f32; 3])) -> Point {
    std::array::from_fn(|i| f64::from(lo[i] + hi[i]) * 0.5)
}

pub(crate) fn vertices(
    snapshot: &RenderSnapshot,
    index: usize,
) -> Option<impl Fn(u32) -> [f32; 3] + '_> {
    let t = &snapshot
        .draws()
        .iter()
        .find(|draw| draw.mesh == index)?
        .transform;
    let points = snapshot.meshes()[index].vertices();
    Some(move |i: u32| {
        let v = &points[i as usize * VERTEX_FLOATS..];
        std::array::from_fn(|r| t[r] * v[0] + t[r + 4] * v[1] + t[r + 8] * v[2] + t[r + 12])
    })
}

// Use the largest visible-facing triangle, including on an inner cylinder.
// Its centroid lies on the drawn face even for a plane with a hole.
fn face_anchor(
    snapshot: &RenderSnapshot,
    face: FacePickId,
    camera: &Camera,
) -> Option<([f64; 3], [f64; 3])> {
    let index = snapshot.definition_of_face(face)?;
    let world = vertices(snapshot, index)?;
    let mut best = None;
    let mut area = 0.;
    let eye = camera.eye();
    for tri in snapshot.indices_of_face(face)?.as_chunks::<3>().0 {
        let [a, b, c] = tri.map(&world);
        let cross: [f32; 3] = std::array::from_fn(|i| {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            (b[j] - a[j]) * (c[k] - a[k]) - (b[k] - a[k]) * (c[j] - a[j])
        });
        let dot = |other: [f32; 3]| cross.iter().zip(other).map(|(x, y)| x * y).sum::<f32>();
        let len = dot(cross).sqrt();
        let score = dot(std::array::from_fn(|i| eye[i] - a[i])).max(len * 0.001);
        if score > area && len > 0. {
            area = score;
            let position = std::array::from_fn(|i| f64::from(a[i] + b[i] + c[i]) / 3.);
            best = Some((position, cross.map(|x| f64::from(x / len))));
        }
    }
    best
}

pub(super) fn body_index(scene: &Scene<'_>, body: ferritecad_types::ObjectId) -> Option<usize> {
    let name = body.to_string();
    scene.definitions.iter().position(
        |row| matches!(row, ferritecad_ui::Selected::Body { object, .. } if *object == name),
    )
}

impl Anchor {
    pub(super) fn line(
        self,
        camera: &Camera,
        snapshot: &RenderSnapshot,
        visible: &Visibility,
        scene: &Scene<'_>,
        cached: &mut Option<(FacePickId, Point, Point)>,
    ) -> Option<(Point, Point)> {
        use Anchor::*;
        let drawing = |id| scene.sketches?.presentation(scene.edit_source?, id);
        let visible = |i| visible.shows(i, snapshot);
        match self {
            Move(..) | Snap(_) | Pipe(_) | LocalBend(_) | Station(..) => None,
            Face(face, _) | Offset(face) => {
                let sign = if let Face(_, s) = self { s } else { 1. };
                visible(snapshot.definition_of_face(face)?).then_some(())?;
                if cached.is_none_or(|(id, ..)| id != face) {
                    *cached = face_anchor(snapshot, face, camera).map(|(p, n)| (face, p, n));
                }
                let (_, p, n) = (*cached)?;
                Some((p, n.map(|x| sign * x)))
            }
            Body(body, sign) => {
                let i = body_index(scene, body)?;
                visible(i).then_some(())?;
                let (lo, hi) = snapshot.bounds_of(snapshot.pick_of(i)?)?;
                let mut p = middle((lo, hi));
                p[0] = f64::from(hi[0]);
                Some((p, [sign, 0., 0.]))
            }
            Edge(edge) => {
                let i = snapshot.definition_of_edge(edge)?;
                visible(i).then_some(())?;
                let segments = snapshot.segments_of_edge(edge)?.as_chunks::<2>().0;
                let [a, b] = segments
                    .get(segments.len() / 2)?
                    .map(vertices(snapshot, i)?);
                let tangent: [f32; 3] = std::array::from_fn(|j| b[j] - a[j]);
                let eye = camera.eye();
                let n: Point = std::array::from_fn(|j| {
                    let (u, v) = ((j + 1) % 3, (j + 2) % 3);
                    f64::from(tangent[u] * (eye[v] - a[v]) - tangent[v] * (eye[u] - a[u]))
                });
                let length = n.iter().map(|x| x * x).sum::<f64>().sqrt();
                let direction = if length > 1e-8 {
                    n.map(|x| x / length)
                } else {
                    camera.up().map(f64::from)
                };
                Some((middle((a, b)), direction))
            }
            Extrude(id, ..) | Axial(id, _) | Rib(id, _) | Diameter(id) => {
                let sketch = drawing(id)?;
                let plane = sketch.plane();
                let sign = match self {
                    Extrude(_, _, true) => -1.,
                    Axial(_, d) | Rib(_, d) => d,
                    _ => 1.,
                };
                let normal = plane.normal();
                let direction = if matches!(self, Diameter(_)) {
                    // A change in the diameter moves the rim by half as much.
                    let x = plane.x_axis();
                    let y = plane.y_axis();
                    let eye = camera.eye();
                    let target = camera.target();
                    let depth = |v: Point| {
                        (0..3)
                            .map(|i| v[i] * f64::from(eye[i] - target[i]))
                            .sum::<f64>()
                            .abs()
                    };
                    let a = [x.x, x.y, x.z];
                    let b = [y.x, y.y, y.z];
                    // Face-on, the axial ruler is vertical. Keep the
                    // diameter handle on the horizontal screen axis.
                    let up = camera.up().map(f64::from);
                    let vertical = |v: Point| (0..3).map(|i| v[i] * up[i]).sum::<f64>().abs();
                    let radial =
                        if depth(a).max(depth(b)) < 0.08 * depth([normal.x, normal.y, normal.z]) {
                            if vertical(a) < vertical(b) { a } else { b }
                        } else if depth(a) < depth(b) {
                            a
                        } else {
                            b
                        };
                    radial.map(|x| x * 0.5)
                } else {
                    [normal.x, normal.y, normal.z].map(|x| x * sign)
                };
                let mut sum = [0., 0.];
                let mut count = 0.;
                for c in sketch.curves().iter().filter(|c| !c.is_construction()) {
                    if let Extrude(_, Some(region), _) = self
                        && c.id() != region
                    {
                        continue;
                    }
                    let p = match c.geometry() {
                        SketchGeometry::Point { at } if matches!(self, Diameter(_) | Axial(..)) => {
                            [at.x, at.y]
                        }
                        _ if matches!(self, Diameter(_) | Axial(..)) => continue,
                        SketchGeometry::Point { .. } => continue,
                        SketchGeometry::Line { start, end } => {
                            [(start.x + end.x) * 0.5, (start.y + end.y) * 0.5]
                        }
                        SketchGeometry::Circle { center, .. }
                        | SketchGeometry::Arc { center, .. } => [center.x, center.y],
                        SketchGeometry::Spline { points, .. } => {
                            let p = points.get(points.len() / 2)?.at;
                            [p.x, p.y]
                        }
                        _ => continue,
                    };

                    sum[0] += p[0];
                    sum[1] += p[1];
                    count += 1.;
                    if !matches!(self, Extrude(..)) {
                        break;
                    }
                }
                if count == 0. {
                    return None;
                }
                let p = plane
                    .to_model(
                        ferritecad_kernel::PlanarPoint::new(sum[0] / count, sum[1] / count).ok()?,
                    )
                    .ok()?;
                Some(([p.x, p.y, p.z], direction))
            }
        }
    }
}
