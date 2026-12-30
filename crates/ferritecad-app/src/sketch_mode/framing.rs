// SPDX-License-Identifier: MIT
//! A one-shot starting view. Once the user navigates, the camera is theirs.
use super::{Camera, Draft, Editor, Point2, geometry};
use ferritecad_kernel::SketchPlane;
use ferritecad_ui::ViewportInput;

pub(super) const ZERO: Point2 = Point2 { x: 0., y: 0. };
type Bounds = ([f32; 3], [f32; 3]);

#[derive(Default, Debug)]
pub(super) struct Start {
    opened: bool,
    face: Option<Bounds>,
    camera: Option<Camera>,
    pub entered: bool,
}

impl Editor {
    pub(crate) fn needs_face_extent(&self) -> bool {
        !self.framing.opened
            && self.draft.as_ref().is_some_and(|d| {
                matches!(
                    d.planes[d.plane].addition,
                    Some(ferritecad_document::DatumPlane::Face { .. })
                )
            })
    }
    pub(crate) fn face_extent(&mut self, bounds: Option<Bounds>) {
        self.framing.face = bounds;
        if let Some(form) = &mut self.lettering
            && form.quick.is_some()
            && let Some(plane) = self.draft.as_ref().and_then(Draft::frame)
        {
            form.center_on(plane, bounds);
        }
    }
}

impl Start {
    pub fn update(&mut self, input: &mut ViewportInput, d: &Draft, look: bool) {
        let Some(plane) = d.frame() else { return };
        if !self.opened && look {
            self.opened = true;
            if d.state.curves.is_empty() {
                let o = plane.origin();
                let center = [o.x as f32, o.y as f32, o.z as f32];
                // Camera::frame fits the bounding sphere on the shorter axis.
                let bounds = self
                    .face
                    .unwrap_or_else(|| (center.map(|v| v - 26.), center.map(|v| v + 26.)));
                let _ = input.frame(bounds);
                self.camera = Some(*input.camera());
            }
            return;
        }
        let Some(mut original) = self.camera else {
            return;
        };
        original.resize(input.camera().width(), input.camera().height());
        if original != *input.camera() || look {
            self.camera = None;
            return;
        }
        if !self.entered || d.busy() {
            return;
        }
        self.entered = false;
        if d.state.curves.is_empty() {
            return;
        }
        self.camera = None;
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let mut outside = false;
        let (o, x, y) = (plane.origin(), plane.x_axis(), plane.y_axis());
        for p in d
            .state
            .curves
            .iter()
            .flat_map(|c| geometry::samples(&d.state, c))
        {
            let xyz = [
                o.x + x.x * p.x + y.x * p.y,
                o.y + x.y * p.x + y.y * p.y,
                o.z + x.z * p.x + y.z * p.y,
            ];
            for i in 0..3 {
                lo[i] = lo[i].min(xyz[i] as f32);
                hi[i] = hi[i].max(xyz[i] as f32);
            }
            let cam = input.camera();
            outside |= cam.project_point(xyz).is_none_or(|[u, v]| {
                u < 6.
                    || v < 6.
                    || u > f64::from(cam.width()) - 6.
                    || v > f64::from(cam.height()) - 6.
            });
        }
        if outside {
            let _ = input.frame((lo, hi));
        }
    }

    pub fn oriented(&mut self, camera: &Camera) {
        if self.camera.is_some() {
            self.camera = Some(*camera);
        }
    }
}

pub(super) fn axis(camera: &Camera, plane: SketchPlane, at: [f64; 2], p: Point2) -> Option<Point2> {
    let mut point = p;
    for target in [Point2 { x: 0., y: p.y }, Point2 { x: p.x, y: 0. }] {
        if let Some([x, y]) = geometry::screen(camera, plane, target)
            && (x - at[0]).hypot(y - at[1]) <= 5.
        {
            if target.x == 0. {
                point.x = 0.;
            }
            if target.y == 0. {
                point.y = 0.;
            }
        }
    }
    (point != p).then_some(point)
}

pub(super) fn axes(painter: &egui::Painter, project: impl Fn(Point2) -> Option<egui::Pos2>) {
    let Some(o) = project(ZERO) else { return };
    for (p, colour) in [
        (
            Point2 { x: 1., y: 0. },
            egui::Color32::from_rgb(233, 109, 102),
        ),
        (
            Point2 { x: 0., y: 1. },
            egui::Color32::from_rgb(94, 198, 142),
        ),
    ] {
        if let Some(q) = project(p) {
            let span = (q - o).normalized();
            let reach =
                painter.clip_rect().size().length() + o.distance(painter.clip_rect().center());
            painter.line_segment(
                [o - span * reach, o + span * reach],
                (1., colour.gamma_multiply(0.55)),
            );
            painter.line_segment([o - span * 10., o + span * 15.], (2., colour));
        }
    }
    painter.circle(
        o,
        3.8,
        egui::Color32::from_gray(25),
        (1.6, egui::Color32::WHITE),
    );
}
