// SPDX-License-Identifier: MIT
//! Use the generated round for a fillet preview and the input edge while picking.
//! Project only the selected elements and the pointer target. No pick pass here.
use super::*;
use egui::{Color32, Pos2, Rect, Stroke, pos2, vec2};
use ferritecad_viewport::{Camera, PixelRect, VERTEX_FLOATS, Visibility};

impl Picker {
    pub(crate) fn paint_rounds(
        &self,
        ctx: &egui::Context,
        camera: &Camera,
        region: PixelRect,
        snapshot: &RenderSnapshot,
        visibility: &Visibility,
        plane: Option<ferritecad_viewport::SectionPlane>,
    ) {
        let Some(rounds) = self
            .rounds
            .as_ref()
            .filter(|r| !self.view_only && !self.stale && r.picture == snapshot.pick_of(0))
        else {
            return;
        };
        let mut marks = Vec::new();
        let mut hot = None;
        for &(edge, face) in &rounds.faces {
            let input = Marked::Edge(edge);
            if self.marks.contains(&input) {
                marks.push(Marked::Face(face));
                if self.hot == Some(input) || self.pointer == Hovered::Edge(edge) {
                    hot = Some(Marked::Face(face));
                }
            }
        }
        paint_marks(
            ctx,
            camera,
            region,
            snapshot,
            visibility,
            plane,
            (&marks, hot, &BTreeMap::new()),
        );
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
        if self.view_only || self.stale || self.picture != snapshot.pick_of(0) {
            return;
        }
        let hot = self.hot.or(match self.pointer {
            Hovered::Edge(e) if self.primary == Kind::Edge => Some(Marked::Edge(e)),
            Hovered::Face(f) if self.primary == Kind::Face => Some(Marked::Face(f)),
            Hovered::Vertex(v) if self.vertex || self.primary == Kind::Vertex => {
                Some(Marked::Vertex(v))
            }
            _ => None,
        });
        paint_marks(
            ctx,
            camera,
            region,
            snapshot,
            visibility,
            plane,
            (&self.marks, hot, &self.outlines),
        );
    }
}

type Marks<'a> = (
    &'a [Marked],
    Option<Marked>,
    &'a BTreeMap<(usize, u32), Vec<[u32; 2]>>,
);

pub(crate) fn paint_marks(
    ctx: &egui::Context,
    camera: &Camera,
    region: PixelRect,
    snapshot: &RenderSnapshot,
    visibility: &Visibility,
    plane: Option<ferritecad_viewport::SectionPlane>,
    (marks, hot, outlines): Marks<'_>,
) {
    let scale = ctx.pixels_per_point();
    let origin = pos2(region.x() as f32, region.y() as f32) / scale;
    let clip = Rect::from_min_size(
        origin,
        vec2(region.width() as f32, region.height() as f32) / scale,
    );
    let painter = ctx
        .layer_painter(egui::LayerId::background())
        .with_clip_rect(clip);
    for mark in marks.iter().copied().filter(|&m| Some(m) != hot).chain(hot) {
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
            Color32::from_rgb(170, 231, 255)
        } else {
            Color32::from_rgb(18, 106, 225)
        };
        let mesh = &snapshot.meshes()[definition];
        for draw in snapshot
            .draws()
            .iter()
            .filter(|item| item.mesh == definition)
        {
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
            match mark {
                Marked::Edge(edge) => {
                    for pair in snapshot
                        .segments_of_edge(edge)
                        .unwrap_or_default()
                        .as_chunks::<2>()
                        .0
                    {
                        if let Some([a, b]) = segment(pair[0], pair[1]) {
                            painter.line_segment(
                                [a, b],
                                Stroke::new(
                                    if Some(mark) == hot { 3.5 } else { 5. },
                                    Color32::from_black_alpha(165),
                                ),
                            );
                            painter.line_segment(
                                [a, b],
                                Stroke::new(if Some(mark) == hot { 2. } else { 3.5 }, colour),
                            );
                        }
                    }
                }
                Marked::Vertex(vertex) => {
                    if let Some(point) = snapshot
                        .occurrences_of_vertex(vertex)
                        .and_then(|v| v.first())
                        .map(|&i| world(i))
                        .filter(|&p| plane.is_none_or(|plane| plane.distance(p) <= 0.))
                        .and_then(project)
                    {
                        painter.circle(point, 5., colour, Stroke::new(1., Color32::BLACK));
                    }
                }
                Marked::Face(face) => {
                    let mut fill = egui::Mesh::default();
                    let indices = snapshot.indices_of_face(face).unwrap_or_default();
                    for tri in indices.as_chunks::<3>().0 {
                        let p = tri.map(world);
                        let mut polygon = [p[0]; 4];
                        let count = crate::section::clip_triangle(plane, p, &mut polygon);
                        for k in 2..count {
                            if let [Some(a), Some(b), Some(c)] =
                                [polygon[0], polygon[k - 1], polygon[k]].map(project)
                            {
                                let i = fill.vertices.len() as u32;
                                for point in [a, b, c] {
                                    fill.colored_vertex(point, colour.gamma_multiply(0.36));
                                }
                                fill.add_triangle(i, i + 1, i + 2);
                            }
                        }
                    }
                    painter.add(egui::Shape::mesh(fill));
                    if let Some(&v) = indices.first()
                        && let Some(lines) =
                            outlines.get(&(definition, mesh.faces_of_vertices()[v as usize]))
                    {
                        for &[a, b] in lines {
                            if let Some([a, b]) = segment(a, b) {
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
