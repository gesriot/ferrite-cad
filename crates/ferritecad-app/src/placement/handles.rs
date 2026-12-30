// SPDX-License-Identifier: MIT
//! Project a model unit at the centre of the exact result. During a drag the
//! same picture stays resident and only its translation column changes.
use super::*;
use crate::sessions::preview::{Feedback, Request};
use egui::{Color32, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use ferritecad_scene::{CatalogueEntry, SceneItem};
use ferritecad_ui::ViewportInput;
use ferritecad_viewport::{Camera, PixelRect, RenderSnapshot, Visibility};
use std::sync::Arc;
use winit::event::{ElementState, MouseButton, WindowEvent};

#[derive(Debug, Default)]
pub(super) struct Handles {
    index: Option<usize>,
    arrows: Vec<Arrow>,
    ready: Option<Arc<Request>>,
    drag: Option<Drag>,
}

#[derive(Debug, Clone, Copy)]
struct Arrow {
    axis: usize,
    head: Pos2,
    per_mm: Vec2,
    scale: f32,
}

#[derive(Debug)]
struct Drag {
    arrow: Arrow,
    start: Pos2,
    initial: f64,
    offset: f32,
    held: bool,
    input: Arc<Request>,
}

impl Handles {
    pub(super) fn frozen(&self) -> Option<&Request> {
        self.drag
            .as_ref()
            .filter(|d| d.held)
            .map(|d| d.input.as_ref())
    }
}

impl Editor {
    pub(crate) fn frozen(&self) -> Option<&Request> {
        self.handles.frozen()
    }
    pub(crate) fn dragging(&self) -> bool {
        self.handles.frozen().is_some()
    }

    pub(crate) fn bind(&mut self, preview: Option<&[CatalogueEntry]>, feedback: &Feedback) {
        let Some(f) = &self.form else { return };
        let h = &mut self.handles;
        h.ready = match feedback {
            Feedback::Ready(input) => Some(input.clone()),
            _ => None,
        };
        if let Some(entries) = preview {
            h.index = entries
                .iter()
                .position(|e| matches!(e.item,SceneItem::Body(id) if id==f.body));
        }
        if h.drag.as_ref().is_some_and(|d| {
            !d.held && !matches!(feedback, Feedback::Pending) && h.ready.as_ref() != Some(&d.input)
        }) {
            h.drag = None;
        }
    }

    pub(crate) fn pointer(
        &mut self,
        input: &mut ViewportInput,
        event: &WindowEvent,
        available: bool,
    ) -> bool {
        let Some(f) = &mut self.form else {
            return false;
        };
        let h = &mut self.handles;
        match event {
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } if available && self.can_apply && h.drag.is_none() => {
                let Some((x, y)) = input.pointer_position() else {
                    return false;
                };
                let start = pos2(x, y);
                let Some(arrow) = h
                    .arrows
                    .iter()
                    .copied()
                    .find(|a| start.distance(a.head) <= 12. * a.scale)
                else {
                    return false;
                };
                let Some(anchor) = h.ready.clone() else {
                    return false;
                };
                let Ok(initial) =
                    crate::quantity::number(&f.xyz[arrow.axis], f.units.length_unit())
                        .map(|x| x / f.units.length_unit().per_base_unit())
                else {
                    return false;
                };
                h.drag = Some(Drag {
                    arrow,
                    start,
                    initial,
                    offset: 0.,
                    held: true,
                    input: anchor,
                });
                input.forget_pending();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let Some(d) = h.drag.as_mut().filter(|d| d.held) else {
                    return false;
                };
                let delta = pos2(position.x as f32, position.y as f32) - d.start;
                let rate = d.arrow.per_mm;
                let mm = delta.dot(rate) / rate.length_sq();
                if mm.is_finite() {
                    let unit = f.units.length_unit().per_base_unit();
                    let value = (d.initial + f64::from(mm) / unit) * 1e6;
                    // Adding zero turns a rounded -0 into 0 in the field.
                    let number = (value.round() + 0.) / 1e6;
                    f.xyz[d.arrow.axis] = number.to_string();
                    d.offset = ((number - d.initial) * unit) as f32;
                }
                input.handle(
                    crate::ViewportEvent::PointerMoved {
                        x: position.x as f32,
                        y: position.y as f32,
                    },
                    true,
                );
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            }
            | WindowEvent::Focused(false) => {
                let Some(d) = h.drag.as_mut().filter(|d| d.held) else {
                    return false;
                };
                d.held = false;
                if d.offset == 0. {
                    h.drag = None;
                }
            }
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
        visible: &Visibility,
        request: Option<&Request>,
    ) -> Option<(usize, [f32; 3])> {
        let f = self.form.as_ref()?;
        let h = &mut self.handles;
        h.arrows.clear();
        if f.method != Method::Translate || request.is_none() || self.blocked.is_some() {
            h.drag = None;
            return None;
        }
        if h.drag.is_none() && h.ready.as_deref() != request {
            return None;
        }
        let index = h.index?;
        if !visible.shows(index, snapshot) {
            return None;
        }
        let (lo, hi) = snapshot.bounds_of(snapshot.pick_of(index)?)?;
        let mut shift = [0.; 3];
        if let Some(d) = &h.drag {
            shift[d.arrow.axis] = d.offset;
        }
        let center = std::array::from_fn(|i| f64::from((lo[i] + hi[i]) * 0.5 + shift[i]));
        let origin = pos2(region.x() as f32, region.y() as f32);
        let project = |p| {
            let [x, y] = camera.project_point(p)?;
            Some(origin + vec2(x as f32, y as f32))
        };
        let scale = ctx.pixels_per_point();
        let clip = Rect::from_min_size(
            origin / scale,
            vec2(region.width() as f32, region.height() as f32) / scale,
        );
        let painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(clip);
        if let Some(at) = project(center) {
            let ink = Color32::from_rgb(22, 33, 48);
            for (axis, (letter, colour)) in [
                ("X", Color32::from_rgb(255, 111, 92)),
                ("Y", Color32::from_rgb(132, 232, 122)),
                ("Z", Color32::from_rgb(95, 190, 255)),
            ]
            .into_iter()
            .enumerate()
            {
                let mut p = center;
                p[axis] += 1.;
                let Some(end) = project(p) else { continue };
                let rate = end - at;
                if rate.length() * camera.world_per_pixel() < 0.1
                    || crate::quantity::number(&f.xyz[axis], f.units.length_unit()).is_err()
                {
                    continue;
                }
                let direction = rate.normalized();
                let head = at + direction * 55. * scale;
                if !clip.contains(head / scale) {
                    continue;
                }
                let hot = ctx
                    .pointer_hover_pos()
                    .is_some_and(|p| p.distance(head / scale) < 12.)
                    || h.drag.as_ref().is_some_and(|d| d.arrow.axis == axis);
                let color = if hot { Color32::WHITE } else { colour };
                for stroke in [Stroke::new(5., ink), Stroke::new(2.5, color)] {
                    painter.arrow(at / scale + direction * 9., direction * 34., stroke);
                }
                painter.circle(head / scale, 10., ink, Stroke::new(1.5, color));
                painter.text(
                    head / scale,
                    egui::Align2::CENTER_CENTER,
                    letter,
                    egui::FontId::proportional(13.),
                    color,
                );
                h.arrows.push(Arrow {
                    axis,
                    head,
                    per_mm: rate,
                    scale,
                });
            }
        }
        h.drag.as_ref().map(|_| (index, shift))
    }
}
