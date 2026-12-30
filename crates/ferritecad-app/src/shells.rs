// SPDX-License-Identifier: MIT
//! Shell and Draft share versioned face picks, list editing and a single Apply.
use crate::{
    edge_selection::{self, Kind},
    feature_facts::{EdgeTarget, PickedEntity},
    sketch_facts::Source,
    sweeps::SavedNumber,
};
#[cfg(test)]
use ferritecad_document::Expression;
use ferritecad_document::{
    DocumentVersion, EditChange, EntityReference, ExpressionSlot, FeatureAddition, ObjectPayload,
    ReferenceMeaning, ShellDirection,
};
use ferritecad_jobs::EditRequest;
use ferritecad_types::{CadError, ObjectId, Result};
use ferritecad_ui::ModelEdit;
#[cfg(test)]
use ferritecad_viewport::Marked;
use pull::Pull;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

mod pull;

#[derive(Debug)]
enum Target {
    Add(EdgeTarget),
    Edit {
        object: ObjectId,
        faces: BTreeSet<ReferenceMeaning>,
        dimension: SavedNumber,
    },
}

/// Settings beside the face list and the one dimension.
#[derive(Debug)]
enum Settings {
    Shell {
        saved: ShellDirection,
        direction: ShellDirection,
    },
    Draft(Pull),
}

impl Settings {
    fn is_draft(&self) -> bool {
        matches!(self, Self::Draft(_))
    }
    fn unchanged(&self) -> bool {
        match self {
            Self::Shell { saved, direction } => saved == direction,
            Self::Draft(pull) => pull.unchanged(),
        }
    }
    fn draw(&mut self, ui: &mut egui::Ui, no_faces: bool) -> bool {
        let direction = match self {
            Self::Shell { direction, .. } => direction,
            Self::Draft(pull) => return pull.draw(ui),
        };
        if no_faces {
            ui.label("No openings. The cavity will be closed.");
        }
        let previous = *direction;
        ui.horizontal(|ui| {
            ui.radio_value(direction, ShellDirection::Inward, "Inward");
            ui.radio_value(direction, ShellDirection::Outward, "Outward");
        });
        previous != *direction
    }
}

#[derive(Debug)]
struct Form {
    inputs: crate::quantity::Inputs,
    edit_name: Option<String>,
    new_feature: ObjectId,
    path: PathBuf,
    version: DocumentVersion,
    target: Target,
    faces: Vec<PickedEntity>,
    dimension: String,
    settings: Settings,
    picker: edge_selection::Picker,
    labels: edge_selection::Labels,
    dismissed: Option<String>,
    refusal: Option<String>,
}

impl Form {
    fn faces(&self) -> Vec<EntityReference> {
        self.faces.iter().map(|face| face.reference).collect()
    }

    fn changes(&self) -> Result<Vec<EditChange>> {
        let value = || self.inputs.value(&self.dimension, self.unit(), None);
        match &self.target {
            Target::Add(target) => match &self.settings {
                Settings::Draft(pull) => target.addition_for(
                    self.new_feature,
                    FeatureAddition::Draft {
                        faces: self.faces(),
                        plane: pull.plane()?,
                        reversed: pull.reversed,
                        angle: value()?,
                    },
                    "Draft",
                ),
                Settings::Shell { direction, .. } => target.addition_for(
                    self.new_feature,
                    FeatureAddition::Shell {
                        direction: *direction,
                        faces: self.faces(),
                        thickness_mm: value()?,
                    },
                    "Shell",
                ),
            },
            Target::Edit {
                object,
                faces,
                dimension,
            } => {
                let mut changes = Vec::new();
                if let Settings::Shell { saved, direction } = &self.settings
                    && saved != direction
                {
                    changes.push(EditChange::SetShellDirection {
                        object: *object,
                        direction: *direction,
                    });
                }
                if !self.same_faces(faces) {
                    changes.push(EditChange::SetFaces {
                        object: *object,
                        faces: self.faces(),
                    });
                }
                if let Settings::Draft(pull) = &self.settings {
                    pull.append_changes(*object, &mut changes)?;
                }
                if !self.same_dimension(dimension) {
                    changes.push(crate::quantity::change(
                        *object,
                        if self.settings.is_draft() {
                            ExpressionSlot::DraftAngle
                        } else {
                            ExpressionSlot::ShellThickness
                        },
                        dimension.expression().expect("saved"),
                        value()?,
                    ));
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

    fn unit(&self) -> ferritecad_types::Unit {
        if self.settings.is_draft() {
            self.inputs.angle()
        } else {
            self.inputs.length()
        }
    }
    fn same_dimension(&self, saved: &SavedNumber) -> bool {
        saved.matches(&self.dimension, self.unit())
    }
    fn unchanged(&self) -> bool {
        matches!(&self.target, Target::Edit { faces, dimension, .. }
            if self.same_faces(faces) && self.same_dimension(dimension) && self.settings.unchanged())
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

    pub(crate) fn begin_selected(
        &mut self,
        path: &Path,
        source: &Source,
        id: ObjectId,
        face: Option<PickedEntity>,
        edit: ModelEdit,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        let Some(object) = source.objects.iter().find(|object| object.id == id) else {
            return false;
        };
        let (target, faces, dimension, settings) = match (&object.payload, edit) {
            (ObjectPayload::Body(_), ModelEdit::Shell | ModelEdit::Draft) => {
                let Some(target) = source
                    .fillet_bodies
                    .iter()
                    .find(|c| c.body == id)
                    .and_then(|c| c.target.as_ref())
                else {
                    return false;
                };
                let settings = if edit == ModelEdit::Draft {
                    Settings::Draft(Pull::new(source, None))
                } else {
                    let direction = ShellDirection::Inward;
                    let saved = direction;
                    Settings::Shell { saved, direction }
                };
                (
                    Target::Add(target.clone()),
                    face.into_iter().collect::<Vec<_>>(),
                    if edit == ModelEdit::Draft {
                        crate::quantity::shown(5f64.to_radians(), source.sketch_units.angle_unit())
                    } else {
                        crate::quantity::shown(1., source.sketch_units.length_unit())
                    },
                    settings,
                )
            }
            _ => {
                let (saved, expression, settings) = match (&object.payload, edit) {
                    (ObjectPayload::Shell(shell), ModelEdit::EditShell) => {
                        let settings = Settings::Shell {
                            saved: shell.direction,
                            direction: shell.direction,
                        };
                        (&shell.faces, &shell.thickness_mm, settings)
                    }
                    (ObjectPayload::Draft(draft), ModelEdit::EditDraft) => (
                        &draft.faces,
                        &draft.angle,
                        Settings::Draft(Pull::new(source, Some(draft))),
                    ),
                    _ => return false,
                };
                let number = crate::quantity::text(
                    expression,
                    if settings.is_draft() {
                        source.sketch_units.angle_unit()
                    } else {
                        source.sketch_units.length_unit()
                    },
                );
                let target = Target::Edit {
                    object: id,
                    faces: saved.iter().map(|f| f.meaning).collect(),
                    dimension: SavedNumber::new(Some(expression), number.clone()),
                };
                let faces = saved
                    .iter()
                    .map(|reference| PickedEntity {
                        reference: *reference,
                        description: String::new(),
                    })
                    .collect();
                (target, faces, number, settings)
            }
        };
        let body = match &target {
            Target::Add(target) => target.body,
            Target::Edit { .. } => source.body_of(id).unwrap_or(id),
        };
        self.form = Some(Form {
            inputs: source.inputs(),
            picker: edge_selection::Picker::new(source.version, body, Kind::Face)
                .editing(source, matches!(target, Target::Edit { .. }).then_some(id)),
            edit_name: match &target {
                Target::Add(_) => None,
                Target::Edit { object, .. } => Some(source.object_name(*object).to_owned()),
            },
            new_feature: ObjectId::new(),
            path: path.into(),
            version: source.version,
            target,
            labels: edge_selection::Labels::new(source),
            dismissed: None,
            faces,
            dimension,
            settings,

            refusal: None,
        });
        true
    }

    pub(crate) fn picker(&mut self) -> Option<&mut edge_selection::Picker> {
        self.form.as_mut().map(|f| &mut f.picker)
    }

    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        outcome: crate::sessions::Outcome<&str>,
        preview: &mut crate::sketch::Preview,
    ) {
        let Some(form) = &mut self.form else {
            return;
        };
        if form.dismissed.as_deref() != Some(outcome.text) {
            form.dismissed = None;
        }
        form.picker.begin_frame();
        let adding = matches!(form.target, Target::Add(_));
        let (title, field, units) = match (form.settings.is_draft(), adding) {
            (false, true) => ("Shell", "Thickness", form.unit()),
            (false, false) => ("Edit Shell", "Thickness", form.unit()),
            (true, true) => ("Draft", "Angle", form.unit()),
            (true, false) => ("Edit Draft", "Angle", form.unit()),
        };
        use crate::operation::{Action, Panel, message};
        let panel = Panel::fields(ui, title, running, |ui| {
            if let Some(name) = &form.edit_name {
                ui.label(name);
            }
            form.picker.status(ui);
            let changed = egui::ScrollArea::vertical()
                .id_salt(("faces", title))
                .max_height(160.)
                .show(ui, |ui| {
                    edge_selection::draw(
                        ui,
                        Kind::Face,
                        &mut form.faces,
                        &mut form.picker,
                        &mut form.refusal,
                        &form.labels,
                    )
                })
                .inner;
            if form.settings.draw(ui, form.faces.is_empty()) || changed {
                form.refusal = None;
                form.dismissed = Some(outcome.text.to_owned());
            }
            {
                ui.label(format!("{field} ({units})"));
                if ui.text_edit_singleline(&mut form.dimension).changed() {
                    form.refusal = None;
                    form.dismissed = Some(outcome.text.to_owned());
                }
            }
        });
        let changes = form.changes();
        let action = panel.finish(
            ui,
            preview,
            form.version,
            &changes,
            self.can_apply && !form.unchanged(),
            |ui| {
                let problem = form.refusal.as_deref();
                if problem.is_none()
                    && let Err(error) = &changes
                {
                    ui.label(format!(
                        "Preview unavailable: {}",
                        crate::quantity::refusal(&error.to_string(), form.inputs.units)
                    ));
                }
                message(ui, problem, form.dismissed.is_none().then_some(&outcome));
            },
        );
        match action {
            Action::Apply => match changes {
                Ok(changes) => {
                    form.refusal = None;
                    form.dismissed = None;
                    self.pending = Some(EditRequest {
                        source: form.path.clone(),
                        expected: form.version,
                        changes,
                        destination: PathBuf::new(),
                    });
                }
                Err(error) => {
                    form.refusal = Some(if form.settings.is_draft() {
                        format!(
                            "Could not apply the change: {}",
                            crate::quantity::refusal(&error.to_string(), form.inputs.units)
                        )
                    } else {
                        crate::quantity::refusal(&error.to_string(), form.inputs.units)
                    })
                }
            },
            Action::Cancel => *self = Self::default(),
            Action::None => {}
        }
    }
}

#[cfg(test)]
#[path = "../../ferritecad-fixtures/tests/support/shell_model.rs"]
pub(crate) mod shell_model;
#[cfg(test)]
#[allow(clippy::panic)]
mod tests;
