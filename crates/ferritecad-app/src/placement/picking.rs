// SPDX-License-Identifier: MIT
//! A placement uses the displayed result, not necessarily the producer of a face.
use super::*;
use crate::{Hovered, LiveScene};
use ferritecad_viewport::RenderSnapshot;

impl Form {
    pub(super) fn label(&self, input: Ref) -> String {
        crate::planes::reference_label(&self.names, &self.sketches, input, self.lang)
    }

    fn independent(&self, id: ObjectId) -> std::result::Result<(), String> {
        if self.history.blocked(id) || (self.link.is_some() && id == self.body) {
            let name = self.names.get(id);
            return Err(match self.lang {
                ferritecad_ui::Language::English => {
                    format!(
                        "{name} depends on this {}. Choose an earlier input.",
                        self.command()
                    )
                }
                ferritecad_ui::Language::Russian => {
                    let op = crate::language::phrases::object_prefix(self.lang, self.command());
                    format!("«{name}» зависит от операции «{op}». Выберите более ранний объект.")
                }
            });
        }
        Ok(())
    }

    fn choose(&mut self, r: Ref) {
        if self.method == Method::Scale {
            if matches!(
                r,
                Ref::DatumPoint { .. } | Ref::Model { .. } | Ref::Point { .. }
            ) {
                self.resize.center = ScaleCenter::Point { point: r };
                self.problem = None;
            } else {
                self.problem = Some(
                    crate::language::tr!(self.lang, "Pick a point or vertex as the centre.").into(),
                );
            }
            return;
        }

        self.problem = None;
        let edge = match r {
            Ref::Axis { .. } | Ref::Curve { .. } => true,
            Ref::Model { entity, .. } => {
                entity.meaning.kind == ferritecad_document::EntityKind::Edge
            }
            _ => false,
        };
        if edge {
            self.method = Method::Rotate;
            self.axis = Some(r);
            self.slot = 0;
        } else {
            self.method = Method::Align;
            self.planes_pair[self.slot] = Some(r);
            if self.planes_pair[1 - self.slot].is_none() {
                self.slot = 1 - self.slot
            }
        }
    }

    fn target<'a, P>(
        &self,
        scene: &'a LiveScene<P>,
        snapshot: &RenderSnapshot,
        hit: Hovered,
    ) -> std::result::Result<(Kind, &'a ferritecad_scene::EntityMeaning), String> {
        use crate::language::tr;
        if scene.edit_source.as_ref().map(|s| s.version) != Some(self.version) {
            return Err(tr!(self.lang, "Wait for the current document.").into());
        }
        if self.method == Method::Scale && !matches!(hit, Hovered::Vertex(_)) {
            return Err(tr!(self.lang, "Pick a vertex or a datum point.").into());
        }
        let (kind, names) = match hit {
            Hovered::Vertex(id) if self.method == Method::Scale => {
                (Kind::Vertex, scene.vertices.of(id, snapshot))
            }
            Hovered::Face(id) if self.method != Method::Rotate => {
                (Kind::Face, scene.faces.of(id, snapshot))
            }
            Hovered::Edge(id) if self.method != Method::Align => {
                (Kind::Edge, scene.edges.of(id, snapshot))
            }
            _ => {
                return Err(match self.method {
                    Method::Scale => tr!(self.lang, "Pick a vertex or point."),
                    Method::Rotate => tr!(self.lang, "Pick a straight edge or a sketch line."),
                    Method::Align => tr!(self.lang, "Pick a plane or planar face."),
                    Method::Translate => {
                        tr!(self.lang, "Pick a face or straight edge, or drag an arrow.")
                    }
                }
                .into());
            }
        };
        let name = kind.unique(names, self.lang)?;
        self.independent(name.feature)?;
        self.independent(name.producer)?;
        Ok((kind, name))
    }
}

impl Editor {
    pub(crate) fn row(&mut self, id: ObjectId) {
        let Some(f) = self.form.as_mut() else { return };
        if self.blocked.is_some() {
            return;
        }
        if let Err(problem) = f.independent(id) {
            f.problem = Some(problem);
        } else if f.axes.contains(&id) {
            f.choose(Ref::Axis { object: id });
        } else if f.points.contains(&id) && f.method == Method::Scale {
            f.choose(Ref::DatumPoint { object: id });
        } else if f.planes.contains(&id) {
            f.choose(Ref::Plane { object: id });
        } else if f.link.is_some()
            && let Some(link) = f.sources.get(&id)
        {
            f.link = Some(*link);
            f.problem = None;
        } else {
            f.problem = Some(
                crate::language::tr!(f.lang, "Pick a plane in the tree or geometry in the view.")
                    .into(),
            )
        }
    }

    pub(crate) fn hover<P>(
        &self,
        scene: &LiveScene<P>,
        snapshot: &RenderSnapshot,
        hit: Hovered,
    ) -> Hovered {
        if self
            .form
            .as_ref()
            .is_some_and(|f| self.blocked.is_some() || f.target(scene, snapshot, hit).is_err())
        {
            Hovered::Nothing
        } else {
            hit
        }
    }

    pub(crate) fn click<P>(
        &mut self,
        scene: &LiveScene<P>,
        snapshot: &RenderSnapshot,
        hit: Hovered,
        overlay: Option<Ref>,
    ) {
        let Some(f) = self.form.as_mut() else { return };
        if self.blocked.is_some() {
            return;
        }
        if let Some(input) = overlay {
            let id = match input {
                Ref::Plane { object } | Ref::Axis { object } | Ref::DatumPoint { object } => {
                    return self.row(object);
                }
                Ref::Point { sketch, .. } if f.method == Method::Scale => sketch,
                Ref::Curve { sketch, .. } => sketch,
                _ => return,
            };
            match f.independent(id) {
                Err(problem) => f.problem = Some(problem),
                Ok(()) => f.choose(input),
            }
        } else {
            match f.target(scene, snapshot, hit) {
                Ok((kind, name)) => f.choose(Ref::Model {
                    result: name.feature,
                    entity: kind.reference(name).reference,
                }),
                Err(problem) => f.problem = Some(problem),
            }
        }
    }

    pub(crate) fn sketch_input(&self) -> Option<(&History, Option<Ref>)> {
        let f = self.form.as_deref()?;
        (f.method == Method::Rotate).then_some((&f.history, f.axis))
    }

    pub(crate) fn blocked_plane(&self, id: ObjectId) -> bool {
        self.form.as_ref().is_some_and(|f| f.history.blocked(id))
    }
}

use std::sync::{Arc, OnceLock};

#[derive(Debug)]
pub(super) struct Check {
    inputs: Vec<(ferritecad_ui::Text, Ref)>,
    pub(super) answer: Arc<OnceLock<Option<String>>>,
}

impl Form {
    fn references(&self) -> Vec<(ferritecad_ui::Text, Ref)> {
        use crate::language::text;
        let mut refs = vec![];
        match self.method {
            Method::Align => {
                for (name, r) in [text!("From"), text!("To")]
                    .into_iter()
                    .zip(self.planes_pair)
                {
                    if let Some(input) = r {
                        refs.push((name, input))
                    }
                }
            }
            Method::Rotate => {
                if let Some(axis) = self.axis {
                    refs.push((text!("Axis"), axis))
                }
            }
            Method::Scale => {
                if let ScaleCenter::Point { point } = self.resize.center {
                    refs.push((text!("Centre"), point));
                }
            }
            Method::Translate => {}
        }
        refs
    }
}

impl Check {
    pub(super) fn failure(&self, f: &Form) -> Option<&String> {
        let failed = self.answer.get()?.as_ref()?;
        (self.inputs == f.references()).then_some(failed)
    }
}

impl Editor {
    pub(crate) fn inspect(&mut self, sessions: &crate::sessions::Sessions, ctx: &egui::Context) {
        self.read_dimensions(sessions, ctx);
        let Some(f) = self.form.as_ref() else { return };
        let inputs = f.references();
        if inputs.is_empty() {
            self.references = None;
            return;
        }
        if self.references.as_ref().is_some_and(|c| c.inputs == inputs) {
            return;
        }
        let Some((port, snapshot)) = sessions
            .switch_picture()
            .filter(|(_, p)| p.version() == f.version)
        else {
            return;
        };
        let object = f.object;
        let lang = f.lang;
        let names: Vec<_> = inputs.iter().map(|(_, r)| f.label(*r)).collect();
        let answer = Arc::new(OnceLock::new());
        let reply = Arc::downgrade(&answer);
        self.references = Some(Check {
            inputs: inputs.clone(),
            answer,
        });
        let ctx = ctx.clone();
        port.inspect(
            snapshot.version(),
            move |model, _| {
                for ((field, input), name) in inputs.into_iter().zip(names) {
                    if let Ref::Model { result, entity } = input
                        && model
                            .topology()
                            .resolve(entity.meaning.kind, object, result, &[entity])
                            .is_err()
                    {
                        let field = field.get(lang);
                        return Err(CadError::input(match lang {
                            ferritecad_ui::Language::English => {
                                format!("{field} · {name}. Pick a replacement.")
                            }
                            ferritecad_ui::Language::Russian => {
                                format!("{field} · {name}. Выберите замену.")
                            }
                        }));
                    }
                }
                Ok(())
            },
            move |answer| {
                if let Some(slot) = reply.upgrade() {
                    let _ = slot.set(answer.err().map(|e| e.to_string()));
                    ctx.request_repaint();
                }
            },
        );
    }
}
