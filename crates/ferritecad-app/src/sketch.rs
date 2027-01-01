// SPDX-License-Identifier: MIT
//! Tab-owned sketch, sweep and numeric forms, separate from the accepted scene.
use crate::sketch_facts::Source as ExtrudeEditSource;
#[cfg(test)]
use ferritecad_types::CadError;
use ferritecad_types::Result;
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;

pub(crate) mod accepted;
pub(crate) mod dimension;
pub(crate) mod grid;
pub(crate) mod guide;
pub(crate) mod ink;

pub(crate) mod patterns;
mod rename;

#[derive(Debug, Default)]
pub(crate) struct Editor {
    rename: Option<rename::Form>,
    pub(crate) focus_number: bool,
    pub(crate) opened_command: Option<crate::commands::bar::Tool>,
    pub(crate) region: Option<(ferritecad_types::ObjectId, ferritecad_types::StableEntityId)>,
    pub(crate) target: Option<crate::commands::bar::Target>,
    pub(crate) handles: crate::size_handles::Handles,
    pub(crate) preview: Preview,
    pub(crate) other: crate::select_other::Other,
    pub(crate) material: crate::material::Editor,
    pub(crate) sheet: crate::exports::drawing::Editor,
    /// The viewport drawing form travels with this same tab-owned editor.
    pub(crate) viewport: crate::sketch_mode::Editor,
    pub(crate) placement: crate::placement::Editor,
    pub(crate) split: crate::split::Editor,
    pub(crate) step: crate::step_import::Editor,
    pub(crate) combine: crate::combine::Editor,
    pub(crate) planes: crate::planes::Editor,
    pub(crate) pipe: crate::pipe::Editor,
    pub(crate) rib: crate::rib::Editor,
    pub(crate) boss: crate::boss::Editor,
    pub(crate) shapes: crate::basic_shapes::Editor,
    pub(crate) holes: crate::holes::Editor,
    /// Sweep drafts share saved-object ownership, tab parking and publication.
    pub(crate) sweeps: crate::sweeps::Editor,
    /// Shell and Draft share the face list editor in the owning tab.
    pub(crate) shells: crate::shells::Editor,
    /// The pattern draft reads selections from the same tab as its Body.
    pub(crate) patterns: patterns::Editor,
    /// Text editing over the current accepted document, following Model selection.
    pub(crate) parameters: crate::parameters::Editor,
    /// The circular cut form: a cut is added to a body's history, not to a
    /// drawing, and it reads its own catalogue of the same pinned reading.
    pub(crate) cuts: crate::cuts::Editor,
    /// §28A: the single-edge fillet form, beside the cut one for the same
    /// reason: it adds to a Body's history and reads its own catalogue.
    pub(crate) fillets: crate::fillets::Editor,
    pub(crate) chains: crate::edge_selection::chains::Chains,
    pub(crate) keep_solids: crate::keep_solids::Commands,
    /// §29A: the single-edge chamfer forms, beside the fillet one for the same
    /// reason: they add to a Body's history (or change its one number) and read
    /// their own catalogue.
    pub(crate) chamfers: crate::chamfers::Editor,
}

impl Editor {
    /// Queue any reads of the accepted model before composing the form.
    pub(crate) fn inspect(&mut self, sessions: &crate::sessions::Sessions, ctx: &egui::Context) {
        self.sheet.inspect(sessions, ctx);
        self.parameters.inspect(sessions, ctx);
        self.viewport.check_links(sessions, ctx);
        self.planes.inspect(sessions, ctx);
        self.patterns.inspect(sessions, ctx);
        self.pipe.inspect(sessions, ctx);
        self.placement.inspect(sessions, ctx);
        self.split.inspect(sessions, ctx);
        self.step.inspect(sessions, ctx);
    }

    /// Availability shared by forms which submit one change list to their owning session.
    pub(crate) fn set_model_apply(&mut self, available: bool) {
        self.sheet.can_edit = available;
        self.viewport.set_apply(available);
        self.rib.set_apply(available);
        self.boss.set_apply(available);
        self.shapes.can_apply = available;
        self.holes.set_apply(available);
        self.sweeps.set_apply(available);
        self.shells.set_apply(available);
        self.placement.can_apply = available;
        self.split.can_apply = available;
        self.step.can_apply = available;
        self.combine.can_apply = available;
        self.planes.can_apply = available;
        self.pipe.can_apply = available;
        self.patterns.set_apply(available);
    }

    /// At most one of the tab's model editors can be open.
    pub(crate) fn take_model_request(&mut self) -> Option<ferritecad_jobs::EditRequest> {
        self.viewport
            .take_request()
            .or_else(|| self.sheet.pending.take())
            .or_else(|| self.material.pending.take())
            .or_else(|| self.rib.take_request())
            .or_else(|| self.boss.take_request())
            .or_else(|| self.shapes.pending.take())
            .or_else(|| self.holes.take_request())
            .or_else(|| self.sweeps.take_request())
            .or_else(|| self.shells.take_request())
            .or_else(|| self.placement.pending.take())
            .or_else(|| self.split.pending.take())
            .or_else(|| self.step.pending.take())
            .or_else(|| self.combine.pending.take())
            .or_else(|| self.planes.pending.take())
            .or_else(|| self.pipe.pending.take())
            .or_else(|| self.patterns.take_request())
            .or_else(|| self.rename.as_mut()?.pending.take())
    }

    pub(crate) fn only_editing_cut(&self) -> bool {
        self.cuts.editing_saved() && !self.fillets.active() && !self.chamfers.active()
    }
    /// §30I: the Add form of a Cut is the only form open.
    pub(crate) fn only_adding_cut(&self) -> bool {
        self.cuts.adding() && !self.fillets.active() && !self.chamfers.active()
    }
    /// §30J: the Add form of a Fillet is the only form open.
    pub(crate) fn only_adding_fillet(&self) -> bool {
        self.fillets.adding() && !self.cuts.active() && !self.chamfers.active()
    }
    pub(crate) fn only_editing_fillet_radius(&self) -> bool {
        self.fillets.editing_radius() && !self.cuts.active() && !self.chamfers.active()
    }
    /// §30K: the Add form of a Chamfer is the only form open.
    pub(crate) fn only_adding_chamfer(&self) -> bool {
        self.chamfers.adding() && !self.cuts.active() && !self.fillets.active()
    }
    pub(crate) fn only_editing_chamfer_distance(&self) -> bool {
        self.chamfers.editing_distance() && !self.cuts.active() && !self.fillets.active()
    }
    pub(crate) fn active(&self) -> bool {
        self.saved_object_open()
    }
    pub(crate) fn dismiss(&mut self) {
        // What the window said about the session is not the draft's: it is said
        // again every frame, but a draft that is replaced must not forget it for
        // the frame in between.
        let cuts = self.cuts.session();
        let cuts_add = self.cuts.add_session();
        let fillets = self.fillets.session();
        let fillets_add = self.fillets.add_session();
        let chamfers = self.chamfers.session();
        let chamfers_add = self.chamfers.add_session();
        let sheet = std::mem::take(&mut self.sheet);
        *self = Self::default();
        self.sheet = sheet;
        self.cuts.set_session(cuts.0, cuts.1);
        self.cuts.set_add(cuts_add);
        self.fillets.set_session(fillets.0, fillets.1);
        self.fillets.set_add(fillets_add);
        self.chamfers.set_session(chamfers.0, chamfers.1);
        self.chamfers.set_add(chamfers_add);
    }
    pub(crate) fn accept_picture(
        &mut self,
        source: Option<&ExtrudeEditSource>,
        navigation: &mut ferritecad_ui::ModelNavigation,
        document: &Path,
        drawings: &accepted::Accepted,
    ) {
        let follow = self.viewport.follow();
        self.region = None;
        if let Some(source) = source {
            self.viewport.select_created(source, navigation);
            self.shapes.select_created(source, navigation);
            self.planes.select_created(source, navigation);
        }
        self.chains = Default::default();
        self.parameters.document_arrived(source);
        self.other = Default::default();
        self.finish_session_change();
        // Follow the submitted identity, never the first or selected sketch.
        // A failed solve, unrelated publication or stale drawing cannot resume it.
        if let Some((id, tool)) = follow
            && let Some(source) = source
            && source.built_sketches.contains(&id)
            && drawings.matches_version(source.version)
            && let Some(object) = source.objects.iter().find(|o| o.id == id)
        {
            use crate::commands::bar::Tool;
            self.focus_number = match tool {
                Tool::Extrude => self.sweeps.begin_with(
                    document,
                    source,
                    drawings,
                    id,
                    crate::sweeps::Kind::Extrude,
                ),
                Tool::Hole if crate::holes::available(source, object).is_ok() => {
                    self.holes.begin(document, source, id)
                }
                _ => false,
            };
            self.opened_command = self.focus_number.then_some(tool);
        }
    }

    /// Saved-object forms describe the picture that was replaced and end here.
    /// Parameters reads each accepted version and keeps its unsubmitted text.
    pub(crate) fn finish_session_change(&mut self) {
        if self.saved_object_open() && !self.parameters.active() {
            self.dismiss();
        }
    }
    /// A form about a saved object of the open document is open: what a hidden
    /// tab keeps (§30P).
    pub(crate) fn saved_object_open(&self) -> bool {
        self.target.is_some()
            || self.rename.is_some()
            || self.keep_solids.editing()
            || self.cuts.active()
            || self.fillets.active()
            || self.chamfers.active()
            || self.parameters.active()
            || self.viewport.active()
            || self.rib.active()
            || self.boss.active()
            || self.shapes.active()
            || self.holes.active()
            || self.sweeps.active()
            || self.shells.active()
            || self.placement.active()
            || self.split.active()
            || self.step.active()
            || self.combine.active()
            || self.planes.active()
            || self.pipe.active()
            || self.patterns.active()
    }
    /// A captured handle holds window transitions
    /// until the pointer is released or the gesture is cancelled.
    pub(crate) fn gesturing(&self) -> bool {
        self.viewport.gesturing() || self.handles.dragging()
    }

    pub(crate) fn cancel_gestures(&mut self) {
        self.viewport.cancel_gesture();
        let _ = self.cancel_handle();
    }

    pub(crate) fn edited_forms(
        &self,
        has_saved_drawing: bool,
    ) -> Vec<crate::close_window::FormKind> {
        use crate::close_window::FormKind;
        use ferritecad_jobs::basic_shapes::Shape;

        let mut forms = Vec::new();
        if self.rename.as_ref().is_some_and(|form| form.has_input()) {
            forms.push(FormKind::Rename);
        }
        if self.material.has_input() {
            forms.push(FormKind::Material);
        }
        if let Some(kind) = self.sheet.edited_kind(has_saved_drawing) {
            forms.push(kind);
        }
        if self.viewport.has_input() {
            forms.push(FormKind::Sketch);
        }
        if self.parameters.has_input() {
            forms.push(FormKind::Parameters);
        }
        if self.cuts.has_input() {
            forms.push(FormKind::Cut);
        }
        if self.fillets.has_input() {
            forms.push(FormKind::Fillet);
        }
        if self.chamfers.has_input() {
            forms.push(FormKind::Chamfer);
        }
        if self.holes.has_input() {
            forms.push(FormKind::Hole);
        }
        if self.rib.has_input() {
            forms.push(FormKind::Rib);
        }
        if self.boss.has_input() {
            forms.push(FormKind::Boss);
        }
        if self.shapes.has_input()
            && let Some(shape) = self.shapes.shape()
        {
            forms.push(match shape {
                Shape::Box => FormKind::Box,
                Shape::Cylinder => FormKind::Cylinder,
                Shape::Sphere => FormKind::Sphere,
                Shape::Cone => FormKind::Cone,
                Shape::Torus => FormKind::Torus,
            });
        }
        if self.sweeps.has_input()
            && let Some(kind) = self.sweeps.kind()
        {
            forms.push(match kind {
                crate::sweeps::Kind::Extrude => FormKind::Extrude,
                crate::sweeps::Kind::Revolve => FormKind::Revolve,
                crate::sweeps::Kind::Sweep => FormKind::Sweep,
                crate::sweeps::Kind::Loft => FormKind::Loft,
                crate::sweeps::Kind::Helix => FormKind::Helix,
            });
        }
        if self.shells.has_input()
            && let Some(kind) = self.shells.form_kind()
        {
            forms.push(kind);
        }
        if self.placement.has_input()
            && let Some(kind) = self.placement.form_kind()
        {
            forms.push(kind);
        }
        if self.split.has_input() {
            forms.push(FormKind::Split);
        }
        if self.combine.has_input() {
            forms.push(FormKind::Combine);
        }
        if self.planes.has_input()
            && let Some(kind) = self.planes.form_kind()
        {
            forms.push(kind);
        }
        if self.pipe.has_input() {
            forms.push(FormKind::Pipe);
        }
        if self.patterns.has_input() {
            forms.push(if self.patterns.is_mirror() {
                FormKind::Mirror
            } else {
                FormKind::Pattern
            });
        }
        if self.step.has_input() {
            forms.push(FormKind::StepImport);
        }
        forms
    }

    pub(crate) fn cancel_workers_for_shutdown(
        &mut self,
        handles: &mut crate::close_window::Workers,
    ) {
        if let Some(handle) = self.sheet.cancel_and_take_worker() {
            handles.push(handle);
        }
        if let Some(handle) = self.parameters.cancel_and_take_worker() {
            handles.push(Box::new(handle));
        }
        // Dropping the remaining sketch and import jobs signals their tokens.
        *self = Self::default();
    }

    pub(crate) fn draw_choices(
        &mut self,
        ui: &mut egui::Ui,
        can_edit: bool,
        path: Option<&Path>,
        source: Option<&ExtrudeEditSource>,
    ) {
        if let Some(form) = &mut self.rename {
            form.enabled = can_edit;
        } else if !self.active() || self.keep_solids.editing() {
            self.keep_solids.draw(ui, path, source);
        }
    }
    pub(crate) fn directional(&self) -> bool {
        self.holes.active() || self.boss.active() || self.sweeps.extruding()
    }

    pub(crate) fn operation_open(&self) -> bool {
        self.active() && !self.viewport.active() && !self.parameters.active()
    }
    pub(crate) fn take_preview(&mut self, idle: bool) -> Option<crate::sessions::preview::Request> {
        if !self.operation_open() {
            self.preview = Preview::default();
            return None;
        }
        let input = self.preview.input.take().filter(|_| idle)?;
        Some(self.handles.sample(input, &self.preview.feedback))
    }
    #[cfg(test)]
    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        outcome: crate::sessions::Outcome<&str>,
    ) {
        if self.viewport.active() {
            self.viewport.draw(ui, running, outcome);
        } else {
            self.draw_with_strip(ui, None, running, outcome);
        }
    }

    pub(crate) fn draw_with_strip(
        &mut self,
        ui: &mut egui::Ui,
        strip: Option<&mut egui::Ui>,
        running: bool,
        outcome: crate::sessions::Outcome<&str>,
    ) {
        if let Some(form) = &mut self.rename {
            if form.draw(ui, running, outcome) {
                self.rename = None;
            }
            return;
        }
        if self.planes.active() {
            self.planes.draw(ui, running, outcome, &mut self.preview);
            return;
        }
        if self.handles.dragging() {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.cancel_handle();
            }
            ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        }
        self.preview.directional = self.directional();
        let mut outcome = outcome;
        if self.preview.directional
            && let Some(message) = crate::operation::direction_refusal(outcome.text)
        {
            outcome.text = message;
        }
        self.preview.dragging = self.handles.dragging();
        self.preview.translating = self.handles.translating();
        if self.placement.active() {
            self.placement.draw(ui, running, outcome, &mut self.preview);
            return;
        }
        if self.step.active() {
            self.step.draw(ui, running, outcome, &mut self.preview);
            return;
        }
        if self.split.active() {
            self.split.draw(ui, running, outcome, &mut self.preview);
            return;
        }
        if self.combine.active() {
            self.combine.draw(ui, running, outcome, &mut self.preview);
            return;
        }
        if self.shells.active() {
            self.shells.draw(ui, running, outcome, &mut self.preview);
            return;
        }
        if self.rib.active() {
            self.rib.draw(ui, running, outcome, &mut self.preview);
            return;
        }
        if self.boss.active() {
            self.boss.draw(ui, running, outcome, &mut self.preview);
            return;
        }
        if self.shapes.active() {
            self.shapes.draw(ui, running, outcome, &mut self.preview);
            return;
        }
        if self.holes.active() {
            self.holes.draw(ui, running, outcome, &mut self.preview);
            return;
        }
        if self.pipe.active() {
            self.pipe.draw(ui, running, outcome, &mut self.preview);
            return;
        }
        if self.sweeps.active() {
            self.sweeps.draw(ui, running, outcome, &mut self.preview);
            return;
        }
        if self.viewport.active() {
            self.viewport.draw_with_strip(ui, strip, running, outcome);
            return;
        }
        if self.cuts.active() {
            self.cuts.set_outcome(outcome);
            self.cuts.draw(ui, running, &mut self.preview);
            return;
        }
        if self.fillets.active() {
            self.fillets.set_outcome(outcome);
            self.fillets.draw(ui, running, &mut self.preview);
            return;
        }
        if self.chamfers.active() {
            self.chamfers.set_outcome(outcome);
            self.chamfers.draw(ui, running, &mut self.preview);
        }
    }
}

/// Only the active tab's form submits a preview.
#[derive(Default, Debug)]
pub(crate) struct Preview {
    pub(crate) limit: Vec<ferritecad_document::EditChange>,
    pub(crate) step: Option<crate::feature_input::Target>,
    pub(crate) whole: bool,
    pub(crate) off: bool,
    initial_status: Option<String>,
    directional: bool,
    pub(crate) dragging: bool,
    translating: bool,
    pub(crate) feedback: crate::sessions::preview::Feedback,
    input: Option<crate::sessions::preview::Request>,
}
impl Preview {
    pub(crate) fn failure(&self) -> Option<&str> {
        match &self.feedback {
            crate::sessions::preview::Feedback::Failed(old, reason)
                if self.input.as_ref() == Some(old.as_ref()) =>
            {
                Some(reason.details.as_deref().unwrap_or(&reason.text))
            }
            _ => None,
        }
    }

    /// The previous command's result belongs in the status strip. Once an
    /// operation starts, even a repeated refusal belongs to the current form.
    pub(crate) fn form_outcome<'a>(
        &mut self,
        outcome: crate::sessions::Outcome<&'a str>,
        running: bool,
    ) -> crate::sessions::Outcome<&'a str> {
        let initial = self
            .initial_status
            .get_or_insert_with(|| outcome.text.to_owned());
        if !running && initial == outcome.text {
            return Default::default();
        }
        initial.clear();
        outcome
    }

    pub(crate) fn set_step(&mut self, target: crate::feature_input::Target) {
        if self.step != Some(target) {
            self.whole = false;
            self.step = Some(target);
            self.limit = target.limit().into_iter().collect();
        }
    }

    pub(crate) fn checkbox(&mut self, ui: &mut egui::Ui) {
        if self.step.is_some_and(|target| target.limit().is_some()) {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.whole, false, "This step");
                ui.selectable_value(&mut self.whole, true, "Whole part");
            });
            if self.whole {
                ui.strong("View only · Return to This step to pick faces or edges.");
            }
        }
        let mut enabled = !self.off;
        ui.checkbox(&mut enabled, "Preview");
        self.off = !enabled;
        self.input = None;
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        expected: ferritecad_document::DocumentVersion,
        changes: &Result<Vec<ferritecad_document::EditChange>>,
    ) {
        if !self.off
            && let Ok(changes) = changes
            && (!changes.is_empty() || (!self.whole && !self.limit.is_empty()))
        {
            let input = crate::sessions::preview::Request {
                expected,
                changes: if self.whole {
                    changes.clone()
                } else {
                    changes.iter().chain(self.limit.iter()).cloned().collect()
                },
            };
            if self.translating {
                ui.label("Release to rebuild.");
            } else {
                self.feedback.draw(ui, &input, self.directional);
            }
            self.input = Some(input);
        }
    }
}

#[cfg(test)]
#[allow(clippy::panic)]
pub(crate) mod tests {
    use super::*;
    use ferritecad_jobs::EditRequest;
    pub(crate) mod analytic_apply;
    pub(crate) mod angle_apply;
    /// §30Q: New over a tab's docked form, through real widgets.
    mod new_over_forms;
    /// §30T: the question asked when a file is chosen over an unfinished New.
    mod open_over_new;

    #[test]
    fn floating_forms_in_two_tabs_do_not_share_keyboard_focus() {
        let (_root, path, reading) = angle_apply::fixture();
        let id = ferritecad_fixtures::expression_slot(
            &reading,
            ferritecad_document::ExpressionSlot::RevolveAngle,
        )
        .object;
        let mut a = Editor::default();
        let mut b = Editor::default();
        for editor in [&mut a, &mut b] {
            assert!(angle_apply::begin(editor, &path, &reading, id));
        }
        let ctx = egui::Context::default();
        let frame = |editor: &mut Editor, tab, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(988., 768.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    crate::in_tab_scope(ui, "tab-forms", tab, |ui| {
                        editor.draw(ui, false, Default::default());
                    });
                },
            );
            output.textures_delta.clear();
            output
        };
        frame(&mut a, 1, vec![]);
        let out = frame(&mut a, 1, vec![]);
        let field = text_at(&out, "137.5");
        for pressed in [true, false] {
            frame(
                &mut a,
                1,
                vec![
                    egui::Event::PointerMoved(field),
                    egui::Event::PointerButton {
                        pos: field,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        frame(&mut a, 1, vec![egui::Event::Text("5".into())]);
        let typed_a = angle_apply::draft_state(&a);
        assert_ne!(typed_a, "137.5", "A received keyboard input");
        frame(&mut b, 2, vec![]);
        frame(&mut b, 2, vec![egui::Event::Text("9".into())]);
        frame(&mut b, 2, vec![egui::Event::Text("9".into())]);
        assert_eq!(
            angle_apply::draft_state(&b),
            "137.5",
            "A's focus edited B's floating form"
        );
        assert_eq!(angle_apply::draft_state(&a), typed_a);
    }

    /// Move the matching sketch corner with real pointer input, or replace the
    /// saved sweep's field through its text widget.
    pub(crate) fn replace_one_in_form(ctx: &egui::Context, e: &mut Editor, from: &str, to: &str) {
        if e.viewport.active() {
            crate::sketch_mode::tests::curve_edits::one_coordinate(e, from, to);
            return;
        }
        frame(ctx, e, vec![]);
        frame(ctx, e, vec![]);
        replace_field(ctx, e, from, to);
        frame(ctx, e, vec![]);
    }

    pub(crate) fn replace_in_form(ctx: &egui::Context, e: &mut Editor, from: &str, to: &str) {
        crate::sketch_mode::tests::curve_edits::move_coordinate(ctx, e, from, to);
    }

    /// Whether the workspace paints the sketch form's Finish action.
    pub(crate) fn offers_apply(ctx: &egui::Context, e: &mut Editor) -> bool {
        let out = frame(ctx, e, vec![]);
        out.shapes
            .iter()
            .any(|c| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text() == "Finish"))
    }

    /// §30P: one press of `label` on a form the window holds, through the widgets.
    pub(crate) fn press(e: &mut Editor, label: &str) {
        press_with(&egui::Context::default(), e, label);
    }
    pub(crate) fn press_with(ctx: &egui::Context, e: &mut Editor, label: &str) {
        frame(ctx, e, vec![]);
        let out = frame(ctx, e, vec![]);
        let at = if e.viewport.active() && !painted(&out, label) {
            ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("top button", label))))
                .expect("sketch command")
                .center()
        } else {
            text_at(&out, label)
        };
        click(ctx, e, at);
        if e.viewport.active() {
            // This form-only harness skips viewport paint. Let the repair
            // overlay observe the new geometry before comparing parked drafts.
            frame(ctx, e, vec![]);
        }
    }

    /// The visible sketch geometry and the depth of its draft Undo and Redo.
    pub(crate) fn sketch_draft(
        e: &Editor,
    ) -> Option<(Vec<ferritecad_document::SketchCurve>, usize, usize)> {
        crate::sketch_mode::tests::curve_edits::state(e)
    }

    pub(crate) fn typed_apply(
        path: &Path,
        reading: &ExtrudeEditSource,
        sketch: ferritecad_types::ObjectId,
        from: &str,
        to: &str,
    ) -> (Editor, EditRequest) {
        crate::sketch_mode::tests::curve_edits::request(path, reading, sketch, from, to)
    }

    #[test]
    fn apply_vertices_is_offered_when_it_would_work_and_keeps_the_draft() {
        use crate::sketch_mode::tests::curve_edits;
        let (_root, path, reading) = crate::fillets::tests::plate();
        let id = curve_edits::sketch_id(&reading);
        let ctx = egui::Context::default();
        let mut e = Editor::default();
        assert!(e.begin_test_drawing(&path, &reading, id));
        replace_in_form(&ctx, &mut e, "33", "41.3");
        let kept = sketch_draft(&e);
        e.viewport.set_apply(false);
        press_with(&ctx, &mut e, "Finish");
        assert!(
            e.viewport.take_request().is_none(),
            "a disabled button asked"
        );
        assert_eq!(sketch_draft(&e), kept);
        e.viewport.set_apply(true);
        press_with(&ctx, &mut e, "Finish");
        let request = e.viewport.take_request().expect("one request");
        assert_eq!(request.source, path);
        assert_eq!(request.expected, reading.version);
        assert_eq!(crate::transaction_tests::sketch(&request), id);
        assert!(
            crate::transaction_tests::vertices(&request)
                .iter()
                .any(|v| { v.start_mm == [41.3, 15.5] })
        );
        assert!(
            e.viewport.take_request().is_none(),
            "one press, one request"
        );
        assert_eq!(sketch_draft(&e), kept, "Finish discarded the draft");
        assert!(e.viewport.active());
    }

    /// The owner and its Finish button share the same availability predicate.
    #[test]
    fn the_open_sketch_form_can_apply_through_the_windows_busy_guard() {
        use crate::{Loads, creates, exports, numeric, sessions};
        let (_root, path, reading) = crate::fillets::tests::plate();
        let private = tempfile::tempdir().expect("private root");
        let mut sessions = sessions::Sessions::default();
        sessions.adopt(
            crate::sessions::test_open::open_in(
                private.path(),
                &path,
                ferritecad_jobs::HistoryLimits::default(),
            )
            .expect("session"),
        );
        let mut creates = creates::Creates::default();
        let mut loads = Loads::default();
        let exports = exports::Exports::default();
        let id = crate::sketch_mode::tests::curve_edits::sketch_id(&reading);
        assert!(creates.sketch.begin_test_drawing(&path, &reading, id));
        assert!(creates.busy(), "New and Open still wait for this form");
        let ready = numeric::can_apply(&creates, &loads, &exports, &sessions);
        creates.sketch.viewport.set_apply(ready);
        let ctx = egui::Context::default();
        replace_in_form(&ctx, &mut creates.sketch, "33", "41.3");
        press_with(&ctx, &mut creates.sketch, "Finish");
        let request = creates
            .sketch
            .viewport
            .take_request()
            .expect("the open form allows Finish");
        assert_eq!(request.expected, reading.version);
        assert!(
            crate::transaction_tests::vertices(&request)
                .iter()
                .any(|v| { v.start_mm == [41.3, 15.5] })
        );
        assert!(numeric::can_apply(&creates, &loads, &exports, &sessions));
        loads
            .open(
                Some(&path),
                std::sync::Arc::new(crate::ProgressRelay::default()),
                |_, _| std::thread::spawn(|| {}),
            )
            .expect("load");
        assert!(!numeric::can_apply(&creates, &loads, &exports, &sessions));
        loads.stop_all();
        let loads = Loads::default();
        sessions
            .begin_apply(|_, _, _| std::thread::spawn(|| {}))
            .expect("operation");
        assert!(!numeric::can_apply(&creates, &loads, &exports, &sessions));
        sessions.stop_all();
        creates.sketch.dismiss();
        assert!(!creates.sketch.viewport.active());
    }

    #[test]
    fn a_new_accepted_version_ends_the_forms_about_the_old_one_and_only_those() {
        let (root, path, reading) = angle_apply::fixture();
        let id = ferritecad_fixtures::expression_slot(
            &reading,
            ferritecad_document::ExpressionSlot::RevolveAngle,
        )
        .object;
        let mut e = Editor::default();
        assert!(angle_apply::begin(&mut e, &path, &reading, id));
        assert!(e.active());
        e.finish_session_change();
        assert!(!e.active(), "a form about the replaced version survived");
        assert!(e.sweeps.take_request().is_none());
        let mut creates = crate::creates::Creates::default();
        let mut input = ferritecad_ui::ViewportInput::new();
        assert!(crate::ask_new(
            &mut creates,
            &crate::Loads::default(),
            &crate::exports::Exports::default(),
            &mut input,
        ));
        creates.form().expect("open New").width = "32.50".into();
        creates.sketch.finish_session_change();
        assert_eq!(creates.form().expect("New is still open").width, "32.50");
        drop(root);
    }

    pub(crate) fn form_labels(e: &mut Editor) -> Vec<String> {
        let ctx = egui::Context::default();
        frame(&ctx, e, vec![]);
        frame(&ctx, e, vec![])
            .shapes
            .into_iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(text) = shape.shape {
                    Some(text.galley.text().to_owned())
                } else {
                    None
                }
            })
            .collect()
    }

    pub(crate) fn frame(
        ctx: &egui::Context,
        e: &mut Editor,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        frame_running(ctx, e, events, false)
    }

    #[test]
    fn a_dirty_document_offers_new_without_the_retired_creation_section() {
        use crate::sessions::tests::tabs::{Drawn, Window};
        use ferritecad_ui::{NewChoice, PointerButton, ViewportEvent};
        let (_root, path, _) = crate::fillets::tests::plate();
        let mut w = Window::new(Drawn::Mock, None);
        w.open(&path);
        w.apply(18.);
        let current = w.sessions.export_path().expect("dirty model");
        let reading = crate::sketch_facts::read(&current).expect("read");
        let id = crate::sketch_mode::tests::curve_edits::sketch_id(&reading);
        assert!(w.creates.sketch.begin_test_drawing(&current, &reading, id));
        w.creates.sketch.viewport.set_apply(true);
        let out = frame(&egui::Context::default(), &mut w.creates.sketch, vec![]);
        assert!(!painted(&out, "Create sketch + Extrude…"));
        w.input
            .handle(ViewportEvent::PointerPressed(PointerButton::Primary), false);
        assert!(!w.begin_new(), "New must wait for the gesture");
        w.input.handle(
            ViewportEvent::PointerReleased(PointerButton::Primary),
            false,
        );
        assert!(w.begin_new());
        assert!(w.creates.form().is_some());
        assert!(!w.creates.running(), "opening New does not start creation");
        assert!(w.answer_new(NewChoice::Cancel).is_none());
        assert!(w.sessions.dirty());
        assert!(w.creates.sketch.viewport.take_request().is_none());
    }
    pub(super) fn frame_running(
        ctx: &egui::Context,
        e: &mut Editor,
        events: Vec<egui::Event>,
        running: bool,
    ) -> egui::FullOutput {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000., 900.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                if e.viewport.active() {
                    e.viewport.draw(ui, running, Default::default());
                } else {
                    e.draw(ui, running, Default::default());
                }
            },
        );
        output.textures_delta.clear();
        output
    }
    pub(super) fn text_at(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
        output
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    assert!(
                        c.clip_rect
                            .expand(1.)
                            .contains_rect(t.visual_bounding_rect()),
                        "clipped {label}"
                    );
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("button {label} was not painted"))
    }
    pub(super) fn click(ctx: &egui::Context, e: &mut Editor, at: egui::Pos2) {
        frame(ctx, e, vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            frame(
                ctx,
                e,
                vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }],
            );
        }
    }
    pub(super) fn replace_field(ctx: &egui::Context, e: &mut Editor, label: &str, value: &str) {
        let out = frame(ctx, e, vec![]);
        click(ctx, e, text_at(&out, label));
        frame(
            ctx,
            e,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                },
                egui::Event::Text(value.into()),
            ],
        );
    }
    /// Clicks into the box on `label`'s row and replaces what it holds.
    fn saved_circle(root: &Path) -> (PathBuf, crate::sketch_facts::Source) {
        use crate::creates::tests::ferritecad;
        let source = root.join("original.fcad");
        let input = root.join("create.json");
        std::fs::write(
            &input,
            r#"{"schema_version":1,"center_mm":[12.0,-7.0],"radius_mm":10.0,"height_mm":15.0}"#,
        )
        .expect("input");
        let p = std::process::Command::new(ferritecad())
            .arg("create-circle-extrude")
            .arg(&input)
            .arg("-o")
            .arg(&source)
            .arg("--json")
            .output()
            .expect("create");
        assert!(p.status.success(), "{p:?}");
        let loaded = {
            let mut k = ferritecad_occt::OcctKernel::new().expect("kernel");
            ferritecad_scene::snapshot_of(
                &source,
                &mut k,
                |k, b| k.import_step(b),
                &Default::default(),
                &ferritecad_kernel::OperationContext::default(),
            )
            .expect("accepted scene")
        };
        (
            source,
            crate::sketch_facts::Source::from(loaded.edit_source.expect("accepted edit facts")),
        )
    }

    /// §27B through the real widgets: a saved Revolve profile opens in the
    /// ordinary coordinate editor with its axis and no height, a radius on the
    /// axis is refused and undone, and the shared worker and the peer CLI
    /// publish the same copy with the same identities.
    #[test]
    fn native_revolve_profile_edit_widgets_worker_and_cli_publish_one_copy() {
        use crate::creates::tests::{ferritecad, read_semantics};
        use ferritecad_document::Document;
        use ferritecad_kernel::OperationContext;
        if !ferritecad_occt::is_available() {
            ferritecad_fixtures::native_dependencies(&[(false, "OCCT")]);
            return;
        }
        let root = tempfile::tempdir().expect("directory");
        let source = root.path().join("bushing.fcad");
        let input = root.path().join("create.json");
        std::fs::write(
            &input,
            concat!(
                r#"{"request_version":1,"points_mm":[[4.5,0.25],[10.5,0.25],[10.5,15.25],"#,
                r#"[4.5,15.25]],"axis":"sketch_y","angle":"full_turn"}"#
            ),
        )
        .expect("request");
        let p = std::process::Command::new(ferritecad())
            .arg("create-sketch-revolve")
            .arg(&input)
            .arg("-o")
            .arg(&source)
            .arg("--json")
            .output()
            .expect("create");
        assert!(p.status.success(), "{p:?}");
        let bytes = std::fs::read(&source).expect("source");
        let loaded = {
            let mut k = ferritecad_occt::OcctKernel::new().expect("kernel");
            ferritecad_scene::snapshot_of(
                &source,
                &mut k,
                |k, b| k.import_step(b),
                &Default::default(),
                &OperationContext::default(),
            )
            .expect("accepted scene")
        };
        let reading =
            crate::sketch_facts::Source::from(loaded.edit_source.expect("accepted edit facts"));
        let literal = [[3.5, 2.5], [8.5, 2.5], [8.5, 12.5], [3.5, 12.5]];
        let (mut window, request, literal_changes) =
            crate::sketch_mode::tests::curve_edits::polygon(&source, &literal);
        assert_eq!(request.expected, reading.version);
        // Crossing the axis still refuses in the evaluator; the draft is a real gesture result.
        let (refused_window, refused, _) = crate::sketch_mode::tests::curve_edits::polygon(
            &source,
            &[[-0.5, 2.5], [8.5, 2.5], [8.5, 12.5], [3.5, 12.5]],
        );
        crate::transaction_tests::assert_refused(&refused, &["Revolve"]);
        drop(refused_window);
        assert!(crate::sketch_mode::tests::window::apply(
            &mut window,
            request
        ));
        let destination = root.path().join("ui.fcad");
        assert!(
            window
                .save(ferritecad_jobs::SaveTarget::As(destination))
                .published
        );

        let edit = root.path().join("edit.json");

        std::fs::write(
            &edit,
            ferritecad_fixtures::edit_request_json(&literal_changes).to_string(),
        )
        .expect("edit request");
        let cli = root.path().join("cli.fcad");
        let p = std::process::Command::new(ferritecad())
            .arg("edit")
            .arg(&source)
            .arg("--expect-version")
            .arg(reading.version.content.to_string())
            .arg("--request")
            .arg(&edit)
            .arg("-o")
            .arg(&cli)
            .arg("--json")
            .output()
            .expect("peer CLI");
        assert!(p.status.success(), "{p:?}");
        let ui = root.path().join("ui.fcad");
        assert_eq!(read_semantics(&ui), read_semantics(&cli));
        let a = Document::open_read_only(&ui).expect("UI");
        let b = Document::open_read_only(&cli).expect("CLI");
        crate::transaction_tests::assert_meta(a.meta(), b.meta());
        assert_eq!(a.objects().expect("objects"), b.objects().expect("objects"));
        assert_eq!(crate::test_names::names(&a), crate::test_names::names(&b));
        let original = Document::open_read_only(&source).expect("source");
        assert_eq!(
            crate::test_names::names(&a),
            crate::test_names::names(&original),
            "no new names"
        );
        original.close().expect("close");
        // The kernel's own volume: π·(8.5² − 3.5²)·10.
        let mut kernel = ferritecad_occt::OcctKernel::new().expect("kernel");
        let context = OperationContext::default();
        let built = ferritecad_eval::rebuild_cold(&a, &mut kernel, &context).expect("cold");
        let body = a
            .objects()
            .expect("objects")
            .iter()
            .find(|o| matches!(o.payload, ferritecad_document::ObjectPayload::Body(_)))
            .map(|o| o.id)
            .expect("Body");
        let body = built.shape(body).expect("one solid");
        let (_, volume) = kernel.shape_stats(body).expect("stats");
        let expected = std::f64::consts::PI * (8.5f64 * 8.5 - 3.5 * 3.5) * 10.;
        assert!((volume - expected).abs() < 1e-6 * expected, "{volume}");
        built.release_all(&mut kernel);
        a.close().expect("close");
        b.close().expect("close");
        let mut exported = Vec::new();
        for path in [&ui, &cli] {
            for (op, extension) in [("export-stl", "stl"), ("export-fbx", "fbx")] {
                let out = path.with_extension(extension);
                let p = std::process::Command::new(ferritecad())
                    .arg(op)
                    .arg(path)
                    .arg("-o")
                    .arg(&out)
                    .output()
                    .expect("export");
                assert!(p.status.success(), "{p:?}");
                exported.push(std::fs::read(&out).expect("bytes"));
            }
        }
        assert_eq!(exported[0], exported[2], "STL bytes");
        assert_eq!(
            exported[1], exported[3],
            "FBX bytes: same stored identities"
        );
        assert_eq!(std::fs::read(&source).expect("source"), bytes);
    }

    /// Scrolls the saved-object actions until `label` is fully visible, then
    /// clicks it through real pointer input.
    /// An independently issued CLI edit and Apply followed by Save As publish the same sector.
    #[test]
    fn native_revolve_angle_apply_save_as_and_cli_publish_identical_models() {
        use crate::creates::tests::{ferritecad, read_semantics};
        use ferritecad_document::{Document, ObjectPayload, RevolveExtent};
        use ferritecad_kernel::OperationContext;
        if !ferritecad_occt::is_available() {
            ferritecad_fixtures::native_dependencies(&[(false, "OCCT")]);
            return;
        }
        let root = tempfile::tempdir().expect("directory");
        let source = root.path().join("sector.fcad");
        let input = root.path().join("create.json");
        std::fs::write(
            &input,
            concat!(
                r#"{"request_version":2,"points_mm":[[4.25,1.5],[10.75,1.5],[10.75,6.5],"#,
                r#"[7.5,6.5],[7.5,16.25],[4.25,16.25]],"axis":"sketch_y","#,
                r#""extent":{"kind":"angle","degrees":137.5}}"#
            ),
        )
        .expect("request");
        let p = std::process::Command::new(ferritecad())
            .arg("create-sketch-revolve")
            .arg(&input)
            .arg("-o")
            .arg(&source)
            .arg("--json")
            .output()
            .expect("create");
        assert!(p.status.success(), "{p:?}");
        let bytes = std::fs::read(&source).expect("source");
        let loaded = {
            let mut k = ferritecad_occt::OcctKernel::new().expect("kernel");
            ferritecad_scene::snapshot_of(
                &source,
                &mut k,
                |k, b| k.import_step(b),
                &Default::default(),
                &OperationContext::default(),
            )
            .expect("accepted scene")
        };
        let reading =
            crate::sketch_facts::Source::from(loaded.edit_source.expect("accepted edit facts"));
        let angle = reading
            .expression_slots
            .iter()
            .find(|s| s.slot == ferritecad_document::ExpressionSlot::RevolveAngle)
            .expect("angle slot");
        assert_eq!(angle.refusal, None);
        assert_eq!(
            ferritecad_types::display_degrees(angle.expression.value()),
            137.5
        );
        let feature = angle.object;
        // §27F: the sector's coordinates are a separate, available edit.
        let sketch = crate::sketch_mode::tests::curve_edits::sketch_id(&reading);
        assert!(crate::sketch_mode::tests::curve_edits::begin(
            &mut Editor::default(),
            &source,
            &reading,
            sketch,
        ));
        assert!(reading.objects.iter().any(|o| matches!(&o.payload,
            ferritecad_document::ObjectPayload::Revolve(r)
                if o.id == feature && r.profile == sketch && matches!(&r.extent,
                    ferritecad_document::RevolveExtent::Partial {angle}
                        if angle.value().to_degrees()==137.5)
        )));

        let request = EditRequest {
            source: source.clone(),
            destination: PathBuf::new(),
            expected: reading.version,
            changes: vec![
                ferritecad_document::EditChange::constant(
                    feature,
                    ferritecad_document::ExpressionSlot::RevolveAngle,
                    220.0_f64.to_radians(),
                )
                .expect("angle"),
            ],
        };
        for occupied in [true, false] {
            let mut request = request.clone();
            request.destination =
                root.path()
                    .join(if occupied { "occupied.fcad" } else { "ui.fcad" });
            if occupied {
                std::fs::write(&request.destination, b"keep").expect("sentinel");
            }
            assert_eq!(crate::tests::apply::apply_and_save(request), !occupied);
            if occupied {
                assert_eq!(
                    std::fs::read(root.path().join("occupied.fcad")).expect("sentinel"),
                    b"keep"
                );
            }
        }

        // The peer CLI, the same request, the same source.
        let edit = root.path().join("angle.json");
        std::fs::write(&edit, format!(r#"{{"request_version":1,"changes":[{{"kind":"set_expression","object":"{feature}","slot":{{"kind":"revolve_angle"}},"value":220,"unit":"deg"}}]}}"#)).expect("request");
        let cli = root.path().join("cli.fcad");
        let p = std::process::Command::new(ferritecad())
            .arg("edit")
            .arg(&source)
            .arg("--expect-version")
            .arg(reading.version.content.to_string())
            .arg("--request")
            .arg(&edit)
            .arg("-o")
            .arg(&cli)
            .arg("--json")
            .output()
            .expect("peer CLI");
        assert!(p.status.success(), "{p:?}");
        let ui = root.path().join("ui.fcad");
        assert_eq!(read_semantics(&ui), read_semantics(&cli));
        let a = Document::open_read_only(&ui).expect("UI");
        let b = Document::open_read_only(&cli).expect("CLI");
        assert_eq!(a.objects().expect("objects"), b.objects().expect("objects"));
        assert_eq!(crate::test_names::names(&a), crate::test_names::names(&b));
        let original = Document::open_read_only(&source).expect("source");
        assert_eq!(
            crate::test_names::names(&a),
            crate::test_names::names(&original),
            "no new names"
        );
        original.close().expect("close");
        let revolve = a
            .objects()
            .expect("objects")
            .into_iter()
            .find_map(|o| match o.payload {
                ObjectPayload::Revolve(r) => Some(r),
                _ => None,
            })
            .expect("Revolve");
        assert!(matches!(revolve.extent,
            RevolveExtent::Partial { angle } if angle.value().to_degrees() == 220.0));
        a.close().expect("close");
        b.close().expect("close");
        let mut exported = Vec::new();
        for path in [&ui, &cli] {
            for (op, extension) in [("export-stl", "stl"), ("export-fbx", "fbx")] {
                let out = path.with_extension(extension);
                let p = std::process::Command::new(ferritecad())
                    .arg(op)
                    .arg(path)
                    .arg("-o")
                    .arg(&out)
                    .output()
                    .expect("export");
                assert!(p.status.success(), "{p:?}");
                exported.push(std::fs::read(&out).expect("bytes"));
            }
        }
        assert_eq!(exported[0], exported[2], "STL bytes");
        assert_eq!(
            exported[1], exported[3],
            "FBX bytes: same stored identities"
        );
        assert_eq!(std::fs::read(&source).expect("source"), bytes);
    }

    #[test]
    fn native_circle_edit_worker_and_cli_publish_equivalent_copies() {
        use crate::creates::tests::{ferritecad, read_semantics};
        use ferritecad_document::Document;
        if !ferritecad_occt::is_available() {
            ferritecad_fixtures::native_dependencies(&[(false, "OCCT")]);
            return;
        }
        let root = tempfile::tempdir().expect("directory");
        let (source, reading) = saved_circle(root.path());
        let bytes = std::fs::read(&source).expect("source");
        let modified = std::fs::metadata(&source)
            .expect("metadata")
            .modified()
            .expect("mtime");
        let id = crate::sketch_mode::tests::curve_edits::sketch_id(&reading);

        let (mut window, request) = crate::sketch_mode::tests::round_edits::edit(
            &source,
            id,
            [-4., 4.],
            &[6.75],
            false,
            || {},
        );
        assert!(crate::sketch_mode::tests::window::apply(
            &mut window,
            request.clone()
        ));
        assert!(
            window
                .save(ferritecad_jobs::SaveTarget::As(root.path().join("ui.fcad")))
                .published
        );

        // The peer CLI applies the same request to the same source.
        let input = root.path().join("edit.json");
        std::fs::write(
            &input,
            ferritecad_fixtures::edit_request_json(&request.changes).to_string(),
        )
        .expect("request");
        let cli = root.path().join("cli.fcad");
        let p = std::process::Command::new(ferritecad())
            .arg("edit")
            .arg(&source)
            .arg("--expect-version")
            .arg(reading.version.content.to_string())
            .arg("--request")
            .arg(&input)
            .arg("-o")
            .arg(&cli)
            .arg("--json")
            .output()
            .expect("peer CLI");
        assert!(p.status.success(), "{p:?}");

        // One source, one request: the two copies are the same document, with
        // the same identities. Only the instant each was written may differ.
        let ui = root.path().join("ui.fcad");
        assert_eq!(read_semantics(&ui), read_semantics(&cli));
        let a = Document::open_read_only(&ui).expect("UI");
        let b = Document::open_read_only(&cli).expect("CLI");
        assert_eq!(a.meta().document_id, b.meta().document_id);
        assert_eq!(a.objects().expect("objects"), b.objects().expect("objects"));
        assert_eq!(
            a.dependencies().expect("deps"),
            b.dependencies().expect("deps")
        );
        assert_eq!(crate::test_names::names(&a), crate::test_names::names(&b));
        a.close().expect("close");
        b.close().expect("close");

        let mut meshes = Vec::new();
        let mut fbxs = Vec::new();
        for (path, name) in [(&ui, "circle-edit-ui"), (&cli, "circle-edit-cli")] {
            for (op, extension) in [("export-stl", "stl"), ("export-fbx", "fbx")] {
                let out = path.with_extension(extension);
                let p = std::process::Command::new(ferritecad())
                    .arg(op)
                    .arg(path)
                    .arg("-o")
                    .arg(&out)
                    .output()
                    .expect("export");
                assert!(p.status.success(), "{p:?}");
                if extension == "stl" {
                    meshes.push(std::fs::read(&out).expect("STL"));
                } else {
                    fbxs.push(std::fs::read(&out).expect("FBX"));
                    if let Some(dir) = std::env::var_os("FCAD_CIRCLE_ARTIFACTS") {
                        // Read by the pinned ufbx reader in the same CI job.
                        let dir = std::path::Path::new(&dir);
                        std::fs::create_dir_all(dir).expect("artifact directory");
                        std::fs::copy(&out, dir.join(format!("{name}.fbx"))).expect("artifact");
                    }
                }
            }
        }
        assert_eq!(meshes[0], meshes[1], "one geometry, two copies");
        assert_eq!(fbxs[0], fbxs[1], "same stored identities, same FBX");
        assert_eq!(std::fs::read(&source).expect("source"), bytes);
        assert_eq!(
            std::fs::metadata(&source)
                .expect("metadata")
                .modified()
                .expect("mtime"),
            modified
        );
    }

    /// A real §25L source and the accepted reading a form may read facts from.
    fn saved_annulus(root: &Path) -> (PathBuf, crate::sketch_facts::Source) {
        use crate::creates::tests::ferritecad;
        let source = root.join("original.fcad");
        let input = root.join("create.json");
        std::fs::write(
            &input,
            concat!(
                r#"{"schema_version":1,"center_mm":[12.0,-7.0],"#,
                r#""outer_radius_mm":10.0,"inner_radius_mm":4.0,"height_mm":15.0}"#
            ),
        )
        .expect("input");
        let p = std::process::Command::new(ferritecad())
            .arg("create-annular-extrude")
            .arg(&input)
            .arg("-o")
            .arg(&source)
            .arg("--json")
            .output()
            .expect("create");
        assert!(p.status.success(), "{p:?}");
        let loaded = {
            let mut k = ferritecad_occt::OcctKernel::new().expect("kernel");
            ferritecad_scene::snapshot_of(
                &source,
                &mut k,
                |k, b| k.import_step(b),
                &Default::default(),
                &ferritecad_kernel::OperationContext::default(),
            )
            .expect("accepted scene")
        };
        (
            source,
            crate::sketch_facts::Source::from(loaded.edit_source.expect("accepted edit facts")),
        )
    }

    #[test]
    fn native_annulus_edit_worker_and_cli_publish_equivalent_copies() {
        use crate::creates::tests::{ferritecad, read_semantics};
        use ferritecad_document::Document;
        if !ferritecad_occt::is_available() {
            ferritecad_fixtures::native_dependencies(&[(false, "OCCT")]);
            return;
        }
        let root = tempfile::tempdir().expect("directory");
        let (source, reading) = saved_annulus(root.path());
        let bytes = std::fs::read(&source).expect("source");
        let modified = std::fs::metadata(&source)
            .expect("metadata")
            .modified()
            .expect("mtime");
        let id = crate::sketch_mode::tests::curve_edits::sketch_id(&reading);

        let (mut window, request) = crate::sketch_mode::tests::round_edits::edit(
            &source,
            id,
            [-4., 4.],
            &[6.75, 2.125],
            false,
            || {},
        );
        assert!(crate::sketch_mode::tests::window::apply(
            &mut window,
            request.clone()
        ));
        assert!(
            window
                .save(ferritecad_jobs::SaveTarget::As(root.path().join("ui.fcad")))
                .published
        );

        // The peer CLI applies the same request to the same source.
        let input = root.path().join("edit.json");
        std::fs::write(
            &input,
            ferritecad_fixtures::edit_request_json(&request.changes).to_string(),
        )
        .expect("request");
        let cli = root.path().join("cli.fcad");
        let p = std::process::Command::new(ferritecad())
            .arg("edit")
            .arg(&source)
            .arg("--expect-version")
            .arg(reading.version.content.to_string())
            .arg("--request")
            .arg(&input)
            .arg("-o")
            .arg(&cli)
            .arg("--json")
            .output()
            .expect("peer CLI");
        assert!(p.status.success(), "{p:?}");

        // One source, one request: the two copies are the same document, with
        // the same identities. Only the instant each was written may differ.
        let ui = root.path().join("ui.fcad");
        assert_eq!(read_semantics(&ui), read_semantics(&cli));
        let a = Document::open_read_only(&ui).expect("UI");
        let b = Document::open_read_only(&cli).expect("CLI");
        assert_eq!(a.meta().document_id, b.meta().document_id);
        assert_eq!(a.objects().expect("objects"), b.objects().expect("objects"));
        assert_eq!(
            a.dependencies().expect("deps"),
            b.dependencies().expect("deps")
        );
        assert_eq!(crate::test_names::names(&a), crate::test_names::names(&b));
        a.close().expect("close");
        b.close().expect("close");

        let mut meshes = Vec::new();
        let mut fbxs = Vec::new();
        for (path, name) in [(&ui, "annulus-edit-ui"), (&cli, "annulus-edit-cli")] {
            for (op, extension) in [("export-stl", "stl"), ("export-fbx", "fbx")] {
                let out = path.with_extension(extension);
                let p = std::process::Command::new(ferritecad())
                    .arg(op)
                    .arg(path)
                    .arg("-o")
                    .arg(&out)
                    .output()
                    .expect("export");
                assert!(p.status.success(), "{p:?}");
                if extension == "stl" {
                    meshes.push(std::fs::read(&out).expect("STL"));
                } else {
                    fbxs.push(std::fs::read(&out).expect("FBX"));
                    if let Some(dir) = std::env::var_os("FCAD_ANNULUS_EDIT_ARTIFACTS") {
                        // Read by the pinned ufbx reader in the same CI job.
                        let dir = std::path::Path::new(&dir);
                        std::fs::create_dir_all(dir).expect("artifact directory");
                        std::fs::copy(&out, dir.join(format!("{name}.fbx"))).expect("artifact");
                    }
                }
            }
        }
        assert_eq!(meshes[0], meshes[1], "one geometry, two copies");
        assert_eq!(fbxs[0], fbxs[1], "same stored identities, same FBX");
        assert_eq!(std::fs::read(&source).expect("source"), bytes);
        assert_eq!(
            std::fs::metadata(&source)
                .expect("metadata")
                .modified()
                .expect("mtime"),
            modified
        );
    }

    #[test]
    fn native_saved_sketch_draft_and_cli_preserve_same_model() {
        saved_sketch_and_cli(false);
    }
    pub(super) fn saved_sketch_and_cli(drag: bool) {
        saved_sketch_and_cli_history(drag, 0);
    }
    #[test]
    fn native_cut_base_widgets_worker_cli_preserve_draft() {
        saved_sketch_and_cli_history(false, 4);
        saved_sketch_and_cli_history(false, 16);
    }
    fn saved_sketch_and_cli_history(drag: bool, cuts: usize) {
        use crate::creates::tests::{ferritecad, read_semantics};
        use ferritecad_document::Document;
        use ferritecad_kernel::OperationContext;
        if !ferritecad_occt::is_available() {
            ferritecad_fixtures::native_dependencies(&[(false, "OCCT")]);
            return;
        }
        let root = tempfile::tempdir().expect("directory");
        let source = root.path().join("original.fcad");
        let input = root.path().join("L.json");
        let json = if cuts == 0 {
            r#"{"request_version":1,"points_mm":[[0,0],[60,0],[60,20],[20,20],[20,40],[0,40]],"height_mm":10}"#
        } else {
            r#"{"request_version":1,"points_mm":[[0,0],[60,0],[60,40],[0,40]],"height_mm":10}"#
        };
        std::fs::write(&input, json).expect("input");
        let p = std::process::Command::new(ferritecad())
            .arg("create-sketch-extrude")
            .arg(&input)
            .arg("-o")
            .arg(&source)
            .arg("--json")
            .output()
            .expect("create");
        assert!(p.status.success(), "{p:?}");
        if cuts > 0 {
            let mut d = Document::open(&source).expect("doc");
            let body = crate::sketch_facts::Source::read(&d)
                .expect("catalog")
                .cut_bodies[0]
                .body;
            for i in 0..cuts {
                let slot = (i * 7) % 16;
                let tool = crate::feature_facts::CircularCut {
                    center_mm: [
                        if i + 1 == cuts {
                            55.
                        } else {
                            6. + (slot % 4) as f64 * 14.
                        },
                        5. + (slot / 4) as f64 * 9.,
                    ],
                    radius_mm: 1. + (i % 3) as f64 * 0.1,
                    extent: crate::feature_facts::CutExtent::Blind {
                        depth_mm: if i % 2 == 0 { 10. } else { 3. + (i % 4) as f64 },
                    },
                };
                let p = ferritecad_fixtures::feature_changes::circular_tool(
                    &d,
                    body,
                    tool.center_mm,
                    tool.radius_mm,
                    tool.extent.end().expect("end"),
                )
                .expect("tool")
                .changes;
                d.write_changes(&p).expect("cut");
            }
            d.close().expect("close");
        }
        if drag {
            super::drag_tests::attach_source_claim(&source);
        }
        let bytes = std::fs::read(&source).expect("source");
        let modified = std::fs::metadata(&source)
            .expect("metadata")
            .modified()
            .expect("mtime");
        let loaded = {
            let mut k = ferritecad_occt::OcctKernel::new().expect("kernel");
            ferritecad_scene::snapshot_of(
                &source,
                &mut k,
                |k, b| k.import_step(b),
                &Default::default(),
                &OperationContext::default(),
            )
            .expect("accepted scene")
        };
        let reading =
            crate::sketch_facts::Source::from(loaded.edit_source.expect("accepted edit facts"));
        if cuts > 0 {
            let (probe, request, literal_changes) = crate::sketch_mode::tests::curve_edits::polygon(
                &source,
                &[[0., 0.], [55.5, 0.], [55.5, 40.], [0., 40.]],
            );
            assert_eq!(
                request.changes, literal_changes,
                "the rebuild judges the Cut"
            );
            assert_eq!(std::fs::read(&source).expect("source"), bytes);
            drop(probe);
        }
        let literal: &[[f64; 2]] = if cuts == 0 {
            &[
                [0., 0.],
                [80., 0.],
                [80., 20.],
                [20., 20.],
                [20., 40.],
                [0., 40.],
            ]
        } else {
            &[[0., 0.], [80., 0.], [80., 40.], [0., 40.]]
        };
        let (mut window, request, literal_changes) =
            crate::sketch_mode::tests::curve_edits::polygon(&source, literal);
        assert_eq!(request.expected, reading.version);
        assert!(crate::sketch_mode::tests::window::apply(
            &mut window,
            request
        ));
        let destination = root.path().join("ui.fcad");
        assert!(
            window
                .save(ferritecad_jobs::SaveTarget::As(destination))
                .published
        );
        // IDs and finite numeric coordinates only; process JSON assertions live
        // in the CLI suite, avoiding an application dependency just for a test.

        std::fs::write(
            &input,
            ferritecad_fixtures::edit_request_json(&literal_changes).to_string(),
        )
        .expect("request");
        let cli = root.path().join("cli.fcad");
        let p = std::process::Command::new(ferritecad())
            .arg("edit")
            .arg(&source)
            .arg("--expect-version")
            .arg(reading.version.content.to_string())
            .arg("--request")
            .arg(input)
            .arg("-o")
            .arg(&cli)
            .arg("--json")
            .output()
            .expect("peer CLI");
        assert!(p.status.success(), "{p:?}");
        let ui = root.path().join("ui.fcad");
        if cuts == 0 {
            assert_eq!(
                read_semantics(&ui),
                read_semantics(&cli),
                "same source: all identities and semantic relationships identical"
            );
        } // Cut names may repeat; the complete UUID-keyed objects/refs follow.
        let a = Document::open_read_only(&ui).expect("UI");
        let b = Document::open_read_only(&cli).expect("CLI");
        crate::transaction_tests::assert_meta(a.meta(), b.meta());
        assert_eq!(a.objects().expect("objects"), b.objects().expect("objects"));
        assert_eq!(
            a.dependencies().expect("deps"),
            b.dependencies().expect("deps")
        );
        assert_eq!(crate::test_names::names(&a), crate::test_names::names(&b));
        if drag {
            super::drag_tests::verify_publications(&source, &ui, &cli);
        }
        if cuts > 0 {
            for format in ["stl", "fbx"] {
                let mut exports = Vec::new();
                for model in [&ui, &cli] {
                    let output = model.with_extension(format);
                    let p = std::process::Command::new(ferritecad())
                        .arg(format!("export-{format}"))
                        .arg(model)
                        .arg("-o")
                        .arg(&output)
                        .arg("--json")
                        .output()
                        .expect("export");
                    assert!(p.status.success(), "{p:?}");
                    exports.push(std::fs::read(output).expect("bytes"));
                }
                assert_eq!(exports[0], exports[1], "worker and fresh CLI {format}");
            }
        }
        assert_eq!(std::fs::read(&source).expect("source"), bytes);
        assert_eq!(
            std::fs::metadata(&source)
                .expect("metadata")
                .modified()
                .expect("mtime"),
            modified
        );
    }

    fn painted(out: &egui::FullOutput, text: &str) -> bool {
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains(text)))
    }

    /// §28J, native: the widgets' request through the app's worker and the
    /// same edit through the shipped `edit` publish one document
    /// under two Fillets: every SQL cell equal with no identifier mapped, and
    /// byte-identical STL and FBX. The Fillet radius test covers recovery after a failed Open.
    #[test]
    fn native_two_fillet_base_sketch_worker_and_cli_publish_the_same_part() {
        use crate::creates::tests::ferritecad;
        if !ferritecad_occt::is_available() {
            ferritecad_fixtures::native_dependencies(&[(false, "OCCT")]);
            return;
        }
        let (root, path, reading) = crate::fillets::tests::rounded_twice(2.375, 3.0625);
        let before = std::fs::read(&path).expect("source");
        let (mut window, request, literal_changes) =
            crate::sketch_mode::tests::curve_edits::plate(&path);
        assert!(crate::sketch_mode::tests::window::apply(
            &mut window,
            request
        ));
        let ui = root.path().join("worker.fcad");
        assert!(
            window
                .save(ferritecad_jobs::SaveTarget::As(ui.clone()))
                .published
        );

        let input = root.path().join("request.json");

        std::fs::write(
            &input,
            ferritecad_fixtures::edit_request_json(&literal_changes).to_string(),
        )
        .expect("request");
        let peer = root.path().join("peer.fcad");
        let out = std::process::Command::new(ferritecad())
            .arg("edit")
            .arg(&path)
            .arg("--expect-version")
            .arg(reading.version.content.to_string())
            .arg("--request")
            .arg(&input)
            .arg("-o")
            .arg(&peer)
            .arg("--json")
            .output()
            .expect("peer");
        assert!(out.status.success(), "{out:?}");
        crate::fillets::tests::same_radius_publication(&path, &ui, &peer);
        assert_eq!(std::fs::read(&path).expect("source"), before);
    }

    /// §28D, native: the widgets' request through the app's worker and the
    /// same edit through the shipped `edit` publish one document:
    /// every SQL cell equal with no identifier mapped (nothing is minted), and
    /// byte-identical STL and FBX. The Fillet radius test covers recovery after a failed Open.
    #[test]
    fn native_fillet_base_sketch_widgets_worker_and_cli_publish_the_same_part() {
        use crate::creates::tests::ferritecad;
        if !ferritecad_occt::is_available() {
            ferritecad_fixtures::native_dependencies(&[(false, "OCCT")]);
            return;
        }
        let (root, path, reading) = crate::fillets::tests::rounded(2.375);
        let before = std::fs::read(&path).expect("source");
        let (mut window, request, literal_changes) =
            crate::sketch_mode::tests::curve_edits::plate(&path);
        assert!(crate::sketch_mode::tests::window::apply(
            &mut window,
            request
        ));
        let ui = root.path().join("worker.fcad");
        assert!(
            window
                .save(ferritecad_jobs::SaveTarget::As(ui.clone()))
                .published
        );

        let input = root.path().join("request.json");

        std::fs::write(
            &input,
            ferritecad_fixtures::edit_request_json(&literal_changes).to_string(),
        )
        .expect("request");
        let peer = root.path().join("peer.fcad");
        let out = std::process::Command::new(ferritecad())
            .arg("edit")
            .arg(&path)
            .arg("--expect-version")
            .arg(reading.version.content.to_string())
            .arg("--request")
            .arg(&input)
            .arg("-o")
            .arg(&peer)
            .arg("--json")
            .output()
            .expect("peer");
        assert!(out.status.success(), "{out:?}");
        let (left, right) = (
            crate::fillets::tests::tables(&ui),
            crate::fillets::tests::tables(&peer),
        );
        assert_eq!(
            left.keys().collect::<Vec<_>>(),
            right.keys().collect::<Vec<_>>()
        );
        for (table, (columns, rows)) in &left {
            let (theirs_columns, theirs) = &right[table];
            assert_eq!(columns, theirs_columns);
            assert_eq!(rows.len(), theirs.len(), "{table} rows");
            for (l, r) in rows.iter().zip(theirs) {
                for (i, column) in columns.iter().enumerate() {
                    if table == "meta" && column == "modified_at" {
                        continue;
                    }
                    assert_eq!(l[i], r[i], "{table}.{column} differs");
                }
            }
        }
        for format in ["stl", "fbx"] {
            let mut exports = Vec::new();
            for model in [&ui, &peer] {
                let output = model.with_extension(format);
                let p = std::process::Command::new(ferritecad())
                    .arg(format!("export-{format}"))
                    .arg(model)
                    .arg("-o")
                    .arg(&output)
                    .arg("--json")
                    .output()
                    .expect("export");
                assert!(p.status.success(), "{p:?}");
                exports.push(std::fs::read(output).expect("bytes"));
            }
            assert_eq!(exports[0], exports[1], "worker and CLI {format}");
        }
        assert_eq!(std::fs::read(&path).expect("source"), before);
    }

    /// §29C, native: the widgets' request through the app's worker and the same
    /// edit through the shipped `edit` publish one document: every
    /// SQL cell equal with no identifier mapped, and byte-identical STL and FBX.
    /// Copy failure recovery is covered by the saved Fillet radius form.
    #[test]
    fn native_chamfer_base_sketch_widgets_worker_and_cli_publish_the_same_part() {
        use crate::creates::tests::ferritecad;
        if !ferritecad_occt::is_available() {
            ferritecad_fixtures::native_dependencies(&[(false, "OCCT")]);
            return;
        }
        let (root, path, reading) = crate::chamfers::tests::chamfered(2.375);
        let before = std::fs::read(&path).expect("source");
        let (mut window, request, literal_changes) =
            crate::sketch_mode::tests::curve_edits::plate(&path);
        assert!(crate::sketch_mode::tests::window::apply(
            &mut window,
            request
        ));
        let ui = root.path().join("worker.fcad");
        assert!(
            window
                .save(ferritecad_jobs::SaveTarget::As(ui.clone()))
                .published
        );

        let input = root.path().join("request.json");

        std::fs::write(
            &input,
            ferritecad_fixtures::edit_request_json(&literal_changes).to_string(),
        )
        .expect("request");
        let peer = root.path().join("peer.fcad");
        let out = std::process::Command::new(ferritecad())
            .arg("edit")
            .arg(&path)
            .arg("--expect-version")
            .arg(reading.version.content.to_string())
            .arg("--request")
            .arg(&input)
            .arg("-o")
            .arg(&peer)
            .arg("--json")
            .output()
            .expect("peer");
        assert!(out.status.success(), "{out:?}");
        let (left, right) = (
            crate::fillets::tests::tables(&ui),
            crate::fillets::tests::tables(&peer),
        );
        assert_eq!(
            left.keys().collect::<Vec<_>>(),
            right.keys().collect::<Vec<_>>()
        );
        for (table, (columns, rows)) in &left {
            let (theirs_columns, theirs) = &right[table];
            assert_eq!(columns, theirs_columns);
            assert_eq!(rows.len(), theirs.len(), "{table} rows");
            for (l, r) in rows.iter().zip(theirs) {
                for (i, column) in columns.iter().enumerate() {
                    if table == "meta" && column == "modified_at" {
                        continue;
                    }
                    assert_eq!(l[i], r[i], "{table}.{column} differs");
                }
            }
        }
        for format in ["stl", "fbx"] {
            let mut exports = Vec::new();
            for model in [&ui, &peer] {
                let output = model.with_extension(format);
                let p = std::process::Command::new(ferritecad())
                    .arg(format!("export-{format}"))
                    .arg(model)
                    .arg("-o")
                    .arg(&output)
                    .arg("--json")
                    .output()
                    .expect("export");
                assert!(p.status.success(), "{p:?}");
                exports.push(std::fs::read(output).expect("bytes"));
            }
            assert_eq!(exports[0], exports[1], "worker and CLI {format}");
        }
        assert_eq!(std::fs::read(&path).expect("source"), before);
    }

    pub(crate) fn click_label(ctx: &egui::Context, e: &mut Editor, label: &str) {
        let out = frame(ctx, e, vec![]);
        click(ctx, e, text_at(&out, label));
    }
}

#[cfg(test)]
#[path = "sketch/analytic_tests.rs"]
pub(crate) mod analytic_tests;
#[cfg(test)]
#[path = "sketch/drag_tests.rs"]
pub(crate) mod drag_tests;
#[cfg(test)]
#[path = "sketch/guide_tests.rs"]
pub(crate) mod guide_tests;
#[cfg(test)]
#[path = "sketch/navigation_tests.rs"]
pub(crate) mod navigation_tests;
#[cfg(test)]
#[path = "sketch/object_snap_tests.rs"]
pub(crate) mod object_snap_tests;
