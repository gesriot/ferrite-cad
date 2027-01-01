// SPDX-License-Identifier: MIT
//! Create or edit a sweep through the ordinary tab-owned saved-object form.
mod loft;
mod path;
mod request;
use crate::{sketch::accepted::Accepted, sketch_facts::Source};
use ferritecad_document::{
    DocumentVersion, ObjectPayload, ObjectRecord, RevolveAxis, SolidOperation,
};
use ferritecad_jobs::EditRequest;
use ferritecad_types::ObjectId;
use request::{Draft, End};

fn object_label(source: &Source, object: &ObjectRecord) -> String {
    let kind = object.payload.display_kind();
    let name = source.object_name(object.id);
    if name == kind || object.name.as_deref().is_none_or(|s| s.trim().is_empty()) {
        name.to_owned()
    } else {
        format!("{kind} '{name}'")
    }
}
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
            object_label(source, object)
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
        object_label(source, profile)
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
    warning: Option<String>,
    support: Option<ObjectId>,
    flipped: bool,
    dismissed: Option<String>,
    end_input: Option<(ferritecad_document::DatumReference, String)>,
    path: PathBuf,
    version: DocumentVersion,
    objects: Vec<ObjectRecord>,
    heading: String,
    links: Option<(Option<String>, String)>,
    profiles: Vec<loft::Profile>,
    route: Option<path::Chooser>,
    has_spline: bool,
    axes: Vec<(RevolveAxis, String)>,
    bodies: Vec<Body>,
    draft: Draft,
    initial: request::DraftInput,
    problem: String,
}
#[derive(Debug, Default)]
pub(crate) struct Editor {
    form: Option<Form>,
    pending: Option<EditRequest>,
    can_apply: bool,
}
impl Editor {
    pub(crate) fn extruding(&self) -> bool {
        self.form
            .as_ref()
            .is_some_and(|f| f.draft.kind == Kind::Extrude)
    }

    pub(crate) fn direction_only(&self) -> Option<crate::size_handles::Anchor> {
        let d = &self.form.as_ref()?.draft;
        (d.kind == Kind::Extrude && !matches!(d.end, End::Blind | End::Symmetric)).then_some(
            crate::size_handles::Anchor::Extrude(d.sketch, d.region, d.reversed),
        )
    }

    pub(crate) fn size(&mut self) -> Option<crate::size_handles::Field<'_>> {
        let d = &mut self.form.as_mut()?.draft;
        if d.kind != Kind::Extrude || !matches!(d.end, End::Blind | End::Symmetric) {
            return None;
        }
        Some(crate::size_handles::Field {
            label: "Length",
            text: &mut d.distance,
            saved: d.saved.as_ref().and_then(|s| s.number.expression()),
            unit: d.inputs.length(),
            anchor: crate::size_handles::Anchor::Extrude(d.sketch, d.region, d.reversed),
            refusal: None,
        })
    }

    pub(crate) fn active(&self) -> bool {
        self.form.is_some()
    }

    pub(crate) fn kind(&self) -> Option<Kind> {
        self.form.as_ref().map(|f| f.draft.kind)
    }

    pub(crate) fn has_input(&self) -> bool {
        self.form
            .as_ref()
            .is_some_and(|f| f.draft.input_state() != f.initial)
    }
    pub(crate) fn region(&mut self, curve: ferritecad_types::StableEntityId) {
        if let Some(form) = &mut self.form
            && matches!(form.draft.kind, Kind::Extrude | Kind::Revolve)
            && form.draft.saved.is_none()
        {
            form.draft.region = Some(curve);
            form.initial = form.draft.input_state();
        }
    }

    pub(crate) fn set_apply(&mut self, available: bool) {
        self.can_apply = available;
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
                    label: object_label(source, body),
                    inserted_after: format!("Inserted after {}", object_label(source, shown)),
                })
            })
            .collect();
        let mut draft = Draft::create(
            source.inputs(),
            kind,
            id,
            source
                .face_body(id)
                .filter(|id| bodies.iter().any(|b| b.id == *id))
                .or_else(|| bodies.first().map(|b| b.id)),
        );
        if kind == Kind::Revolve {
            let mut lines = presentation.curves().iter().filter(|c| {
                c.is_construction()
                    && matches!(
                        c.geometry(),
                        ferritecad_document::SketchGeometry::Line { .. }
                    )
            });
            if let Some(c) = lines.next()
                && lines.next().is_none()
            {
                draft.axis = ferritecad_document::RevolveAxis::Line(c.id())
            }
        }
        let initial = draft.input_state();
        self.form = Some(Form {
            path: path.to_owned(),
            version: source.version,
            warning: None,
            support: source.face_body(id),
            flipped: false,
            dismissed: None,
            links: None,
            end_input: None,
            profiles: loft::choices(source, kind),
            route: path::Chooser::new(source, accepted, kind),
            heading: if matches!(kind, Kind::Loft | Kind::Sweep) {
                kind.label().into()
            } else {
                format!("{} {}", kind.label(), source.object_name(object.id))
            },
            has_spline: request::has_spline(presentation),
            axes: if matches!(kind, Kind::Loft | Kind::Sweep) {
                Vec::new()
            } else {
                request::axes_in(presentation, source.sketch_units.length_unit())
                    .into_iter()
                    .chain(source.axes.keys().map(|&id| {
                        (
                            ferritecad_document::RevolveAxis::Datum(id),
                            source.object_name(id).to_owned(),
                        )
                    }))
                    .collect()
            },
            draft,
            initial,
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
        let Some(draft) = Draft::open(source.inputs(), object, row.1) else {
            return false;
        };
        let (profile, axes, has_spline) = if matches!(draft.kind, Kind::Loft | Kind::Sweep) {
            (None, Vec::new(), false)
        } else {
            let Some(presentation) = accepted.presentation(source, draft.sketch) else {
                return false;
            };
            let Some(profile) = find(draft.sketch) else {
                return false;
            };
            (
                Some(format!("Profile: {}", object_label(source, profile))),
                request::axes_in(presentation, source.sketch_units.length_unit())
                    .into_iter()
                    .chain(source.axes.keys().map(|&id| {
                        (
                            ferritecad_document::RevolveAxis::Datum(id),
                            source.object_name(id).to_owned(),
                        )
                    }))
                    .collect(),
                request::has_spline(presentation),
            )
        };
        let body = row
            .1
            .and_then(find)
            .map(|o| object_label(source, o))
            .unwrap_or_else(|| "None".into());
        self.form = Some(Form {
            path: path.to_owned(),
            version: source.version,
            objects: Vec::new(),
            warning: source.cut_warning(object.id),
            support: source.face_body(draft.sketch),
            flipped: false,
            dismissed: None,
            heading: format!("Edit {}", object_label(source, object)),
            profiles: loft::choices(source, draft.kind),
            route: path::Chooser::new(source, accepted, draft.kind),
            end_input: object
                .payload
                .model_inputs()
                .first()
                .map(|&(result, entity)| {
                    (
                        ferritecad_document::DatumReference::Model { result, entity },
                        source.model_tree.labels.reference(entity),
                    )
                }),
            links: Some((profile, format!("Body: {body}"))),
            axes,
            has_spline,
            bodies: Vec::new(),
            initial: draft.input_state(),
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
        preview: &mut crate::sketch::Preview,
    ) {
        let Some(form) = &mut self.form else { return };
        use crate::operation::{Action, Panel, message};
        let panel = Panel::fields(ui, &form.heading, running, |ui| {
            if let Some(warning) = &form.warning {
                ui.colored_label(ui.visuals().warn_fg_color, warning);
            }
            let draft = &mut form.draft;
            if let Some((profile, body)) = &form.links {
                if let Some(profile) = profile {
                    let response = crate::references::row(ui, profile, false);
                    crate::references::drawing(ui, draft.sketch, &response);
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
                Kind::Sweep => form.route.as_mut().expect("sweep inputs").draw(
                    ui,
                    &mut draft.sketch,
                    &mut draft.path,
                    &mut draft.reversed,
                ),
                Kind::Loft => loft::draw(ui, &mut draft.sections, &mut draft.ruled, &form.profiles),
                Kind::Helix => {
                    ui.label(format!("Pitch ({})", draft.inputs.length()));
                    ui.add(ferritecad_ui::number(egui::TextEdit::singleline(
                        &mut draft.pitch,
                    )));
                    ui.label("Turns");
                    ui.add(ferritecad_ui::number(egui::TextEdit::singleline(
                        &mut draft.turns,
                    )));
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut draft.left_handed, "Left-handed");
                        ui.checkbox(&mut draft.reversed, "Reverse");
                    });
                }
                Kind::Extrude => {
                    ui.label("End");
                    if matches!(draft.end, End::SavedFace | End::SavedVertex)
                        && let Some((r, label)) = &form.end_input
                    {
                        crate::references::link(ui, label, *r, false);
                    }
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
                        #[cfg(test)]
                        crate::interface_frame::tests::reveal(ui, "sweep distance");
                        ui.label(format!("Distance ({})", draft.inputs.length()));
                        let distance = ui.add(ferritecad_ui::number(egui::TextEdit::singleline(
                            &mut draft.distance,
                        )));
                        #[cfg(all(
                            test,
                            fcad_memory_stress,
                            target_os = "macos",
                            not(debug_assertions)
                        ))]
                        crate::interface_frame::tests::stress::distance_rect(ui, &distance);
                        let _ = distance;
                        if draft.end == End::Symmetric {
                            ui.label("Distance on each side of the sketch.");
                        }
                    }
                    if matches!(draft.end, End::SavedFace | End::SavedVertex) {
                        ui.label(
                            "This end is kept as saved; the form cannot choose a face or vertex.",
                        );
                    }
                    let on_face = form.support.is_some() && form.support == draft.body;
                    if saved.is_none() && !form.flipped {
                        draft.reversed = on_face && draft.operation == SolidOperation::Cut;
                    }
                    if crate::operation::direction(ui, &mut draft.reversed, on_face, false) {
                        form.flipped = true;
                        form.dismissed = Some(outcome.text.into());
                    }
                }
                Kind::Revolve => {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut draft.full_turn, true, "Full turn");
                        ui.selectable_value(
                            &mut draft.full_turn,
                            false,
                            format!("Angle ({})", draft.inputs.angle()),
                        );
                    });
                    if !draft.full_turn {
                        ui.add(ferritecad_ui::number(egui::TextEdit::singleline(
                            &mut draft.angle,
                        )));
                    }
                }
            }
            match saved.map_or(0, |s| s.regions) {
                _ if matches!(draft.kind, Kind::Loft | Kind::Sweep) => {}
                _ if draft.kind == Kind::Helix => {
                    ui.label("Use one region on one side of the axis.");
                }
                _ if draft.region.is_some() => {
                    ui.label("One closed region selected.");
                    if ui.button("Use all regions").clicked() {
                        draft.region = None;
                    }
                }
                0 => {
                    ui.label("All closed regions of the sketch are used.");
                }
                count => {
                    let noun = if count == 1 { "region" } else { "regions" };
                    ui.label(format!("The saved choice of {count} {noun} is kept."));
                }
            }
        });
        let changes = form.draft.changes(&form.objects);
        let unchanged = matches!(&changes, Ok(c) if c.is_empty());
        let missing_path = form.draft.kind == Kind::Sweep && form.draft.path.is_none();
        if changes.is_ok() {
            form.problem.clear();
        }
        #[cfg(test)]
        crate::interface_frame::tests::reveal(ui, "sweep actions");
        let action = panel.finish(
            ui,
            preview,
            form.version,
            &changes,
            self.can_apply && !unchanged && !missing_path,
            |ui| {
                if unchanged {
                    ui.small(format!(
                        "The form matches the saved {}: there is nothing to apply.",
                        form.draft.kind.label()
                    ));
                }
                let problem = (!form.problem.is_empty()).then_some(form.problem.as_str());
                if !missing_path
                    && problem.is_none()
                    && let Err(error) = &changes
                {
                    ui.label(format!(
                        "Preview unavailable: {}",
                        form.draft.inputs.units.error(error)
                    ));
                }
                message(
                    ui,
                    problem,
                    (form.dismissed.as_deref() != Some(outcome.text)).then_some(&outcome),
                );
            },
        );
        match action {
            Action::Apply => match changes {
                Ok(changes) => {
                    form.problem.clear();
                    form.dismissed = None;

                    self.pending = Some(EditRequest {
                        source: form.path.clone(),
                        expected: form.version,
                        changes,
                        destination: PathBuf::new(),
                    });
                }
                Err(error) => form.problem = form.draft.inputs.units.error(&error),
            },
            Action::Cancel => *self = Self::default(),
            Action::None => {}
        }
    }
}

#[cfg(test)]
#[allow(clippy::panic)]
pub(crate) mod tests;

#[cfg(test)]
#[path = "../../ferritecad-fixtures/tests/support/helix_model.rs"]
mod helix_model;
