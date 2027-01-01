// SPDX-License-Identifier: MIT
use super::*;
use crate::{
    LiveScene, PreparedSnapshot, Renderer, ViewportInput, commands::bar::Pick, feature_input,
};
use ferritecad_document::invert_rigid;
use ferritecad_types::Result;

impl Editor {
    pub fn drop_part(&mut self, path: PathBuf) {
        self.update = None;
        self.chosen(path);
    }
    pub fn inserting(&self) -> bool {
        matches!(self.mode, Mode::Insert)
    }
    pub fn focused(&self) -> bool {
        self.editing.is_some() || self.basis != Transform::IDENTITY
    }
    pub fn follow_pick(&mut self, source: &Source, pick: Pick<'_>) {
        if let Pick::Face(body, ..) | Pick::Body(body) | Pick::Edge(body, ..) = pick
            && let Some(id) = self.picked
            && let Some(a) = &source.assembly
            && let Some(c) = a.instance(id).and_then(|i| a.component(i.component))
            && matches!(c.source, ComponentSource::LocalBody { body: b } if body == b)
        {
            self.editing = Some(id);
        }
    }

    pub fn view<P>(
        &self,
        scene: &LiveScene<P>,
        snapshot: &RenderSnapshot,
    ) -> Result<Option<(Transform, usize)>> {
        let Some(id) = self.editing else {
            return Ok(None);
        };
        let Some(world) = scene
            .edit_source
            .as_ref()
            .and_then(|s| s.instance_world.get(&id))
        else {
            return Ok(None);
        };
        let Some(draw) =
            (0..snapshot.draws().len()).find(|&d| scene.faces.occurrence(d, snapshot) == Some(id))
        else {
            return Ok(None);
        };
        Ok(Some((invert_rigid(world)?, draw)))
    }

    // The editor, sketches and feature tools already work in component
    // coordinates. Carry both the camera and all occurrences into that frame
    // so the chosen face stays under the pointer and saved inputs stay local.
    pub fn camera(
        &mut self,
        input: &mut ViewportInput,
        view: Option<(Transform, usize)>,
    ) -> Result<()> {
        let basis = view.map(|(t, _)| t).unwrap_or_default();
        if self.basis != basis {
            let change = invert_rigid(&self.basis)?.then(&basis)?;
            input.restore_camera(input.camera().transformed(&change)?);
            self.basis = basis;
            input.request_redraw();
        }
        Ok(())
    }

    pub fn sync(
        &mut self,
        input: &mut ViewportInput,
        renderer: &Renderer,
        scene: &mut LiveScene<PreparedSnapshot>,
        feature: &mut feature_input::Input,
        preview: Option<&mut PreparedSnapshot>,
    ) -> Result<()> {
        let view = self.view(scene, scene.prepared.snapshot())?;
        self.camera(input, view)?;
        renderer.edit_in_place(&mut scene.prepared, view)?;
        if feature.active() {
            let model = feature.hover_scene(scene);
            let edit = self.view(model, model.prepared.snapshot())?;
            renderer.edit_in_place(&mut model.prepared, edit)?;
        }
        if let Some(p) = preview {
            renderer.edit_in_place(p, view)?;
        }
        Ok(())
    }

    pub(super) fn shift(&mut self, source: &Source, path: &Path, axis: usize, distance: f64) {
        let Some(id) = self.selected else { return };
        let Some(t) = source.instance_world.get(&id) else {
            return;
        };
        let mut rows = *t.rows();
        rows[axis][3] += distance;
        if let Ok(placement) = Transform::from_rows(rows) {
            self.submit(source, path, vec![move_instance(id, placement, None)]);
        }
    }

    pub fn arrows(
        &mut self,
        ui: &mut egui::Ui,
        scene: &crate::workspace::Scene<'_>,
        input: &ViewportInput,
    ) {
        if !matches!(self.mode, Mode::Move) || !self.can_apply {
            return;
        }
        let (Some(id), Some(s), Some(path)) = (self.selected, scene.edit_source, scene.document)
        else {
            return;
        };
        let Some(t) = s.instance_world.get(&id) else {
            return;
        };
        let camera = input.camera();
        let scale = ui.ctx().pixels_per_point();
        let project = |p| {
            let [x, y] = camera.project_point(p)?;
            let (x, y) = input.region().window((x as f32, y as f32));
            Some(egui::pos2(x, y) / scale)
        };
        let origin = std::array::from_fn(|i| t.rows()[i][3]);
        let Some(start) = project(origin) else { return };
        let painter = ui
            .painter()
            .with_clip_rect(crate::interface_frame::clip(ui.ctx(), input.region()));
        for (i, (label, color)) in [
            ("X", [221, 71, 55]),
            ("Y", [36, 162, 86]),
            ("Z", [54, 114, 238]),
        ]
        .into_iter()
        .enumerate()
        {
            let mut tip = origin;
            tip[i] += f64::from(camera.world_per_pixel() * scale * 60.);
            let Some(end) = project(tip) else { continue };
            let dir = end - start;
            if dir.length() < 5. {
                continue;
            }
            let tip = start + dir.normalized() * 65.;
            let rect = egui::Rect::from_center_size(tip, egui::vec2(26., 26.));
            crate::interface_frame::arrow_hit(ui.ctx(), rect);
            #[cfg(test)]
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new(("instance axis", label)), rect));
            let r = ui.interact(
                rect,
                ui.id().with(("instance axis", i)),
                egui::Sense::click_and_drag(),
            );
            let [red, green, blue] = color;
            let ink = egui::Color32::from_rgb(red, green, blue);
            let distance = f64::from(
                r.total_drag_delta()
                    .unwrap_or_default()
                    .dot(dir.normalized())
                    / dir.length()
                    * 60.
                    * camera.world_per_pixel()
                    * scale,
            );
            let offset = if r.dragged() {
                dir.normalized()
                    * r.total_drag_delta()
                        .unwrap_or_default()
                        .dot(dir.normalized())
            } else {
                egui::Vec2::ZERO
            };
            painter.arrow(
                start,
                tip + offset - start,
                (if r.hovered() { 4. } else { 3. }, ink),
            );
            painter.text(
                tip + offset + dir.normalized() * 13.,
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(14.),
                ink,
            );
            if r.clicked() {
                self.shift(s, path, i, self.step);
            }
            if r.dragged() {
                self.drag = Some((i, distance));
            }
            if r.drag_stopped()
                && let Some((axis, distance)) = self.drag.take()
                && axis == i
                && distance.abs() > 1e-8
            {
                self.shift(s, path, i, distance);
            }
        }
    }
}
