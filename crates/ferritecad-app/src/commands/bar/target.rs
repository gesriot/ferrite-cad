// SPDX-License-Identifier: MIT
//! The first page of a command lives in the same tab as its parameter form.
use super::*;
use crate::commands::Access;
use ferritecad_viewport::{Camera, Hovered, PixelRect};

impl Scene<'_> {
    pub(super) fn hidden(&self, id: ObjectId) -> bool {
        self.offers.iter().zip(self.definitions).any(|(offer, item)| {
            matches!(offer, ferritecad_ui::RowVisibility::Show(_))
                && matches!(item, ferritecad_ui::Selected::Body { object, .. } if *object == id.to_string())
        })
    }
}

impl Tool {
    fn sketch(self) -> bool {
        matches!(
            self,
            Sketch | Extrude | Revolve | Loft | Sweep | Helix | Rib | Boss | Hole
        )
    }

    fn hint(self) -> &'static str {
        self.hint_in(Language::English)
    }

    fn hint_in(self, lang: Language) -> &'static str {
        match self {
            Hole => tr!(lang, "Click a sketch with hole centres."),
            Boss => tr!(lang, "Click a sketch with boss centres."),
            Rib => tr!(lang, "Click an open sketch between walls."),
            Fillet | Chamfer => tr!(lang, "Click edges on one body."),
            Lip => tr!(lang, "Click the flat end of the housing wall."),
            Snap => tr!(lang, "Click the mounting face for the hook."),
            Joint => tr!(lang, "Click the flat end of the first plate."),
            Grid => tr!(lang, "Click a flat face for the grid."),
            Thread => tr!(lang, "Click a cylindrical shaft or hole wall."),
            Shell | Draft | DeleteFaces | MoveFaces => tr!(lang, "Click faces on one body."),
            NewSketch => tr!(lang, "Click a base plane or a planar face."),
            _ if self.sketch() => tr!(lang, "Click a sketch."),
            _ => tr!(lang, "Click a body."),
        }
    }
}

impl<'a> Context<'_, 'a> {
    // A selected input still takes the direct route. Only input failures can
    // enter the chooser. A busy or stale document cannot start a second edit.
    pub(super) fn resolve(&self, tool: Tool) -> Result<Start<'a>, String> {
        let direct = self.resolve_input(tool);
        if direct.is_ok()
            && tool.sketch()
            && self.row.is_none()
            && matches!(self.pick, Pick::None)
            && !self.scene.definitions.is_empty()
        {
            return Ok(Start::Choose(tool, None));
        }
        if direct.is_ok()
            || self.scene.document.is_none()
            || !(tool.sketch()
                || matches!(
                    tool,
                    NewSketch
                        | Fillet
                        | Chamfer
                        | Shell
                        | Draft
                        | DeleteFaces
                        | Thread
                        | Lip
                        | Snap
                        | Joint
                        | Grid
                        | MoveFaces
                        | Cut
                        | Move
                        | Scale
                        | Copy
                        | Split
                        | Pattern
                        | Mirror
                ))
        {
            return direct;
        }
        let Some(source) = self.scene.edit_source else {
            return direct;
        };
        super::super::editing_available(source, self.idle).map_err(|e| self.err(e))?;
        if tool.sketch()
            && !self
                .scene
                .sketches
                .is_some_and(|s| s.matches_version(source.version))
        {
            return direct;
        }
        let problem = if matches!(tool, Hole | Boss)
            && self.row.is_some()
            && let Ok(id) = self.sketch(source)
        {
            direct
                .err()
                .map(|reason| format!("{} · {reason}", source.object_name(id)))
        } else {
            None
        };
        Ok(Start::Choose(tool, problem))
    }
}

#[derive(Debug)]
enum Input {
    Row(ModelKey),
    Picture,
}

#[derive(Debug)]
pub(crate) struct Target {
    tool: Tool,
    input: Option<Input>,
    refused_sketch: Option<ObjectId>,
    problem: Option<String>,
}

impl Target {
    pub(super) fn new(tool: Tool, problem: Option<String>) -> Self {
        Self {
            tool,
            input: None,
            refused_sketch: None,
            problem,
        }
    }

    pub(crate) fn plane(&self) -> bool {
        self.tool == NewSketch
    }

    pub(crate) fn sketch(&self) -> bool {
        self.tool.sketch()
    }

    pub(crate) fn row(&mut self, row: ModelKey) {
        self.input = Some(Input::Row(row));
    }
    pub(crate) fn picture(&mut self) {
        self.input = Some(Input::Picture);
    }

    pub(crate) fn drawing(&mut self, id: Option<ObjectId>) {
        if let Some(id) = id {
            self.row((id, None, None));
        } else {
            self.refused_sketch = None;
            self.problem = Some(self.tool.hint().into());
        }
    }

    fn resolve<'a>(
        &self,
        scene: &Scene<'a>,
        input: Input,
        lang: Language,
    ) -> Result<Start<'a>, String> {
        let mut context = Context::new(scene, None, Ok(Access::Idle)).with_language(lang);
        match input {
            Input::Row(row) => context.row = Some(row),
            Input::Picture => {
                match (self.tool, scene.pick) {
                    (Fillet | Chamfer, Pick::Edge(..))
                    | (
                        Shell | Draft | DeleteFaces | MoveFaces | Thread | Lip | Snap | Joint
                        | Grid | NewSketch,
                        Pick::Face(..),
                    ) => {}
                    (
                        Fillet | Chamfer | Shell | Draft | DeleteFaces | MoveFaces | Thread | Lip
                        | Snap | Joint | Grid | NewSketch,
                        _,
                    )
                    | (_, Pick::None | Pick::Other) => return Err(self.tool.hint_in(lang).into()),
                    _ => {}
                }
                context.pick = scene.pick;
            }
        }
        match context.resolve_input(self.tool)? {
            Start::Choose(..) => Err(self.tool.hint_in(lang).into()),
            start => Ok(start),
        }
    }

    pub(crate) fn form(ui: &mut egui::Ui, scene: &Scene<'_>, editor: &mut Editor, running: bool) {
        let lang = Language::from_ui(ui);
        let Some(mut target) = editor.target.take() else {
            return;
        };
        // The short support chooser must preserve the inspector width for
        // the next form, including its plane and offset controls.
        if target.plane() {
            ui.set_min_width(ui.available_width());
        }
        // Escape wins even when a fast pick is waiting for this frame.
        if !running
            && ui.is_enabled()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            ui.ctx().request_repaint();
            return;
        }
        if !running && let Some(input) = target.input.take() {
            target.refused_sketch = match &input {
                Input::Row(row)
                    if matches!(target.tool, Extrude | Revolve | Sweep | Loft | Helix) =>
                {
                    Some(row.0)
                }
                _ => None,
            };
            match Press(target.resolve(scene, input, lang), target.tool, lang).open(scene, editor) {
                Ok(()) => {
                    ui.ctx().request_repaint();
                    return;
                }
                Err(reason) => target.problem = Some(reason),
            }
        }
        ui.heading(target.tool.command().name.get(lang).trim_end_matches('…'));
        ui.label(target.tool.hint_in(lang));
        if target.plane() {
            let mut selected = None;
            ui.horizontal_wrapped(|ui| {
                for base in crate::sketch_mode::BasePlane::ALL {
                    if ui
                        .add_enabled(!running, egui::Button::new(base.name()))
                        .clicked()
                    {
                        selected = Some(base);
                    }
                }
            });
            if let (Some(base), Some(path), Some(source)) =
                (selected, scene.document, scene.edit_source)
                && editor.viewport.begin_base_in(path, source, base, lang)
            {
                ui.ctx().request_repaint();
                return;
            }
        }
        if target.sketch() {
            ui.small(if matches!(target.tool, Extrude | Revolve) {
                tr!(
                    lang,
                    "Click inside a region or click a line for the whole sketch."
                )
            } else {
                tr!(
                    lang,
                    "Click a line or a closed region to use the whole sketch."
                )
            });
        }
        ui.small(tr!(lang, "You can also choose a row in Model."));
        if let Some(reason) = &target.problem {
            ui.colored_label(
                ui.visuals().error_fg_color,
                phrases::translate_refusal(lang, reason).as_ref(),
            );
            if let Some(id) = target.refused_sketch {
                crate::references::repair_link(ui, scene, id);
            }
        }
        if ui
            .add_enabled(!running, egui::Button::new(tr!(lang, "Cancel")))
            .clicked()
        {
            ui.ctx().request_repaint();
        } else {
            editor.target = Some(target);
        }
    }

    fn accepts(&self, hit: Hovered) -> bool {
        match self.tool {
            Fillet | Chamfer => matches!(hit, Hovered::Edge(_)),
            Shell | Draft | DeleteFaces | MoveFaces | Thread | Lip | Snap | Joint | Grid
            | NewSketch => {
                matches!(hit, Hovered::Face(_))
            }
            _ => !self.sketch() && hit != Hovered::Nothing,
        }
    }
}

impl Editor {
    pub(crate) fn command_hover(
        &mut self,
        hit: Hovered,
        scene: &crate::LiveScene<crate::PreparedSnapshot>,
    ) -> Hovered {
        let snapshot = scene.prepared.snapshot();
        if let Some(t) = &self.target {
            let named = match hit {
                Hovered::Edge(e) if matches!(t.tool, Fillet | Chamfer) => {
                    scene.edges.of(e, snapshot).len() == 1
                }
                Hovered::Face(f)
                    if matches!(
                        t.tool,
                        Shell
                            | Draft
                            | DeleteFaces
                            | MoveFaces
                            | Thread
                            | Lip
                            | Snap
                            | Joint
                            | Grid
                            | NewSketch
                    ) =>
                {
                    let unique = scene.faces.of(f, snapshot).len() == 1;
                    if t.plane() && unique {
                        let Some(pick) = snapshot
                            .definition_of_face(f)
                            .and_then(|row| snapshot.pick_of(row))
                        else {
                            return Hovered::Nothing;
                        };
                        let selection = Selection::at(
                            pick,
                            f,
                            ferritecad_viewport::EdgePickId::NOTHING,
                            ferritecad_viewport::VertexPickId::NOTHING,
                            snapshot,
                            &scene.faces,
                            &scene.edges,
                            &scene.vertices,
                        );
                        matches!(selection, Selection::Face(face) if face.sketch_plane().is_some())
                    } else {
                        unique
                    }
                }
                _ => true,
            };
            if !named
                || !t.accepts(hit)
                || !matches!(
                    hit.definition(snapshot)
                        .and_then(|i| scene.catalogue.get(i))
                        .map(|r| &r.item),
                    Some(SceneItem::Body(_))
                )
            {
                return Hovered::Nothing;
            }
        }
        if let Some(picker) = self.picker()
            && (picker.mismatch(hit).is_some() || !picker.owns(hit, scene))
        {
            return Hovered::Nothing;
        }
        hit
    }

    pub(crate) fn paint_target(
        &mut self,
        ctx: &egui::Context,
        camera: &Camera,
        region: PixelRect,
        scene: &Scene<'_>,
        hit: Hovered,
    ) {
        if self.target.is_none() && self.picker().is_none() {
            return;
        }
        let scale = ctx.pixels_per_point();
        let origin = egui::pos2(region.x() as f32, region.y() as f32) / scale;
        let clip = egui::Rect::from_min_size(
            origin,
            egui::vec2(region.width() as f32, region.height() as f32) / scale,
        );
        let cursor = ctx.pointer_hover_pos().filter(|p| clip.contains(*p));
        let painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(clip);
        let lang = Language::of(ctx);
        let reason = if let Some(t) = &self.target {
            if t.plane() {
                return;
            }
            if t.sketch()
                && let Some(drawings) = scene.sketches
            {
                let candidate = cursor.and_then(|p| {
                    drawings.pick(
                        camera,
                        [p.x - origin.x, p.y - origin.y].map(|x| f64::from(x * scale)),
                        scale,
                    )
                });
                let resolved =
                    candidate.map(|(id, _)| t.resolve(scene, Input::Row((id, None, None)), lang));
                let hot = candidate
                    .filter(|_| matches!(resolved, Some(Ok(_))))
                    .map(|(id, curve)| (id, curve.filter(|_| matches!(t.tool, Extrude | Revolve))));
                drawings.highlight(camera, &painter, origin, scale, hot);
                resolved.map_or_else(|| Some(t.tool.hint_in(lang).to_owned()), Result::err)
            } else {
                (!t.accepts(hit)).then(|| t.tool.hint_in(lang).to_owned())
            }
        } else {
            self.picker()
                .and_then(|p| p.mismatch(hit))
                .map(str::to_owned)
        };
        if let (Some(cursor), Some(reason)) = (cursor, reason) {
            let text = painter.layout(
                reason,
                egui::FontId::proportional(13.),
                egui::Color32::WHITE,
                clip.width().min(250.),
            );
            let bounds = clip.shrink(5.);
            let at = (cursor + egui::vec2(16., 20.))
                .min(bounds.max - text.size())
                .max(bounds.min);
            painter.rect_filled(
                egui::Rect::from_min_size(at, text.size()).expand(4.),
                4.,
                egui::Color32::from_gray(37),
            );
            painter.galley(at, text, egui::Color32::WHITE);
        }
    }
}
