// SPDX-License-Identifier: MIT
//! Enumerate only on explicit request. The ordinary pointer path does no mesh walk.
use super::*;
use ferritecad_viewport::{Camera, RenderSnapshot, SectionPlane, VERTEX_FLOATS, Visibility};

type V = [f64; 3];
fn sub(a: V, b: V) -> V {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: V, b: V) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}
fn cross(a: V, b: V) -> V {
    std::array::from_fn(|i| a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3])
}

struct Ray {
    origin: V,
    dir: V,
    pixel: [f64; 2],
    plane: Option<SectionPlane>,
}
impl Ray {
    fn depth(&self, p: V) -> Option<f64> {
        let t = dot(sub(p, self.origin), self.dir);
        (t >= 0. && self.plane.is_none_or(|plane| plane.distance(p) <= 0.)).then_some(t)
    }

    fn triangle(&self, [a, b, c]: [V; 3]) -> Option<f64> {
        let (u, v) = (sub(b, a), sub(c, a));
        let p = cross(self.dir, v);
        let det = dot(u, p);
        if det == 0. {
            return None;
        }
        let delta = sub(self.origin, a);
        let s = dot(delta, p) / det;
        let q = cross(delta, u);
        let r = dot(self.dir, q) / det;
        if s < 0. || r < 0. || s + r > 1. {
            return None;
        }
        let t = dot(v, q) / det;
        self.depth(std::array::from_fn(|i| self.origin[i] + t * self.dir[i]))
    }

    fn segment(&self, camera: &Camera, a: V, b: V, radius: f64) -> Option<f64> {
        let [a, b] = if let Some(plane) = self.plane {
            plane.segment(a, b)?
        } else {
            [a, b]
        };
        let [x, y] = camera.project_point(a)?;
        let [u, v] = camera.project_point(b)?;
        let (dx, dy) = (u - x, v - y);
        let [px, py] = self.pixel;
        let d = dx * dx + dy * dy;
        let f = if d > 0. {
            (((px - x) * dx + (py - y) * dy) / d).clamp(0., 1.)
        } else {
            0.
        };
        if (x + dx * f - px).hypot(y + dy * f - py) > radius {
            return None;
        }
        let f = if camera.projection_mode() == ferritecad_viewport::Projection::Perspective {
            let axis = sub(camera.target().map(f64::from), camera.eye().map(f64::from));
            let z0 = dot(axis, sub(a, self.origin));
            let z1 = dot(axis, sub(b, self.origin));
            f * z0 / ((1. - f) * z1 + f * z0)
        } else {
            f
        };
        self.depth(std::array::from_fn(|i| a[i] + f * (b[i] - a[i])))
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Candidate {
    pub sample: Sample,
    pub draw: usize,
    depth: f64,
}

pub(super) fn under(
    snapshot: &RenderSnapshot,
    visible: &Visibility,
    camera: &Camera,
    pixel: [f64; 2],
    scale: f64,
    filter: Filter,
    plane: Option<SectionPlane>,
) -> Vec<Candidate> {
    let Some((origin, dir)) = camera.pixel_ray(pixel) else {
        return Vec::new();
    };
    let ray = Ray {
        origin,
        dir,
        pixel,
        plane,
    };
    let mut list = Vec::new();
    for (draw, item) in snapshot.draws().iter().enumerate() {
        let index = item.mesh;
        if !visible.shows(index, snapshot) {
            continue;
        }
        let mesh = &snapshot.meshes()[index];
        let world = |vertex: u32| {
            let p = &mesh.vertices()[vertex as usize * VERTEX_FLOATS..];
            let t = &item.transform;
            std::array::from_fn(|i| {
                f64::from(t[i] * p[0] + t[4 + i] * p[1] + t[8 + i] * p[2] + t[12 + i])
            })
        };
        let body = Sample::body(item.pick);
        let mut push = |sample: Sample, depth: f64| {
            if filter.allows(sample.kind()) {
                list.push(Candidate {
                    sample,
                    draw,
                    depth,
                });
            }
        };
        let face = |v: u32| FacePickId::from_raw(mesh.faces_of_vertices()[v as usize], snapshot);
        if filter.allows(Filter::Faces) || filter.allows(Filter::Bodies) {
            let mut nearest = std::collections::BTreeMap::new();
            for tri in mesh.indices().as_chunks::<3>().0 {
                if let Some(depth) = ray.triangle(tri.map(world)) {
                    let raw = mesh.faces_of_vertices()[tri[0] as usize];
                    let best = nearest.entry(raw).or_insert(f64::INFINITY);
                    *best = best.min(depth);
                }
            }
            if let Some(&depth) = nearest.values().min_by(|a, b| a.total_cmp(b)) {
                push(body, depth);
            }
            for (raw, depth) in nearest {
                push(
                    Sample {
                        face: FacePickId::from_raw(raw, snapshot),
                        ..body
                    },
                    depth,
                );
            }
        }
        if filter.allows(Filter::Edges) {
            for (i, run) in mesh.edge_runs().enumerate() {
                if let Some((depth, support)) = run
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .filter_map(|&[a, b]| {
                        Some((
                            ray.segment(camera, world(a), world(b), 5. * scale)?,
                            face(a),
                        ))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    && let Some(edge) = snapshot.edge_of(index, i)
                {
                    push(
                        Sample {
                            edge,
                            face: support,
                            ..body
                        },
                        depth,
                    );
                }
            }
        }
        if filter.allows(Filter::Vertices) {
            for (i, run) in mesh.corner_runs().enumerate() {
                let Some(&v) = run.first() else { continue };
                let p = world(v);
                if let Some([x, y]) = camera.project_point(p)
                    && (x - pixel[0]).hypot(y - pixel[1]) <= 7. * scale
                    && let Some(depth) = ray.depth(p)
                    && let Some(vertex) = snapshot.vertex_of(index, i)
                {
                    push(
                        Sample {
                            vertex,
                            face: face(v),
                            ..body
                        },
                        depth,
                    );
                }
            }
        }
    }
    list.sort_by(|a, b| {
        a.depth
            .total_cmp(&b.depth)
            .then_with(|| a.sample.kind().cmp(&b.sample.kind()))
    });
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferritecad_kernel::{OperationContext, TessellationParams};

    fn plate() -> Option<(RenderSnapshot, Camera)> {
        if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
            return None;
        }
        let drawing = crate::curve_fixtures::Drawing::new(crate::curve_fixtures::rectangle(), true);
        let mut kernel = ferritecad_occt::OcctKernel::new().expect("OCCT");
        let s = ferritecad_scene::snapshot_of(
            &drawing.path,
            &mut kernel,
            |_, _| unreachable!(),
            &TessellationParams::default(),
            &OperationContext::default(),
        )
        .expect("scene")
        .snapshot;
        let mut camera = Camera::new();
        camera.resize(960, 720);
        camera.frame(s.bounds().expect("solid")).expect("camera");
        assert!(camera.look_along([0., 0., 1.], [0., 1., 0.]));
        Some((s, camera))
    }

    #[test]
    fn nearest_face_first_hidden_definitions_and_sectioned_surfaces_are_absent() {
        let Some((s, camera)) = plate() else { return };
        let mut visible = Visibility::new(&s);
        let pixel = camera.project_point([5., 4., 3.]).expect("centre");
        let hits = under(&s, &visible, &camera, pixel, 1., Filter::Faces, None);
        assert_eq!(hits.len(), 2);
        assert!(hits[0].depth < hits[1].depth);
        assert!((hits[1].depth - hits[0].depth - 3.).abs() < 1e-6);
        let back = under(
            &s,
            &visible,
            &camera,
            pixel,
            1.,
            Filter::Faces,
            Some(SectionPlane {
                normal: [0., 0., 1.],
                offset: 1.,
            }),
        );
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].sample.face, hits[1].sample.face);
        assert!(visible.hide(Marked::Definition(s.pick_of(0).expect("body")), &s));
        assert!(under(&s, &visible, &camera, pixel, 1., Filter::Any, None).is_empty());
    }

    #[test]
    fn each_filter_is_strict_at_a_shared_corner_and_in_the_face_interior() {
        let Some((s, camera)) = plate() else { return };
        let visible = Visibility::new(&s);
        let pixel = camera.project_point([0., 0., 3.]).expect("corner");
        let body = Sample::body(s.pick_of(0).expect("body"));
        for f in [Filter::Faces, Filter::Edges, Filter::Vertices] {
            assert_eq!(f.apply(body).kind(), Filter::Any);
            let hits = under(&s, &visible, &camera, pixel, 2., f, None);
            assert!(!hits.is_empty());
            assert!(
                hits.iter()
                    .all(|h| h.sample.kind() == f && !h.sample.accepts(body.mark()))
            );
        }
        let body_hits = under(
            &s,
            &visible,
            &camera,
            [480., 360.],
            1.,
            Filter::Bodies,
            None,
        );
        assert_eq!(body_hits.len(), 1);
        assert_eq!(body_hits[0].sample.mark(), body.mark());
    }
    #[test]
    fn hold_then_click_the_rear_face_and_reset_the_filter() {
        use crate::sketch_mode::tests::widgets::{clicks, rect};
        use egui::{Event, PointerButton, RawInput, pos2};
        let Some((s, camera)) = plate() else { return };
        let visible = Visibility::new(&s);
        let mut other = Other {
            filter: Filter::Faces,
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let frame = |state: &mut Other, time, events| {
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_max(pos2(0., 0.), pos2(960., 720.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    state.show(
                        ui.ctx(),
                        &camera,
                        PixelRect::sized(960, 720),
                        &s,
                        &visible,
                        None,
                    )
                },
            );
            out.textures_delta.clear();
            out
        };
        let pos = pos2(480., 360.);
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(&mut other, 0., vec![]);
        frame(
            &mut other,
            0.1,
            vec![Event::PointerMoved(pos), button(true)],
        );
        frame(&mut other, 0.4, vec![]);
        assert!(other.list.is_none());
        frame(&mut other, 0.7, vec![]);
        frame(&mut other, 0.8, vec![button(false)]);
        assert!(other.consume_release());
        let rear = other.list.as_ref().expect("held").entries[1].sample.face;
        let output = frame(&mut other, 0.9, vec![]);
        let at = rect(
            &output,
            &format!("Face {}  ·  Part 1", rear.to_raw()),
            false,
        )
        .center();
        frame(&mut other, 1., clicks(at));
        assert_eq!(other.pending(), Some(pos.to_vec2()));
        assert_eq!(other.take().expect("choice").0.face, rear);
        assert!(other.list.is_none());
        let output = frame(&mut other, 1.1, vec![]);
        frame(
            &mut other,
            1.2,
            clicks(rect(&output, "Reset", false).center()),
        );
        assert_eq!(other.filter, Filter::Any);
    }
}
