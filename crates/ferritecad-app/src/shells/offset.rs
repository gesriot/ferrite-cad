// SPDX-License-Identifier: MIT
//! Offset along the chosen face normal. Keep the screen tangent fixed between
//! press and release even when a newer preview arrives during a drag.
use super::{Editor, Settings};
use crate::sessions::preview::{Feedback, Request};
use egui::{Color32, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use ferritecad_ui::ViewportInput;
use ferritecad_viewport::{
    Camera, FacePickId, PixelRect, RenderSnapshot, VERTEX_FLOATS, Visibility,
};
use winit::event::{ElementState, MouseButton, WindowEvent};

#[derive(Debug, Clone, Copy)]
struct Arrow {
    head: Pos2,
    per_mm: Vec2,
    scale: f32,
}

#[derive(Debug)]
struct Drag {
    start: Pos2,
    arrow: Arrow,
    initial: f64,
    sampling: Option<Request>,
}

#[derive(Debug, Default)]
pub(super) struct Handle {
    arrow: Option<Arrow>,
    drag: Option<Drag>,
    anchor: Option<(FacePickId, [f64; 3], [f64; 3])>,
}

impl super::Form {
    fn offset(&self) -> Option<f64> {
        // A gesture must never silently replace a parameter or a formula.
        crate::quantity::number(&self.dimension, self.unit()).ok()
    }
}

// Use the largest visible-facing triangle, including on an inner cylinder.
// Its centroid lies on the drawn face even for a plane with a hole.
fn anchor(
    snapshot: &RenderSnapshot,
    face: FacePickId,
    camera: &Camera,
) -> Option<([f64; 3], [f64; 3])> {
    let index = snapshot.definition_of_face(face)?;
    let vertices = snapshot.meshes()[index].vertices();
    let t = &snapshot
        .draws()
        .iter()
        .find(|draw| draw.mesh == index)?
        .transform;
    let world = |i: u32| -> [f32; 3] {
        let v = &vertices[i as usize * VERTEX_FLOATS..];
        std::array::from_fn(|r| t[r] * v[0] + t[r + 4] * v[1] + t[r + 8] * v[2] + t[r + 12])
    };
    let mut best = None;
    let mut area = 0.;
    let eye = camera.eye();
    for tri in snapshot.indices_of_face(face)?.as_chunks::<3>().0 {
        let [a, b, c] = tri.map(world);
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

impl Editor {
    pub(crate) fn dragging(&self) -> bool {
        self.handle.drag.is_some()
    }

    // Hold each sample through the normal preview debounce and worker call.
    // Once it returns, sample the latest pointer position. On release the
    // exact current request takes precedence immediately.
    pub(crate) fn sample(&mut self, input: Request, feedback: &Feedback) -> Request {
        let Some(d) = &mut self.handle.drag else {
            return input;
        };
        if matches!(feedback, Feedback::Pending)
            && let Some(old) = &d.sampling
        {
            return old.clone();
        }
        d.sampling = Some(input.clone());
        input
    }

    pub(crate) fn pointer(
        &mut self,
        input: &mut ViewportInput,
        event: &WindowEvent,
        available: bool,
    ) -> bool {
        let Some(form) = self.form.as_mut() else {
            return false;
        };
        let h = &mut self.handle;
        match event {
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } if available && self.can_apply && !input.is_dragging() && h.drag.is_none() => {
                let (Some(arrow), Some((x, y)), Some(initial)) =
                    (h.arrow, input.pointer_position(), form.offset())
                else {
                    return false;
                };
                let start = pos2(x, y);
                if start.distance(arrow.head) > 12. * arrow.scale {
                    return false;
                }
                h.drag = Some(Drag {
                    start,
                    initial,
                    arrow,
                    sampling: None,
                });
                input.forget_pending();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let Some(d) = &h.drag else { return false };
                let (x, y) = (position.x as f32, position.y as f32);
                let delta = pos2(x, y) - d.start;
                let rate = d.arrow.per_mm;
                let mm = d.initial + f64::from(delta.dot(rate) / rate.length_sq());
                if mm.is_finite() {
                    let display = mm / form.unit().per_base_unit();
                    form.dimension = ((display * 1e6).round() / 1e6 + 0.).to_string();
                    form.refusal = None;
                }
                input.handle(crate::ViewportEvent::PointerMoved { x, y }, true);
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            }
            | WindowEvent::Focused(false)
                if h.drag.take().is_some() => {}
            _ => return false,
        }
        input.request_redraw();
        true
    }

    pub(crate) fn paint(
        &mut self,
        ctx: &egui::Context,
        camera: &Camera,
        region: PixelRect,
        snapshot: &RenderSnapshot,
        visibility: &Visibility,
    ) {
        self.handle.arrow = None;
        let Some(f) = &self.form else { return };
        if !matches!(f.settings, Settings::Move) {
            return;
        }
        let Some(mm) = f.offset() else { return };
        let Some(item) = f.faces.get(f.page).or_else(|| f.faces.last()) else {
            return;
        };
        let Some(face) = f.picker.face(item.reference.meaning) else {
            return;
        };
        let Some(index) = snapshot.definition_of_face(face) else {
            return;
        };
        if !visibility.shows(index, snapshot) {
            return;
        }
        if self.handle.anchor.is_none_or(|a| a.0 != face) {
            self.handle.anchor = anchor(snapshot, face, camera).map(|(p, n)| (face, p, n));
        }
        let Some((_, base, normal)) = self.handle.anchor else {
            return;
        };
        let origin = pos2(region.x() as f32, region.y() as f32);
        let scale = ctx.pixels_per_point();
        let clip = Rect::from_min_size(
            origin / scale,
            vec2(region.width() as f32, region.height() as f32) / scale,
        );
        let project = |d: f64| -> Option<Pos2> {
            let [x, y] = camera.project_point(std::array::from_fn(|i| base[i] + normal[i] * d))?;
            Some(origin + vec2(x as f32, y as f32))
        };
        let (Some(at), Some(next)) = (project(mm), project(mm + 1.)) else {
            return;
        };
        let per_mm = next - at;
        if per_mm.length_sq() < 1e-6 {
            return;
        }
        let head = at + per_mm.normalized() * (40. * scale);
        if !clip.contains(head / scale) {
            return;
        }
        let painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(clip);
        let ink = Color32::from_rgb(19, 31, 44);
        let gold = Color32::from_rgb(255, 195, 54);
        for stroke in [Stroke::new(5., ink), Stroke::new(2.5, gold)] {
            painter.arrow(at / scale, (head - at) / scale, stroke);
        }
        painter.circle(head / scale, 5., gold, Stroke::new(1.5, ink));
        self.handle.arrow = Some(Arrow {
            head,
            per_mm,
            scale,
        });
    }
}

#[cfg(test)]
impl Handle {
    pub(super) fn drag_line(&self) -> (Pos2, Vec2) {
        let arrow = self.arrow.expect("move handle");
        (arrow.head, arrow.per_mm)
    }
}
