// SPDX-License-Identifier: MIT
//! Exact face planes set the stored coordinates. The accepted triangulation
//! bounds the usable part of each plane, including holes and disconnected spans.
use super::*;
use ferritecad_kernel::SketchPlane;
use ferritecad_viewport::{FacePickId, RenderSnapshot};
use std::{collections::BTreeMap, sync::Arc};

pub(super) type Point = [f64; 3];
type Triangle = [Point; 3];
const EPS: f64 = 1e-5;

pub(super) fn dot(a: Point, b: Point) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

pub(super) fn shift(p: Point, v: Point, distance: f64) -> Point {
    std::array::from_fn(|i| p[i] + v[i] * distance)
}

fn cross(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        a[j] * b[k] - a[k] * b[j]
    })
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Plane {
    pub normal: Point,
    pub x: Point,
    pub y: Point,
    offset: f64,
}

impl Plane {
    fn new(plane: SketchPlane) -> Self {
        let n = plane.normal();
        let normal = [n.x, n.y, n.z];
        let p = plane.origin();
        // ADR 0063 switches to Y sooner than the ordinary sketch frame.
        let axis = if n.x.abs() < 0.99 {
            [1., 0., 0.]
        } else {
            [0., 1., 0.]
        };
        let y = cross(normal, axis);
        let y = y.map(|v| v / dot(y, y).sqrt());
        Self {
            normal,
            x: cross(y, normal),
            y,
            offset: dot(normal, [p.x, p.y, p.z]),
        }
    }

    pub fn at(self, x: f64, y: f64) -> Point {
        shift(
            shift(self.normal.map(|v| v * self.offset), self.x, x),
            self.y,
            y,
        )
    }

    fn hit(self, (p, v): edge_selection::Ray) -> Option<Point> {
        let denominator = dot(v, self.normal);
        (denominator.abs() > 1e-10)
            .then(|| shift(p, v, (self.offset - dot(p, self.normal)) / denominator))
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Face {
    id: FacePickId,
    body: ObjectId,
    pub plane: Plane,
}

#[derive(Debug)]
pub(super) struct Stock {
    picture: Arc<RenderSnapshot>,
    pub faces: BTreeMap<ReferenceMeaning, Face>,
}

impl Editor {
    pub(crate) fn bind_stock<P>(
        &mut self,
        scene: &crate::LiveScene<P>,
        snapshot: &Arc<RenderSnapshot>,
    ) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        if !matches!(
            form.settings,
            Settings::Snap(_) | Settings::Grid(_) | Settings::Joint(_) | Settings::Lip(_)
        ) || Some(form.version) != scene.edit_source.as_ref().map(|s| s.version)
            || form
                .stock
                .as_ref()
                .is_some_and(|s| Arc::ptr_eq(&s.picture, snapshot))
        {
            return;
        }
        if form.picker.named_faces().next().is_none() {
            return;
        }
        let faces = form
            .picker
            .named_faces()
            .filter_map(|(key, id)| {
                let i = snapshot.definition_of_face(id)?;
                let ferritecad_scene::SceneItem::Body(body) = scene.catalogue.get(i)?.item else {
                    return None;
                };
                let ferritecad_scene::Selection::Face(face) = ferritecad_scene::Selection::at(
                    snapshot.pick_of(i)?,
                    id,
                    ferritecad_viewport::EdgePickId::NOTHING,
                    ferritecad_viewport::VertexPickId::NOTHING,
                    snapshot,
                    &scene.faces,
                    &scene.edges,
                    &scene.vertices,
                ) else {
                    return None;
                };
                Some((
                    key,
                    Face {
                        id,
                        body,
                        plane: Plane::new(face.sketch_plane()?),
                    },
                ))
            })
            .collect();
        form.stock = Some(Stock {
            picture: snapshot.clone(),
            faces,
        });
        // Include a preselected face's mate on the first bound frame. Adding
        // its row a frame later would shift the controls under the pointer.
        form.fit();
    }
}

impl Stock {
    fn triangles(&self, face: Face) -> Vec<Triangle> {
        let s = &self.picture;
        let Some(world) = s
            .definition_of_face(face.id)
            .and_then(|i| crate::size_handles::vertices(s, i))
        else {
            return vec![];
        };
        s.indices_of_face(face.id)
            .unwrap_or_default()
            .as_chunks::<3>()
            .0
            .iter()
            .map(|tri| tri.map(|i| world(i).map(f64::from)))
            .collect()
    }

    // A second parallel wall beyond the first exit must not inflate thickness.
    pub fn thickness(&self, face: Face, point: Point) -> Option<f64> {
        let p = face.plane;
        self.faces
            .values()
            .filter(|other| {
                other.body == face.body && dot(p.normal, other.plane.normal) < -1. + 1e-12
            })
            .filter_map(|&other| {
                let depth = p.offset + other.plane.offset;
                (depth > EPS
                    && section(&self.triangles(other), p.x, p.y, dot(point, p.y))
                        .iter()
                        .any(|[a, b]| *a - EPS <= dot(point, p.x) && dot(point, p.x) <= b + EPS))
                .then_some(depth)
            })
            .min_by(f64::total_cmp)
    }

    pub fn spans(&self, face: Face) -> [f64; 2] {
        let points = self.triangles(face);
        [face.plane.x, face.plane.y].map(|axis| {
            let [lo, hi] = extent(&points, axis);
            hi - lo
        })
    }

    pub fn centre(&self, face: Face) -> Point {
        let points = self.triangles(face);
        let [x, y] = [face.plane.x, face.plane.y].map(|axis| {
            let [lo, hi] = extent(&points, axis);
            (hi + lo) / 2.
        });
        face.plane.at(x, y)
    }

    pub fn band_width(&self, face: Face) -> Option<f64> {
        let s = &self.picture;
        let i = s.definition_of_face(face.id)?;
        let mesh = &s.meshes()[i];
        let world = crate::size_handles::vertices(s, i)?;
        let perimeter: f64 = mesh
            .line_indices()
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|pair| mesh.faces_of_vertices()[pair[0] as usize] == face.id.to_raw())
            .map(|pair| {
                let [a, b] = pair.map(|j| world(j).map(f64::from));
                let d = shift(a, b, -1.);
                dot(d, d).sqrt()
            })
            .sum();
        let area: f64 = self
            .triangles(face)
            .iter()
            .map(|&[a, b, c]| {
                dot(cross(shift(b, a, -1.), shift(c, a, -1.)), face.plane.normal).abs() / 2.
            })
            .sum();
        (perimeter > EPS && area > EPS).then_some(2. * area / perimeter)
    }

    pub fn mate(&self, face: Face, joint: bool) -> Option<(ObjectId, PickedEntity)> {
        let p = face.plane;
        let source = self.triangles(face);
        let mut choices = self.faces.iter().filter(|(_, other)| {
            if other.body == face.body
                || dot(p.normal, other.plane.normal) > -1. + 1e-12
                || (p.offset + other.plane.offset).abs() > 1e-7
            {
                return false;
            }
            let target = self.triangles(**other);
            [p.x, p.y].into_iter().all(|axis| {
                let [a, b] = extent(&source, axis);
                let [c, d] = extent(&target, axis);
                if joint {
                    (a - c).abs() < EPS && (b - d).abs() < EPS
                } else {
                    c <= a + EPS && d >= b - EPS
                }
            })
        });
        let (&name, other) = choices.next()?;
        if choices.next().is_some() {
            return None;
        }
        Some((
            other.body,
            PickedEntity {
                reference: EntityReference::new(name),
                description: String::new(),
            },
        ))
    }
}

fn extent(tris: &[Triangle], axis: Point) -> [f64; 2] {
    tris.iter()
        .flatten()
        .map(|&p| dot(p, axis))
        .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], x| {
            [lo.min(x), hi.max(x)]
        })
}

// Union intervals cut through individual triangles. A bounding box would
// connect opposite sides of a slot or bridge the bore of an annulus.
fn section(tris: &[Triangle], along: Point, across: Point, offset: f64) -> Vec<[f64; 2]> {
    let mut cuts = Vec::new();
    for tri in tris {
        let points = tri.map(|v| (dot(v, along), dot(v, across) - offset));
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for i in 0..3 {
            let (a, u) = points[i];
            let (b, v) = points[(i + 1) % 3];
            let x = if u.abs() <= EPS {
                a
            } else if u * v < 0. {
                a + (b - a) * u / (u - v)
            } else {
                continue;
            };
            lo = lo.min(x);
            hi = hi.max(x);
        }
        if hi > lo {
            cuts.push([lo, hi]);
        }
    }
    cuts.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]));
    let mut spans: Vec<[f64; 2]> = Vec::new();
    for [lo, hi] in cuts {
        if let Some(last) = spans.last_mut()
            && lo <= last[1] + EPS
        {
            last[1] = last[1].max(hi);
        } else {
            spans.push([lo, hi]);
        }
    }
    spans
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Seat {
    pub base: Plane,
    pub row: Point,
    pub point: Point,
    pub angle: f64,
    pub scale: f64,
    pub height: f64,
    pub span: [f64; 2],
}

const MISS: ferritecad_ui::Text = crate::language::text!(
    "The faces do not meet along a usable edge. Pick a wall touching the base and rising above it."
);

impl Stock {
    pub fn seat(
        &self,
        base: Face,
        wall: Face,
        ray: Option<edge_selection::Ray>,
    ) -> std::result::Result<Seat, ferritecad_ui::Text> {
        let (b, w) = (base.plane, wall.plane);
        if dot(b.normal, w.normal).abs() > 1e-8 {
            return Err(crate::language::text!(
                "Pick a flat wall perpendicular to the mounting face (90°)."
            ));
        }
        let into = w.normal.map(|x| -x);
        let row = cross(b.normal, into);
        let along = ray
            .and_then(|r| w.hit(r))
            .map_or_else(|| dot(self.centre(wall), row), |p| dot(p, row));
        let foot = self.triangles(base);
        let side = self.triangles(wall);
        let bases = section(&foot, row, w.normal, w.offset);
        let walls = section(&side, row, b.normal, b.offset);
        let span = bases
            .iter()
            .flat_map(|&[a, b]| walls.iter().map(move |&[c, d]| [a.max(c), b.min(d)]))
            .filter(|[a, b]| b - a > EPS)
            .min_by(|[a, b], [c, d]| {
                (along - along.clamp(*a, *b))
                    .abs()
                    .total_cmp(&(along - along.clamp(*c, *d)).abs())
            })
            .ok_or(MISS)?;
        let width = span[1] - span[0];
        let sample = along.clamp(span[0] + width * 0.05, span[1] - width * 0.05);
        let room = |tris: &[Triangle], axis, zero| {
            section(tris, axis, row, sample)
                .into_iter()
                .find(|[a, b]| *a <= zero + EPS && *b > zero + EPS)
                .map(|[_, b]| b - zero)
                .ok_or(MISS)
        };
        let height = room(&side, b.normal, b.offset)?;
        let support = room(&foot, w.normal, w.offset)?;
        let origin = shift(b.normal.map(|v| v * b.offset), w.normal, w.offset);
        let centre = shift(shift(origin, row, sample), b.normal, height * 0.6);
        let thickness = self.thickness(wall, centre).unwrap_or(height * 0.15);
        // At this scale the tooth, two clearances and both styles fit.
        // L >= 10s, t = 1.5s, delta = 0.8s gives 1.8% or less (ADR 0063).
        let scale = (thickness / 3.)
            .min(height / 15.)
            .min(width / 7.)
            .min(support / 3.);
        let position = along.clamp(span[0], span[1]);
        Ok(Seat {
            base: b,
            row,
            point: shift(origin, row, position),
            angle: dot(into, b.y).atan2(dot(into, b.x)),
            scale,
            height,
            span,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferritecad_types::{Point3, Vec3};

    #[test]
    fn the_seam_stops_at_a_cutout_even_on_a_triangle_edge() {
        let strip = |a, b| {
            let corners = [[a, 0., 0.], [b, 0., 0.], [b, 4., 0.], [a, 4., 0.]];
            [
                [corners[0], corners[1], corners[2]],
                [corners[0], corners[2], corners[3]],
            ]
        };
        let triangles = [strip(-9., -3.), strip(2., 8.)].concat();
        for depth in [0., 1., 4.] {
            assert_eq!(
                section(&triangles, [1., 0., 0.], [0., 1., 0.], depth),
                [[-9., -3.], [2., 8.]]
            );
        }
        assert!(section(&triangles, [1., 0., 0.], [0., 1., 0.], 5.).is_empty());
    }

    #[test]
    fn near_x_uses_the_print_frame_and_intersects_an_oblique_click() -> Result<()> {
        let n = Vec3::new(1., 0., 0.1)?.normalized()?;
        let plane = Plane::new(SketchPlane::new(Point3::new(10., 0., 1.)?, Vec3::X, n)?);
        assert!((plane.x[1] - 1.).abs() < 1e-12);
        let p = plane.at(-5., 3.);
        let ray = [-1., 0.2, 0.4];
        let hit = plane.hit((shift(p, ray, -20.), ray)).expect("non-parallel");
        assert!((dot(hit, plane.x) + 5.).abs() < 1e-10);
        assert!((dot(hit, plane.y) - 3.).abs() < 1e-10);
        Ok(())
    }
}
