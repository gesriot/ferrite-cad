// SPDX-License-Identifier: MIT
//! A read belongs to one disposable sketch, including while the tab is inactive.
use super::{Draft, Editor, Selection, Source, Tool, geometry};
use crate::{Hovered, LiveScene, edge_selection::Kind, sessions::Sessions};
use ferritecad_document::{EditChange, ObjectLabels, Projection, SketchCurve, SketchGeometry};
use ferritecad_scene::EntityMeaning;
use ferritecad_types::{ObjectId, StableEntityId as Id};
use ferritecad_viewport::RenderSnapshot;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, OnceLock},
};

type Resolved = (Projection, Result<SketchGeometry, String>);
type Answer = Result<Vec<Resolved>, String>;
type Read = Arc<OnceLock<Answer>>;

#[derive(Debug, Default)]
pub(super) struct Links {
    labels: Arc<ObjectLabels>,
    /// This sketch and everything built from it.
    blocked: HashSet<ObjectId>,
    /// Feature to the one before it in the same Body.
    previous: HashMap<ObjectId, ObjectId>,
    pub(super) recovering: bool,
    missing: HashMap<Id, String>,
    replacing: Option<Id>,
    pub(super) pending: Option<Read>,
    preview: Option<(Hovered, Read)>,
    menu: Option<egui::Pos2>,
}

pub(super) fn change(
    sketch: ObjectId,
    prior: &SketchCurve,
    current: &SketchCurve,
) -> Option<EditChange> {
    if prior.projection == current.projection {
        return None;
    }
    let curve = current.id;
    Some(match current.projection.as_deref() {
        Some(source) => EditChange::ReplaceProjection {
            sketch,
            curve,
            source: *source,
            geometry: current.geometry.clone(),
        },
        None => EditChange::DetachProjection { sketch, curve },
    })
}

impl Links {
    pub(super) fn new(source: &Source, draft: &Draft) -> Self {
        let mut links = Self {
            labels: Arc::new(if draft.original.is_none() {
                let payload =
                    ferritecad_document::ObjectPayload::Sketch(ferritecad_document::Sketch {
                        plane: draft.planes[draft.plane].id,
                        curves: Vec::new(),
                        constraints: Vec::new(),
                    });
                ObjectLabels::from_rows(
                    source
                        .objects
                        .iter()
                        .map(|o| (o.id, o.name.as_deref(), &o.payload))
                        .chain([(draft.sketch, Some(draft.name.as_str()), &payload)]),
                )
            } else {
                source.model_tree.labels.clone()
            }),
            ..Self::default()
        };
        if let Some(original) = &draft.original {
            links.recovering =
                original.has_projections() && !source.built_sketches.contains(&draft.sketch);
            let mut consumers = HashMap::<_, Vec<_>>::new();
            for obj in &source.objects {
                if let Some(previous) = obj.payload.previous_feature() {
                    links.previous.insert(obj.id, previous);
                }
                for edge in obj.payload.dependencies(obj.id) {
                    consumers.entry(edge.dependency).or_default().push(obj.id);
                }
            }
            let mut stack = vec![draft.sketch];
            while let Some(id) = stack.pop() {
                if links.blocked.insert(id)
                    && let Some(next) = consumers.remove(&id)
                {
                    stack.extend(next);
                }
            }
        }
        links
    }

    pub(super) fn busy(&self) -> bool {
        self.pending.is_some() || self.recovering
    }

    pub(super) fn interrupt(&mut self) {
        if !self.recovering {
            self.pending = None;
        }
        self.replacing = None;
        self.menu = None;
        self.preview = None;
    }

    /// The picture shows each Body after its last feature. When that one is
    /// built from this sketch, read the entity from the last result that is
    /// not. A tool Body joined later is outside that history, so its entity
    /// comes from the feature that made it.
    fn result(&self, name: &EntityMeaning) -> Option<ObjectId> {
        if self.blocked.contains(&name.producer) {
            return None;
        }
        let history = |from| std::iter::successors(Some(from), |id| self.previous.get(id).copied());
        history(name.feature)
            .find(|id| !self.blocked.contains(id))
            .filter(|&id| history(id).any(|id| id == name.producer))
            .or(Some(name.producer))
    }

    fn target<'a, P>(
        &self,
        scene: &'a LiveScene<P>,
        snapshot: &RenderSnapshot,
        hit: Hovered,
    ) -> Result<(Kind, &'a EntityMeaning, ObjectId), String> {
        let (kind, names) = match hit {
            Hovered::Edge(id) => (Kind::Edge, scene.edges.of(id, snapshot)),
            Hovered::Vertex(id) => (Kind::Vertex, scene.vertices.of(id, snapshot)),
            _ => return Err("Pick a model edge or vertex.".into()),
        };
        if names.is_empty() {
            return Err(
                "No named feature here. Imported STEP geometry cannot be projected.".into(),
            );
        }
        let name = kind.unique(names)?;
        let result = self
            .result(name)
            .ok_or_else(|| format!("{} depends on this sketch.", self.labels.get(name.producer)))?;
        Ok((kind, name, result))
    }

    fn duplicate(&self, draft: &mut Draft, source: Projection) -> bool {
        // A later feature moves the result on, but the edge stays the same.
        let Some(curve) = draft.state.curves.iter().find(|c| {
            c.projection
                .as_ref()
                .is_some_and(|s| s.entity.meaning == source.entity.meaning)
        }) else {
            return false;
        };
        if self.replacing.is_some_and(|id| id != curve.id) {
            draft.message = "That source is already projected. Pick another.".into();
        } else {
            let id = curve.id;
            draft.select(Some(Selection::Curve(id)), false);
            draft.clear_message();
        }
        true
    }

    fn apply(&mut self, draft: &mut Draft, source: Projection, geometry: SketchGeometry) {
        let mut next = draft.state.clone();
        let id = if let Some(id) = self.replacing {
            let Some(curve) = next.curves.iter_mut().find(|c| c.id == id) else {
                return;
            };
            curve.projection = Some(Box::new(source));
            curve.geometry = geometry;
            id
        } else {
            let id = Id::new();
            next.curves.push(SketchCurve {
                id,
                projection: Some(Box::new(source)),
                geometry,
                construction: true,
            });
            id
        };
        next.selected = vec![Selection::Curve(id)];
        let replacing = self.replacing();
        if draft.accept(next, replacing && ferritecad_eval::solver_available()) && replacing {
            self.interrupt();
            draft.tool = Tool::Select;
        }
    }

    fn recover(&mut self, draft: &mut Draft, results: Vec<Resolved>) {
        self.recovering = false;
        for (link, result) in results {
            if let Some(curve) = draft
                .state
                .curves
                .iter_mut()
                .find(|c| c.projection.as_deref() == Some(&link))
            {
                match result {
                    Ok(g) => curve.geometry = g,
                    Err(error) => {
                        self.missing.insert(link.entity.id, error);
                    }
                }
            }
        }
        let first = self.lost(draft).next().map(|c| c.id);
        if let Some(id) = first {
            draft.state.selected = vec![Selection::Curve(id)];
        }
    }

    fn lost<'a>(&'a self, draft: &'a Draft) -> impl Iterator<Item = &'a SketchCurve> {
        draft.state.curves.iter().filter(|c| {
            c.projection
                .as_ref()
                .is_some_and(|p| self.missing.contains_key(&p.entity.id))
        })
    }
}

impl Editor {
    pub(crate) fn projecting(&self) -> bool {
        self.draft.as_ref().is_some_and(|d| d.tool == Tool::Project)
    }

    pub(crate) fn project_hover<P>(
        &mut self,
        sessions: &Sessions,
        ctx: &egui::Context,
        scene: &LiveScene<P>,
        snapshot: &RenderSnapshot,
        hit: Hovered,
    ) -> Hovered {
        if !self.projecting() {
            return hit;
        }
        if self
            .links
            .preview
            .as_ref()
            .is_some_and(|(prior, _)| *prior == hit)
        {
            return hit;
        }
        self.links.preview = None;
        let Ok((kind, name, result)) = self.links.target(scene, snapshot, hit) else {
            return Hovered::Nothing;
        };
        let source = Projection {
            result,
            entity: kind.reference(name).reference,
        };
        if let Ok(read) = self.read_links(sessions, ctx, vec![source]) {
            self.links.preview = Some((hit, read));
        }
        hit
    }

    pub(super) fn project_click<P>(
        &mut self,
        sessions: &Sessions,
        scene: &LiveScene<P>,
        snapshot: &RenderSnapshot,
        hit: ferritecad_types::Result<Hovered>,
        ctx: &egui::Context,
    ) {
        if self.links.busy() {
            return;
        }
        let Some(draft) = &mut self.draft else {
            return;
        };
        let preview = self
            .links
            .preview
            .take()
            .filter(|(prior, _)| hit.as_ref().ok() == Some(prior));
        let result = hit.map_err(|e| e.to_string()).and_then(|hit| {
            let (kind, name, result) = self.links.target(scene, snapshot, hit)?;
            let picked = kind.pick(
                scene.edit_source.as_ref().map(|s| s.version),
                self.version,
                Some(std::slice::from_ref(name)),
            )?;
            Ok(Projection {
                result,
                entity: picked.reference,
            })
        });
        match result {
            Err(error) => draft.message = error,
            Ok(source) => {
                if !self.links.duplicate(draft, source) {
                    if let Some((_, read)) = preview {
                        self.links.pending = Some(read);
                        return;
                    }
                    match self.read_links(sessions, ctx, vec![source]) {
                        Ok(read) => self.links.pending = Some(read),
                        Err(reason) => self.draft.as_mut().expect("active").message = reason,
                    }
                }
            }
        }
    }

    fn read_links(
        &self,
        sessions: &Sessions,
        ctx: &egui::Context,
        sources: Vec<Projection>,
    ) -> Result<Read, String> {
        let draft = self.draft.as_ref().ok_or("Open a sketch first.")?;
        let plane = draft.frame().ok_or("Choose a built plane first.")?;
        let (port, snapshot) = sessions
            .switch_picture()
            .filter(|(_, s)| Some(s.version()) == self.version)
            .ok_or("Wait for the current document.")?;
        let labels = self.links.labels.clone();
        let sketch = draft.sketch;
        // Only this editor keeps the request alive. Undo, Cancel and closing the
        // tab release it even if the owner is still busy with an earlier command.
        let pending = Arc::new(OnceLock::new());
        let reply = Arc::downgrade(&pending);
        let cancel = reply.clone();
        let ctx = ctx.clone();
        port.inspect(
            snapshot.version(),
            move |model, kernel| {
                Ok(sources
                    .into_iter()
                    .take_while(|_| cancel.strong_count() != 0)
                    .map(|source| {
                        let result = model
                            .project_curve(
                                kernel,
                                sketch,
                                plane,
                                source,
                                &labels,
                                Default::default(),
                            )
                            .map_err(|e| e.to_string());
                        (source, result)
                    })
                    .collect())
            },
            move |result| {
                if let Some(slot) = reply.upgrade() {
                    let _ = slot.set(result.map_err(|e| e.to_string()));
                    ctx.request_repaint();
                }
            },
        );
        Ok(pending)
    }

    pub(crate) fn check_links(&mut self, sessions: &Sessions, ctx: &egui::Context) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        if self.links.busy() && sessions.export_source().map(|s| s.version()) != self.version {
            self.links.recovering = false;
            self.links.interrupt();
            return;
        }
        if self.links.recovering && self.links.pending.is_none() {
            let sources = draft
                .state
                .curves
                .iter()
                .filter_map(|c| c.projection.as_deref().copied())
                .collect();
            match self.read_links(sessions, ctx, sources) {
                Ok(read) => self.links.pending = Some(read),
                Err(reason) => {
                    self.links.recovering = false;
                    self.draft.as_mut().expect("active").message = reason;
                }
            }
            return;
        }
        let Some(answer) = self.links.pending.as_ref().and_then(|p| p.get()).cloned() else {
            return;
        };
        self.links.pending = None;
        match answer {
            Err(message) => {
                self.links.recovering = false;
                draft.message = message;
            }
            Ok(results) if self.links.recovering => self.links.recover(draft, results),
            Ok(results) => {
                for (source, result) in results {
                    match result {
                        Ok(g) => self.links.apply(draft, source, g),
                        Err(message) => draft.message = message,
                    }
                }
            }
        }
    }
}

impl Links {
    pub(super) fn replacing(&self) -> bool {
        self.replacing.is_some()
    }

    fn actions(&mut self, ui: &mut egui::Ui, draft: &mut Draft, id: Id) -> bool {
        if ui
            .button("Detach")
            .on_hover_text("Keep this geometry and remove its link to the model.")
            .clicked()
        {
            let mut next = draft.state.clone();
            let Some(curve) = next.curves.iter_mut().find(|c| c.id == id) else {
                return false;
            };
            curve.projection = None;
            draft.accept(next, ferritecad_eval::solver_available());
            return true;
        }
        if ui.button("Replace…").clicked() {
            draft.tool = Tool::Project;
            draft.pending = None;
            draft.clear_message();
            self.replacing = Some(id);
            return true;
        }
        false
    }

    pub(super) fn panel(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> bool {
        let count = self.lost(draft).count();
        if count != 0 {
            let labels = draft.labels();
            let mut picked = None;
            egui::ComboBox::from_id_salt("lost projections")
                .selected_text(format!("Lost projections ({count})"))
                .show_ui(ui, |ui| {
                    for c in self.lost(draft) {
                        let link = c.projection.as_ref().expect("lost link");
                        let label =
                            format!("{} – {}", labels.curve(c.id), self.labels.get(link.result));
                        if ui
                            .selectable_label(
                                draft.state.selected.contains(&Selection::Curve(c.id)),
                                label,
                            )
                            .on_hover_text(&self.missing[&link.entity.id])
                            .clicked()
                        {
                            picked = Some(c.id);
                        }
                    }
                });
            if let Some(id) = picked {
                self.interrupt();
                draft.select(Some(Selection::Curve(id)), false);
                draft.tool = Tool::Select;
            }
        }
        if draft.tool == Tool::Project {
            if let Some((_, read)) = &self.preview
                && let Some(Ok(results)) = read.get()
                && let [(source, result)] = results.as_slice()
            {
                match result {
                    Ok(_) => {
                        let action = if self.replacing() {
                            "Replace with"
                        } else {
                            "Project"
                        };
                        ui.label(format!(
                            "{action} {} – {}",
                            source.entity.meaning.kind.as_str(),
                            self.labels.get(source.result)
                        ));
                    }
                    Err(reason) if draft.message != *reason => {
                        ui.label(reason);
                    }
                    Err(_) => {}
                }
            } else {
                ui.label(if self.replacing() {
                    "Pick a replacement edge or vertex. Esc cancels."
                } else {
                    "Pick a model edge or vertex."
                });
            }
        }
        if let [selection] = &draft.state.selected[..]
            && let Some(id) = match selection {
                Selection::Point(point) => Some(point.curve),
                _ => selection.whole(),
            }
            && let Some(link) = draft
                .state
                .curves
                .iter()
                .find(|c| c.id == id)
                .and_then(|c| c.projection.as_ref())
        {
            let label = self.labels.get(link.result);
            let kind = link.entity.meaning.kind.as_str();
            let status = if self.missing.contains_key(&link.entity.id) {
                "Lost "
            } else {
                ""
            };
            ui.label(format!("{status}{kind} – {label}"));
            if !self.replacing() && matches!(draft.tool, Tool::Select | Tool::Project) {
                ui.horizontal(|ui| self.actions(ui, draft, id));
                if let Some(position) = self.menu {
                    let area = egui::Area::new(egui::Id::new("projection commands"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(position)
                        .show(ui.ctx(), |ui| {
                            egui::Frame::popup(ui.style())
                                .show(ui, |ui| self.actions(ui, draft, id))
                                .inner
                        });
                    if area.inner
                        || area.response.clicked_elsewhere()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        self.menu = None;
                    }
                }
            }
        }
        count != 0
    }
}

impl crate::App {
    pub(crate) fn sketch_context(&mut self, x: f32, y: f32) -> bool {
        let editable = super::input_editable(&self.creates, &self.sessions);
        let editor = &mut self.creates.sketch.viewport;
        let Some(draft) = &mut editor.draft else {
            return false;
        };
        editor.links.menu = None;
        if editable
            && !editor.links.busy()
            && editor.gesture.is_none()
            && matches!(draft.tool, Tool::Project | Tool::Select)
            && let Some(plane) = draft.frame()
            && let Some(id) = geometry::pick(
                &draft.state,
                self.input.camera(),
                plane,
                [x.into(), y.into()],
            )
            && draft
                .state
                .curves
                .iter()
                .any(|c| c.id == id && c.projection.is_some())
            && let Some(live) = &self.live
        {
            editor.links.interrupt();
            draft.select(Some(Selection::Curve(id)), false);
            editor.links.menu = live.egui.pointer_latest_pos();
            self.input.request_redraw();
        }
        true
    }
}
