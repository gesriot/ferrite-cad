// SPDX-License-Identifier: MIT
//! The draft owns model references. Only the document owner resolves them.
mod overlay;
use crate::{
    edge_selection::{History, Kind},
    operation::{Action, Panel, message},
    quantity::{Inputs, shown, text},
    sessions::{Outcome, Sessions},
    sketch::Preview,
    sketch_facts::Source,
};
use ferritecad_document::{
    DatumReference as Ref, DocumentVersion, EditChange, Expression, FeatureAddition, ObjectPayload,
    PathPoint, Pipe, PipeSection, SolidOperation as Op, SpacePath,
};
use ferritecad_jobs::EditRequest;
use ferritecad_kernel::{OperationContext, PathRun};
use ferritecad_types::{CadError, ObjectId, Point3 as P, Result, StableEntityId as Id};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

#[derive(Default, Debug)]
pub(crate) struct Editor {
    form: Option<Box<Form>>,
    pub(crate) pending: Option<EditRequest>,
    pub(crate) can_apply: bool,
}

#[derive(Debug)]
struct Row {
    id: Id,
    xyz: [String; 3],
    radius: String,
    anchor: Option<Ref>,
}

#[derive(Debug, Clone, PartialEq)]
enum Sources {
    Anchors(Vec<Option<Ref>>),
    Chain(Ref, bool),
}
#[derive(Debug, Default)]
struct Geometry {
    bases: Vec<P>,
    chain: Vec<PathRun>,
}

#[derive(Debug)]
struct Read {
    sources: Sources,
    value: Arc<OnceLock<std::result::Result<Geometry, String>>>,
}

#[derive(Debug)]
struct Form {
    points: Vec<ObjectId>,
    file: PathBuf,
    version: DocumentVersion,
    object: ObjectId,
    body: ObjectId,
    saved: Option<Pipe>,
    inputs: Inputs,
    history: History,
    names: ferritecad_document::ObjectLabels,
    title: String,
    body_name: String,
    bodies: Vec<(ObjectId, String)>,
    profiles: Vec<(ObjectId, String)>,
    operation: Op,
    profile: Option<ObjectId>,
    diameter: String,
    wall: String,
    radius: String,
    closed: bool,
    edges: bool,
    seed: Option<Ref>,
    reversed: bool,
    rows: Vec<Row>,
    selected: usize,
    read: Option<Read>,
    lang: ferritecad_ui::Language,
    problem: Option<String>,
    fit: bool,
}

impl Editor {
    pub(crate) fn active(&self) -> bool {
        self.form.is_some()
    }
    pub(crate) fn sketch_input(&self) -> Option<&History> {
        let f = self.form.as_ref()?;
        (!f.edges).then_some(&f.history)
    }
    pub(crate) fn begin(
        &mut self,
        path: &Path,
        source: &Source,
        edit: Option<ObjectId>,
        lang: ferritecad_ui::Language,
    ) -> bool {
        if self.active() {
            return false;
        }
        let object = edit.unwrap_or_else(ObjectId::new);
        let saved = if let Some(id) = edit {
            let Some(ObjectPayload::Pipe(p)) = source
                .objects
                .iter()
                .find(|o| o.id == id)
                .map(|o| &o.payload)
            else {
                return false;
            };
            Some(p.clone())
        } else {
            None
        };
        let inputs = source.inputs();
        let unit = inputs.length();
        let history = History::before(source, object);
        let bodies = source
            .fillet_bodies
            .iter()
            .filter_map(|choice| {
                let id = choice.target.as_ref()?.body;
                Some((id, source.object_name(id).to_owned()))
            })
            .collect();
        let profiles = source
            .objects
            .iter()
            .filter(|o| matches!(o.payload, ObjectPayload::Sketch(_)) && !history.blocked(o.id))
            .map(|o| (o.id, source.object_name(o.id).to_owned()))
            .collect();
        let mut f = Form {
            points: source
                .points
                .keys()
                .copied()
                .filter(|id| !history.blocked(*id))
                .collect(),
            file: path.into(),
            version: source.version,
            object,
            body: ObjectId::new(),
            operation: Op::NewBody,
            profile: None,
            diameter: shown(8., unit),
            wall: shown(1., unit),
            radius: shown(12., unit),
            closed: false,
            edges: false,
            seed: None,
            reversed: false,
            rows: vec![],
            selected: 0,
            read: None,
            title: crate::object_names::next(&source.objects, "Pipe", lang),
            body_name: crate::object_names::next(&source.objects, "Body", lang),
            bodies,
            profiles,
            names: source.model_tree.labels.clone(),
            history,
            inputs,
            saved,
            lang,
            problem: None,
            fit: true,
        };
        if let Some(p) = &f.saved {
            f.operation = p.operation;
            match &p.section {
                PipeSection::Round {
                    diameter,
                    thickness,
                } => {
                    f.diameter = text(diameter, unit);
                    f.wall = text(thickness, unit);
                }
                PipeSection::Sketch { profile } => f.profile = Some(*profile),
            }
            match &p.path {
                SpacePath::Edges { seed, reversed } => {
                    f.edges = true;
                    f.seed = Some(*seed);
                    f.reversed = *reversed;
                }
                SpacePath::Points {
                    points,
                    radius,
                    closed,
                } => {
                    f.radius = text(radius, unit);
                    f.closed = *closed;
                    f.rows = points
                        .iter()
                        .map(|p| Row {
                            id: p.id,
                            anchor: p.anchor,
                            xyz: p.xyz.each_ref().map(|e| text(e, unit)),
                            radius: p
                                .radius
                                .as_ref()
                                .map_or_else(String::new, |e| text(e, unit)),
                        })
                        .collect();
                }
            }
        }
        self.form = Some(Box::new(f));
        true
    }

    pub(crate) fn inspect(&mut self, sessions: &Sessions, ctx: &egui::Context) {
        let Some(f) = &mut self.form else { return };
        let Some(sources) = f.sources() else {
            f.read = None;
            return;
        };
        if f.read.as_ref().is_some_and(|r| r.sources == sources) {
            return;
        }
        let Some((port, snapshot)) = sessions
            .switch_picture()
            .filter(|(_, s)| s.version() == f.version)
        else {
            return;
        };
        let value = Arc::new(OnceLock::new());
        let reply = Arc::downgrade(&value);
        f.read = Some(Read {
            sources: sources.clone(),
            value,
        });
        let id = f.object;
        let ctx = ctx.clone();
        port.inspect(
            snapshot.version(),
            move |model, kernel| {
                let mut g = Geometry::default();
                let context = OperationContext::default();
                match sources {
                    Sources::Anchors(list) => {
                        for anchor in list {
                            g.bases.push(match anchor {
                                None => P::ORIGIN,
                                Some(r) => model.pipe_point(id, r, kernel, &context)?,
                            });
                        }
                    }
                    Sources::Chain(seed, rev) => {
                        g.chain = model.pipe_edges(id, seed, rev, kernel, &context)?
                    }
                }
                Ok(g)
            },
            move |result| {
                if let Some(slot) = reply.upgrade() {
                    let _ = slot.set(result.map_err(|e| e.to_string()));
                    ctx.request_repaint();
                }
            },
        );
    }

    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        outcome: Outcome<&str>,
        preview: &mut Preview,
    ) {
        let Some(f) = &mut self.form else { return };
        let lang = ferritecad_ui::Language::from_ui(ui);
        f.lang = lang;
        let panel = Panel::fields(
            ui,
            if f.saved.is_some() {
                crate::language::tr!(lang, "Edit Pipe")
            } else {
                crate::language::tr!(lang, "Pipe")
            },
            running,
            |ui| f.fields(ui),
        );
        let changes = f.changes();
        let enabled = self.can_apply && changes.as_ref().is_ok_and(|c| !c.is_empty());
        let response = panel.finish(ui, preview, f.version, &changes, enabled, |ui| {
            if let Err(e) = &changes {
                ui.label(
                    crate::language::messages::diagnostic(
                        ferritecad_ui::Language::from_ui(ui),
                        &f.inputs.units.error(e),
                    )
                    .as_ref(),
                );
            }
            let read = f
                .read
                .as_ref()
                .and_then(|r| r.value.get())
                .and_then(|r| r.as_ref().err());
            message(
                ui,
                f.problem.as_ref().or(read).map(String::as_str),
                Some(&outcome),
            );
        });
        match response {
            Action::Apply => {
                if let Ok(changes) = changes {
                    self.pending = Some(EditRequest {
                        source: f.file.clone(),
                        expected: f.version,
                        changes,
                        destination: PathBuf::new(),
                    });
                }
            }
            Action::Cancel => *self = Self::default(),
            Action::None => {}
        }
    }
}

impl Form {
    fn sources(&self) -> Option<Sources> {
        if self.edges {
            return self.seed.map(|s| Sources::Chain(s, self.reversed));
        }
        self.rows
            .iter()
            .any(|p| p.anchor.is_some())
            .then(|| Sources::Anchors(self.rows.iter().map(|p| p.anchor).collect()))
    }
    fn geometry(&self) -> Option<&Geometry> {
        let read = self.read.as_ref()?;
        if Some(&read.sources) != self.sources().as_ref() {
            return None;
        }
        read.value.get()?.as_ref().ok()
    }
    fn push(&mut self, p: [f64; 3], anchor: Option<Ref>) {
        self.selected = self.rows.len();
        self.rows.push(Row {
            id: Id::new(),
            anchor,
            xyz: p.map(|v| shown(v, self.inputs.length())),
            radius: String::new(),
        });
        self.problem = None;
        self.fit = true;
    }
    fn length(&self, s: &str, old: Option<&Expression>) -> Result<Expression> {
        self.inputs.value(s, self.inputs.length(), old)
    }
    fn point(&self, p: &Row) -> Result<PathPoint> {
        let saved = match self.saved.as_ref().map(|s| &s.path) {
            Some(SpacePath::Points { points, .. }) => points.iter().find(|old| old.id == p.id),
            _ => None,
        };
        let coord = |i: usize| self.length(&p.xyz[i], saved.map(|old| &old.xyz[i]));
        Ok(PathPoint {
            id: p.id,
            anchor: p.anchor,
            xyz: [coord(0)?, coord(1)?, coord(2)?],
            radius: if p.radius.trim().is_empty() {
                None
            } else {
                Some(self.length(&p.radius, saved.and_then(|p| p.radius.as_ref()))?)
            },
        })
    }
    fn changes(&self) -> Result<Vec<EditChange>> {
        let path = if self.edges {
            SpacePath::Edges {
                seed: self.seed.ok_or_else(|| {
                    CadError::input(crate::language::tr!(
                        self.lang,
                        "Click an edge to follow its tangent chain."
                    ))
                })?,
                reversed: self.reversed,
            }
        } else {
            let minimum = if self.closed { 3 } else { 2 };
            if self.rows.len() < minimum {
                return Err(CadError::input(match self.lang {
                    ferritecad_ui::Language::English => {
                        format!("Choose at least {minimum} points.")
                    }
                    ferritecad_ui::Language::Russian => {
                        format!("Выберите не менее {minimum} точек.")
                    }
                }));
            }
            let old = match self.saved.as_ref().map(|p| &p.path) {
                Some(SpacePath::Points { radius, .. }) => Some(radius),
                _ => None,
            };
            SpacePath::Points {
                points: self
                    .rows
                    .iter()
                    .map(|p| self.point(p))
                    .collect::<Result<_>>()?,
                radius: self.length(&self.radius, old)?,
                closed: self.closed,
            }
        };
        let section = if let Some(profile) = self.profile {
            PipeSection::Sketch { profile }
        } else {
            let (d, t) = match self.saved.as_ref().map(|s| &s.section) {
                Some(PipeSection::Round {
                    diameter,
                    thickness,
                }) => (Some(diameter), Some(thickness)),
                _ => (None, None),
            };
            PipeSection::Round {
                diameter: self.length(&self.diameter, d)?,
                thickness: self.length(&self.wall, t)?,
            }
        };
        let operation = self.operation;
        let object = self.object;
        if let Some(saved) = &self.saved {
            let mut edits = vec![];
            if saved.path != path || saved.section != section {
                edits.push(EditChange::SetPipe {
                    object,
                    path,
                    section,
                });
            }
            if operation != saved.operation {
                edits.push(EditChange::SetOperation { object, operation });
            }
            return Ok(edits);
        }
        let feature = FeatureAddition::Pipe {
            path,
            section,
            operation,
        };
        let name = Some(self.title.clone());
        Ok(vec![if operation == Op::NewBody {
            EditChange::AddBody {
                object: self.body,
                name: Some(self.body_name.clone()),
                feature_object: object,
                feature_name: name,
                feature,
            }
        } else {
            EditChange::AddFeature {
                object,
                body: self.body,
                name,
                feature,
            }
        }])
    }

    fn fields(&mut self, ui: &mut egui::Ui) {
        use crate::language::{text, tr};
        let lang = ferritecad_ui::Language::from_ui(ui);
        let unit = self.inputs.length();
        let existing = self.saved.as_ref().map(|p| p.previous.is_some());
        ui.horizontal_wrapped(|ui| {
            for (op, label) in [
                (Op::NewBody, text!("New body")),
                (Op::Add, text!("Add")),
                (Op::Cut, text!("Cut")),
            ] {
                let target = op != Op::NewBody;
                if existing.is_some_and(|was| was != target) {
                    continue;
                }
                if ui
                    .add_enabled(
                        !target || !self.bodies.is_empty(),
                        egui::Button::selectable(self.operation == op, label.get(lang)),
                    )
                    .clicked()
                {
                    if !target && self.operation != op {
                        self.body = ObjectId::new();
                    }
                    self.operation = op;
                    if target && existing.is_none() && !self.bodies.iter().any(|b| b.0 == self.body)
                    {
                        self.body = self.bodies[0].0;
                    }
                }
            }
        });
        if self.saved.is_none() && self.operation != Op::NewBody {
            egui::ComboBox::from_id_salt("pipe body")
                .selected_text(self.names.get(self.body))
                .show_ui(ui, |ui| {
                    for (id, name) in &self.bodies {
                        ui.selectable_value(&mut self.body, *id, name);
                    }
                });
        }
        ui.separator();
        if !self.profiles.is_empty() || self.profile.is_some() {
            egui::ComboBox::from_id_salt("pipe profile")
                .selected_text(
                    self.profile
                        .map_or(tr!(lang, "Round section"), |id| self.names.get(id)),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.profile, None, tr!(lang, "Round section"));
                    for (id, name) in &self.profiles {
                        ui.selectable_value(
                            &mut self.profile,
                            Some(*id),
                            format!("{} · {name}", tr!(lang, "Sweep")),
                        );
                    }
                });
        }
        if self.profile.is_none() {
            number(
                ui,
                &format!("{} ({unit})", tr!(lang, "Diameter")),
                &mut self.diameter,
            );
            number(
                ui,
                &format!("{} ({unit})", tr!(lang, "Wall")),
                &mut self.wall,
            );
            ui.small(tr!(lang, "Zero wall thickness makes a solid rod."));
        } else {
            ui.small(tr!(
                lang,
                "Place the sketch normal to the path at its start."
            ));
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.edges, false, tr!(lang, "Points"));
            ui.selectable_value(&mut self.edges, true, tr!(lang, "Edge chain"));
        });
        if self.edges {
            ui.label(tr!(
                lang,
                "Click a straight or circular edge. Tangent neighbours follow automatically."
            ));
            if let Some(Ref::Model { entity, .. }) = self.seed {
                ui.label(
                    crate::language::messages::geometry(lang, &self.names.reference(entity))
                        .as_ref(),
                );
            }
            ui.checkbox(&mut self.reversed, tr!(lang, "Reverse"));
        } else {
            number(
                ui,
                &format!("{} ({unit})", tr!(lang, "Bend")),
                &mut self.radius,
            );
            ui.checkbox(&mut self.closed, tr!(lang, "Closed path"));
            ui.small(tr!(
                lang,
                "Click a vertex, circle centre or sketch point. Enter offsets for linked points."
            ));
            self.table(ui);
        }
        if let Some(runs) = self.runs() {
            let length = runs.iter().map(PathRun::length).sum();
            let label = if self.profile.is_none() {
                tr!(lang, "Developed length")
            } else {
                tr!(lang, "Axis length")
            };
            ui.label(format!("{label}  {}", self.inputs.units.length(length)));
        }
    }
    fn table(&mut self, ui: &mut egui::Ui) {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        if !self.points.is_empty() {
            egui::ComboBox::from_id_salt("pipe_datum")
                .selected_text(tr!(lang, "Add datum point…"))
                .show_ui(ui, |ui| {
                    for i in 0..self.points.len() {
                        let object = self.points[i];
                        if ui.button(self.names.get(object)).clicked() {
                            self.push([0.; 3], Some(Ref::DatumPoint { object }));
                        }
                    }
                });
        }
        let width = ((ui.available_width() - 46.) / 4.).max(33.);
        ui.spacing_mut().item_spacing.x = 4.;
        egui::Grid::new("pipe stations")
            .spacing([3., 4.])
            .min_col_width(16.)
            .show(ui, |ui| {
                ui.label("#");
                for label in ["X", "Y", "Z", "R"] {
                    ui.add_sized([width, 18.], egui::Label::new(label));
                }
                ui.end_row();
                for (i, p) in self.rows.iter_mut().enumerate() {
                    ui.selectable_value(&mut self.selected, i, (i + 1).to_string());
                    for (axis, s) in p.xyz.iter_mut().chain([&mut p.radius]).enumerate() {
                        let r = ui.add_sized(
                            [width, 20.],
                            ferritecad_ui::number(
                                egui::TextEdit::singleline(s)
                                    .id(egui::Id::new(("pipe field", p.id, axis)))
                                    .desired_width(width),
                            ),
                        );
                        #[cfg(test)]
                        ui.data_mut(|d| {
                            d.insert_temp(egui::Id::new(("pipe cell", i, axis)), r.rect)
                        });
                        if r.gained_focus() {
                            self.selected = i;
                        }
                        if r.changed() {
                            self.fit = true;
                        }
                    }
                    ui.end_row();
                }
            });
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr!(lang, "Add point")).clicked() {
                self.push([0.; 3], None);
            }
            if ui
                .add_enabled(self.rows.len() >= 2, egui::Button::new(tr!(lang, "Insert")))
                .on_hover_text(tr!(lang, "Insert midway along the selected segment."))
                .clicked()
            {
                let i = self
                    .selected
                    .min(self.rows.len() - if self.closed { 1 } else { 2 });
                self.insert(i);
            }
            if ui
                .add_enabled(
                    !self.rows.is_empty(),
                    egui::Button::new(tr!(lang, "Delete")),
                )
                .clicked()
            {
                self.rows.remove(self.selected);
                self.selected = self.selected.min(self.rows.len().saturating_sub(1));
                self.problem = None;
            }
        });
        if let Some(row) = self.rows.get_mut(self.selected)
            && let Some(anchor) = row.anchor
        {
            let name = match anchor {
                Ref::DatumPoint { object } => self.names.get(object).into(),
                Ref::Model { entity, .. } => {
                    crate::language::messages::geometry(lang, &self.names.reference(entity))
                        .into_owned()
                }
                Ref::Point { sketch, .. } => {
                    format!("{} · {}", self.names.get(sketch), tr!(lang, "sketch point"))
                }
                _ => String::new(),
            };
            ui.label(name);
        }
        ui.small(tr!(lang, "Leave R blank to use the common bend radius."));
    }
}
fn number(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(ferritecad_ui::number(
            egui::TextEdit::singleline(value).desired_width(76.),
        ));
    });
}

#[cfg(test)]
mod tests;
