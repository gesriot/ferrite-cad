// SPDX-License-Identifier: MIT
//! Create or edit a sweep through the ordinary tab-owned saved-object form.
mod loft;
mod path;
mod request;
use crate::{sketch::accepted::Accepted, sketch_facts::Source};
#[cfg(test)]
use ferritecad_document::RevolveAxis;
use ferritecad_document::{DocumentVersion, ObjectPayload, ObjectRecord, SolidOperation};
use ferritecad_jobs::EditRequest;
use ferritecad_types::ObjectId;
use request::{Draft, End};

fn object_label(source: &Source, object: &ObjectRecord, lang: ferritecad_ui::Language) -> String {
    let raw_kind = object.payload.display_kind();
    let kind = ferritecad_ui::i18n::model_kind(raw_kind, lang);
    let name = source.object_name(object.id);
    if name == raw_kind
        || name == kind
        || object.name.as_deref().is_none_or(|s| s.trim().is_empty())
    {
        name.to_owned()
    } else {
        match lang {
            ferritecad_ui::Language::English => format!("{kind} '{name}'"),
            ferritecad_ui::Language::Russian => format!("{kind} «{name}»"),
        }
    }
}
pub(crate) use request::{Kind, SavedNumber};
use std::path::{Path, PathBuf};

pub(crate) fn available(
    source: &Source,
    object: &ObjectRecord,
    lang: ferritecad_ui::Language,
) -> Result<(), String> {
    match source
        .profile_failures
        .iter()
        .find(|(id, _)| *id == object.id)
    {
        Some((_, reason)) => Err(crate::language::phrases::no_profile_reason(
            lang,
            &object_label(source, object, lang),
            reason,
        )),
        None => Ok(()),
    }
}

/// The catalogue's drawing identities come from the same accepted scene as its forms.
pub(crate) fn edit_available(
    source: &Source,
    object: &ObjectRecord,
    lang: ferritecad_ui::Language,
) -> Result<(), String> {
    let sketch = match &object.payload {
        ObjectPayload::Extrude(e) => e.profile,
        ObjectPayload::Revolve(r) => r.profile,
        ObjectPayload::Helix(h) => h.profile,
        _ => {
            return Err(crate::language::tr!(
                lang,
                "This editor is unavailable for the selected object."
            )
            .into());
        }
    };
    if source.built_sketches.contains(&sketch) {
        return Ok(());
    }
    let profile = source
        .objects
        .iter()
        .find(|o| o.id == sketch)
        .ok_or_else(|| {
            crate::language::tr!(lang, "The profile is no longer in the document.").to_owned()
        })?;
    Err(crate::language::phrases::repair_sketch_first(
        lang,
        &object_label(source, profile, lang),
    ))
}

#[derive(Debug)]
struct Body {
    id: ObjectId,
    label: String,
    shown_label: String,
}
#[derive(Debug)]
struct Form {
    closed_cut: Option<String>,
    support: Option<ObjectId>,
    flipped: bool,
    dismissed: Option<String>,
    end_input: Option<(ferritecad_document::DatumReference, String)>,
    path: PathBuf,
    version: DocumentVersion,
    objects: Vec<ObjectRecord>,
    subject_name: String,
    links: Option<(Option<String>, Option<String>)>,
    profiles: Vec<loft::Profile>,
    route: Option<path::Chooser>,
    has_spline: bool,
    axes: Vec<request::AxisChoice>,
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
            label: crate::language::text!("Length"),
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
    pub(crate) fn region(&mut self, curve: ferritecad_types::StableEntityId) {
        if let Some(form) = &mut self.form
            && matches!(form.draft.kind, Kind::Extrude | Kind::Revolve)
            && form.draft.saved.is_none()
        {
            form.draft.region = Some(curve);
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
        lang: ferritecad_ui::Language,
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
        if available(source, object, lang).is_err() {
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
                    label: object_label(source, body, lang),
                    shown_label: object_label(source, shown, lang),
                })
            })
            .collect();
        self.form = Some(Form {
            path: path.to_owned(),
            version: source.version,
            closed_cut: None,
            support: source.face_body(id),
            flipped: false,
            dismissed: None,
            links: None,
            end_input: None,
            profiles: loft::choices(source, kind, lang),
            route: path::Chooser::new(source, accepted, kind, lang),
            subject_name: source.object_name(object.id).to_owned(),
            has_spline: request::has_spline(presentation),
            axes: if matches!(kind, Kind::Loft | Kind::Sweep) {
                Vec::new()
            } else {
                request::axes_in(presentation, source.sketch_units.length_unit())
                    .into_iter()
                    .chain(source.axes.keys().map(|&id| {
                        request::AxisChoice::Datum(
                            ferritecad_document::RevolveAxis::Datum(id),
                            source.object_name(id).to_owned(),
                        )
                    }))
                    .collect()
            },
            draft: {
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
                draft
            },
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
        lang: ferritecad_ui::Language,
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
                Some(object_label(source, profile, lang)),
                request::axes_in(presentation, source.sketch_units.length_unit())
                    .into_iter()
                    .chain(source.axes.keys().map(|&id| {
                        request::AxisChoice::Datum(
                            ferritecad_document::RevolveAxis::Datum(id),
                            source.object_name(id).to_owned(),
                        )
                    }))
                    .collect(),
                request::has_spline(presentation),
            )
        };
        let body = row.1.and_then(find).map(|o| object_label(source, o, lang));
        self.form = Some(Form {
            path: path.to_owned(),
            version: source.version,
            objects: Vec::new(),
            closed_cut: source
                .closed_cuts
                .contains(&object.id)
                .then(|| source.object_name(object.id).to_owned()),
            support: source.face_body(draft.sketch),
            flipped: false,
            dismissed: None,
            subject_name: object_label(source, object, lang),
            profiles: loft::choices(source, draft.kind, lang),
            route: path::Chooser::new(source, accepted, draft.kind, lang),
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
            links: Some((profile, body)),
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
        preview: &mut crate::sketch::Preview,
    ) {
        let Some(form) = &mut self.form else { return };
        use crate::language::{text, tr};
        use crate::operation::{Action, Panel, message};
        let lang = ferritecad_ui::Language::from_ui(ui);
        let heading = if form.draft.saved.is_some() {
            match lang {
                ferritecad_ui::Language::English => format!("Edit {}", form.subject_name),
                ferritecad_ui::Language::Russian => format!("Правка: {}", form.subject_name),
            }
        } else if matches!(form.draft.kind, Kind::Loft | Kind::Sweep) {
            form.draft.kind.display(lang).into()
        } else {
            match lang {
                ferritecad_ui::Language::English => {
                    format!("{} {}", form.draft.kind.display(lang), form.subject_name)
                }
                ferritecad_ui::Language::Russian => {
                    format!("{} · {}", form.draft.kind.display(lang), form.subject_name)
                }
            }
        };
        let panel = Panel::fields(ui, &heading, running, |ui| {
            if let Some(name) = &form.closed_cut {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    crate::language::phrases::closed_cut_warning(lang, name),
                );
            }
            let draft = &mut form.draft;
            if let Some((profile, body)) = &form.links {
                if let Some(profile) = profile {
                    let text = format!("{}: {profile}", tr!(lang, "Profile"));
                    let response = crate::references::row(ui, &text, false);
                    crate::references::drawing(ui, draft.sketch, &response);
                }
                let body_name = body.as_deref().unwrap_or(tr!(lang, "None"));
                ui.label(format!("{}: {body_name}", tr!(lang, "Body")));
            }
            let saved = draft.saved.as_deref();
            if saved.is_some_and(|s| s.operation == SolidOperation::NewBody) {
                ui.label(tr!(lang, "Operation: New body"));
            } else {
                ui.label(tr!(lang, "Operation"));
                ui.horizontal_wrapped(|ui| {
                    for (operation, label) in [
                        (SolidOperation::NewBody, text!("New body")),
                        (SolidOperation::Add, text!("Add")),
                        (SolidOperation::Cut, text!("Cut")),
                        (SolidOperation::Intersect, text!("Intersect")),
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
                                egui::Button::new(label.get(lang))
                                    .selected(draft.operation == operation),
                            )
                            .on_disabled_hover_text(tr!(
                                lang,
                                "The document has no body to change."
                            ))
                            .clicked()
                        {
                            draft.operation = operation;
                        }
                    }
                });
            }
            if saved.is_none() && draft.operation != SolidOperation::NewBody {
                ui.label(tr!(lang, "Body"));
                let label = form
                    .bodies
                    .iter()
                    .find(|b| Some(b.id) == draft.body)
                    .map(|b| b.label.as_str())
                    .unwrap_or(tr!(lang, "Choose a body"));
                egui::ComboBox::from_id_salt("sweep body")
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for body in &form.bodies {
                            ui.selectable_value(&mut draft.body, Some(body.id), &body.label);
                        }
                    });
                if let Some(body) = form.bodies.iter().find(|b| Some(b.id) == draft.body) {
                    ui.label(match lang {
                        ferritecad_ui::Language::English => {
                            format!("Inserted after {}", body.shown_label)
                        }
                        ferritecad_ui::Language::Russian => {
                            format!("Вставка после: {}", body.shown_label)
                        }
                    });
                }
            }
            if matches!(draft.kind, Kind::Revolve | Kind::Helix) {
                ui.label(tr!(lang, "Axis"));
                let label = form
                    .axes
                    .iter()
                    .find(|a| a.axis() == draft.axis)
                    .expect("selected axis belongs to the accepted sketch")
                    .display(lang);
                egui::ComboBox::from_id_salt("sweep axis")
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for choice in &form.axes {
                            ui.selectable_value(
                                &mut draft.axis,
                                choice.axis(),
                                choice.display(lang),
                            );
                        }
                        if form.has_spline {
                            ui.add_enabled(
                                false,
                                egui::Button::selectable(false, tr!(lang, "Spline")),
                            )
                            .on_disabled_hover_text(tr!(
                                lang,
                                "A spline cannot be an axis. Choose a straight line or a sketch axis."
                            ));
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
                    ui.label(format!(
                        "{} ({})",
                        tr!(lang, "Pitch"),
                        draft.inputs.length()
                    ));
                    ui.add(ferritecad_ui::number(egui::TextEdit::singleline(
                        &mut draft.pitch,
                    )));
                    ui.label(tr!(lang, "Turns"));
                    ui.add(ferritecad_ui::number(egui::TextEdit::singleline(
                        &mut draft.turns,
                    )));
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut draft.left_handed, tr!(lang, "Left-handed"));
                        ui.checkbox(&mut draft.reversed, tr!(lang, "Reverse"));
                    });
                }
                Kind::Extrude => {
                    ui.label(tr!(lang, "End"));
                    if matches!(draft.end, End::SavedFace | End::SavedVertex)
                        && let Some((r, label)) = &form.end_input
                    {
                        crate::references::link(ui, label, *r, false);
                    }
                    egui::ComboBox::from_id_salt("sweep end")
                        .selected_text(draft.end.display(lang))
                        .show_ui(ui, |ui| {
                            for end in [End::Blind, End::Symmetric, End::ThroughAll, End::UpToNext]
                                .into_iter()
                                .chain(saved.and_then(|s| s.referenced_end()))
                            {
                                ui.selectable_value(&mut draft.end, end, end.display(lang));
                            }
                        });
                    if matches!(draft.end, End::Blind | End::Symmetric) {
                        #[cfg(test)]
                        crate::interface_frame::tests::reveal(ui, "sweep distance");
                        ui.label(format!(
                            "{} ({})",
                            tr!(lang, "Distance"),
                            draft.inputs.length()
                        ));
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
                            ui.label(tr!(lang, "Distance on each side of the sketch."));
                        }
                    }
                    if matches!(draft.end, End::SavedFace | End::SavedVertex) {
                        ui.label(tr!(
                            lang,
                            "This end is kept as saved; the form cannot choose a face or vertex."
                        ));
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
                        ui.selectable_value(&mut draft.full_turn, true, tr!(lang, "Full turn"));
                        ui.selectable_value(
                            &mut draft.full_turn,
                            false,
                            format!("{} ({})", tr!(lang, "Angle"), draft.inputs.angle()),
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
                    ui.label(tr!(lang, "Use one region on one side of the axis."));
                }
                _ if draft.region.is_some() => {
                    ui.label(tr!(lang, "One closed region selected."));
                    if ui.button(tr!(lang, "Use all regions")).clicked() {
                        draft.region = None;
                    }
                }
                0 => {
                    ui.label(tr!(lang, "All closed regions of the sketch are used."));
                }
                count => {
                    ui.label(match lang {
                        ferritecad_ui::Language::English => {
                            let noun = if count == 1 { "region" } else { "regions" };
                            format!("The saved choice of {count} {noun} is kept.")
                        }
                        ferritecad_ui::Language::Russian => {
                            let noun = match ferritecad_ui::plural_ru(count as u64) {
                                ferritecad_ui::PluralRu::One => "контура",
                                ferritecad_ui::PluralRu::Few | ferritecad_ui::PluralRu::Many => {
                                    "контуров"
                                }
                            };
                            format!("Сохранён выбор из {count} {noun}.")
                        }
                    });
                }
            }
        });
        let changes = form.draft.changes(&form.objects, lang);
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
                    ui.small(match lang {
                        ferritecad_ui::Language::English => format!(
                            "The form matches the saved {}: there is nothing to apply.",
                            form.draft.kind.label()
                        ),
                        ferritecad_ui::Language::Russian => format!(
                            "Параметры совпадают с сохранённой операцией «{}»: применять нечего.",
                            form.draft.kind.display(lang)
                        ),
                    });
                }
                let problem = (!form.problem.is_empty()).then_some(form.problem.as_str());
                if !missing_path
                    && problem.is_none()
                    && let Err(error) = &changes
                {
                    ui.label(format!(
                        "{}: {}",
                        tr!(lang, "Preview unavailable"),
                        crate::language::messages::diagnostic(
                            ferritecad_ui::Language::from_ui(ui),
                            &form.draft.inputs.units.error(error)
                        )
                        .as_ref()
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
