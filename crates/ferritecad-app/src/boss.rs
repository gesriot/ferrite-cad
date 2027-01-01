// SPDX-License-Identifier: MIT
use crate::edge_selection::{Kind, Labels, Picker};
use crate::{
    feature_field::{Field, targets},
    operation::{Action, Panel, message},
    sketch_facts::Source,
};
use ferritecad_document::{
    BossExtent, DocumentVersion, EditChange, ExpressionSlot, FeatureAddition, ObjectPayload,
    ObjectRecord,
};
use ferritecad_jobs::EditRequest;
use ferritecad_types::{CadError, ObjectId, Result};
use ferritecad_ui::ModelKey;
use std::path::{Path, PathBuf};

#[derive(Debug)]
struct LimitSource {
    body: ObjectId,
    result: ObjectId,
    label: String,
    picker: Picker,
}

fn centres(object: &ObjectRecord) -> usize {
    match &object.payload {
        ObjectPayload::Sketch(sketch) => sketch.hole_points().count(),
        _ => 0,
    }
}

pub(crate) fn available(
    source: &Source,
    object: &ObjectRecord,
    lang: ferritecad_ui::Language,
) -> std::result::Result<(), String> {
    use crate::language::tr;
    match centres(object) {
        0 => Err(tr!(lang, "Select a sketch with a non-construction point.").into()),
        1001.. => Err(tr!(lang, "A Boss can use at most 1000 non-construction points.").into()),
        _ if targets(source).next().is_none() => {
            Err(tr!(lang, "Boss needs a body with a built solid.").into())
        }
        _ => Ok(()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Profile {
    reversed: bool,
    face: Option<(ObjectId, ferritecad_document::EntityReference)>,
}
#[derive(Debug)]
struct Form {
    new_feature: ObjectId,
    path: PathBuf,
    version: DocumentVersion,
    saved: Option<(ObjectId, Profile)>,
    name: String,
    sketch: ObjectId,
    drawing: String,
    support: Option<ObjectId>,
    count: usize,
    bodies: Vec<(ObjectId, String)>,
    body: Option<ObjectId>,
    profile: Profile,
    diameter: Field,
    bore: Field,
    height: Field,
    draft: Field,
    fillet: Field,
    to_face: bool,
    limits: Vec<LimitSource>,
    limit_body: Option<ObjectId>,
    labels: Labels,
    refusal: Option<String>,
    dismissed: Option<String>,
}
impl Form {
    fn extent(&self, lang: ferritecad_ui::Language) -> Result<BossExtent> {
        if self.to_face {
            let (result, face) = self.profile.face.ok_or_else(|| {
                CadError::input(crate::language::tr!(
                    lang,
                    "Pick a planar face above the points."
                ))
            })?;
            Ok(BossExtent::UpToFace { result, face })
        } else {
            Ok(BossExtent::Height {
                height: self.height.expression()?,
            })
        }
    }
    fn end_controls(&mut self, ui: &mut egui::Ui) -> bool {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let old = self.to_face;
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.to_face, false, tr!(lang, "Height"));
            ui.radio_value(&mut self.to_face, true, tr!(lang, "Up to face"));
        });
        if !self.to_face {
            self.profile.face = None;
            return self.height.draw(ui, tr!(lang, "Height")) || old;
        }
        let previous = self.limit_body;
        if self.limits.len() > 1 {
            let label = self
                .limits
                .iter()
                .find(|l| Some(l.body) == previous)
                .map_or(tr!(lang, "Choose limit body…"), |l| l.label.as_str());
            egui::ComboBox::from_id_salt("boss limit")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for l in &self.limits {
                        ui.selectable_value(&mut self.limit_body, Some(l.body), &l.label);
                    }
                });
        }
        if previous != self.limit_body {
            self.profile.face = None;
        }
        if let Some(l) = self
            .limits
            .iter_mut()
            .find(|l| Some(l.body) == self.limit_body)
        {
            l.picker.begin_frame();
            l.picker.status(ui);
            ui.small(tr!(lang, "Pick a planar face to limit all posts."));
            for picked in l.picker.input(ui, Kind::Face) {
                match picked {
                    Ok(item) => {
                        self.profile.face = Some((l.result, item.reference));
                        self.refusal = None;
                    }
                    Err(message) => self.refusal = Some(message),
                }
            }
            if let Some((_, reference)) = self.profile.face {
                let item = crate::feature_facts::PickedEntity {
                    reference,
                    description: tr!(lang, "Face").into(),
                };
                l.picker.row(ui, &item, self.labels.describe(&item));
            }
        }
        old != self.to_face || previous != self.limit_body
    }

    fn controls(&mut self, ui: &mut egui::Ui) -> bool {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let previous = (self.body, self.profile);
        let selected = self
            .bodies
            .iter()
            .find(|b| Some(b.0) == self.body)
            .map_or(tr!(lang, "Choose body…"), |b| b.1.as_str());
        if self.bodies.len() > 1 {
            egui::ComboBox::from_id_salt("boss body")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for (id, label) in &self.bodies {
                        ui.selectable_value(&mut self.body, Some(*id), label);
                    }
                });
        } else {
            ui.label(crate::language::phrases::body_target(lang, selected));
        }
        let mut changed = false;
        changed |= self.diameter.draw(ui, tr!(lang, "Outside diameter"));
        changed |= self.bore.draw(ui, tr!(lang, "Bore diameter"));
        ui.weak(tr!(lang, "Set the bore to 0 for a solid post."));
        changed |= self.draft.draw(ui, tr!(lang, "Draft"));
        changed |= self.fillet.draw(ui, tr!(lang, "Root radius"));
        if self.body != previous.0 {
            self.limit_body = self.body;
            self.profile.face = None;
        }
        changed |= self.end_controls(ui);
        crate::operation::direction(
            ui,
            &mut self.profile.reversed,
            self.support.is_some() && self.support == self.body,
            false,
        );
        changed || previous != (self.body, self.profile)
    }
    fn changes(&self, lang: ferritecad_ui::Language) -> Result<Vec<EditChange>> {
        let p = self.profile;
        let Some((object, original)) = self.saved else {
            return Ok(vec![EditChange::AddFeature {
                object: self.new_feature,
                body: self
                    .body
                    .ok_or_else(|| CadError::input(crate::language::tr!(lang, "Choose a body.")))?,
                name: Some(self.name.clone()),
                feature: FeatureAddition::Boss {
                    sketch: self.sketch,
                    diameter: self.diameter.expression()?,
                    bore: self.bore.expression()?,
                    draft: self.draft.expression()?,
                    fillet: self.fillet.expression()?,
                    reversed: p.reversed,
                    extent: self.extent(lang)?,
                },
            }]);
        };
        let mut changes = Vec::new();
        let replace_end = p != original || self.to_face != original.face.is_some();
        if replace_end {
            changes.push(EditChange::SetBoss {
                object,
                reversed: p.reversed,
                extent: self.extent(lang)?,
            });
        }
        for field in [
            &self.diameter,
            &self.bore,
            &self.height,
            &self.draft,
            &self.fillet,
        ] {
            if (self.to_face || replace_end) && field.slot == ExpressionSlot::BossHeight {
                continue;
            }
            if let Some(old) = &field.saved {
                let new = field.expression()?;
                if &new != old {
                    changes.push(crate::quantity::change(object, field.slot, old, new));
                }
            }
        }
        Ok(changes)
    }
}
#[derive(Debug, Default)]
pub(crate) struct Editor {
    form: Option<Box<Form>>,
    pending: Option<EditRequest>,
    can_apply: bool,
}

impl Editor {
    pub(crate) fn direction_only(&self) -> Option<crate::size_handles::Anchor> {
        let f = self.form.as_ref()?;
        (f.to_face).then_some(crate::size_handles::Anchor::Axial(
            f.sketch,
            if f.profile.reversed { -1. } else { 1. },
        ))
    }

    pub(crate) fn size(&mut self, slot: usize) -> Option<crate::size_handles::Field<'_>> {
        use crate::size_handles::{Anchor, Field};
        let f = self.form.as_mut()?;
        match slot {
            0 => Some(Field::length(
                crate::language::text!("Diameter"),
                &mut f.diameter,
                Anchor::Diameter(f.sketch),
                &mut f.refusal,
            )),
            1 if !f.to_face => Some(Field::length(
                crate::language::text!("Height"),
                &mut f.height,
                Anchor::Axial(f.sketch, if f.profile.reversed { -1. } else { 1. }),
                &mut f.refusal,
            )),
            _ => None,
        }
    }

    pub(crate) fn picker(&mut self) -> Option<&mut Picker> {
        let form = self.form.as_mut().filter(|f| f.to_face)?;
        form.limits
            .iter_mut()
            .find(|l| Some(l.body) == form.limit_body)
            .map(|l| &mut l.picker)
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

    pub(crate) fn begin(
        &mut self,
        path: &Path,
        source: &Source,
        sketch: ObjectId,
        lang: ferritecad_ui::Language,
    ) -> bool {
        self.open(path, source, sketch, None, lang)
    }

    pub(crate) fn edit(&mut self, path: &Path, source: &Source, row: ModelKey) -> bool {
        let Some(record) = source.objects.iter().find(|o| o.id == row.0) else {
            return false;
        };
        let ObjectPayload::Boss(feature) = &record.payload else {
            return false;
        };
        self.open(
            path,
            source,
            feature.sketch,
            Some((
                row,
                Profile {
                    reversed: feature.reversed,
                    face: match feature.extent {
                        BossExtent::UpToFace { result, face } => Some((result, face)),
                        _ => None,
                    },
                },
            )),
            ferritecad_ui::Language::English,
        )
    }

    fn open(
        &mut self,
        path: &Path,
        source: &Source,
        sketch: ObjectId,
        edit: Option<(ModelKey, Profile)>,
        lang: ferritecad_ui::Language,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        let Some(drawing) = source.objects.iter().find(|o| o.id == sketch) else {
            return false;
        };
        let label = |id| source.object_name(id).to_owned();
        let (name, bodies, body, profile) = if let Some((row, profile)) = edit {
            let bodies = row
                .1
                .into_iter()
                .map(|id| (id, source.object_name(id).to_owned()))
                .collect();
            (label(row.0), bodies, row.1, profile)
        } else {
            let bodies: Vec<_> = targets(source)
                .map(|id| (id, source.object_name(id).to_owned()))
                .collect();
            let body = source
                .face_body(sketch)
                .filter(|id| bodies.iter().any(|b| b.0 == *id))
                .or_else(|| (bodies.len() == 1).then(|| bodies[0].0));
            (
                crate::object_names::next(&source.objects, "Boss", lang),
                bodies,
                body,
                Profile {
                    reversed: false,
                    face: None,
                },
            )
        };
        let saved = edit.map(|(row, p)| (row.0, p));
        let inputs = source.inputs();
        let field = |slot, default| Field::new(&inputs, source, saved.map(|s| s.0), slot, default);

        let limits: Vec<_> = targets(source)
            .filter_map(|id| {
                let editing = saved.filter(|_| Some(id) == body).map(|s| s.0);
                let payload = &source
                    .objects
                    .iter()
                    .find(|o| o.id == editing.unwrap_or(id))?
                    .payload;
                let result = match payload {
                    ObjectPayload::Body(b) => b.shown_feature()?,
                    other => other.previous_feature()?,
                };
                Some(LimitSource {
                    body: id,
                    result,
                    label: label(id),
                    picker: Picker::new(source.version, id, Kind::Face).editing(source, editing),
                })
            })
            .collect();
        let limit_body = profile
            .face
            .and_then(|(result, _)| limits.iter().find(|l| l.result == result).map(|l| l.body))
            .or(body);
        self.form = Some(Box::new(Form {
            new_feature: ObjectId::new(),
            path: path.into(),
            version: source.version,
            saved,
            name,
            sketch,
            drawing: label(sketch),
            support: source.face_body(sketch),
            count: centres(drawing),
            bodies,
            body,
            profile,
            diameter: field(ExpressionSlot::BossDiameter, 8.),
            bore: field(ExpressionSlot::BossBore, 4.),
            height: field(ExpressionSlot::BossHeight, 6.),
            draft: field(ExpressionSlot::BossDraft, 0.),
            fillet: field(ExpressionSlot::BossFillet, 0.),
            to_face: profile.face.is_some(),
            limits,
            limit_body,
            labels: Labels::new(source),
            refusal: None,
            dismissed: None,
        }));
        true
    }
}

impl Editor {
    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        outcome: crate::sessions::Outcome<&str>,
        preview: &mut crate::sketch::Preview,
    ) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let adding = form.saved.is_none();
        let title = if adding {
            tr!(lang, "Boss").to_owned()
        } else {
            match lang {
                ferritecad_ui::Language::English => format!("Edit Boss · {}", form.name),
                ferritecad_ui::Language::Russian => format!("Правка стойки · {}", form.name),
            }
        };
        let panel = Panel::fields(ui, &title, running, |ui| {
            ui.label(match lang {
                ferritecad_ui::Language::English => format!("Centres in {}", form.drawing),
                ferritecad_ui::Language::Russian => format!("Центры в «{}»", form.drawing),
            });
            ui.label(match lang {
                ferritecad_ui::Language::English => format!(
                    "{} {}",
                    form.count,
                    if form.count == 1 { "boss" } else { "bosses" }
                ),
                ferritecad_ui::Language::Russian => {
                    let word = match ferritecad_ui::plural_ru(form.count as u64) {
                        ferritecad_ui::PluralRu::One => "стойка",
                        ferritecad_ui::PluralRu::Few => "стойки",
                        ferritecad_ui::PluralRu::Many => "стоек",
                    };
                    format!("{} {word}", form.count)
                }
            });
            if form.dismissed.as_deref() != Some(outcome.text) {
                form.dismissed = None;
            }
            if form.controls(ui) {
                form.refusal = None;
                form.dismissed = Some(outcome.text.into());
            }
        });
        let changes = form.changes(lang);
        let changed = if adding {
            form.body.is_some()
        } else {
            !matches!(&changes, Ok(c) if c.is_empty())
        };
        let action = panel.finish(
            ui,
            preview,
            form.version,
            &changes,
            self.can_apply && changed,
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
                            &form.diameter.inputs.units.error(error)
                        )
                        .as_ref()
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
                    form.refusal = Some(format!(
                        "{}: {}",
                        tr!(lang, "Could not apply the change"),
                        form.diameter.inputs.units.error(&error)
                    ))
                }
            },
            Action::Cancel => *self = Self::default(),
            Action::None => {}
        }
    }
}

#[test]
fn boss_form_applies_edits_and_replays_one_history_step() -> Result<()> {
    use crate::holes::hole_model::{centre, id, plate};
    use crate::{
        sessions::tests::tabs::Drawn,
        sketch_mode::tests::{
            tools::{parity, volume},
            widgets::Ui,
            window::{enter, open},
        },
    };
    if !crate::feature_parity::native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    plate(
        &path,
        ferritecad_types::Unit::Millimeter,
        10.,
        vec![
            centre(1, 10., 10.)?,
            centre(2, 50., 10.)?,
            centre(3, 10., 30.)?,
            centre(4, 50., 30.)?,
        ],
    )?;
    let expected = |h: f64| 24000. + 4. * std::f64::consts::PI * 12. * h;
    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    crate::commands::select_row(
        w.scene.edit_source.as_ref().expect("source"),
        w.tabs.model_navigation(w.sessions.tab()),
        (id(6), None, None),
    );
    assert_eq!(ui.press(&mut w, "Boss…", false).tool_refusal, None);
    let frame = ui.settle(&mut w);
    let left = |value| crate::sketch_mode::tests::widgets::rect(&frame, value, true).left();
    for value in ["4", "0", "6"] {
        // Allow for individual digit bearings in the painted text.
        assert!((left(value) - left("8")).abs() < 2., "misaligned {value}");
    }
    ui.press(&mut w, "Apply", true);
    let request = w.creates.sketch.boss.take_request().expect("add");
    let [EditChange::AddFeature { object, .. }] = request.changes.as_slice() else {
        unreachable!()
    };
    let object = *object;
    parity(&mut w, request);
    volume(&w, expected(6.));
    enter(&mut w, object, ferritecad_ui::ModelEdit::EditBoss);
    ui.type_value(&mut w, "6", "9");
    ui.press(&mut w, "Apply", true);
    let edit = w.creates.sketch.boss.take_request().expect("edit");
    parity(&mut w, edit);
    volume(&w, expected(9.));
    enter(&mut w, object, ferritecad_ui::ModelEdit::EditBoss);
    ui.type_value(&mut w, "4", "0");
    ui.press(&mut w, "Apply", true);
    let solid = w.creates.sketch.boss.take_request().expect("solid");
    parity(&mut w, solid);
    volume(&w, 24000. + 4. * std::f64::consts::PI * 16. * 9.);
    w.step(true);
    volume(&w, expected(9.));
    w.step(true);
    volume(&w, expected(6.));
    Ok(())
}

#[test]
fn boss_form_limits_the_whole_set_to_one_named_face() -> Result<()> {
    use crate::{
        holes::hole_model::{centre, id, plate},
        sessions::tests::tabs::Drawn,
        sketch_mode::tests::{
            tools::{parity, volume},
            widgets::Ui,
            window::open,
        },
    };
    use ferritecad_kernel::{NamingInput, OperationContext};
    if !crate::feature_parity::native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("lid.fcad");
    let mut doc = plate(
        &path,
        ferritecad_types::Unit::Millimeter,
        10.,
        vec![centre(1, 10., 10.)?, centre(2, 40., 10.)?],
    )?;
    doc.write_changes(&[EditChange::AddBody {
        object: id(8),
        name: Some("Lid".into()),
        feature_object: id(9),
        feature_name: None,
        feature: ferritecad_fixtures::result_sets::extrusion(
            id(4),
            ferritecad_document::SolidOperation::NewBody,
            17.,
        )?,
    }])?;
    let mut kernel = ferritecad_occt::OcctKernel::new()?;
    let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &OperationContext::default())?;
    let reference = ferritecad_fixtures::datum_planes::sweep_face(
        &built,
        &mut kernel,
        id(9),
        NamingInput::Cap { end: true },
    )?;
    built.release_all(&mut kernel);
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    crate::commands::select_row(
        w.scene.edit_source.as_ref().expect("source"),
        w.tabs.model_navigation(w.sessions.tab()),
        (id(6), None, None),
    );
    ui.press(&mut w, "Boss…", false);
    ui.press(&mut w, "Choose body…", true);
    ui.press(&mut w, "body", true);
    ui.press(&mut w, "Up to face", true);
    ui.press(&mut w, "body", true);
    ui.press(&mut w, "Lid", true);
    ui.settle(&mut w);
    w.creates.sketch.boss.picker().expect("face input").receive(
        Kind::Face,
        Ok(crate::feature_facts::PickedEntity {
            reference,
            description: "Top".into(),
        }),
    );
    ui.press(&mut w, "Apply", true);
    let request = w.creates.sketch.boss.take_request().expect("boss to face");
    assert!(
        matches!(&request.changes[..],[EditChange::AddFeature{body,feature:FeatureAddition::Boss{extent:BossExtent::UpToFace{result,..},..},..}] if *body==id(2)&&*result==id(9))
    );
    parity(&mut w, request);
    volume(&w, 24000. + 2. * std::f64::consts::PI * 12. * 7.);
    Ok(())
}
