// SPDX-License-Identifier: MIT
//! Project input edges, even when the preview has removed the solid.
use super::{Editor, TARGET, TOOL};
use egui::{Color32, Pos2, Rect, Stroke, pos2, vec2};
use ferritecad_scene::{CatalogueEntry, SceneItem};
use ferritecad_viewport::{Camera, PixelRect, RenderSnapshot, VERTEX_FLOATS, Visibility};

impl Editor {
    pub(crate) fn bind(&mut self, catalogue: &[CatalogueEntry], pointer: Option<usize>) {
        let Some(form) = &mut self.form else { return };
        form.definitions.clear();
        form.definitions.extend(catalogue.iter().map(|e| {
            match &e.item {
                SceneItem::Body(id) => Some(*id),
                SceneItem::Imported(r) => form
                    .choices
                    .iter()
                    .find(|c| c.import == Some(r.source()))
                    .map(|c| c.id),
            }
        }));
        form.hot = pointer.and_then(|i| form.definitions.get(i).copied().flatten());
    }
    pub(crate) fn click(&mut self, index: usize) {
        if let Some(id) = self
            .form
            .as_ref()
            .and_then(|f| f.definitions.get(index).copied().flatten())
        {
            self.choose(id);
        }
    }
    pub(crate) fn paint(
        &self,
        ctx: &egui::Context,
        camera: &Camera,
        region: PixelRect,
        snapshot: &RenderSnapshot,
        visibility: &Visibility,
        plane: Option<ferritecad_viewport::SectionPlane>,
    ) {
        let Some(form) = &self.form else { return };
        if self.blocked.is_some() {
            return;
        }
        let scale = ctx.pixels_per_point();
        let origin = pos2(region.x() as f32, region.y() as f32) / scale;
        let clip = Rect::from_min_size(
            origin,
            vec2(region.width() as f32, region.height() as f32) / scale,
        );
        let painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(clip);
        for draw in snapshot.draws() {
            let definition = draw.mesh;
            let Some(&Some(id)) = form.definitions.get(definition) else {
                continue;
            };
            let colour = if Some(id) == form.hot {
                Color32::WHITE
            } else if Some(id) == form.body {
                TARGET
            } else if form.tools.contains(&id) {
                TOOL
            } else {
                continue;
            };
            if !visibility.shows(definition, snapshot) {
                continue;
            }
            let mesh = &snapshot.meshes()[definition];
            let world = |index: u32| {
                let xyz = &mesh.vertices()[index as usize * VERTEX_FLOATS..];
                let t = &draw.transform;
                std::array::from_fn(|row| {
                    f64::from(
                        t[row] * xyz[0] + t[4 + row] * xyz[1] + t[8 + row] * xyz[2] + t[12 + row],
                    )
                })
            };
            let project = |position| -> Option<Pos2> {
                let [x, y] = camera.project_point(position)?;
                Some(origin + vec2(x as f32, y as f32) / scale)
            };
            let segment = |a, b| {
                let pair = [world(a), world(b)];
                let [p, q] = match plane {
                    Some(plane) => plane.segment(pair[0], pair[1])?,
                    None => pair,
                };
                Some([project(p)?, project(q)?])
            };

            for ordinal in 0..mesh.edge_count().unwrap_or_default() {
                let Some(edge) = snapshot.edge_of(definition, ordinal) else {
                    continue;
                };
                for &[a, b] in snapshot
                    .segments_of_edge(edge)
                    .unwrap_or_default()
                    .as_chunks::<2>()
                    .0
                {
                    if let Some([a, b]) = segment(a, b) {
                        painter.line_segment([a, b], Stroke::new(2., colour));
                    }
                }
            }
        }
    }
}
