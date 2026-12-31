// SPDX-License-Identifier: MIT
//! View-local selection tools. Only an explicit request traverses occluded geometry.
mod ray;
use crate::language::{Language, tr};
use egui::Pos2;
use ferritecad_viewport::{
    Camera, EdgePickId, FacePickId, Hovered, Marked, PickId, PixelRect, RenderSnapshot,
    SectionPlane, VertexPickId, Visibility,
};
use ferritecad_viewport_gpu::Hit;
use ray::Candidate;
use std::time::Duration;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Filter {
    #[default]
    Any,
    Vertices,
    Edges,
    Faces,
    Bodies,
}

impl Filter {
    fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Any => tr!(lang, "Selection filter"),
            Self::Vertices => tr!(lang, "Vertices only"),
            Self::Edges => tr!(lang, "Edges only"),
            Self::Faces => tr!(lang, "Faces only"),
            Self::Bodies => tr!(lang, "Bodies only"),
        }
    }
    fn allows(self, kind: Self) -> bool {
        self == Self::Any || self == kind
    }

    fn apply(self, mut hit: Sample) -> Sample {
        if self == Self::Any {
            return hit;
        }
        if self != Self::Vertices {
            hit.vertex = VertexPickId::NOTHING;
        }
        if matches!(self, Self::Faces | Self::Bodies) {
            hit.edge = EdgePickId::NOTHING;
        }
        if self == Self::Bodies {
            hit.face = FacePickId::NOTHING;
        }
        if self.allows(hit.kind()) {
            hit.strict = true;
            hit
        } else {
            Sample::body(PickId::NOTHING)
        }
    }
}

/// Keep the supporting face with an edge so Selection::at can still check incidence.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    body: PickId,
    face: FacePickId,
    edge: EdgePickId,
    vertex: VertexPickId,
    strict: bool,
}

impl From<Hit> for Sample {
    fn from(hit: Hit) -> Self {
        Self {
            body: hit.definition(),
            face: hit.face(),
            edge: hit.edge(),
            vertex: hit.vertex(),
            strict: false,
        }
    }
}
impl Sample {
    fn body(body: PickId) -> Self {
        Self {
            body,
            face: FacePickId::NOTHING,
            edge: EdgePickId::NOTHING,
            vertex: VertexPickId::NOTHING,
            strict: true,
        }
    }
    pub(crate) fn definition(self) -> PickId {
        self.body
    }
    pub(crate) fn face(self) -> FacePickId {
        self.face
    }
    pub(crate) fn edge(self) -> EdgePickId {
        self.edge
    }
    pub(crate) fn vertex(self) -> VertexPickId {
        self.vertex
    }
    fn kind(self) -> Filter {
        if self.vertex != VertexPickId::NOTHING {
            Filter::Vertices
        } else if self.edge != EdgePickId::NOTHING {
            Filter::Edges
        } else if self.face != FacePickId::NOTHING {
            Filter::Faces
        } else if self.body != PickId::NOTHING {
            Filter::Bodies
        } else {
            Filter::Any
        }
    }
    pub(crate) fn accepts(self, mark: Marked) -> bool {
        !self.strict || mark == self.mark()
    }
    pub(crate) fn hovered(self) -> Hovered {
        match self.mark() {
            Marked::Vertex(id) => Hovered::Vertex(id),
            Marked::Edge(id) => Hovered::Edge(id),
            Marked::Face(id) => Hovered::Face(id),
            Marked::Definition(id) => Hovered::Definition(id),
            Marked::Nothing => Hovered::Nothing,
        }
    }

    fn mark(self) -> Marked {
        match self.kind() {
            Filter::Vertices => Marked::Vertex(self.vertex),
            Filter::Edges => Marked::Edge(self.edge),
            Filter::Faces => Marked::Face(self.face),
            Filter::Bodies => Marked::Definition(self.body),
            Filter::Any => Marked::Nothing,
        }
    }
}

#[derive(Debug)]
struct List {
    at: Pos2,
    entries: Vec<Candidate>,
    camera: Camera,
    plane: Option<SectionPlane>,
    hidden: Vec<bool>,
    picture: Option<PickId>,
}

#[derive(Default, Debug)]
pub(crate) struct Other {
    filter: Filter,
    context: Option<Pos2>,
    requested: Option<Pos2>,
    list: Option<List>,
    chosen: Option<(Candidate, egui::Vec2)>,
    hold: Option<(Pos2, f64)>,
    held: bool,
}

impl Other {
    pub(crate) fn hover(&self, hit: Hit) -> Hovered {
        if self.filter == Filter::Any {
            crate::hovered_at(hit)
        } else {
            self.filter(hit).hovered()
        }
    }

    pub(crate) fn filter(&self, hit: Hit) -> Sample {
        self.filter.apply(hit.into())
    }
    pub(crate) fn menu(&mut self, ui: &mut egui::Ui) -> bool {
        let lang = Language::from_ui(ui);
        if let Some(at) = self.context
            && ui.button(tr!(lang, "Select other…")).clicked()
        {
            self.requested = Some(at);
            ui.ctx().request_repaint();
            return true;
        }
        false
    }
    pub(crate) fn context(&mut self, at: Pos2) {
        self.context = Some(at);
    }
    pub(crate) fn consume_release(&mut self) -> bool {
        std::mem::take(&mut self.held)
    }
    pub(crate) fn pending(&self) -> Option<egui::Vec2> {
        self.chosen.map(|(_, at)| at)
    }
    pub(crate) fn take(&mut self) -> Option<(Sample, Option<usize>)> {
        self.chosen.take().map(|(c, _)| (c.sample, Some(c.draw)))
    }

    pub(crate) fn misses_filter(&self, sample: Sample) -> bool {
        !self.filter.allows(sample.kind())
    }

    fn controls(&mut self, ctx: &egui::Context, at: Pos2) {
        let lang = Language::of(ctx);
        let old = self.filter;
        egui::Area::new(egui::Id::new("pick filter"))
            .fixed_pos(at)
            .order(egui::Order::Middle)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let selected = self.filter != Filter::Any;
                    let label = egui::RichText::new(self.filter.label(lang));
                    let label = if selected {
                        label.strong().color(ui.visuals().warn_fg_color)
                    } else {
                        label
                    };
                    egui::ComboBox::from_id_salt("kind")
                        .selected_text(label)
                        .show_ui(ui, |ui| {
                            for f in [
                                Filter::Any,
                                Filter::Faces,
                                Filter::Edges,
                                Filter::Vertices,
                                Filter::Bodies,
                            ] {
                                ui.selectable_value(
                                    &mut self.filter,
                                    f,
                                    if f == Filter::Any {
                                        tr!(lang, "All geometry")
                                    } else {
                                        f.label(lang)
                                    },
                                );
                            }
                        });
                    if selected && ui.button(tr!(lang, "Reset")).clicked() {
                        self.filter = Filter::Any;
                    }
                });
            });
        if old != self.filter {
            self.list = None;
            self.chosen = None;
            ctx.request_repaint();
        }
    }

    fn hold(&mut self, ctx: &egui::Context, clip: egui::Rect) {
        let (press, down, pos, now) = ctx.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.interact_pos(),
                i.time,
            )
        });
        if press {
            self.held = false;
            self.hold = pos
                .filter(|p| clip.contains(*p) && !ctx.is_pointer_over_egui() && self.list.is_none())
                .map(|p| (p, now));
        }
        if let Some((start, time)) = self.hold {
            if !down || pos.is_none_or(|p| p.distance(start) > 3.) {
                self.hold = None;
            } else if now - time >= 0.5 {
                self.hold = None;
                self.held = true;
                self.requested = Some(start);
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(
                    (0.5 - (now - time)).clamp(0.001, 0.5),
                ));
            }
        }
    }

    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        camera: &Camera,
        region: PixelRect,
        snapshot: &RenderSnapshot,
        visible: &Visibility,
        plane: Option<SectionPlane>,
    ) {
        let scale = ctx.pixels_per_point();
        let origin = egui::pos2(region.x() as f32, region.y() as f32) / scale;
        let clip = egui::Rect::from_min_size(
            origin,
            egui::vec2(region.width() as f32, region.height() as f32) / scale,
        );
        if clip.width() < 150. || snapshot.is_empty() {
            return;
        }
        self.controls(ctx, origin + egui::vec2(8., 8.));
        self.hold(ctx, clip);
        if let Some(at) = self.requested.take().filter(|p| clip.contains(*p)) {
            let p = (at - origin) * scale;
            let entries = ray::under(
                snapshot,
                visible,
                camera,
                [p.x.into(), p.y.into()],
                scale.into(),
                self.filter,
                plane,
            );
            self.list = Some(List {
                at,
                entries,
                camera: *camera,
                plane,
                hidden: visible.hidden_in(snapshot).to_vec(),
                picture: snapshot.pick_of(0),
            });
        }
        let Some(list) = &self.list else { return };
        if list.camera != *camera
            || list.plane != plane
            || list.picture != snapshot.pick_of(0)
            || list.hidden != visible.hidden_in(snapshot)
        {
            self.list = None;
            return;
        }
        let lang = Language::of(ctx);
        let mut hot = None;
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let area = egui::Area::new(egui::Id::new("select other"))
            .fixed_pos(list.at + egui::vec2(12., 8.))
            .constrain_to(clip)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong(tr!(lang, "Select other"));
                        if ui.small_button(tr!(lang, "Close")).clicked() {
                            close = true;
                        }
                    });
                    if list.entries.is_empty() {
                        ui.label(tr!(lang, "No matching geometry."));
                    }
                    egui::ScrollArea::vertical()
                        .max_height(240.)
                        .show(ui, |ui| {
                            for entry in &list.entries {
                                let s = entry.sample;
                                let (kind, id) = match s.kind() {
                                    Filter::Vertices => (tr!(lang, "Vertex"), s.vertex.to_raw()),
                                    Filter::Edges => (tr!(lang, "Edge"), s.edge.to_raw()),
                                    Filter::Faces => (tr!(lang, "Face"), s.face.to_raw()),
                                    Filter::Bodies => (tr!(lang, "Body"), s.body.to_raw()),
                                    Filter::Any => continue,
                                };
                                let button = ui.selectable_label(
                                    false,
                                    format!(
                                        "{kind} {id}  ·  {} {}",
                                        tr!(lang, "Part"),
                                        entry.draw + 1
                                    ),
                                );
                                if button.hovered() {
                                    hot = Some(s);
                                }
                                if button.clicked() {
                                    self.chosen = Some((*entry, (list.at - origin) * scale));
                                    close = true;
                                }
                            }
                        });
                });
            });
        if let Some(s) = hot {
            let mut marks = vec![s.mark()];
            if s.kind() == Filter::Bodies
                && let Some(i) = snapshot.definition(s.body)
            {
                marks = (0..snapshot.meshes()[i].face_count())
                    .filter_map(|j| snapshot.face_of(i, j).map(Marked::Face))
                    .collect();
            }
            crate::edge_selection::paint::paint_marks(
                ctx,
                camera,
                region,
                snapshot,
                visible,
                plane,
                (&marks, None, &Default::default()),
            );
        }
        if close || area.response.clicked_elsewhere() && !self.held {
            self.list = None;
            ctx.request_repaint();
        }
    }
}
