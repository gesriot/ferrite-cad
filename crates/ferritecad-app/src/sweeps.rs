// SPDX-License-Identifier: MIT
//! Create or edit a sweep through the ordinary tab-owned saved-object form.
mod loft;
mod request;
use crate::{sketch::accepted::Accepted, sketch_facts::Source};
use ferritecad_document::{
    DocumentVersion, ObjectPayload, ObjectRecord, RevolveAxis, SolidOperation,
};
use ferritecad_jobs::EditRequest;
use ferritecad_types::ObjectId;
use request::{Draft, End, object_label};
pub(crate) use request::{Kind, SavedNumber};
use std::path::{Path, PathBuf};

pub(crate) fn available(source: &Source, object: &ObjectRecord) -> Result<(), String> {
    match source
        .profile_failures
        .iter()
        .find(|(id, _)| *id == object.id)
    {
        Some((_, reason)) => Err(format!(
            "{} gives no profile: {reason}",
            object_label(object)
        )),
        None => Ok(()),
    }
}

/// The catalogue's drawing identities come from the same accepted scene as its forms.
pub(crate) fn edit_available(source: &Source, object: &ObjectRecord) -> Result<(), String> {
    let sketch = match &object.payload {
        ObjectPayload::Extrude(e) => e.profile,
        ObjectPayload::Revolve(r) => r.profile,
        ObjectPayload::Helix(h) => h.profile,
        _ => return Err("This editor is unavailable for the selected object.".into()),
    };
    if source.built_sketches.contains(&sketch) {
        return Ok(());
    }
    let profile = source
        .objects
        .iter()
        .find(|o| o.id == sketch)
        .ok_or("The profile is no longer in the document.")?;
    Err(format!(
        "Repair {} with Edit sketch first: it has no accepted drawing.",
        object_label(profile)
    ))
}

#[derive(Debug)]
struct Body {
    id: ObjectId,
    label: String,
    inserted_after: String,
}
#[derive(Debug)]
struct Form {
    path: PathBuf,
    version: DocumentVersion,
    objects: Vec<ObjectRecord>,
    heading: String,
    links: Option<(Option<String>, String)>,
    profiles: Vec<loft::Profile>,
    has_spline: bool,
    axes: Vec<(RevolveAxis, String)>,
    bodies: Vec<Body>,
    draft: Draft,
    problem: String,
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
    pub(crate) fn preview(
        &self,
    ) -> Option<ferritecad_types::Result<crate::sessions::preview::Request>> {
        let form = self.form.as_ref()?;
        Some(
            form.draft
                .changes(&form.objects)
                .map(|changes| crate::sessions::preview::Request {
                    expected: form.version,
                    changes,
                }),
        )
    }
    pub(crate) fn take_request(&mut self) -> Option<EditRequest> {
        self.pending.take()
    }
    pub(crate) fn begin_with(
        &mut self,
        path: &Path,
        source: &Source,
        accepted: &Accepted,
        id: ObjectId,
        kind: Kind,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        let Some(presentation) = accepted.presentation(source, id) else {
            return false;
        };
        let Some(object) = source.objects.iter().find(|o| o.id == id) else {
            return false;
        };
        if available(source, object).is_err() {
            return false;
        }
        let bodies: Vec<_> = source
            .fillet_bodies
            .iter()
            .filter_map(|choice| {
                let target = choice.target.as_ref()?;
                let body = source.objects.iter().find(|o| o.id == target.body)?;
                let shown = source
                    .objects
                    .iter()
                    .find(|o| o.id == target.previous_feature)?;
                Some(Body {
                    id: body.id,
                    label: object_label(body),
                    inserted_after: format!("Inserted after {}", object_label(shown)),
                })
            })
            .collect();
        self.form = Some(Form {
            path: path.to_owned(),
            version: source.version,
            links: None,
            profiles: loft::choices(source, kind),
            heading: if kind == Kind::Loft {
                kind.label().into()
            } else {
                format!(
                    "{} {}",
                    kind.label(),
                    object.name.as_deref().unwrap_or("Unnamed")
                )
            },
            has_spline: request::has_spline(presentation),
            axes: if kind == Kind::Loft {
                Vec::new()
            } else {
                request::axes(presentation)
            },
            draft: Draft::new(kind, id, bodies.first().map(|b| b.id)),
            bodies,
            objects: source.objects.clone(),
            problem: String::new(),
        });
        true
    }

    pub(crate) fn begin_edit(
        &mut self,
        path: &Path,
        source: &Source,
        accepted: &Accepted,
        row: ferritecad_ui::ModelKey,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        let find = |id| source.objects.iter().find(|o| o.id == id);
        let Some(object) = find(row.0) else {
            return false;
        };
        let Some(draft) = Draft::edit(object, row.1) else {
            return false;
        };
        let (profile, axes, has_spline) = if draft.kind == Kind::Loft {
            (None, Vec::new(), false)
        } else {
            let Some(presentation) = accepted.presentation(source, draft.sketch) else {
                return false;
            };
            let Some(profile) = find(draft.sketch) else {
                return false;
            };
            (
                Some(format!("Profile: {}", object_label(profile))),
                request::axes(presentation),
                request::has_spline(presentation),
            )
        };
        let body = row
            .1
            .and_then(find)
            .map(object_label)
            .unwrap_or_else(|| "None".into());
        self.form = Some(Form {
            path: path.to_owned(),
            version: source.version,
            objects: Vec::new(),
            heading: format!("Edit {}", object_label(object)),
            profiles: loft::choices(source, draft.kind),
            links: Some((profile, format!("Body: {body}"))),
            axes,
            has_spline,
            bodies: Vec::new(),
            draft,
            problem: String::new(),
        });
        true
    }

    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        outcome: crate::sessions::Outcome<&str>,
    ) {
        let Some(form) = &mut self.form else { return };
        ui.heading(&form.heading);
        let mut requested = None;
        let mut cancel = false;
        ui.add_enabled_ui(!running, |ui| {
            let draft = &mut form.draft;
            if let Some((profile, body)) = &form.links {
                if let Some(profile) = profile {
                    ui.label(profile);
                }
                ui.label(body);
            }
            let saved = draft.saved.as_deref();
            if saved.is_some_and(|s| s.operation == SolidOperation::NewBody) {
                ui.label("Operation: New body");
            } else {
                ui.label("Operation");
                ui.horizontal_wrapped(|ui| {
                    for (operation, label) in [
                        (SolidOperation::NewBody, "New body"),
                        (SolidOperation::Add, "Add"),
                        (SolidOperation::Cut, "Cut"),
                        (SolidOperation::Intersect, "Intersect"),
                    ] {
                        if saved.is_some() && operation == SolidOperation::NewBody {
                            continue;
                        }
                        let enabled = saved.is_some()
                            || operation == SolidOperation::NewBody
                            || !form.bodies.is_empty();
                        if ui
                            .add_enabled(
                                enabled,
                                egui::Button::new(label).selected(draft.operation == operation),
                            )
                            .on_disabled_hover_text("The document has no body to change.")
                            .clicked()
                        {
                            draft.operation = operation;
                        }
                    }
                });
            }
            if saved.is_none() && draft.operation != SolidOperation::NewBody {
                ui.label("Body");
                let label = form
                    .bodies
                    .iter()
                    .find(|b| Some(b.id) == draft.body)
                    .map(|b| b.label.as_str())
                    .unwrap_or("Choose a body");
                egui::ComboBox::from_id_salt("sweep body")
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for body in &form.bodies {
                            ui.selectable_value(&mut draft.body, Some(body.id), &body.label);
                        }
                    });
                if let Some(body) = form.bodies.iter().find(|b| Some(b.id) == draft.body) {
                    ui.label(&body.inserted_after);
                }
            }
            if matches!(draft.kind, Kind::Revolve | Kind::Helix) {
                ui.label("Axis");
                let label = form
                    .axes
                    .iter()
                    .find(|(axis, _)| *axis == draft.axis)
                    .expect("selected axis belongs to the accepted sketch")
                    .1
                    .as_str();
                egui::ComboBox::from_id_salt("sweep axis")
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for (axis, label) in &form.axes {
                            ui.selectable_value(&mut draft.axis, *axis, label);
                        }
                        if form.has_spline {
                            ui.add_enabled(false, egui::Button::selectable(false, "Spline"))
                                .on_disabled_hover_text("A spline cannot be an axis. Choose a straight line or a sketch axis.");
                        }
                    });
            }
            match draft.kind {
                Kind::Loft => loft::draw(ui, &mut draft.sections, &mut draft.ruled, &form.profiles),
                Kind::Helix => {
                    for (label, value, formula) in [
                        (
                            "Pitch (mm)",
                            &mut draft.pitch,
                            saved.and_then(request::Saved::formula),
                        ),
                        (
                            "Turns",
                            &mut draft.turns,
                            saved.and_then(request::Saved::turns_formula),
                        ),
                    ] {
                        if let Some(formula) = formula {
                            ui.label(format!(
                                "{label} is the expression '{formula}'; change it in Parameters."
                            ));
                        } else {
                            ui.label(label);
                            ui.text_edit_singleline(value);
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut draft.left_handed, "Left-handed");
                        ui.checkbox(&mut draft.reversed, "Reverse");
                    });
                }
                Kind::Extrude => {
                    ui.label("End");
                    egui::ComboBox::from_id_salt("sweep end")
                        .selected_text(draft.end.label())
                        .show_ui(ui, |ui| {
                            for end in [End::Blind, End::Symmetric, End::ThroughAll, End::UpToNext]
                                .into_iter()
                                .chain(saved.and_then(|s| s.referenced_end()))
                            {
                                ui.selectable_value(&mut draft.end, end, end.label());
                            }
                        });
                    if matches!(draft.end, End::Blind | End::Symmetric) {
                        if let Some(formula) = saved.and_then(request::Saved::formula) {
                            ui.label(format!(
                                "Distance is the expression '{formula}'; change it in Parameters."
                            ));
                        } else {
                            #[cfg(test)]
                            crate::interface_frame::tests::reveal(ui, "sweep distance");
                            ui.label("Distance (mm)");
                            let distance = ui.text_edit_singleline(&mut draft.distance);
                            #[cfg(all(
                                test,
                                fcad_memory_stress,
                                target_os = "macos",
                                not(debug_assertions)
                            ))]
                            crate::interface_frame::tests::stress::distance_rect(ui, &distance);
                            let _ = distance;
                        }
                        if draft.end == End::Symmetric {
                            ui.label("Distance on each side of the sketch.");
                        }
                    }
                    if matches!(draft.end, End::SavedFace | End::SavedVertex) {
                        ui.label(
                            "This end is kept as saved; the form cannot choose a face or vertex.",
                        );
                    }
                    ui.checkbox(&mut draft.reversed, "Reversed");
                }
                Kind::Revolve => {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut draft.full_turn, true, "Full turn");
                        ui.selectable_value(&mut draft.full_turn, false, "Angle (°)");
                    });
                    if !draft.full_turn {
                        if let Some(formula) = saved.and_then(request::Saved::formula) {
                            ui.label(format!(
                                "Angle is the expression '{formula}'; change it in Parameters."
                            ));
                        } else {
                            ui.text_edit_singleline(&mut draft.angle);
                        }
                    }
                }
            }
            match saved.map_or(0, |s| s.regions) {
                _ if draft.kind == Kind::Loft => {}
                _ if draft.kind == Kind::Helix => {
                    ui.label("Use one region without holes on one side of the axis.");
                }
                0 => {
                    ui.label("All closed regions of the sketch are used.");
                }
                count => {
                    let noun = if count == 1 { "region" } else { "regions" };
                    ui.label(format!("The saved choice of {count} {noun} is kept."));
                }
            }
            let changes = saved.map(|_| draft.changes(&form.objects));
            let unchanged = matches!(&changes, Some(Ok(changes)) if changes.is_empty());
            if unchanged {
                ui.label(format!(
                    "The form matches the saved {}: there is nothing to apply.",
                    draft.kind.label()
                ));
            }
            #[cfg(test)]
            crate::interface_frame::tests::reveal(ui, "sweep actions");
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.can_apply && !unchanged, egui::Button::new("Apply"))
                    .clicked()
                {
                    requested = Some(changes.unwrap_or_else(|| draft.changes(&form.objects)));
                }
                cancel = ui.button("Cancel").clicked();
            });
        });
        ui.label(&form.problem);
        outcome.draw(ui, "");
        if let Some(changes) = requested {
            match changes {
                Ok(changes) => {
                    form.problem.clear();
                    self.pending = Some(EditRequest {
                        source: form.path.clone(),
                        expected: form.version,
                        changes,
                        destination: PathBuf::new(),
                    });
                }
                Err(error) => form.problem = error.to_string(),
            }
        }
        if cancel {
            *self = Self::default();
        }
    }
}

#[cfg(test)]
#[allow(clippy::panic)]
pub(crate) mod tests;

#[cfg(test)]
#[path = "../../ferritecad-fixtures/tests/support/helix_model.rs"]
mod helix_model;
