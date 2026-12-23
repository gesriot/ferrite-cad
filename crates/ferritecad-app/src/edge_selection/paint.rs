// SPDX-License-Identifier: MIT
//! Marks use accepted geometry even when the preview no longer contains it.
//! Project only the selected elements and the pointer target. No pick pass here.
use super::*;
use egui::{Color32, Pos2, Rect, Stroke, pos2, vec2};
use ferritecad_viewport::{Camera, PixelRect, VERTEX_FLOATS, Visibility};

impl Picker {
    pub(crate) fn paint(
        &self,
        ctx: &egui::Context,
        camera: &Camera,
        region: PixelRect,
        snapshot: &RenderSnapshot,
        visibility: &Visibility,
    ) {
        if self.stale || self.picture != snapshot.pick_of(0) {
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
        let hot = self.hot.or(match self.pointer {
            Hovered::Edge(e) if self.primary == Kind::Edge => Some(Marked::Edge(e)),
            Hovered::Face(f) if self.primary == Kind::Face => Some(Marked::Face(f)),
            Hovered::Vertex(v) if self.vertex || self.primary == Kind::Vertex => {
                Some(Marked::Vertex(v))
            }
            _ => None,
        });
        for mark in self
            .marks
            .iter()
            .copied()
            .filter(|&m| Some(m) != hot)
            .chain(hot)
        {
            let Some(definition) = (match mark {
                Marked::Face(f) => snapshot.definition_of_face(f),
                Marked::Edge(e) => snapshot.definition_of_edge(e),
                Marked::Vertex(v) => snapshot.definition_of_vertex(v),
                _ => None,
            }) else {
                continue;
            };
            if !visibility.shows(definition, snapshot) {
                continue;
            }
            let colour = if Some(mark) == hot {
                Color32::from_rgb(255, 185, 52)
            } else {
                Color32::from_rgb(33, 194, 255)
            };
            let mesh = &snapshot.meshes()[definition];
            for draw in snapshot
                .draws()
                .iter()
                .filter(|item| item.mesh == definition)
            {
                let project = |index: u32| -> Option<Pos2> {
                    let xyz = &mesh.vertices()[index as usize * VERTEX_FLOATS..];
                    let t = &draw.transform;
                    let world = std::array::from_fn(|row| {
                        f64::from(
                            t[row] * xyz[0]
                                + t[4 + row] * xyz[1]
                                + t[8 + row] * xyz[2]
                                + t[12 + row],
                        )
                    });
                    let [x, y] = camera.project_point(world)?;
                    Some(origin + vec2(x as f32, y as f32) / scale)
                };
                match mark {
                    Marked::Edge(edge) => {
                        for pair in snapshot
                            .segments_of_edge(edge)
                            .unwrap_or_default()
                            .as_chunks::<2>()
                            .0
                        {
                            if let (Some(a), Some(b)) = (project(pair[0]), project(pair[1])) {
                                painter.line_segment(
                                    [a, b],
                                    Stroke::new(3.5, Color32::from_black_alpha(165)),
                                );
                                painter.line_segment([a, b], Stroke::new(2., colour));
                            }
                        }
                    }
                    Marked::Vertex(vertex) => {
                        if let Some(point) = snapshot
                            .occurrences_of_vertex(vertex)
                            .and_then(|v| v.first())
                            .and_then(|&i| project(i))
                        {
                            painter.circle(point, 5., colour, Stroke::new(1., Color32::BLACK));
                        }
                    }
                    Marked::Face(face) => {
                        let mut fill = egui::Mesh::default();
                        let indices = snapshot.indices_of_face(face).unwrap_or_default();
                        for tri in indices.as_chunks::<3>().0 {
                            if let (Some(a), Some(b), Some(c)) =
                                (project(tri[0]), project(tri[1]), project(tri[2]))
                            {
                                let i = fill.vertices.len() as u32;
                                for point in [a, b, c] {
                                    fill.colored_vertex(point, colour.gamma_multiply(0.36));
                                }
                                fill.add_triangle(i, i + 1, i + 2);
                            }
                        }
                        painter.add(egui::Shape::mesh(fill));
                        if let Some(&v) = indices.first()
                            && let Some(lines) =
                                self.outlines.get(&mesh.faces_of_vertices()[v as usize])
                        {
                            for &[a, b] in lines {
                                if let (Some(a), Some(b)) = (project(a), project(b)) {
                                    painter.line_segment([a, b], Stroke::new(1.5, colour));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}
