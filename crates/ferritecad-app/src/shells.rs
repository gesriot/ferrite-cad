// SPDX-License-Identifier: MIT
//! A tab-owned draft of a Shell's openings and wall thickness.
use crate::{
    edge_selection::{self, Kind},
    feature_facts::{EdgeTarget, PickedEntity},
    sketch_facts::Source,
    sweeps::SavedNumber,
};
use ferritecad_document::{
    DocumentVersion, EditChange, EntityReference, Expression, ExpressionSlot, FeatureAddition,
    ObjectPayload, ReferenceMeaning,
};
use ferritecad_jobs::EditRequest;
use ferritecad_scene::FaceNames;
use ferritecad_types::{CadError, ObjectId, Result};
use ferritecad_viewport::{Marked, RenderSnapshot};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Debug)]
enum Target {
    Add(EdgeTarget),
    Edit {
        object: ObjectId,
        faces: BTreeSet<ReferenceMeaning>,
        thickness: SavedNumber,
    },
}

#[derive(Debug)]
struct Form {
    path: PathBuf,
    version: DocumentVersion,
    target: Target,
    faces: Vec<PickedEntity>,
    thickness: String,
    selected: Option<std::result::Result<PickedEntity, String>>,
    describe_saved: bool,
    refusal: Option<String>,
}

impl Form {
    fn faces(&self) -> Vec<EntityReference> {
        self.faces.iter().map(|face| face.reference).collect()
    }

    fn changes(&self) -> Result<Vec<EditChange>> {
        let value = || {
            self.thickness
                .trim()
                .parse::<f64>()
                .map_err(|_| CadError::input("enter a finite wall thickness in mm"))
        };
        match &self.target {
            Target::Add(target) => target.addition(
                FeatureAddition::Shell {
                    direction: ferritecad_document::ShellDirection::Inward,
                    faces: self.faces(),
                    thickness_mm: Expression::constant(value()?)?,
                },
                "Shell",
            ),
            Target::Edit {
                object,
                faces,
                thickness,
            } => {
                let mut changes = Vec::new();
                if !self.same_faces(faces) {
                    changes.push(EditChange::SetFaces {
                        object: *object,
                        faces: self.faces(),
                    });
                }
                if !thickness.matches(&self.thickness, |mm| mm) {
                    changes.push(EditChange::constant(
                        *object,
                        ExpressionSlot::ShellThickness,
                        value()?,
                    )?);
                }
                Ok(changes)
            }
        }
    }

    fn same_faces(&self, saved: &BTreeSet<ReferenceMeaning>) -> bool {
        self.faces.len() == saved.len()
            && self
                .faces
                .iter()
                .all(|f| saved.contains(&f.reference.meaning))
    }

    fn unchanged(&self) -> bool {
        matches!(&self.target, Target::Edit { faces, thickness, .. }
            if self.same_faces(faces) && thickness.matches(&self.thickness, |mm| mm))
    }
}

#[derive(Debug, Default)]
pub(crate) struct Editor {
    form: Option<Form>,
    pending: Option<EditRequest>,
    can_apply: bool,
}

impl Editor {
    pub(crate) fn active(&self) -> bool {
        self.form.is_some()
    }
    pub(crate) fn set_apply(&mut self, available: bool) {
        self.can_apply = available;
    }
    pub(crate) fn take_request(&mut self) -> Option<EditRequest> {
        self.pending.take()
    }

    pub(crate) fn begin(&mut self, path: &Path, source: &Source, id: ObjectId) -> bool {
        self.begin_selected(path, source, id, None)
    }
    pub(crate) fn begin_selected(
        &mut self,
        path: &Path,
        source: &Source,
        id: ObjectId,
        face: Option<PickedEntity>,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        let Some(object) = source.objects.iter().find(|object| object.id == id) else {
            return false;
        };
        let (target, faces, thickness) = match &object.payload {
            ObjectPayload::Body(_) => {
                let Some(target) = source
                    .fillet_bodies
                    .iter()
                    .find(|c| c.body == id)
                    .and_then(|c| c.target.as_ref())
                else {
                    return false;
                };
                (
                    Target::Add(target.clone()),
                    face.into_iter().collect::<Vec<_>>(),
                    "1".to_owned(),
                )
            }
            ObjectPayload::Shell(shell) => {
                let number = shell.thickness_mm.value().to_string();
                let target = Target::Edit {
                    object: id,
                    faces: shell.faces.iter().map(|f| f.meaning).collect(),
                    thickness: SavedNumber::new(Some(&shell.thickness_mm), number.clone()),
                };
                let faces = shell
                    .faces
                    .iter()
                    .map(|reference| PickedEntity {
                        reference: *reference,
                        description: format!(
                            "{} · {}",
                            reference.meaning.producer, reference.meaning.digest
                        ),
                    })
                    .collect();
                (target, faces, number)
            }
            _ => return false,
        };
        self.form = Some(Form {
            path: path.into(),
            version: source.version,
            describe_saved: matches!(target, Target::Edit { .. }) && !faces.is_empty(),
            target,
            faces,
            thickness,
            selected: None,
            refusal: None,
        });
        true
    }

    pub(crate) fn update(
        &mut self,
        shown: Option<DocumentVersion>,
        current: Option<DocumentVersion>,
        marked: Marked,
        names: &FaceNames,
        picture: &RenderSnapshot,
    ) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        form.selected = Some(Kind::Face.pick(
            shown,
            current,
            match marked {
                Marked::Face(face) => Some(names.of(face, picture)),
                _ => None,
            },
        ));
        if form.describe_saved && shown == Some(form.version) && shown == current {
            for (definition, mesh) in picture.meshes().iter().enumerate() {
                for ordinal in 0..mesh.face_count() {
                    let Some(face) = picture.face_of(definition, ordinal) else {
                        continue;
                    };
                    for name in names.of(face, picture) {
                        for entry in &mut form.faces {
                            let m = entry.reference.meaning;
                            if (m.producer, m.digest) == (name.producer, name.digest) {
                                entry.description.clone_from(&name.description);
                            }
                        }
                    }
                }
            }
            form.describe_saved = false;
        }
    }

    pub(crate) fn draw(&mut self, ui: &mut egui::Ui, running: bool, outcome: &str) {
        let Some(form) = &mut self.form else {
            return;
        };
        let adding = matches!(form.target, Target::Add(_));
        ui.heading(if adding { "Shell" } else { "Edit Shell" });
        let mut cancel = false;
        ui.add_enabled_ui(!running, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("shell openings")
                .max_height(160.)
                .show(ui, |ui| {
                    edge_selection::draw(
                        ui,
                        Kind::Face,
                        &mut form.faces,
                        form.selected.as_ref(),
                        &mut form.refusal,
                    )
                });
            if let Target::Edit { thickness, .. } = &form.target
                && let Some(formula) = thickness.formula()
            {
                ui.label(format!(
                    "Thickness is the expression '{formula}'; change it in Parameters."
                ));
            } else {
                ui.label("Thickness (mm)");
                ui.text_edit_singleline(&mut form.thickness);
            }
            let button = if adding { "Add shell" } else { "Apply" };
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.can_apply && !form.unchanged(),
                        egui::Button::new(button),
                    )
                    .clicked()
                {
                    match form.changes() {
                        Ok(changes) => {
                            form.refusal = None;
                            self.pending = Some(EditRequest {
                                source: form.path.clone(),
                                expected: form.version,
                                changes,
                                destination: PathBuf::new(),
                            });
                        }
                        Err(error) => form.refusal = Some(error.to_string()),
                    }
                }
                cancel = ui.button("Cancel").clicked();
            });
        });
        if let Some(reason) = &form.refusal {
            ui.label(reason);
        }
        ui.label(outcome);
        if cancel {
            *self = Self::default();
        }
    }
}

#[cfg(test)]
#[path = "../../ferritecad-fixtures/tests/support/shell_model.rs"]
mod shell_model;
#[cfg(test)]
#[allow(clippy::panic)]
mod tests;
