// SPDX-License-Identifier: MIT
//! One tab owns the hit targets, captured screen tangent and preview sample.
//! A drag changes only the text the ordinary operation form will validate.
mod geometry;
pub(crate) use geometry::vertices;
mod paint;
pub(crate) use paint::View;

use crate::{
    sessions::preview::{Feedback, Request},
    sketch::Editor,
};
use egui::{Pos2, Vec2, pos2};
use ferritecad_scene::{CatalogueEntry, SceneItem};
use ferritecad_types::{ObjectId, StableEntityId, Unit};
use ferritecad_ui::ViewportInput;
use ferritecad_viewport::{EdgePickId, FacePickId};
use std::sync::Arc;
use winit::event::{ElementState, MouseButton, WindowEvent};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Anchor {
    Extrude(ObjectId, Option<StableEntityId>, bool),
    Axial(ObjectId, f64),
    Rib(ObjectId, f64),
    Diameter(ObjectId),
    Edge(EdgePickId),
    Face(FacePickId, f64),
    Offset(FacePickId),
    Body(ObjectId, f64),
    Move(ObjectId, usize),
    Station(StableEntityId, usize),
    LocalBend(StableEntityId),
    Pipe(usize),
    Snap(usize),
}

pub(crate) struct Field<'a> {
    pub label: ferritecad_ui::Text,
    pub text: &'a mut String,
    pub unit: Unit,
    pub saved: Option<&'a ferritecad_document::Expression>,
    pub anchor: Anchor,
    pub refusal: Option<&'a mut Option<String>>,
}

impl<'a> Field<'a> {
    pub(crate) fn length(
        label: ferritecad_ui::Text,
        field: &'a mut crate::feature_field::Field,
        anchor: Anchor,
        refusal: &'a mut Option<String>,
    ) -> Self {
        Self {
            label,
            text: &mut field.text,
            unit: field.unit,
            saved: field.saved.as_ref(),
            anchor,
            refusal: Some(refusal),
        }
    }

    fn number(&self) -> Option<f64> {
        // A stored quotient such as 3/8 is still an expression even though
        // the input parser also accepts fractions as lengths.
        if self
            .saved
            .is_some_and(|e| e.source == self.text.trim() && e.numeric_form_refusal().is_some())
        {
            return None;
        }
        if self.text.trim().is_empty() {
            return Some(0.);
        }
        crate::quantity::number(self.text, self.unit).ok()
    }

    fn set(&mut self, value: String) {
        if *self.text != value {
            *self.text = value;
            if let Some(reason) = &mut self.refusal {
                **reason = None;
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Arrow {
    slot: usize,
    anchor: Anchor,
    head: Pos2,
    per_mm: Vec2,
    scale: f32,
}

#[derive(Debug)]
struct Drag {
    arrow: Arrow,
    start: Pos2,
    original: String,
    initial: f64,
    offset: f32,
    sample: Option<Request>,
    frozen: Option<Arc<Request>>,
    held: bool,
    immediate: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Handles {
    arrows: Vec<Arrow>,
    drag: Option<Drag>,
    ready: Option<Arc<Request>>,
    moving: Option<usize>,
    face: Option<(FacePickId, [f64; 3], [f64; 3])>,
}

// About four logical pixels per increment. Round in display units so inch
// fields also land on a decimal grid, independently of monitor density.
fn step(pixels_per_unit: f64) -> f64 {
    let desired = 4. / pixels_per_unit;
    crate::sketch::grid::nearest_step(desired)
}

impl Drag {
    fn update(&mut self, field: &mut Field<'_>, at: Pos2) {
        let v = self.arrow.per_mm;
        let delta = f64::from((at - self.start).dot(v) / v.length_sq());
        let unit = field.unit.per_base_unit();
        let grid = step(f64::from(v.length() / self.arrow.scale) * unit);
        if !delta.is_finite() {
            return;
        }
        if delta.abs() < grid * unit * 0.5 {
            self.offset = 0.;
            field.set(self.original.clone());
            return;
        }
        let ticks = ((self.initial + delta) / unit / grid).round();
        let signed = matches!(
            field.anchor,
            Anchor::Move(..) | Anchor::Offset(_) | Anchor::Station(..) | Anchor::Snap(1)
        );
        let value = (if signed { ticks } else { ticks.max(1.) }) * grid + 0.;
        let precision = (-grid.log10() - 1e-10).ceil().max(0.) as usize;
        let number = format!("{value:.precision$}");
        self.offset = (value * unit - self.initial) as f32;
        field.set(number);
    }
}

impl Handles {
    pub(crate) fn dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.held)
    }

    pub(crate) fn translating(&self) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|d| d.held && d.frozen.is_some())
    }

    pub(crate) fn interim(&mut self, shown: bool) {
        if let Some(drag) = &mut self.drag {
            drag.immediate = shown;
        }
    }

    // One outstanding sample at a time prevents an uninterrupted stream of
    // motion from restarting the preview debounce indefinitely. A rigid
    // translation can reuse the exact mesh until release.
    pub(crate) fn sample(&mut self, input: Request, feedback: &Feedback) -> Request {
        let Some(d) = self.drag.as_mut().filter(|d| d.held) else {
            return input;
        };
        if let Some(frozen) = &d.frozen {
            return (**frozen).clone();
        }
        if !d.immediate
            && matches!(feedback, Feedback::Pending)
            && let Some(previous) = &d.sample
        {
            return previous.clone();
        }
        d.sample = Some(input.clone());
        input
    }

    #[cfg(test)]
    pub(crate) fn drag_line(&self) -> (Pos2, Vec2) {
        let a = self.arrows.first().expect("size arrow");
        (a.head, a.per_mm)
    }
}

impl Editor {
    fn field(&mut self, slot: usize) -> Option<Field<'_>> {
        if self.pipe.active() {
            return self.pipe.size(slot);
        }
        if self.placement.active() {
            return self.placement.size(slot);
        }
        if self.holes.active() {
            return self.holes.size(slot);
        }
        if self.boss.active() {
            return self.boss.size(slot);
        }
        if self.shells.active() {
            return self.shells.size(slot);
        }
        if slot != 0 {
            return None;
        }
        self.sweeps
            .size()
            .or_else(|| self.rib.size())
            .or_else(|| self.fillets.size())
            .or_else(|| self.chamfers.size())
    }

    pub(crate) fn bind_handles(&mut self, preview: Option<&[CatalogueEntry]>, feedback: &Feedback) {
        let body = self.placement.size(0).and_then(|f| match f.anchor {
            Anchor::Move(body, _) => Some(body),
            _ => None,
        });
        let h = &mut self.handles;
        h.ready = match feedback {
            Feedback::Ready(input) if body.is_some() => Some(input.clone()),
            _ => None,
        };
        h.moving = preview.and_then(|items| {
            items
                .iter()
                .position(|e| matches!(e.item, SceneItem::Body(id) if Some(id) == body))
        });
        if h.drag.as_ref().is_some_and(|d| {
            !d.held && !matches!(feedback, Feedback::Pending) && h.ready != d.frozen
        }) {
            h.drag = None;
        }
    }

    pub(crate) fn cancel_handle(&mut self) -> bool {
        if !self.handles.dragging() {
            return false;
        }
        let d = self.handles.drag.take().expect("captured drag");
        if let Some(mut f) = self
            .field(d.arrow.slot)
            .filter(|f| f.anchor == d.arrow.anchor)
        {
            f.set(d.original);
        }
        true
    }

    pub(crate) fn pointer(
        &mut self,
        input: &mut ViewportInput,
        event: &WindowEvent,
        available: bool,
    ) -> bool {
        match event {
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } if available && !input.is_dragging() && self.handles.drag.is_none() => {
                let Some((x, y)) = input.pointer_position() else {
                    return false;
                };
                let start = pos2(x, y);
                let Some(arrow) = self
                    .handles
                    .arrows
                    .iter()
                    .copied()
                    .find(|a| start.distance(a.head) <= 12. * a.scale)
                else {
                    return false;
                };
                let Some(f) = self.field(arrow.slot).filter(|f| f.anchor == arrow.anchor) else {
                    return false;
                };
                let Some(initial) = f.number() else {
                    return false;
                };
                let original = f.text.clone();
                let frozen = if matches!(arrow.anchor, Anchor::Move(..)) {
                    self.handles.ready.clone()
                } else {
                    None
                };
                self.handles.drag = Some(Drag {
                    arrow,
                    start,
                    original,
                    initial,
                    offset: 0.,
                    sample: None,
                    frozen,
                    held: true,
                    immediate: false,
                });
                input.forget_pending();
            }
            WindowEvent::CursorMoved { position, .. } if self.handles.dragging() => {
                let mut d = self.handles.drag.take().expect("captured drag");
                let (x, y) = (position.x as f32, position.y as f32);
                if let Some(mut f) = self
                    .field(d.arrow.slot)
                    .filter(|f| f.anchor == d.arrow.anchor)
                {
                    d.update(&mut f, pos2(x, y));
                    self.handles.drag = Some(d);
                }
                input.handle(crate::ViewportEvent::PointerMoved { x, y }, true);
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } if self.handles.dragging() => {
                let d = self.handles.drag.as_mut().expect("captured drag");
                d.held = false;
                if d.frozen.is_none() || d.offset == 0. {
                    self.handles.drag = None;
                }
            }
            WindowEvent::Focused(false) if self.cancel_handle() => {}
            _ => return false,
        }
        input.request_redraw();
        true
    }
}

#[cfg(test)]
pub(crate) mod tests;
