// SPDX-License-Identifier: MIT
//! Routes the form through the existing window owners.
use crate::{App, sketch::accepted::Accepted};
use crate::{claimed_by_interface, translate};
use ferritecad_types::Result;
use ferritecad_ui::{ViewportEvent, ViewportInput};
use ferritecad_viewport_gpu::{PreparedSnapshot, Renderer};
use winit::event::WindowEvent;

pub(crate) fn sync(
    renderer: &mut Renderer,
    prepared: &mut PreparedSnapshot,
    accepted: &mut Accepted,
    editor: &super::Editor,
    visibility: &ferritecad_viewport::Visibility,
    catalogue: &[ferritecad_scene::CatalogueEntry],
    source: Option<&crate::sketch_facts::Source>,
) -> Result<()> {
    let filter = editor.filter();
    let changed = accepted.visibility(visibility.hidden_in(prepared.snapshot()), catalogue, source);
    if changed || accepted.mode_filter != filter {
        let drawings = accepted.drawings_except(filter.flatten())?;
        renderer.replace_sketches(prepared, &drawings)?;
        accepted.mode_filter = filter;
    }
    Ok(())
}

/// Viewport edits wait for the same workers as the panel, and for a writable session.
pub(crate) fn input_editable(
    creates: &crate::creates::Creates,
    sessions: &crate::sessions::Sessions,
) -> bool {
    sessions.takes_form_apply() && !creates.running()
}

impl App {
    pub(crate) fn draw_or_pick(&mut self, x: f32, y: f32) {
        let editable = input_editable(&self.creates, &self.sessions);
        if self.creates.sketch.viewport.projecting() {
            if editable && let Some(live) = &mut self.live {
                let hit = Self::hit_at(live, &self.input, x, y);
                self.creates.sketch.viewport.project_click(
                    &self.sessions,
                    &live.scene,
                    live.scene.prepared.snapshot(),
                    hit.map(crate::hovered_at),
                    &live.egui,
                );
                self.input.request_redraw();
            }
            return;
        }
        if !self.creates.sketch.viewport.take_click(
            &mut self.input,
            [x, y],
            self.modifiers.shift_key(),
            editable,
        ) {
            self.choose_at(x, y, false);
        }
    }

    pub(crate) fn sketch_history(&mut self, undo: bool) -> bool {
        let editable = input_editable(&self.creates, &self.sessions);
        self.creates
            .sketch
            .viewport
            .take_history(&mut self.input, undo, editable)
    }

    pub(crate) fn sketch_hover(&mut self) -> bool {
        if self.creates.sketch.viewport.projecting() {
            return false;
        }
        if !self.creates.sketch.viewport.take_hover(&mut self.input) {
            return false;
        }
        if let Some(live) = &mut self.live {
            live.scene.hovered = crate::Hovered::Nothing;
        }
        true
    }
}

impl super::Editor {
    /// Handle hover without asking the rendered body for an entity pixel.
    pub(crate) fn take_hover(&mut self, input: &mut ferritecad_ui::ViewportInput) -> bool {
        if !self.active() {
            return false;
        }
        self.resume_events(input);
        let hover = input.take_hover();
        if self.gesture.is_some() {
            let moved = self
                .gesture
                .as_ref()
                .is_some_and(super::drag::Gesture::pending_frame);
            self.drag_frame(input.camera());
            self.resume_events(input);
            if moved {
                input.request_redraw();
            }
            return true;
        }
        match hover {
            ferritecad_ui::Hover::At(x, y) => {
                self.pointer(input.camera(), [f64::from(x), f64::from(y)], false, false);
                input.request_redraw();
            }
            ferritecad_ui::Hover::Cleared => {
                self.clear_pointer();
                input.request_redraw();
            }
            ferritecad_ui::Hover::Unchanged => {}
        }
        true
    }

    /// Consume a drawing click even while its saved-object form is read-only.
    pub(crate) fn take_click(
        &mut self,
        input: &mut ferritecad_ui::ViewportInput,
        at: [f32; 2],
        shift: bool,
        editable: bool,
    ) -> bool {
        if !self.active() {
            return false;
        }
        if editable && !self.links.busy() {
            self.pointer(input.camera(), at.map(f64::from), true, shift);
            input.request_redraw();
        }
        true
    }

    /// A draft owns history keys until its ordinary form lifecycle closes it.
    pub(crate) fn take_history(
        &mut self,
        input: &mut ferritecad_ui::ViewportInput,
        undo: bool,
        editable: bool,
    ) -> bool {
        if !self.active() {
            return false;
        }
        if editable {
            self.history(undo);
            input.request_redraw();
        }
        true
    }
}

/// Translates one window event and gives only viewport state to its answers.
///
/// Selection and visibility are deliberately absent: camera gestures cannot
/// change either through this semantic route. Keeping the small piece of
/// window wiring free also lets tests drive the same path without a window.
pub(crate) fn apply_viewport_input(
    input: &mut ViewportInput,
    event: &WindowEvent,
    consumed: bool,
    wants_pointer: bool,
) {
    route_viewport_events(event, consumed, wants_pointer, |event, claimed| {
        input.handle(event, claimed)
    });
}

fn route_viewport_events(
    event: &WindowEvent,
    consumed: bool,
    wants_pointer: bool,
    mut route: impl FnMut(ViewportEvent, bool),
) {
    for event in translate(event) {
        route(event, claimed_by_interface(&event, consumed, wants_pointer));
    }
}

impl super::Editor {
    pub(crate) fn window_event(
        &mut self,
        input: &mut ViewportInput,
        event: &WindowEvent,
        consumed: bool,
        wants_pointer: bool,
        editable: bool,
        shift: bool,
    ) {
        if self.active() {
            if let WindowEvent::ModifiersChanged(mods) = event {
                let mods = mods.state();
                let disabled = mods.control_key() || mods.super_key();
                if self.inference.disabled != disabled {
                    self.inference.disabled = disabled;
                    if let Some(at) = self.inference.at {
                        self.pointer(input.camera(), at, false, false);
                    }
                }
                input.request_redraw();
            }
            if matches!(event, WindowEvent::Focused(false)) {
                self.inference.disabled = false;
            }
            route_viewport_events(event, consumed, wants_pointer, |event, claimed| {
                self.route(input, event, claimed, editable, shift);
            });
        } else {
            apply_viewport_input(input, event, consumed, wants_pointer);
        }
    }
}
