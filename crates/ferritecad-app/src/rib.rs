// SPDX-License-Identifier: MIT
use crate::{
    feature_field::{Field, targets},
    operation::{Action, Panel, message},
    sketch_facts::Source,
};
use ferritecad_document::{
    DocumentVersion, EditChange, ExpressionSlot, FeatureAddition, ObjectPayload, ObjectRecord,
    RibSide,
};
use ferritecad_jobs::EditRequest;
use ferritecad_types::{CadError, ObjectId, Result};
use ferritecad_ui::ModelKey;
use std::path::{Path, PathBuf};

fn line_count(object: &ObjectRecord) -> usize {
    let ObjectPayload::Sketch(sketch) = &object.payload else {
        return 0;
    };
    sketch
        .curves
        .iter()
        .filter(|c| {
            !c.construction
                && matches!(c.geometry, ferritecad_document::SketchGeometry::Line { .. })
        })
        .count()
}
pub(crate) fn available(
    source: &Source,
    object: &ObjectRecord,
    lang: ferritecad_ui::Language,
) -> std::result::Result<(), String> {
    if line_count(object) == 0 {
        return Err(crate::language::tr!(
            lang,
            "Select a sketch with one line or an open polyline."
        )
        .into());
    }
    if targets(source).next().is_none() {
        return Err(crate::language::tr!(lang, "Rib needs a body with supporting walls.").into());
    }
    Ok(())
}

/// The side of the sketch where the only body lies. A sketch on its end face
/// leaves no material on the other side for half of the thickness.
fn material_side(source: &Source, sketch: &ObjectRecord) -> RibSide {
    let ObjectPayload::Sketch(s) = &sketch.payload else {
        return RibSide::Both;
    };
    let plane = source.datum_planes.iter().find(|(id, _)| *id == s.plane);
    let (Some((_, frame)), Some((low, high))) = (plane, source.bounds) else {
        return RibSide::Both;
    };
    let (n, p) = (frame.normal(), frame.origin());
    let corners = (0..8).map(|i| {
        let at = |axis: usize| {
            f64::from(if i >> axis & 1 == 0 {
                low[axis]
            } else {
                high[axis]
            })
        };
        (at(0) - p.x) * n.x + (at(1) - p.y) * n.y + (at(2) - p.z) * n.z
    });
    // The bounds come from the picture, in single precision.
    const FLUSH: f64 = 1e-3;
    if corners.clone().all(|d| d <= FLUSH) {
        RibSide::Negative
    } else if corners.clone().all(|d| d >= -FLUSH) {
        RibSide::Positive
    } else {
        RibSide::Both
    }
}

#[derive(Debug)]
struct Form {
    new_feature: ObjectId,
    path: PathBuf,
    version: DocumentVersion,
    saved: Option<(ObjectId, RibSide)>,
    name: String,
    sketch: ObjectId,
    drawing: String,
    count: usize,
    bodies: Vec<(ObjectId, String)>,
    body: Option<ObjectId>,
    side: RibSide,
    thickness: Field,
    draft: Field,
    refusal: Option<String>,
    dismissed: Option<String>,
}
impl Form {
    fn controls(&mut self, ui: &mut egui::Ui) -> bool {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let previous = (self.body, self.side);
        let selected = self
            .bodies
            .iter()
            .find(|b| Some(b.0) == self.body)
            .map_or(tr!(lang, "Choose body…"), |b| b.1.as_str());
        if self.bodies.len() > 1 {
            egui::ComboBox::from_id_salt("rib body")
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
        changed |= self.thickness.draw(ui, tr!(lang, "Thickness"));
        changed |= self.draft.draw(ui, tr!(lang, "Draft"));
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.side, RibSide::Both, tr!(lang, "Both sides"));
            ui.radio_value(&mut self.side, RibSide::Positive, tr!(lang, "Positive"));
            ui.radio_value(&mut self.side, RibSide::Negative, tr!(lang, "Negative"));
        });
        ui.small(tr!(lang, "The ends extend to the nearest enclosing walls."));
        changed || previous != (self.body, self.side)
    }
    fn changes(&self, lang: ferritecad_ui::Language) -> Result<Vec<EditChange>> {
        let p = self.side;
        let Some((object, original)) = self.saved else {
            return Ok(vec![EditChange::AddFeature {
                object: self.new_feature,
                body: self
                    .body
                    .ok_or_else(|| CadError::input(crate::language::tr!(lang, "Choose a body.")))?,
                name: Some(self.name.clone()),
                feature: FeatureAddition::Rib {
                    sketch: self.sketch,
                    thickness: self.thickness.expression()?,
                    draft: self.draft.expression()?,
                    side: p,
                },
            }]);
        };
        let mut changes = Vec::new();
        if p != original {
            changes.push(EditChange::SetRib { object, side: p });
        }
        for field in [&self.thickness, &self.draft] {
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
    pub(crate) fn size(&mut self) -> Option<crate::size_handles::Field<'_>> {
        use crate::size_handles::{Anchor, Field};
        let f = self.form.as_mut()?;
        let sign = match f.side {
            RibSide::Both => 0.5,
            RibSide::Positive => 1.,
            RibSide::Negative => -1.,
        };
        Some(Field::length(
            crate::language::text!("Thickness"),
            &mut f.thickness,
            Anchor::Rib(f.sketch, sign),
            &mut f.refusal,
        ))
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
        let ObjectPayload::Rib(feature) = &record.payload else {
            return false;
        };
        self.open(
            path,
            source,
            feature.sketch,
            Some((row, feature.side)),
            ferritecad_ui::Language::English,
        )
    }

    fn open(
        &mut self,
        path: &Path,
        source: &Source,
        sketch: ObjectId,
        edit: Option<(ModelKey, RibSide)>,
        lang: ferritecad_ui::Language,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        let Some(drawing) = source.objects.iter().find(|o| o.id == sketch) else {
            return false;
        };
        let label = |id| source.object_name(id).to_owned();
        let (name, bodies, body, side) = if let Some((row, side)) = edit {
            let bodies = row
                .1
                .into_iter()
                .map(|id| (id, source.object_name(id).to_owned()))
                .collect();
            (label(row.0), bodies, row.1, side)
        } else {
            let bodies: Vec<_> = targets(source)
                .map(|id| (id, source.object_name(id).to_owned()))
                .collect();
            let body = (bodies.len() == 1).then(|| bodies[0].0);
            let side = body.map_or(RibSide::Both, |_| material_side(source, drawing));
            (
                crate::object_names::next(&source.objects, "Rib", lang),
                bodies,
                body,
                side,
            )
        };
        let saved = edit.map(|(row, p)| (row.0, p));
        let inputs = source.inputs();
        let field = |slot, default| Field::new(&inputs, source, saved.map(|s| s.0), slot, default);
        self.form = Some(Box::new(Form {
            new_feature: ObjectId::new(),
            path: path.into(),
            version: source.version,
            saved,
            name,
            sketch,
            drawing: label(sketch),
            count: line_count(drawing),
            bodies,
            body,
            side,
            thickness: field(ExpressionSlot::RibThickness, 3.),
            draft: field(ExpressionSlot::RibDraft, 0.),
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
            tr!(lang, "Rib").to_owned()
        } else {
            match lang {
                ferritecad_ui::Language::English => format!("Edit Rib · {}", form.name),
                ferritecad_ui::Language::Russian => format!("Правка ребра · {}", form.name),
            }
        };
        let panel = Panel::fields(ui, &title, running, |ui| {
            ui.label(match lang {
                ferritecad_ui::Language::English => format!("Path in {}", form.drawing),
                ferritecad_ui::Language::Russian => format!("Траектория в «{}»", form.drawing),
            });
            ui.label(match lang {
                ferritecad_ui::Language::English => format!(
                    "{} {}",
                    form.count,
                    if form.count == 1 { "line" } else { "lines" }
                ),
                ferritecad_ui::Language::Russian => {
                    let word = match ferritecad_ui::plural_ru(form.count as u64) {
                        ferritecad_ui::PluralRu::One => "отрезок",
                        ferritecad_ui::PluralRu::Few => "отрезка",
                        ferritecad_ui::PluralRu::Many => "отрезков",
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
                            &form.thickness.inputs.units.error(error)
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
                        form.thickness.inputs.units.error(&error)
                    ))
                }
            },
            Action::Cancel => *self = Self::default(),
            Action::None => {}
        }
    }
}

#[cfg(test)]
#[path = "../../ferritecad-fixtures/tests/support/rib_model.rs"]
pub(crate) mod rib_model;

#[test]
fn rib_form_applies_edits_and_replays_one_history_step() -> Result<()> {
    use crate::{
        sessions::tests::tabs::Drawn,
        sketch_mode::tests::{
            tools::{parity, volume},
            widgets::Ui,
            window::{enter, open},
        },
    };
    use rib_model::{bracket, id};
    if !crate::feature_parity::native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bracket.fcad");
    bracket(&path, 0., &[[7., 13.], [13., 7.]], false)?;
    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    crate::commands::select_row(
        w.scene.edit_source.as_ref().expect("source"),
        w.tabs.model_navigation(w.sessions.tab()),
        (id(6), None, None),
    );
    assert_eq!(ui.press(&mut w, "Rib…", false).tool_refusal, None);
    ui.press(&mut w, "Positive", true);
    ui.press(&mut w, "Apply", true);
    let request = w.creates.sketch.rib.take_request().expect("add");
    let [EditChange::AddFeature { object, .. }] = request.changes.as_slice() else {
        unreachable!()
    };
    let object = *object;
    parity(&mut w, request);
    volume(&w, 8100.);
    enter(&mut w, object, ferritecad_ui::ModelEdit::EditRib);
    ui.type_value(&mut w, "3", "5");
    ui.press(&mut w, "Both sides", true);
    ui.press(&mut w, "Apply", true);
    let edit = w.creates.sketch.rib.take_request().expect("edit");
    parity(&mut w, edit);
    volume(&w, 8500.);
    w.step(true);
    volume(&w, 8100.);
    Ok(())
}

#[test]
fn rib_starts_on_the_side_with_material() -> Result<()> {
    use crate::{
        sessions::tests::tabs::Drawn,
        sketch_mode::tests::{
            tools::{parity, volume},
            widgets::Ui,
            window::open,
        },
    };
    use rib_model::{bracket, id};
    if !crate::feature_parity::native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    // The bracket is 20 mm high.
    for (height, side) in [
        (0., RibSide::Positive),
        (10., RibSide::Both),
        (20., RibSide::Negative),
    ] {
        let path = dir.path().join(format!("{height}.fcad"));
        bracket(&path, 0., &[[7., 13.], [13., 7.]], false)?;
        let mut doc = ferritecad_document::Document::open(&path)?;
        doc.write_changes(&[EditChange::constant(
            id(5),
            ExpressionSlot::DatumOffset,
            height,
        )?])?;
        doc.close()?;
        let mut w = open(&path, Drawn::Native);
        let mut ui = Ui::new(&mut w);
        crate::commands::select_row(
            w.scene.edit_source.as_ref().expect("source"),
            w.tabs.model_navigation(w.sessions.tab()),
            (id(6), None, None),
        );
        ui.press(&mut w, "Rib…", false);
        let form = w.creates.sketch.rib.form.as_ref().expect("form");
        assert_eq!(form.side, side, "{height}");
        ui.press(&mut w, "Apply", true);
        let request = w.creates.sketch.rib.take_request().expect("add");
        parity(&mut w, request);
        volume(&w, 8100.);
    }
    Ok(())
}
