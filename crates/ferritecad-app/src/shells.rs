// SPDX-License-Identifier: MIT
//! Body operations share versioned face picks, list editing and a single Apply.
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

mod fitting;
mod grid;
mod joint;
mod lip;
mod pull;
mod snap;
mod thread;

#[derive(Debug)]
enum Target {
    Add(EdgeTarget),
    Edit {
        object: ObjectId,
        faces: BTreeSet<ReferenceMeaning>,
        dimension: SavedNumber,
    },
}

/// Settings beside the face list and optional dimension.
#[derive(Debug)]
enum Settings {
    Shell {
        saved: ShellDirection,
        direction: ShellDirection,
    },
    Draft(Pull),
    Lip(Box<lip::Form>),
    Snap(Box<snap::Form>),
    Catch(String),
    Joint(Box<joint::Form>),
    Sockets(String),
    Grid(Box<grid::Form>),
    Groove(String),
    Thread(Box<thread::Form>),
    Delete,
    Move,
}

impl Settings {
    fn direct(&self) -> bool {
        matches!(
            self,
            Self::Delete
                | Self::Move
                | Self::Thread(_)
                | Self::Lip(_)
                | Self::Groove(_)
                | Self::Snap(_)
                | Self::Catch(_)
                | Self::Joint(_)
                | Self::Sockets(_)
                | Self::Grid(_)
        )
    }

    fn is_draft(&self) -> bool {
        matches!(self, Self::Draft(_))
    }
    fn unchanged(&self) -> bool {
        match self {
            Self::Shell { saved, direction } => saved == direction,
            Self::Lip(l) => l.unchanged(),
            Self::Snap(l) => l.unchanged(),
            Self::Joint(l) => l.unchanged(),
            Self::Grid(l) => l.unchanged(),
            Self::Catch(_) | Self::Groove(_) | Self::Sockets(_) => true,
            Self::Thread(t) => t.unchanged(),
            Self::Draft(pull) => pull.unchanged(),
            Self::Delete | Self::Move => true,
        }
    }
    fn draw(&mut self, ui: &mut egui::Ui, no_faces: bool) -> bool {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let direction = match self {
            Self::Shell { direction, .. } => direction,
            Self::Lip(l) => return l.draw(ui),
            Self::Snap(l) => return l.draw(ui),
            Self::Joint(l) => return l.draw(ui),
            Self::Grid(l) => return l.draw(ui),
            Self::Catch(name) | Self::Groove(name) | Self::Sockets(name) => {
                ui.label(match lang {
                    ferritecad_ui::Language::English => {
                        format!("Edit {name} to change the dimensions and clearance.")
                    }
                    ferritecad_ui::Language::Russian => {
                        format!("Измените размеры и зазор в «{name}».")
                    }
                });
                return false;
            }
            Self::Thread(t) => return t.draw(ui),
            Self::Draft(pull) => return pull.draw(ui),
            Self::Delete | Self::Move => return false,
        };
        if no_faces {
            ui.label(tr!(lang, "No openings. The cavity will be closed."));
        }
        let previous = *direction;
        ui.horizontal(|ui| {
            ui.radio_value(direction, ShellDirection::Inward, tr!(lang, "Inward"));
            ui.radio_value(direction, ShellDirection::Outward, tr!(lang, "Outward"));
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
    page: usize,
    faces: Vec<PickedEntity>,
    dimension: String,
    settings: Settings,
    stock: Option<fitting::Stock>,
    picker: edge_selection::Picker,
    labels: edge_selection::Labels,
    dismissed: Option<String>,
    refusal: Option<String>,
}

impl Form {
    fn fit(&mut self) {
        let Some(stock) = &self.stock else { return };
        let Some(first) = self.faces.first() else {
            return;
        };
        let base = stock.faces.get(&first.reference.meaning).copied();
        if let Settings::Snap(s) = &mut self.settings {
            s.locate(
                stock,
                base,
                &self.picker,
                matches!(self.target, Target::Add(_)),
            );
            return;
        }
        let Some(face) = base else { return };
        if !matches!(self.target, Target::Add(_)) {
            return;
        }
        match &mut self.settings {
            Settings::Joint(j) => j.fit(stock, face),
            Settings::Lip(l) => l.fit(stock, face),
            Settings::Grid(g) => g.fit(stock, face),
            _ => {}
        }
    }

    fn faces(&self) -> Vec<EntityReference> {
        self.faces.iter().map(|face| face.reference).collect()
    }

    fn changes(&self, lang: ferritecad_ui::Language) -> Result<Vec<EditChange>> {
        use crate::language::{phrases::object_prefix, tr};
        if self.settings.direct() && self.faces.is_empty() {
            return Err(CadError::input(tr!(lang, "Choose at least one face.")));
        }
        if matches!(self.settings, Settings::Thread(_)) && self.faces.len() != 1 {
            return Err(CadError::input(tr!(lang, "Select one cylindrical wall.")));
        }
        if matches!(
            self.settings,
            Settings::Lip(_)
                | Settings::Groove(_)
                | Settings::Snap(_)
                | Settings::Catch(_)
                | Settings::Joint(_)
                | Settings::Sockets(_)
                | Settings::Grid(_)
        ) && self.faces.len() != 1
        {
            return Err(CadError::input(tr!(lang, "Choose one flat face.")));
        }
        let value = || self.inputs.value(&self.dimension, self.unit(), None);
        match &self.target {
            Target::Add(target) => match &self.settings {
                Settings::Lip(l) => l.pair(target, self.new_feature, self.faces(), lang),
                Settings::Snap(l) => l.pair(target, self.new_feature, self.faces(), lang),
                Settings::Joint(l) => l.pair(target, self.new_feature, self.faces(), lang),
                Settings::Grid(g) => target.addition_for(
                    self.new_feature,
                    g.feature(self.faces())?,
                    object_prefix(lang, "Grid"),
                ),
                Settings::Catch(_) | Settings::Groove(_) | Settings::Sockets(_) => {
                    unreachable!("added with the driving feature")
                }
                Settings::Thread(t) => target.addition_for(
                    self.new_feature,
                    FeatureAddition::Thread {
                        faces: self.faces(),
                        spec: t.spec()?,
                    },
                    object_prefix(lang, "Thread"),
                ),
                Settings::Delete => target.addition_for(
                    self.new_feature,
                    FeatureAddition::DeleteFaces {
                        faces: self.faces(),
                    },
                    object_prefix(lang, "Delete faces"),
                ),
                Settings::Move => target.addition_for(
                    self.new_feature,
                    FeatureAddition::MoveFaces {
                        faces: self.faces(),
                        distance_mm: value()?,
                    },
                    object_prefix(lang, "Move faces"),
                ),
                Settings::Draft(pull) => target.addition_for(
                    self.new_feature,
                    FeatureAddition::Draft {
                        faces: self.faces(),
                        plane: pull.plane(lang)?,
                        reversed: pull.reversed,
                        angle: value()?,
                    },
                    object_prefix(lang, "Draft"),
                ),
                Settings::Shell { direction, .. } => target.addition_for(
                    self.new_feature,
                    FeatureAddition::Shell {
                        direction: *direction,
                        faces: self.faces(),
                        thickness_mm: value()?,
                    },
                    object_prefix(lang, "Shell"),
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
                    pull.append_changes(*object, &mut changes, lang)?;
                }
                if let Settings::Lip(l) = &self.settings {
                    l.edit(*object, &mut changes)?;
                    return Ok(changes);
                }
                if let Settings::Snap(l) = &self.settings {
                    l.edit(*object, &mut changes)?;
                    return Ok(changes);
                }
                if let Settings::Joint(l) = &self.settings {
                    l.edit(*object, &mut changes)?;
                    return Ok(changes);
                }
                if let Settings::Grid(l) = &self.settings {
                    l.edit(*object, &mut changes)?;
                    return Ok(changes);
                }
                if matches!(
                    self.settings,
                    Settings::Catch(_) | Settings::Groove(_) | Settings::Sockets(_)
                ) {
                    return Ok(changes);
                }
                if let Settings::Thread(t) = &self.settings {
                    if !t.unchanged() {
                        changes.push(EditChange::SetThread {
                            object: *object,
                            spec: t.spec()?,
                        });
                    }
                    return Ok(changes);
                }
                if !self.same_dimension(dimension) {
                    changes.push(crate::quantity::change(
                        *object,
                        if self.settings.is_draft() {
                            ExpressionSlot::DraftAngle
                        } else if matches!(self.settings, Settings::Move) {
                            ExpressionSlot::MoveFacesDistance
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
    pub(crate) fn placing_hook(&self) -> bool {
        self.form.as_ref().is_some_and(|f| {
            matches!(f.settings, Settings::Snap(_)) && matches!(f.target, Target::Add(_))
        })
    }

    pub(crate) fn row(&self) -> Option<snap::Row> {
        let Settings::Snap(form) = &self.form.as_ref()?.settings else {
            return None;
        };
        form.row()
    }

    pub(crate) fn size(&mut self, slot: usize) -> Option<crate::size_handles::Field<'_>> {
        use crate::size_handles::{Anchor, Field};
        let f = self.form.as_mut()?;
        if slot != 0 && !matches!(f.settings, Settings::Snap(_)) {
            return None;
        }
        let face = f
            .faces
            .get(f.page)
            .or_else(|| f.faces.last())
            .and_then(|item| f.picker.face(item.reference.meaning));
        let unit = f.unit();
        let (label, anchor) = match &mut f.settings {
            Settings::Lip(l) => {
                return Some(Field::length(
                    crate::language::text!("Height"),
                    &mut l.height,
                    Anchor::Face(face?, 1.),
                    &mut f.refusal,
                ));
            }
            Settings::Snap(l) => {
                if l.row().is_some() {
                    return l.handle(slot, &mut f.refusal);
                }
                if slot != 0 {
                    return None;
                }
                return Some(Field::length(
                    crate::language::text!("Length"),
                    &mut l.length,
                    Anchor::Face(face?, 1.),
                    &mut f.refusal,
                ));
            }
            Settings::Joint(l) => {
                return Some(Field::length(
                    crate::language::text!("Clearance"),
                    &mut l.clearance,
                    Anchor::Face(face?, 1.),
                    &mut f.refusal,
                ));
            }
            Settings::Grid(l) if !l.through => {
                return Some(Field::length(
                    crate::language::text!("Depth"),
                    &mut l.depth,
                    Anchor::Face(face?, -1.),
                    &mut f.refusal,
                ));
            }
            Settings::Move => (crate::language::text!("Offset"), Anchor::Offset(face?)),
            Settings::Shell { direction, .. } => {
                let sign = if *direction == ShellDirection::Inward {
                    -1.
                } else {
                    1.
                };
                (
                    crate::language::text!("Wall"),
                    if f.faces.is_empty() {
                        Anchor::Body(f.picker.body(), sign)
                    } else {
                        Anchor::Face(face?, sign)
                    },
                )
            }
            _ => return None,
        };
        Some(Field {
            label,
            anchor,
            unit,
            text: &mut f.dimension,
            saved: match &f.target {
                Target::Edit { dimension, .. } => dimension.expression(),
                Target::Add(_) => None,
            },
            refusal: Some(&mut f.refusal),
        })
    }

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
            (
                ObjectPayload::Body(_),
                ModelEdit::Thread
                | ModelEdit::Lip
                | ModelEdit::Snap
                | ModelEdit::Joint
                | ModelEdit::Grid
                | ModelEdit::Shell
                | ModelEdit::Draft
                | ModelEdit::MoveFaces
                | ModelEdit::DeleteFaces,
            ) => {
                let Some(target) = source
                    .fillet_bodies
                    .iter()
                    .find(|c| c.body == id)
                    .and_then(|c| c.target.as_ref())
                else {
                    return false;
                };
                let settings = if edit == ModelEdit::Lip {
                    Settings::Lip(lip::Form::new(source, None))
                } else if edit == ModelEdit::Snap {
                    Settings::Snap(snap::Form::new(source, id, None))
                } else if edit == ModelEdit::Joint {
                    Settings::Joint(joint::Form::new(source, None))
                } else if edit == ModelEdit::Grid {
                    Settings::Grid(grid::Form::new(source, None))
                } else if edit == ModelEdit::Thread {
                    Settings::Thread(thread::Form::new(source, None))
                } else if edit == ModelEdit::DeleteFaces {
                    Settings::Delete
                } else if edit == ModelEdit::MoveFaces {
                    Settings::Move
                } else if edit == ModelEdit::Draft {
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
                    (ObjectPayload::Hook(h), ModelEdit::EditHook) => (
                        &h.faces,
                        None,
                        Settings::Snap(snap::Form::new(
                            source,
                            source.body_of(id).unwrap_or(id),
                            Some((id, h.style)),
                        )),
                    ),
                    (ObjectPayload::Catch(c), ModelEdit::EditCatch) => (
                        &c.faces,
                        None,
                        Settings::Catch(source.object_name(c.hook).to_owned()),
                    ),
                    (ObjectPayload::Grid(g), ModelEdit::EditGrid) => (
                        &g.faces,
                        None,
                        Settings::Grid(grid::Form::new(source, Some((id, g)))),
                    ),
                    (ObjectPayload::Fingers(h), ModelEdit::EditFingers) => (
                        &h.faces,
                        None,
                        Settings::Joint(joint::Form::new(source, Some(id))),
                    ),
                    (ObjectPayload::Sockets(c), ModelEdit::EditSockets) => (
                        &c.faces,
                        None,
                        Settings::Sockets(source.object_name(c.fingers).to_owned()),
                    ),
                    (ObjectPayload::Lip(l), ModelEdit::EditLip) => (
                        &l.faces,
                        None,
                        Settings::Lip(lip::Form::new(source, Some(id))),
                    ),
                    (ObjectPayload::Groove(g), ModelEdit::EditGroove) => (
                        &g.faces,
                        None,
                        Settings::Groove(source.object_name(g.lip).to_owned()),
                    ),
                    (ObjectPayload::Thread(t), ModelEdit::EditThread) => (
                        &t.faces,
                        None,
                        Settings::Thread(thread::Form::new(source, Some(t.spec))),
                    ),
                    (ObjectPayload::Shell(shell), ModelEdit::EditShell) => {
                        let settings = Settings::Shell {
                            saved: shell.direction,
                            direction: shell.direction,
                        };
                        (&shell.faces, Some(&shell.thickness_mm), settings)
                    }
                    (ObjectPayload::Draft(draft), ModelEdit::EditDraft) => (
                        &draft.faces,
                        Some(&draft.angle),
                        Settings::Draft(Pull::new(source, Some(draft))),
                    ),
                    (ObjectPayload::DeleteFaces(op), ModelEdit::EditDeleteFaces) => {
                        (&op.faces, None, Settings::Delete)
                    }
                    (ObjectPayload::MoveFaces(op), ModelEdit::EditMoveFaces) => {
                        (&op.faces, Some(&op.distance_mm), Settings::Move)
                    }
                    _ => return false,
                };
                let number = expression.map_or_else(String::new, |expression| {
                    crate::quantity::text(
                        expression,
                        if settings.is_draft() {
                            source.sketch_units.angle_unit()
                        } else {
                            source.sketch_units.length_unit()
                        },
                    )
                });
                let target = Target::Edit {
                    object: id,
                    faces: saved.iter().map(|f| f.meaning).collect(),
                    dimension: SavedNumber::new(expression, number.clone()),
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
            page: 0,
            picker: edge_selection::Picker::new(source.version, body, Kind::Face)
                .across_bodies(
                    matches!(
                        settings,
                        Settings::Snap(_) | Settings::Lip(_) | Settings::Joint(_)
                    ) && matches!(target, Target::Add(_)),
                )
                .suggest_details(matches!(settings, Settings::Delete | Settings::Move))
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
            stock: None,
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
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        if form.dismissed.as_deref() != Some(outcome.text) {
            form.dismissed = None;
        }
        form.picker.begin_frame();
        let adding = matches!(form.target, Target::Add(_));
        let (salt, title, field) = match (&form.settings, adding) {
            (Settings::Shell { .. }, true) => ("Shell", tr!(lang, "Shell"), tr!(lang, "Thickness")),
            (Settings::Shell { .. }, false) => (
                "Edit Shell",
                tr!(lang, "Edit Shell"),
                tr!(lang, "Thickness"),
            ),
            (Settings::Draft(_), true) => ("Draft", tr!(lang, "Draft"), tr!(lang, "Angle")),
            (Settings::Draft(_), false) => {
                ("Edit Draft", tr!(lang, "Edit Draft"), tr!(lang, "Angle"))
            }
            (Settings::Snap(_), true) => ("Snap fit", tr!(lang, "Snap fit"), ""),
            (Settings::Snap(_), false) => ("Edit Hook", tr!(lang, "Edit Hook"), ""),
            (Settings::Catch(_), _) => ("Edit Catch", tr!(lang, "Edit Catch"), ""),
            (Settings::Grid(_), true) => ("Grid", tr!(lang, "Grid"), ""),
            (Settings::Grid(_), false) => ("Edit Grid", tr!(lang, "Edit Grid"), ""),
            (Settings::Joint(_), true) => ("Finger joint", tr!(lang, "Finger joint"), ""),
            (Settings::Joint(_), false) => ("Edit Fingers", tr!(lang, "Edit Fingers"), ""),
            (Settings::Sockets(_), _) => ("Edit Sockets", tr!(lang, "Edit Sockets"), ""),
            (Settings::Lip(_), true) => ("Lip and groove", tr!(lang, "Lip and groove"), ""),
            (Settings::Lip(_), false) => ("Edit Lip", tr!(lang, "Edit Lip"), ""),
            (Settings::Groove(_), _) => ("Edit Groove", tr!(lang, "Edit Groove"), ""),
            (Settings::Thread(_), true) => ("Thread", tr!(lang, "Thread"), ""),
            (Settings::Thread(_), false) => ("Edit Thread", tr!(lang, "Edit Thread"), ""),
            (Settings::Delete, true) => ("Delete faces", tr!(lang, "Delete faces"), ""),
            (Settings::Delete, false) => ("Edit delete faces", tr!(lang, "Edit delete faces"), ""),
            (Settings::Move, true) => {
                ("Move faces", tr!(lang, "Move faces"), tr!(lang, "Distance"))
            }
            (Settings::Move, false) => (
                "Edit move faces",
                tr!(lang, "Edit move faces"),
                tr!(lang, "Distance"),
            ),
        };
        use crate::operation::{Action, Panel, message};
        let panel = Panel::fields(ui, title, running, |ui| {
            if let Some(name) = &form.edit_name {
                ui.label(name);
            }
            form.picker.status(ui);
            let pair = match &mut form.settings {
                Settings::Lip(l) if adding => Some((&mut l.selection, lip::Pair::Lip)),
                Settings::Snap(s) if adding => Some((&mut s.selection, lip::Pair::Snap)),
                Settings::Joint(s) if adding => Some((&mut s.selection, lip::Pair::Joint)),
                _ => None,
            };
            let changed = if let Some((selection, joint)) = pair {
                selection.pick(
                    joint,
                    ui,
                    &mut form.picker,
                    &mut form.faces,
                    &form.labels,
                    &mut form.refusal,
                )
            } else if form.settings.direct() {
                form.picker.direct(
                    ui,
                    &mut form.faces,
                    &mut form.refusal,
                    &form.labels,
                    &mut form.page,
                )
            } else {
                egui::ScrollArea::vertical()
                    .id_salt(("faces", salt))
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
                    .inner
            };
            if changed {
                form.fit();
            }
            if let Settings::Thread(t) = &mut form.settings {
                t.select(&form.faces);
            }
            if form.settings.draw(ui, form.faces.is_empty()) || changed {
                form.refusal = None;
                form.dismissed = Some(outcome.text.to_owned());
            }
            if field.is_empty() {
                return;
            }
            ui.label(format!("{field} ({})", form.unit()));
            if ui
                .add(ferritecad_ui::number(egui::TextEdit::singleline(
                    &mut form.dimension,
                )))
                .changed()
            {
                form.refusal = None;
                form.dismissed = Some(outcome.text.to_owned());
            }
        });
        let changes = form.changes(lang);
        let action = panel.finish(
            ui,
            preview,
            form.version,
            &changes,
            self.can_apply
                && !form.unchanged()
                && (!matches!(
                    form.settings,
                    Settings::Lip(_)
                        | Settings::Groove(_)
                        | Settings::Snap(_)
                        | Settings::Catch(_)
                        | Settings::Joint(_)
                        | Settings::Sockets(_)
                        | Settings::Grid(_)
                ) || changes.is_ok())
                && (!form.settings.direct() || !form.faces.is_empty()),
            |ui| {
                let problem = form.refusal.as_deref();
                if problem.is_none()
                    && let Err(error) = &changes
                {
                    ui.label(format!(
                        "{}: {}",
                        tr!(lang, "Preview unavailable"),
                        crate::language::messages::diagnostic(
                            ferritecad_ui::Language::from_ui(ui),
                            &form.inputs.units.error(error)
                        )
                        .as_ref()
                    ));
                }
                message(ui, problem, form.dismissed.is_none().then_some(&outcome));
            },
        );
        if matches!(form.settings, Settings::Move) {
            let error = if let Some(problem) = preview.failure() {
                Some(problem)
            } else if form.dismissed.is_none() {
                outcome.details.or(Some(outcome.text))
            } else {
                None
            };
            if let Some(text) = error {
                form.picker.obstruction(&form.labels, text)
            }
        }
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
                            "{}: {}",
                            tr!(lang, "Could not apply the change"),
                            form.inputs.units.error(&error)
                        )
                    } else {
                        form.inputs.units.error(&error)
                    })
                }
            },
            Action::Cancel => *self = Self::default(),
            Action::None => {}
        }
    }
}

#[cfg(test)]
#[path = "../../ferritecad-fixtures/tests/support/lip_model.rs"]
pub(crate) mod lip_model;
#[cfg(test)]
#[path = "../../ferritecad-fixtures/tests/support/shell_model.rs"]
pub(crate) mod shell_model;
#[cfg(test)]
#[allow(clippy::panic)]
mod tests;
