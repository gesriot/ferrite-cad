// SPDX-License-Identifier: MIT
//! Edit a placement, scale or linked copy at its history position.
mod picking;
mod scale;
use ferritecad_document::ScaleCenter;

use crate::{
    edge_selection::{History, Kind},
    feature_input::Target,
    operation::{Action, Panel, message},
    sessions::Outcome,
    sketch::Preview,
    sketch_facts::Source,
};
use ferritecad_document::{
    CopySource, DatumReference as Ref, DocumentVersion, EditChange, FeatureAddition, Motion,
    ObjectLabels, ObjectPayload, SketchLabels, SketchUnits,
};
use ferritecad_jobs::EditRequest;
use ferritecad_types::{CadError, ObjectId, Result, Unit};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Debug, Default)]
pub(crate) struct Editor {
    form: Option<Box<Form>>,
    pub(crate) pending: Option<EditRequest>,
    pub(crate) blocked: Option<String>,
    pub(crate) can_apply: bool,
    references: Option<picking::Check>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Method {
    Scale,
    Translate,
    Rotate,
    Align,
}

#[derive(Debug)]
struct Form {
    resize: scale::Resize,
    axes: Vec<ObjectId>,
    points: Vec<ObjectId>,
    path: PathBuf,
    version: DocumentVersion,
    body: ObjectId,
    object: ObjectId,
    name: String,
    body_name: String,
    link: Option<CopySource>,
    saved: Option<(Option<CopySource>, Motion)>,
    target: Option<Target>,
    names: ObjectLabels,
    history: History,
    sources: HashMap<ObjectId, CopySource>,
    planes: Vec<ObjectId>,
    sketches: HashMap<ObjectId, SketchLabels>,
    units: SketchUnits,
    inputs: crate::quantity::Inputs,
    method: Method,
    xyz: [String; 3],
    angle: String,
    axis: Option<Ref>,
    planes_pair: [Option<Ref>; 2],
    slot: usize,
    lang: ferritecad_ui::Language,
    problem: Option<String>,
}

impl Editor {
    pub(crate) fn size(&mut self, slot: usize) -> Option<crate::size_handles::Field<'_>> {
        let f = self.form.as_mut()?;
        if f.method != Method::Translate || self.blocked.is_some() {
            return None;
        }
        Some(crate::size_handles::Field {
            label: [
                ferritecad_ui::Text::new("X", "X"),
                ferritecad_ui::Text::new("Y", "Y"),
                ferritecad_ui::Text::new("Z", "Z"),
            ][slot],
            text: &mut f.xyz[slot],
            saved: match &f.saved {
                Some((_, Motion::Translate { x, y, z })) => Some([x, y, z][slot]),
                _ => None,
            },
            unit: f.units.length_unit(),
            anchor: crate::size_handles::Anchor::Move(f.body, slot),
            refusal: Some(&mut f.problem),
        })
    }

    pub(crate) fn active(&self) -> bool {
        self.form.is_some()
    }
    pub(crate) fn target(&self) -> Option<Target> {
        self.form.as_ref()?.target
    }

    pub(crate) fn begin(
        &mut self,
        path: &Path,
        source: &Source,
        body: ObjectId,
        link: Option<CopySource>,
        lang: ferritecad_ui::Language,
    ) -> bool {
        if self.active() {
            return false;
        }
        let copy = link.is_some();
        let object = ObjectId::new();
        let mut f = Form {
            resize: Default::default(),
            axes: source.axes.keys().copied().collect(),
            points: source.points.keys().copied().collect(),
            path: path.into(),
            version: source.version,
            object,
            body: if copy { ObjectId::new() } else { body },
            name: crate::object_names::next(
                &source.objects,
                if copy { "Copy" } else { "Move" },
                lang,
            ),
            body_name: if copy {
                crate::object_names::next(&source.objects, "Body", lang)
            } else {
                source.object_name(body).into()
            },
            link,
            saved: None,
            target: None,
            names: source.model_tree.labels.clone(),
            history: History::before(source, object),
            sources: HashMap::new(),
            planes: vec![],
            sketches: HashMap::new(),
            units: source.sketch_units,
            inputs: source.inputs(),
            method: Method::Translate,
            xyz: std::array::from_fn(|_| "0".into()),
            angle: crate::quantity::shown(90f64.to_radians(), source.sketch_units.angle_unit()),
            axis: None,
            planes_pair: [None; 2],
            slot: 0,
            lang,
            problem: None,
        };
        for o in &source.objects {
            match &o.payload {
                ObjectPayload::DatumPlane(_) => f.planes.push(o.id),
                ObjectPayload::Sketch(s) => {
                    f.sketches.insert(o.id, SketchLabels::new(s, f.units));
                }
                ObjectPayload::Body(b) if b.shown_feature().is_some() => {
                    f.sources.insert(o.id, CopySource::Body(o.id));
                }
                p if p.kind().is_some_and(|k| k.is_feature()) => {
                    f.sources.insert(o.id, CopySource::Feature(o.id));
                }
                _ => {}
            }
        }
        self.form = Some(Box::new(f));
        true
    }

    pub(crate) fn edit(
        &mut self,
        path: &Path,
        source: &Source,
        id: ObjectId,
        lang: ferritecad_ui::Language,
    ) -> bool {
        let (link, motion) = match source
            .objects
            .iter()
            .find(|o| o.id == id)
            .map(|o| &o.payload)
        {
            Some(ObjectPayload::MoveBody(m)) => (None, &m.motion),
            Some(ObjectPayload::CopyBody(m)) => (Some(m.source), &m.motion),
            _ => return false,
        };
        let Some(body) = source.body_of(id) else {
            return false;
        };
        if !self.begin(path, source, body, link, lang) {
            return false;
        }
        let f = self.form.as_mut().expect("just opened");
        f.object = id;
        f.body = body;
        f.body_name = source.object_name(body).into();
        f.name = source.object_name(id).into();
        f.history = History::before(source, id);
        f.target = link.is_none().then(|| Target::new(source, body, id));
        f.saved = Some((link, motion.clone()));
        match motion {
            Motion::Scale { center, factors } => {
                f.method = Method::Scale;
                f.resize.center = *center;
                f.resize.uniform = factors[0] == factors[1] && factors[1] == factors[2];
                f.resize.input = source
                    .objects
                    .iter()
                    .find(|o| o.id == id)
                    .and_then(|o| o.payload.previous_feature());
                f.xyz = factors.each_ref().map(|e| text(e, Unit::Unitless));
            }
            Motion::Translate { x, y, z } => {
                f.xyz = [x, y, z].map(|e| text(e, f.units.length_unit()))
            }
            Motion::Rotate { axis, angle } => {
                f.method = Method::Rotate;
                f.axis = Some(*axis);
                f.angle = text(angle, f.units.angle_unit());
            }
            Motion::Align { from, to } => {
                f.method = Method::Align;
                f.planes_pair = [Some(*from), Some(*to)];
            }
        }
        true
    }

    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        outcome: Outcome<&str>,
        preview: &mut Preview,
    ) {
        let Some(f) = self.form.as_mut() else { return };
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        f.lang = lang;
        let title = if f.saved.is_some() {
            match (lang, f.command()) {
                (ferritecad_ui::Language::English, cmd) => format!("Edit {cmd} · {}", f.name),
                (ferritecad_ui::Language::Russian, "Scale") => {
                    format!("Правка масштаба · {}", f.name)
                }
                (ferritecad_ui::Language::Russian, "Copy") => {
                    format!("Правка копии · {}", f.name)
                }
                (ferritecad_ui::Language::Russian, _) => format!("Правка сдвига · {}", f.name),
            }
        } else {
            crate::language::phrases::object_prefix(lang, f.command()).into()
        };
        let panel = Panel::fields(ui, &title, running, |ui| {
            ui.add_enabled_ui(self.blocked.is_none(), |ui| f.fields(ui));
        });
        let changes = if let Some(reason) = self
            .blocked
            .as_ref()
            .or_else(|| self.references.as_ref()?.failure(f))
        {
            Err(CadError::input(reason.clone()))
        } else {
            f.changes()
        };
        let enabled = self.can_apply && matches!(&changes,Ok(c) if !c.is_empty());
        // The edit borrows the input scene. Show the saved result even
        // before a field changes, without allowing a no-op Apply.
        let unchanged;
        let picture = if matches!(&changes,Ok(c) if c.is_empty())
            && let Some((_, motion)) = &f.saved
            && matches!(f.method, Method::Translate | Method::Scale)
        {
            unchanged = Ok(vec![EditChange::SetMotion {
                object: f.object,
                motion: motion.clone(),
            }]);
            &unchanged
        } else {
            &changes
        };
        let action = panel.finish(ui, preview, f.version, picture, enabled, |ui| {
            if f.problem.is_none() {
                match &changes {
                    Err(_)
                        if self.blocked.is_none()
                            && match f.method {
                                Method::Scale | Method::Translate => false,
                                Method::Rotate => f.axis.is_none(),
                                Method::Align => f.planes_pair.contains(&None),
                            } => {}
                    Err(e) => {
                        ui.label(crate::language::messages::error(
                            ferritecad_ui::Language::from_ui(ui),
                            e,
                        ));
                    }
                    Ok(c) if c.is_empty() => {
                        ui.small(tr!(lang, "No changes."));
                    }
                    _ => {}
                }
            }
            message(ui, f.problem.as_deref(), Some(&outcome));
        });
        match action {
            Action::Cancel => *self = Self::default(),
            Action::Apply => {
                self.pending = Some(EditRequest {
                    source: f.path.clone(),
                    destination: PathBuf::new(),
                    expected: f.version,
                    changes: changes.expect("enabled"),
                })
            }
            Action::None => {}
        }
    }
}

use crate::quantity::text;
#[cfg(test)]
use ferritecad_document::Expression;
impl Form {
    fn command(&self) -> &'static str {
        if self.method == Method::Scale {
            "Scale"
        } else if self.link.is_some() {
            "Copy"
        } else {
            "Move"
        }
    }

    fn motion(&self) -> Result<Motion> {
        let saved = self.saved.as_ref().map(|s| &s.1);
        Ok(match self.method {
            Method::Scale => self.scale_motion()?,
            Method::Translate => {
                let old = match saved {
                    Some(Motion::Translate { x, y, z }) => [Some(x), Some(y), Some(z)],
                    _ => [None; 3],
                };
                let field = |i: usize| {
                    self.inputs
                        .value(&self.xyz[i], self.units.length_unit(), old[i])
                };
                Motion::Translate {
                    x: field(0)?,
                    y: field(1)?,
                    z: field(2)?,
                }
            }
            Method::Rotate => {
                let old = match saved {
                    Some(Motion::Rotate { angle, .. }) => Some(angle),
                    _ => None,
                };
                Motion::Rotate {
                    axis: self.axis.ok_or_else(|| {
                        CadError::input(crate::language::tr!(
                            self.lang,
                            "Pick a straight edge or a sketch line."
                        ))
                    })?,
                    angle: self
                        .inputs
                        .value(&self.angle, self.units.angle_unit(), old)?,
                }
            }
            Method::Align => {
                let [Some(from), Some(to)] = self.planes_pair else {
                    return Err(CadError::input(crate::language::tr!(
                        self.lang,
                        "Pick the two planes or planar faces."
                    )));
                };
                Motion::Align { from, to }
            }
        })
    }

    fn changes(&self) -> Result<Vec<EditChange>> {
        let object = self.object;
        let motion = self.motion()?;
        let mut changes = vec![];
        if let Some((link, old)) = &self.saved {
            if let Some(source) = self.link
                && self.link != *link
            {
                changes.push(EditChange::SetCopySource { object, source });
            }
            if *old != motion {
                changes.push(EditChange::SetMotion { object, motion });
            }
        } else if let Some(source) = self.link {
            changes.push(EditChange::AddBody {
                object: self.body,
                name: Some(self.body_name.clone()),
                feature_object: object,
                feature_name: Some(self.name.clone()),
                feature: FeatureAddition::CopyBody { source, motion },
            });
        } else {
            changes.push(EditChange::AddFeature {
                object,
                body: self.body,
                name: Some(self.name.clone()),
                feature: FeatureAddition::MoveBody { motion },
            });
        }
        Ok(changes)
    }

    fn fields(&mut self, ui: &mut egui::Ui) {
        use crate::language::{text, tr};
        let lang = ferritecad_ui::Language::from_ui(ui);
        self.lang = lang;
        if let Some(link) = self.link {
            ui.label(format!(
                "{} · {}",
                tr!(lang, "Source"),
                self.names.get(link.id())
            ));
            ui.small(match link {
                CopySource::Body(_) => {
                    tr!(
                        lang,
                        "Follows the Body, including later operations and rollback."
                    )
                }
                CopySource::Feature(_) => tr!(lang, "Follows edits through this operation only."),
            });
            ui.small(tr!(
                lang,
                "Choose a Body or operation in the tree to change the source."
            ));
        } else {
            ui.label(format!("{} · {}", tr!(lang, "Body"), self.body_name));
        }
        if self.method == Method::Scale {
            return self.scale_fields(ui);
        }
        ui.horizontal(|ui| {
            for (method, label) in [
                (Method::Translate, text!("Translate")),
                (Method::Rotate, text!("Rotate")),
                (Method::Align, text!("Align")),
            ] {
                if ui
                    .selectable_label(self.method == method, label.get(lang))
                    .clicked()
                {
                    self.method = method;
                    self.slot = 0;
                    self.problem = None;
                }
            }
        });
        let field = |ui: &mut egui::Ui, salt: &str, label: &str, s: &mut String, unit: Unit| {
            ui.horizontal(|ui| {
                ui.label(format!("{label} ({unit})"));
                ui.push_id(salt, |ui| {
                    ui.add(ferritecad_ui::number(
                        egui::TextEdit::singleline(s).desired_width(115.),
                    ))
                });
            });
        };
        match self.method {
            Method::Scale => unreachable!(),
            Method::Translate => {
                for (label, s) in ["X", "Y", "Z"].into_iter().zip(&mut self.xyz) {
                    field(ui, label, label, s, self.units.length_unit());
                }
                ui.small(tr!(
                    lang,
                    "Drag a numeric arrow or edit a formula in its field. Pick a face to align or a straight edge to rotate."
                ));
            }
            Method::Rotate => {
                self.reference(ui, tr!(lang, "Axis"), 0, self.axis);
                ui.small(tr!(lang, "You can also select an axis in the tree."));
                field(
                    ui,
                    "Angle",
                    tr!(lang, "Angle"),
                    &mut self.angle,
                    self.units.angle_unit(),
                );
                ui.small(tr!(
                    lang,
                    "Pick a straight edge or a sketch line. Hold Shift to prefer sketch lines."
                ));
            }
            Method::Align => {
                self.reference(ui, tr!(lang, "From"), 0, self.planes_pair[0]);
                self.reference(ui, tr!(lang, "To"), 1, self.planes_pair[1]);
                ui.small(tr!(lang, "Align both origins, normals and X directions."));
            }
        }
    }
    fn reference(&mut self, ui: &mut egui::Ui, title: &str, i: usize, input: Option<Ref>) {
        let lang = ferritecad_ui::Language::from_ui(ui);
        let label = input.map_or_else(
            || crate::language::tr!(lang, "Pick…").into(),
            |r| self.label(r),
        );
        let clicked = if let Some(r) = input {
            crate::references::link(ui, &format!("{title} · {label}"), r, self.slot == i).clicked()
        } else {
            ui.selectable_label(self.slot == i, format!("{title} · {label}"))
                .clicked()
        };
        if clicked {
            self.slot = i;
        }
    }
}
#[cfg(test)]
mod tests;
