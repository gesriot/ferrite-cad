// SPDX-License-Identifier: MIT
//! Link one line of a form to the immutable picture that supplied its geometry.
use crate::{
    edge_selection::{Kind, paint::paint_marks},
    sketch_facts::Source,
};
use ferritecad_document::{DatumReference as Ref, ReferenceMeaning};
use ferritecad_scene::{EdgeNames, EntityMeaning, FaceNames, VertexNames};
use ferritecad_viewport::{Marked, PickId, PixelRect, RenderSnapshot, Visibility};
use std::collections::BTreeMap;

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Index {
    picture: Option<PickId>,
    names: BTreeMap<ReferenceMeaning, Marked>,
}

impl Index {
    pub(crate) fn new(
        snapshot: &RenderSnapshot,
        faces: &FaceNames,
        edges: &EdgeNames,
        vertices: &VertexNames,
    ) -> Self {
        let mut index = Self {
            picture: snapshot.pick_of(0),
            ..Default::default()
        };
        let mut record = |kind: Kind, names: &[EntityMeaning], mark| {
            for n in names {
                index
                    .names
                    .entry(kind.meaning(n))
                    .and_modify(|existing| *existing = Marked::Nothing)
                    .or_insert(mark);
            }
        };
        for (i, mesh) in snapshot.meshes().iter().enumerate() {
            for j in 0..mesh.face_count() {
                if let Some(id) = snapshot.face_of(i, j) {
                    record(Kind::Face, faces.of(id, snapshot), Marked::Face(id));
                }
            }
            for j in 0..mesh.edge_count().unwrap_or_default() {
                if let Some(id) = snapshot.edge_of(i, j) {
                    record(Kind::Edge, edges.of(id, snapshot), Marked::Edge(id));
                }
            }
            for j in 0..mesh.corner_count().unwrap_or_default() {
                if let Some(id) = snapshot.vertex_of(i, j) {
                    record(Kind::Vertex, vertices.of(id, snapshot), Marked::Vertex(id));
                }
            }
        }
        index
    }

    pub(crate) fn get(
        &self,
        snapshot: &RenderSnapshot,
        meaning: ReferenceMeaning,
    ) -> Option<Marked> {
        if self.picture != snapshot.pick_of(0) {
            return None;
        }
        self.names.get(&meaning).copied()
    }
}

pub(crate) fn drawing_bounds<'a>(
    mut points: impl Iterator<Item = &'a [f32; 3]>,
) -> Option<([f32; 3], [f32; 3])> {
    let mut lo = *points.next()?;
    let mut hi = lo;
    for p in points {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    Some((lo, hi))
}

fn shorten(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> String {
    if measure(text) <= width {
        return text.into();
    }
    let chars: Vec<_> = text.chars().collect();
    let elide = |n: usize| {
        chars[..n.div_ceil(2)]
            .iter()
            .chain([&'…'])
            .chain(&chars[chars.len() - n / 2..])
            .collect::<String>()
    };
    let mut lo = 0;
    let mut hi = chars.len();
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if measure(&elide(mid)) <= width {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    elide(lo)
}

pub(crate) fn row(ui: &mut egui::Ui, text: &str, active: bool) -> egui::Response {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let clipped = shorten(text, ui.available_width(), |s| {
        ui.painter()
            .layout_no_wrap(s.into(), font.clone(), egui::Color32::WHITE)
            .size()
            .x
    });
    let mut label = egui::RichText::new(clipped);
    if active {
        label = label
            .color(ui.visuals().selection.stroke.color)
            .background_color(ui.visuals().selection.bg_fill);
    }
    ui.add(egui::Label::new(label).sense(egui::Sense::click()).extend())
        .on_hover_text(text)
}

#[derive(Clone, Copy)]
enum Focus {
    Drawing(ferritecad_types::ObjectId, bool),
    Inputs(ferritecad_types::ObjectId, bool),
    Reference(Ref, bool),
    Pick(Marked),
    Selection(ReferenceMeaning, bool),
}

fn key() -> egui::Id {
    egui::Id::new("reference under pointer")
}
pub(crate) fn clear(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Focus>(key()));
}
fn send(ui: &egui::Ui, f: Focus) {
    ui.ctx().data_mut(|d| d.insert_temp(key(), f));
}
pub(crate) fn zoom(ui: &egui::Ui, mark: Marked) {
    send(ui, Focus::Pick(mark));
}
pub(crate) fn link(ui: &mut egui::Ui, text: &str, r: Ref, active: bool) -> egui::Response {
    let response = row(ui, text, active);
    if response.hovered() || response.clicked() {
        send(ui, Focus::Reference(r, response.clicked()));
    }
    response
}
pub(crate) fn inputs(ui: &mut egui::Ui, source: &Source, id: ferritecad_types::ObjectId) {
    if let Some(o) = source.objects.iter().find(|o| o.id == id) {
        for (result, entity) in o.payload.model_inputs() {
            link(
                ui,
                &source.model_tree.labels.reference(entity),
                Ref::Model { result, entity },
                false,
            );
        }
    }
}
pub(crate) fn selection(ui: &mut egui::Ui, source: &Source, n: &EntityMeaning) {
    use ferritecad_kernel::SubShapeKind;
    let m = match n.kind {
        SubShapeKind::Face => Kind::Face,
        SubShapeKind::Edge => Kind::Edge,
        SubShapeKind::Vertex => Kind::Vertex,
        _ => return,
    }
    .meaning(n);
    if let Some(text) = source
        .model_tree
        .labels
        .geometry(m.producer, m.kind, m.digest)
    {
        let response = row(ui, text, false);
        if response.hovered() || response.clicked() {
            send(ui, Focus::Selection(m, response.clicked()));
        }
    }
}

pub(crate) fn focus(
    ctx: &egui::Context,
    view: &crate::workspace::Scene<'_>,
    input: &mut crate::ViewportInput,
    region: PixelRect,
    snapshot: &RenderSnapshot,
    visibility: &Visibility,
) -> ferritecad_types::Result<()> {
    let Some(focus) = ctx.data(|d| d.get_temp::<Focus>(key())) else {
        return Ok(());
    };
    let lookup = |m| view.edit_source?.index.get(snapshot, m);
    let (mark, click) = match focus {
        Focus::Inputs(id, zoom) => {
            if let Some(source) = view.edit_source
                && let Some((sketch, curves)) = source.model_tree.labels.profile_problem(id)
            {
                if let Some(drawing) = view.sketches.and_then(|s| s.presentation(source, sketch))
                    && let Some(mark) = drawing.repair().filter(|m| {
                        !crate::sketch_mode::repairs::intentional(*m, source.open_path(sketch))
                    })
                {
                    let plane = drawing.plane();
                    if zoom {
                        crate::sketch_mode::repairs::zoom(input, plane, mark);
                    }
                    let scale = ctx.pixels_per_point();
                    let at = |p: [f64; 2]| {
                        let (x, y) = region.window((p[0] as f32, p[1] as f32));
                        egui::pos2(x, y) / scale
                    };
                    let clip = egui::Rect::from_min_max(
                        at([0., 0.]),
                        at([region.width().into(), region.height().into()]),
                    );
                    let painter = ctx
                        .layer_painter(egui::LayerId::new(
                            egui::Order::Middle,
                            egui::Id::new("profile witnesses"),
                        ))
                        .with_clip_rect(clip);
                    if let Some(ferritecad_document::ObjectPayload::Sketch(definition)) = source
                        .objects
                        .iter()
                        .find(|o| o.id == sketch)
                        .map(|o| &o.payload)
                    {
                        crate::sketch_mode::repairs::witnesses(
                            &painter,
                            drawing,
                            definition,
                            curves,
                            source.sketch_units,
                            |p| crate::sketch_mode::screen(input.camera(), plane, p).map(at),
                        );
                    }
                    let project = |p| crate::sketch_mode::screen(input.camera(), plane, p).map(at);
                    if let ferritecad_eval::ProfileMark::Branch(point) = mark
                        && !curves.is_empty()
                        && let Some(center) = project(point)
                    {
                        // The sidebar already contains the repair link.
                        // Repeating its text here covers short curve labels.
                        painter.circle_stroke(
                            center,
                            6.,
                            (2., egui::Color32::from_rgb(255, 176, 68)),
                        );
                    } else {
                        crate::sketch_mode::repairs::paint(
                            &painter,
                            mark,
                            source.sketch_units,
                            project,
                        );
                    }
                    return Ok(());
                }
                for &curve in curves {
                    crate::planes::focus(
                        ctx,
                        view,
                        input,
                        region,
                        snapshot,
                        Ref::Curve { sketch, curve },
                        false,
                    )?;
                }
                return Ok(());
            }
            if let Some(source) = view.edit_source
                && let Some(o) = source.objects.iter().find(|o| o.id == id)
            {
                let marks: Vec<_> = o
                    .payload
                    .model_inputs()
                    .iter()
                    .filter_map(|(_, r)| {
                        (!source.model_tree.labels.missing(*r))
                            .then(|| lookup(r.meaning))
                            .flatten()
                    })
                    .collect();
                for mark in marks {
                    paint_marks(
                        ctx,
                        input.camera(),
                        region,
                        snapshot,
                        visibility,
                        input.section.map(|v| v.plane()),
                        (&[], Some(mark), &BTreeMap::new()),
                    );
                }
            }
            return Ok(());
        }
        Focus::Drawing(id, click) => {
            if let (Some(source), Some(drawings)) = (view.edit_source, view.sketches)
                && let Some(presentation) = drawings.presentation(source, id)
            {
                let drawing = ferritecad_scene::sketch_drawing(presentation)?;
                if click {
                    input.frame_extent(drawing_bounds(
                        drawing.strokes().iter().flat_map(|s| s.points()),
                    ))?;
                }
                let scale = ctx.pixels_per_point();
                let origin = egui::pos2(region.x() as f32, region.y() as f32) / scale;
                let clip = egui::Rect::from_min_size(
                    origin,
                    egui::vec2(region.width() as f32, region.height() as f32) / scale,
                );
                let painter = ctx
                    .layer_painter(egui::LayerId::background())
                    .with_clip_rect(clip);
                for stroke in drawing.strokes() {
                    let points = stroke
                        .points()
                        .iter()
                        .filter_map(|p| input.camera().project_point(p.map(f64::from)))
                        .map(|[x, y]| origin + egui::vec2(x as f32, y as f32) / scale)
                        .collect();
                    painter.add(egui::Shape::line(
                        points,
                        egui::Stroke::new(3., egui::Color32::from_rgb(255, 185, 52)),
                    ));
                }
            }
            return Ok(());
        }
        Focus::Pick(m) => (Some(m), true),
        Focus::Selection(m, clicked) => (lookup(m), clicked),
        Focus::Reference(Ref::Model { entity, .. }, clicked) => {
            if view
                .edit_source
                .is_some_and(|s| s.model_tree.labels.missing(entity))
            {
                return Ok(());
            }
            (lookup(entity.meaning), clicked)
        }
        Focus::Reference(r, clicked) => {
            return crate::planes::focus(ctx, view, input, region, snapshot, r, clicked);
        }
    };
    let Some(mark) = mark else { return Ok(()) };
    if click {
        let bounds = match mark {
            Marked::Face(id) => snapshot.bounds_of_face(id),
            Marked::Edge(id) => snapshot.bounds_of_edge(id),
            Marked::Vertex(id) => snapshot.bounds_of_vertex(id),
            _ => None,
        };
        input.frame_extent(bounds)?;
    }
    if !matches!(focus, Focus::Pick(_)) {
        paint_marks(
            ctx,
            input.camera(),
            region,
            snapshot,
            visibility,
            input.section.map(|v| v.plane()),
            (&[], Some(mark), &BTreeMap::new()),
        );
    }
    Ok(())
}

pub(crate) fn drawing(
    ui: &egui::Ui,
    object: ferritecad_types::ObjectId,
    response: &egui::Response,
) {
    if response.hovered() || response.clicked() {
        send(ui, Focus::Drawing(object, response.clicked()));
    }
}

pub(crate) fn plane_choice(
    ui: &mut egui::Ui,
    chosen: &mut Option<ferritecad_types::ObjectId>,
    object: ferritecad_types::ObjectId,
    name: &str,
) {
    let response = ui.selectable_value(chosen, Some(object), name);
    if response.hovered() || response.clicked() {
        send(
            ui,
            Focus::Reference(Ref::Plane { object }, response.clicked()),
        );
    }
}

pub(crate) fn tree(ui: &egui::Ui, id: ferritecad_types::ObjectId) {
    send(ui, Focus::Inputs(id, false));
}

pub(crate) fn repair_link(
    ui: &mut egui::Ui,
    scene: &crate::workspace::Scene<'_>,
    id: ferritecad_types::ObjectId,
) {
    if let Some(source) = scene.edit_source
        && let Some((sketch, _)) = source.model_tree.labels.profile_problem(id)
        && let Some(drawing) = scene.sketches.and_then(|s| s.presentation(source, sketch))
        && let Some(mark) = drawing
            .repair()
            .filter(|m| !crate::sketch_mode::repairs::intentional(*m, source.open_path(sketch)))
    {
        if matches!(mark, ferritecad_eval::ProfileMark::Branch(_)) {
            ui.label("Check the highlighted curves for duplicate lines. Trim repeated portions or use Remove duplicates when importing.");
        }
        let zoom = crate::sketch_mode::repairs::link(ui, mark, source.sketch_units);
        if zoom || ui.ctx().data(|d| d.get_temp::<Focus>(key()).is_none()) {
            send(ui, Focus::Inputs(id, zoom));
        }
    }
}

pub(crate) fn problem(ui: &egui::Ui, sketch: ferritecad_types::ObjectId) {
    tree(ui, sketch);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortened_labels_keep_both_ends_and_fit_even_with_wide_glyphs() {
        let measure = |s: &str| s.chars().map(|c| if c == 'W' { 2. } else { 1. }).sum();
        let full = "WW Edge between Top and Side – missing";
        let clipped = shorten(full, 20., measure);
        assert!(clipped.starts_with("WW Edge") && clipped.ends_with("missing"));
        assert!(clipped.contains('…') && measure(&clipped) <= 20.);
        assert_eq!(shorten(full, 120., measure), full);
    }
}
