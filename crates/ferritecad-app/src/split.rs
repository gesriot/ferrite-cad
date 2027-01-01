// SPDX-License-Identifier: MIT
//! Keep the exact retained side in the normal operation preview. Only its
//! complement is drawn from the input mesh, and only after a successful split.
use crate::{
    Hovered, LiveScene,
    edge_selection::{History, Kind},
    feature_input::Target,
    operation::{Action, Panel, message},
    sessions::{
        Outcome, Sessions,
        preview::{Feedback, Request},
    },
    sketch::Preview,
    sketch_facts::Source,
};
use ferritecad_document::{
    DatumReference as Ref, DocumentVersion, EditChange, FeatureAddition, ObjectLabels,
    ObjectPayload, SplitSide as Side,
};
use ferritecad_jobs::EditRequest;
use ferritecad_kernel::OperationContext;
use ferritecad_types::{CadError, ObjectId, Result};
use ferritecad_viewport::{RenderSnapshot, SectionPlane};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

#[derive(Debug, Default)]
pub(crate) struct Editor {
    form: Option<Box<Form>>,
    pub(crate) pending: Option<EditRequest>,
    pub(crate) blocked: Option<String>,
    pub(crate) can_apply: bool,
}

#[derive(Debug)]
struct Form {
    path: PathBuf,
    version: DocumentVersion,
    body: ObjectId,
    object: ObjectId,
    name: String,
    names: ObjectLabels,
    history: History,
    planes: Vec<ObjectId>,
    target: Option<Target>,
    saved: Option<(Ref, Side)>,
    plane: Option<Ref>,
    side: Side,
    lang: ferritecad_ui::Language,
    problem: Option<String>,
    read: Option<Read>,
    index: Option<usize>,
}

#[derive(Debug)]
struct Read {
    plane: Ref,
    answer: Arc<OnceLock<std::result::Result<SectionPlane, String>>>,
}

impl Editor {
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
        lang: ferritecad_ui::Language,
    ) -> bool {
        if self.active() {
            return false;
        }
        let object = ObjectId::new();
        self.form = Some(Box::new(Form {
            path: path.into(),
            version: source.version,
            body,
            object,
            name: crate::object_names::next(&source.objects, "Split", lang),
            names: source.model_tree.labels.clone(),
            history: History::before(source, object),
            planes: source
                .objects
                .iter()
                .filter(|o| matches!(o.payload, ObjectPayload::DatumPlane(_)))
                .map(|o| o.id)
                .collect(),
            target: None,
            saved: None,
            plane: None,
            side: Side::Both,
            lang,
            problem: None,
            read: None,
            index: None,
        }));
        true
    }

    pub(crate) fn edit(
        &mut self,
        path: &Path,
        source: &Source,
        id: ObjectId,
        lang: ferritecad_ui::Language,
    ) -> bool {
        let Some(ObjectPayload::SplitBody(split)) = source
            .objects
            .iter()
            .find(|o| o.id == id)
            .map(|o| &o.payload)
        else {
            return false;
        };
        let Some(body) = source.body_of(id) else {
            return false;
        };
        if !self.begin(path, source, body, lang) {
            return false;
        }
        let f = self.form.as_mut().expect("just opened");
        f.object = id;
        f.name = source.object_name(id).into();
        f.history = History::before(source, id);
        f.target = Some(Target::new(source, body, id));
        f.saved = Some((split.plane, split.side));
        f.plane = Some(split.plane);
        f.side = split.side;
        true
    }

    pub(crate) fn inspect(&mut self, sessions: &Sessions, ctx: &egui::Context) {
        let Some(f) = self.form.as_mut() else { return };
        let Some(plane) = f.plane else { return };
        if f.read.as_ref().is_some_and(|r| r.plane == plane) {
            return;
        }
        let Some((port, snapshot)) = sessions
            .switch_picture()
            .filter(|(_, p)| p.version() == f.version)
        else {
            return;
        };
        let object = f.object;
        let answer = Arc::new(OnceLock::new());
        let reply = Arc::downgrade(&answer);
        f.read = Some(Read { plane, answer });
        let ctx = ctx.clone();
        port.inspect(
            snapshot.version(),
            move |model, kernel| {
                let frame =
                    model.cutting_plane(object, plane, kernel, &OperationContext::default())?;
                let p = frame.origin();
                let n = frame.normal();
                Ok(SectionPlane {
                    normal: [n.x, n.y, n.z],
                    offset: n.x * p.x + n.y * p.y + n.z * p.z,
                })
            },
            move |answer| {
                if let Some(slot) = reply.upgrade() {
                    let _ = slot.set(answer.map_err(|e| e.to_string()));
                    ctx.request_repaint();
                }
            },
        );
    }

    pub(crate) fn bind(&mut self, catalogue: &[ferritecad_scene::CatalogueEntry]) {
        if let Some(f) = &mut self.form {
            f.index = catalogue
                .iter()
                .position(|e| matches!(e.item,ferritecad_scene::SceneItem::Body(id) if id==f.body));
        }
    }

    pub(crate) fn ghost(
        &self,
        feedback: &Feedback,
        input: Option<&Request>,
    ) -> Option<(usize, SectionPlane)> {
        let f = self.form.as_ref()?;
        let Feedback::Ready(ready) = feedback else {
            return None;
        };
        if Some(ready.as_ref()) != input || self.blocked.is_some() {
            return None;
        }
        let plane = *f.answer()?.as_ref().ok()?;
        Some((
            f.index?,
            match f.side {
                Side::Both => return None,
                Side::Negative => plane.flipped(),
                Side::Positive => plane,
            },
        ))
    }

    pub(crate) fn row(&mut self, id: ObjectId) {
        let Some(f) = &mut self.form else { return };
        if self.blocked.is_some() {
            return;
        }
        f.choose(f.independent(id).and_then(|_| {
            f.planes
                .contains(&id)
                .then_some(Ref::Plane { object: id })
                .ok_or_else(|| {
                    crate::language::tr!(f.lang, "Pick a datum plane or a planar face.").into()
                })
        }));
    }

    pub(crate) fn blocked_plane(&self, id: ObjectId) -> bool {
        self.form.as_ref().is_some_and(|f| f.history.blocked(id))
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
            .is_some_and(|f| self.blocked.is_some() || f.face(scene, snapshot, hit).is_err())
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
        plane: Option<ObjectId>,
    ) {
        if let Some(id) = plane {
            self.row(id);
        } else if self.blocked.is_none()
            && let Some(f) = &mut self.form
        {
            f.choose(f.face(scene, snapshot, hit));
        }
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
            match lang {
                ferritecad_ui::Language::English => format!("Edit Split · {}", f.name),
                ferritecad_ui::Language::Russian => format!("Правка разделения · {}", f.name),
            }
        } else {
            crate::language::phrases::object_prefix(lang, "Split").into()
        };
        let panel = Panel::fields(ui, &title, running, |ui| {
            ui.add_enabled_ui(self.blocked.is_none(), |ui| f.fields(ui));
        });
        let changes = if let Some(reason) = &self.blocked {
            Err(CadError::input(reason.clone()))
        } else {
            f.changes()
        };
        let enabled = self.can_apply && matches!(&changes,Ok(c) if !c.is_empty());
        // Edit Split shows the input for picking. Restore the saved result in
        // Preview without publishing another copy of an unchanged step.
        let unchanged;
        let picture = if matches!(&changes,Ok(c) if c.is_empty())
            && let Some((plane, side)) = f.saved
            && side != Side::Both
        {
            unchanged = Ok(vec![EditChange::SetSplit {
                object: f.object,
                plane,
                side,
            }]);
            &unchanged
        } else {
            &changes
        };
        let action = panel.finish(ui, preview, f.version, picture, enabled, |ui| {
            if let Some(s) = &self.blocked {
                ui.label(s);
            } else if let Some(Err(_)) = f.answer() {
                ui.label(tr!(
                    lang,
                    "The selected plane is unavailable. Pick a datum plane or a flat face."
                ));
            } else if matches!(&changes,Ok(c) if c.is_empty()) {
                ui.small(tr!(lang, "No changes."));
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

impl Form {
    fn fields(&mut self, ui: &mut egui::Ui) {
        use crate::language::{text, tr};
        let lang = ferritecad_ui::Language::from_ui(ui);
        self.lang = lang;
        ui.label(format!(
            "{} · {}",
            tr!(lang, "Body"),
            self.names.get(self.body)
        ));
        let label = self.plane.map_or_else(
            || tr!(lang, "Pick…").into(),
            |p| crate::planes::reference_label(&self.names, &Default::default(), p, lang),
        );
        let plane_label = format!("{} · {label}", tr!(lang, "Plane"));
        let clear = if let Some(r) = self.plane {
            crate::references::link(ui, &plane_label, r, false);
            ui.small_button(tr!(lang, "Clear plane")).clicked()
        } else {
            ui.button(plane_label).clicked()
        };
        if clear {
            self.plane = None;
            self.problem = None;
            self.read = None;
        }
        ui.small(tr!(
            lang,
            "Pick a datum plane or a planar face. The plane extends through the entire Body."
        ));
        ui.horizontal(|ui| {
            ui.label(tr!(lang, "Keep"));
            for (side, name) in [
                (Side::Both, text!("Both")),
                (Side::Positive, text!("Positive")),
                (Side::Negative, text!("Negative")),
            ] {
                ui.selectable_value(&mut self.side, side, name.get(lang));
            }
        });
        ui.small(match self.side {
            Side::Both => tr!(lang, "Keep all pieces in one Body."),
            Side::Positive => tr!(
                lang,
                "Keep the side along the plane normal. Orange material will be removed."
            ),
            Side::Negative => tr!(
                lang,
                "Keep the side opposite the plane normal. Orange material will be removed."
            ),
        });
    }

    fn answer(&self) -> Option<&std::result::Result<SectionPlane, String>> {
        let read = self.read.as_ref()?;
        if self.plane != Some(read.plane) {
            return None;
        }
        read.answer.get()
    }
    fn independent(&self, id: ObjectId) -> std::result::Result<(), String> {
        if self.history.blocked(id) {
            let name = self.names.get(id);
            return Err(match self.lang {
                ferritecad_ui::Language::English => {
                    format!("{name} depends on this Split. Choose an earlier input.")
                }
                ferritecad_ui::Language::Russian => {
                    format!("«{name}» зависит от этого разделения. Выберите более ранний объект.")
                }
            });
        }
        Ok(())
    }
    fn choose(&mut self, pick: std::result::Result<Ref, String>) {
        match pick {
            Ok(plane) => {
                self.plane = Some(plane);
                self.problem = None;
            }
            Err(s) => self.problem = Some(s),
        }
    }
    fn face<P>(
        &self,
        scene: &LiveScene<P>,
        snapshot: &RenderSnapshot,
        hit: Hovered,
    ) -> std::result::Result<Ref, String> {
        use crate::language::tr;
        if scene.edit_source.as_ref().map(|s| s.version) != Some(self.version) {
            return Err(tr!(self.lang, "Wait for the current document.").into());
        }
        let Hovered::Face(id) = hit else {
            return Err(tr!(self.lang, "Pick a datum plane or a planar face.").into());
        };
        let name = Kind::Face.unique(scene.faces.of(id, snapshot), self.lang)?;
        self.independent(name.feature)?;
        self.independent(name.producer)?;
        Ok(Ref::Model {
            result: name.feature,
            entity: Kind::Face.reference(name).reference,
        })
    }
    fn changes(&self) -> Result<Vec<EditChange>> {
        let plane = self.plane.ok_or_else(|| {
            CadError::input(crate::language::tr!(self.lang, "Pick a cutting plane."))
        })?;
        let side = self.side;
        let object = self.object;
        if let Some(saved) = self.saved {
            if saved == (plane, side) {
                return Ok(vec![]);
            }
            Ok(vec![EditChange::SetSplit {
                object,
                plane,
                side,
            }])
        } else {
            Ok(vec![EditChange::AddFeature {
                object,
                body: self.body,
                name: Some(self.name.clone()),
                feature: FeatureAddition::SplitBody { plane, side },
            }])
        }
    }
}

#[cfg(test)]
mod tests;
