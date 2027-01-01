// SPDX-License-Identifier: MIT
//! Draft fields over stored geometry; the shared transaction judges Apply.
mod variable;
use crate::feature_facts::{EdgeChoice as FilletChoice, PickedEdge};
use crate::operation::{Action, Panel, message};
use crate::sketch_facts::Source as ExtrudeEditSource;

use ferritecad_document::{DocumentVersion, ExpressionSlotValue};
use ferritecad_document::{
    EditChange, ExpressionSlot, FeatureAddition, ObjectPayload, VariableFillet,
};
use ferritecad_jobs::EditRequest;
use ferritecad_types::{CadError, ObjectId, Result};
use std::path::{Path, PathBuf};
use variable::Variable;

/// Selected viewport meanings and the typed amount, before transaction validation.
#[derive(Debug, Clone, Default, PartialEq)]
struct Typed {
    edges: Vec<PickedEdge>,
    radius: String,
    variable: Variable,
}

#[derive(Debug, Clone)]
struct Draft {
    picker: crate::edge_selection::Picker,
    inputs: crate::quantity::Inputs,
    new_feature: ObjectId,
    body_label: String,
    labels: crate::edge_selection::Labels,
    source: PathBuf,
    version: DocumentVersion,
    choice: FilletChoice,
    typed: Typed,
    /// The last selection and radius Apply accepted.
    refusal: Option<String>,
}

impl Draft {
    fn fillet(&self, typed: &Typed, lang: ferritecad_ui::Language) -> Result<Vec<EditChange>> {
        let radius = self
            .inputs
            .value(&typed.radius, self.inputs.length(), None)?;
        let target = self.choice.target.as_ref().expect("form has target");
        let feature = FeatureAddition::Fillet {
            edges: typed.edges.iter().map(|edge| edge.reference).collect(),
            radius_mm: radius,
            variable: typed.variable.value(&self.inputs, None, lang)?,
        };
        let name = crate::language::phrases::object_prefix(lang, "Fillet");
        if typed.variable.enabled && !typed.edges.is_empty() {
            // The owner reports invalid edge counts and endpoint relationships
            // through the same transaction as the CLI.
            Ok(target.add_change(self.new_feature, feature, name))
        } else {
            target.addition_for(self.new_feature, feature, name)
        }
    }
}

/// The edge list, radii and starting endpoint are submitted together.
#[derive(Debug)]
struct RadiusDraft {
    original: Vec<ferritecad_document::EntityReference>,
    edges: Vec<PickedEdge>,
    picker: crate::edge_selection::Picker,
    label: String,
    source: PathBuf,
    version: DocumentVersion,
    inputs: crate::quantity::Inputs,
    choice: ExpressionSlotValue,
    saved: Option<VariableFillet>,
    labels: crate::edge_selection::Labels,
    typed: String,
    variable: Variable,
    refusal: Option<String>,
}

impl RadiusDraft {
    fn changes(&self, lang: ferritecad_ui::Language) -> Result<Vec<EditChange>> {
        let mut changes = Vec::new();
        let object = self.choice.object;
        if self.edges.is_empty() {
            return Err(CadError::input(crate::language::tr!(
                lang,
                "choose at least one edge"
            )));
        }
        if !self
            .original
            .iter()
            .map(|r| r.meaning)
            .eq(self.edges.iter().map(|e| e.reference.meaning))
        {
            changes.push(EditChange::SetEdges {
                object,
                edges: self.edges.iter().map(|e| e.reference).collect(),
            });
        }
        let old = &self.choice.expression;
        let radius = self
            .inputs
            .value(&self.typed, self.inputs.length(), Some(old))?;
        if &radius != old {
            if self.choice.refusal.is_none() {
                self.choice.validate(radius.value())?;
            }
            changes.push(crate::quantity::change(
                object,
                ExpressionSlot::FilletRadius,
                old,
                radius,
            ));
        }
        let variable = self
            .variable
            .value(&self.inputs, self.saved.as_ref(), lang)?;
        if let (Some(old), Some(new)) = (&self.saved, &variable)
            && old.start == new.start
        {
            if old.end_radius_mm != new.end_radius_mm {
                changes.push(crate::quantity::change(
                    object,
                    ExpressionSlot::FilletEndRadius,
                    &old.end_radius_mm,
                    new.end_radius_mm.clone(),
                ));
            }
        } else if variable != self.saved {
            changes.push(EditChange::SetFilletVariable { object, variable });
        }
        Ok(changes)
    }

    fn request(&self, changes: Vec<EditChange>) -> EditRequest {
        EditRequest {
            source: self.source.clone(),
            expected: self.version,
            changes,
            destination: PathBuf::new(),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Editor {
    draft: Option<Draft>,
    radius: Option<RadiusDraft>,
    pending_apply: Option<EditRequest>,
    /// §30J: the new Fillet the Add form asked to add to the open document.
    pending_add: Option<EditRequest>,
    /// Whether the window's `can_add_fillet` allows the Add form's own Add now.
    can_add: bool,
    can_begin_radius: bool,
    can_apply: bool,
    outcome: crate::sessions::Outcome<String>,
    dismissed: bool,
}

impl Editor {
    pub(crate) fn size(&mut self) -> Option<crate::size_handles::Field<'_>> {
        use crate::size_handles::{Anchor, Field};
        let (picker, edges, text, unit, refusal, saved) = if let Some(d) = &mut self.draft {
            (
                &d.picker,
                &d.typed.edges,
                &mut d.typed.radius,
                d.inputs.length(),
                &mut d.refusal,
                None,
            )
        } else {
            let d = self.radius.as_mut()?;
            (
                &d.picker,
                &d.edges,
                &mut d.typed,
                d.inputs.length(),
                &mut d.refusal,
                Some(&d.choice.expression),
            )
        };
        let edge = picker.edge(edges.last()?.reference.meaning)?;
        Some(Field {
            label: crate::language::text!("Radius"),
            anchor: Anchor::Edge(edge),
            text,
            unit,
            saved,
            refusal: Some(refusal),
        })
    }

    pub(crate) fn feature(&self) -> Option<ObjectId> {
        self.draft
            .as_ref()
            .map(|d| d.new_feature)
            .or_else(|| self.radius.as_ref().map(|d| d.choice.object))
    }

    pub(crate) fn picker(&mut self) -> Option<&mut crate::edge_selection::Picker> {
        if let Some(d) = &mut self.draft {
            d.picker.vertex = d.typed.variable.enabled;
            return Some(&mut d.picker);
        }
        self.radius.as_mut().map(|d| {
            d.picker.vertex = d.variable.enabled;
            &mut d.picker
        })
    }

    pub(crate) fn active(&self) -> bool {
        self.draft.is_some() || self.radius.is_some()
    }
    pub(crate) fn dismiss(&mut self) {
        let availability = self.session();
        let add = self.can_add;
        *self = Self::default();
        self.set_session(availability.0, availability.1);
        self.can_add = add;
    }

    pub(crate) fn editing_radius(&self) -> bool {
        self.radius.is_some() && self.draft.is_none()
    }
    /// §30J: the Add form is open (not the radius edit of a saved Fillet).
    pub(crate) fn adding(&self) -> bool {
        self.draft.is_some() && self.radius.is_none()
    }
    /// What the window's `can_add_fillet` says, each frame.
    pub(crate) fn set_add(&mut self, can_add: bool) {
        self.can_add = can_add;
    }
    pub(crate) fn add_session(&self) -> bool {
        self.can_add
    }
    /// §30J: the new Fillet the user asked to add to the open document.
    pub(crate) fn take_add_request(&mut self) -> Option<EditRequest> {
        self.pending_add.take()
    }
    pub(crate) fn set_session(&mut self, can_begin: bool, can_apply: bool) {
        self.can_begin_radius = can_begin;
        self.can_apply = can_apply;
    }
    pub(crate) fn session(&self) -> (bool, bool) {
        (self.can_begin_radius, self.can_apply)
    }
    pub(crate) fn set_outcome(&mut self, outcome: crate::sessions::Outcome<&str>) {
        if self.outcome.text != outcome.text {
            self.dismissed = false;
        }
        self.outcome = outcome.saved();
    }
    pub(crate) fn take_apply_request(&mut self) -> Option<EditRequest> {
        self.pending_apply.take()
    }

    /// Begin changing the radius of one saved Fillet. The form opens on the
    /// stored radius.
    pub(crate) fn begin_radius(
        &mut self,
        path: &Path,
        source: &ExtrudeEditSource,
        feature: ObjectId,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        let Some(choice) =
            source.expression_slot(feature, ferritecad_document::ExpressionSlot::FilletRadius)
        else {
            return false;
        };
        let Some(ObjectPayload::Fillet(fillet)) = source
            .objects
            .iter()
            .find(|o| o.id == feature)
            .map(|o| &o.payload)
        else {
            return false;
        };
        self.radius = Some(RadiusDraft {
            picker: crate::edge_selection::Picker::new(
                source.version,
                source.body_of(feature).unwrap_or(feature),
                crate::edge_selection::Kind::Edge,
            )
            .editing(source, Some(feature)),
            original: fillet.edges.clone(),
            edges: fillet
                .edges
                .iter()
                .map(|reference| PickedEdge {
                    reference: *reference,
                    description: String::new(),
                })
                .collect(),
            label: source.object_name(feature).to_owned(),
            variable: Variable::from_saved(
                fillet.variable.as_ref(),
                source.sketch_units.length_unit(),
            ),
            saved: fillet.variable.clone(),
            labels: crate::edge_selection::Labels::new(source),
            source: path.to_path_buf(),
            version: source.version,
            typed: crate::quantity::text(&choice.expression, source.sketch_units.length_unit()),
            inputs: source.inputs(),
            choice: choice.clone(),
            refusal: None,
        });
        true
    }

    #[cfg(test)]
    pub(crate) fn begin(
        &mut self,
        path: &Path,
        source: &ExtrudeEditSource,
        body: ObjectId,
    ) -> bool {
        self.begin_selected(path, source, body, None)
    }

    pub(crate) fn begin_selected(
        &mut self,
        path: &Path,
        source: &ExtrudeEditSource,
        body: ObjectId,
        edge: Option<PickedEdge>,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        let Some(choice) = source
            .fillet_bodies
            .iter()
            .find(|c| c.body == body && c.refusal.is_none() && c.target.is_some())
        else {
            return false;
        };
        let typed = Typed {
            edges: edge.into_iter().collect(),
            ..Default::default()
        };
        self.draft = Some(Draft {
            picker: crate::edge_selection::Picker::new(
                source.version,
                body,
                crate::edge_selection::Kind::Edge,
            ),
            new_feature: ObjectId::new(),
            body_label: source.object_name(body).to_owned(),
            labels: crate::edge_selection::Labels::new(source),
            source: path.to_path_buf(),
            version: source.version,
            inputs: source.inputs(),
            choice: choice.clone(),
            typed,
            refusal: None,
        });
        true
    }

    fn draw_radius(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        preview: &mut crate::sketch::Preview,
    ) {
        let Some(draft) = &mut self.radius else {
            return;
        };
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        draft.picker.begin_frame();
        let panel = Panel::fields(ui, tr!(lang, "Edit Fillet radius"), running, |ui| {
            ui.label(&draft.label);
            draft.picker.status(ui);
            if crate::edge_selection::draw(
                ui,
                crate::edge_selection::Kind::Edge,
                &mut draft.edges,
                &mut draft.picker,
                &mut draft.refusal,
                &draft.labels,
            ) {
                self.dismissed = true;
            }
            ui.small(format!(
                "{} {}",
                tr!(lang, "Saved value"),
                draft.inputs.units.length(draft.choice.expression.value())
            ));
            {
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "{} ({}):",
                        tr!(lang, "New radius"),
                        draft.inputs.length()
                    ));
                    if ui
                        .add(ferritecad_ui::number(
                            egui::TextEdit::singleline(&mut draft.typed)
                                .id_salt("fillet-new-radius")
                                .desired_width(86.),
                        ))
                        .changed()
                    {
                        draft.refusal = None;
                        self.dismissed = true;
                    }
                });
            }
            if draft.variable.draw(
                ui,
                draft.inputs.length(),
                &mut draft.picker,
                &draft.labels,
                &mut draft.refusal,
            ) {
                self.dismissed = true;
            }
        });
        let valid = draft.changes(lang);
        let differs = valid.as_ref().is_ok_and(|v| !v.is_empty());
        let action = panel.finish(
            ui,
            preview,
            draft.version,
            &valid,
            self.can_apply && differs,
            |ui| {
                if let Err(error) = &valid {
                    if draft.variable.complete() && !draft.typed.trim().is_empty() {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            crate::language::messages::diagnostic(
                                ferritecad_ui::Language::from_ui(ui),
                                &draft.inputs.units.error(error),
                            )
                            .as_ref(),
                        );
                    }
                } else if !differs {
                    ui.small(tr!(
                        lang,
                        "This is the stored radius: there is nothing to apply."
                    ));
                }
                message(
                    ui,
                    draft.refusal.as_deref(),
                    (!self.dismissed).then_some(&self.outcome),
                );
            },
        );
        match action {
            Action::Apply => {
                self.dismissed = false;
                self.pending_apply = Some(draft.request(valid.expect("validated radius")));
            }
            Action::Cancel => self.dismiss(),
            Action::None => {}
        }
    }

    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        preview: &mut crate::sketch::Preview,
    ) {
        if self.radius.is_some() {
            self.draw_radius(ui, running, preview);
            return;
        }
        let Some(draft) = &mut self.draft else {
            return;
        };
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        draft.picker.begin_frame();
        let panel = Panel::fields(ui, tr!(lang, "Fillet selected edges"), running, |ui| {
            ui.label(crate::language::phrases::body_target(
                lang,
                &draft.body_label,
            ));
            if crate::edge_selection::draw(
                ui,
                crate::edge_selection::Kind::Edge,
                &mut draft.typed.edges,
                &mut draft.picker,
                &mut draft.refusal,
                &draft.labels,
            ) {
                self.dismissed = true;
            }
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{} ({}):",
                    tr!(lang, "Radius"),
                    draft.inputs.length()
                ));
                if ui
                    .add(ferritecad_ui::number(
                        egui::TextEdit::singleline(&mut draft.typed.radius)
                            .id_salt("fillet-radius")
                            .desired_width(86.),
                    ))
                    .changed()
                {
                    draft.refusal = None;
                    self.dismissed = true;
                }
            });
            if draft.typed.variable.draw(
                ui,
                draft.inputs.length(),
                &mut draft.picker,
                &draft.labels,
                &mut draft.refusal,
            ) {
                self.dismissed = true;
            }
        });
        let valid = draft.fillet(&draft.typed, lang);
        let action = panel.finish(
            ui,
            preview,
            draft.version,
            &valid,
            self.can_add && valid.is_ok(),
            |ui| {
                if !draft.typed.radius.trim().is_empty()
                    && draft.typed.variable.complete()
                    && let Err(error) = &valid
                {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        crate::language::messages::diagnostic(
                            ferritecad_ui::Language::from_ui(ui),
                            &draft.inputs.units.error(error),
                        )
                        .as_ref(),
                    );
                }
                message(
                    ui,
                    draft.refusal.as_deref(),
                    (!self.dismissed).then_some(&self.outcome),
                );
            },
        );
        match action {
            Action::Apply => {
                self.dismissed = false;
                self.pending_add = Some(EditRequest {
                    source: draft.source.clone(),
                    expected: draft.version,
                    changes: valid.expect("validated draft"),
                    destination: PathBuf::new(),
                });
            }
            Action::Cancel => self.dismiss(),
            Action::None => {}
        }
    }
}

#[cfg(test)]
#[path = "../../ferritecad-fixtures/tests/support/fillet_model.rs"]
mod model;

#[cfg(test)]
#[allow(clippy::panic)]
pub(crate) mod tests {
    mod variable_radius;
    use crate::feature_facts::EdgeFillet;
    pub(crate) mod add_session;
    pub(crate) mod session_apply;
    use super::*;
    use ferritecad_document::{
        Body, DatumPlane, Dependency, DependencyRole, Document, EndCondition, Expression, Extrude,
        ObjectPayload, Point2, Sketch, SketchCurve, SketchGeometry, SolidOperation,
    };
    use ferritecad_types::{StableEntityId, Transform};

    /// The asymmetric, translated plate of the probe, drawn clockwise from a
    /// corner other than the first.
    const PLATE: [[f64; 2]; 4] = [[33., 15.5], [33., 3.25], [-4.5, 3.25], [-4.5, 15.5]];

    pub(crate) fn run(
        ctx: &egui::Context,
        e: &mut Editor,
        events: Vec<egui::Event>,
        running: bool,
    ) -> egui::FullOutput {
        let mut o = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(988., 768.),
                )),
                events,
                ..Default::default()
            },
            |ui| e.draw(ui, running, &mut Default::default()),
        );
        o.textures_delta.clear();
        o
    }
    pub(crate) fn frame(ctx: &egui::Context, e: &mut Editor, running: bool) -> egui::FullOutput {
        run(ctx, e, Vec::new(), running)
    }
    fn press(ctx: &egui::Context, e: &mut Editor, at: egui::Pos2, running: bool) {
        run(ctx, e, vec![egui::Event::PointerMoved(at)], running);
        for pressed in [true, false] {
            run(
                ctx,
                e,
                vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }],
                running,
            );
        }
    }
    pub(crate) fn find(out: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with(label) => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
    }
    fn click_while(ctx: &egui::Context, e: &mut Editor, label: &str, running: bool) {
        let out = frame(ctx, e, running);
        let at = find(&out, label).unwrap_or_else(|| panic!("not painted: {label}"));
        press(ctx, e, at, running);
    }
    pub(crate) fn click(ctx: &egui::Context, e: &mut Editor, label: &str) {
        click_while(ctx, e, label, false);
    }
    pub(crate) fn painted(out: &egui::FullOutput, label: &str) -> bool {
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains(label)))
    }
    pub(crate) fn radius(ctx: &egui::Context, e: &mut Editor, value: &str) {
        enter(ctx, e, "Radius (mm):", value);
    }
    fn enter(ctx: &egui::Context, e: &mut Editor, field: &str, value: &str) {
        let out = frame(ctx, e, false);
        let label = find(&out, field).unwrap_or_else(|| panic!("label {field}"));
        press(ctx, e, egui::pos2(label.x + 90., label.y), false);
        run(
            ctx,
            e,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                },
                egui::Event::Key {
                    key: egui::Key::Backspace,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                },
                egui::Event::Text(value.into()),
            ],
            false,
        );
    }

    /// The plate written straight into a document: no kernel is needed to
    /// discover it, and the native gate below rebuilds exactly this.
    pub(crate) fn plate() -> (tempfile::TempDir, PathBuf, ExtrudeEditSource) {
        let root = tempfile::tempdir().expect("dir");
        let path = root.path().join("плита.fcad");
        let mut d = Document::create(&path).expect("document");
        let [plane, profile, extrude, body] = std::array::from_fn(|_| ObjectId::new());
        let segments: Vec<StableEntityId> = (0..4).map(|_| StableEntityId::new()).collect();
        d.write(|w| {
            w.put_object(
                plane,
                None,
                0,
                Some("XY"),
                &ObjectPayload::DatumPlane(DatumPlane::Fixed {
                    placement: Transform::IDENTITY,
                }),
            )?;
            let curves = (0..4)
                .map(|i| {
                    Ok(SketchCurve {
                        projection: None,
                        id: segments[i],
                        construction: false,
                        geometry: SketchGeometry::Line {
                            start: Point2::new(PLATE[i][0], PLATE[i][1])?,
                            end: Point2::new(PLATE[(i + 1) % 4][0], PLATE[(i + 1) % 4][1])?,
                        },
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            w.put_object(
                profile,
                None,
                1,
                Some("Profile"),
                &ObjectPayload::Sketch(Sketch {
                    plane,
                    curves,
                    constraints: Vec::new(),
                }),
            )?;
            w.put_object(
                extrude,
                None,
                2,
                Some("Extrude1"),
                &ObjectPayload::Extrude(Extrude {
                    regions: Vec::new(),
                    profile,
                    end_condition: EndCondition::Blind {
                        distance: Expression::constant(6.75)?,
                    },
                    reversed: false,
                    operation: SolidOperation::NewBody,
                    previous: None,
                }),
            )?;
            w.put_object(
                body,
                None,
                3,
                Some("Plate"),
                &ObjectPayload::Body(Body {
                    material: None,
                    tip_feature: Some(extrude),
                    rollback: None,
                }),
            )?;
            for (dependent, dependency, role) in [
                (profile, plane, DependencyRole::Plane),
                (extrude, profile, DependencyRole::Profile),
                (body, extrude, DependencyRole::BodyTip),
            ] {
                w.add_dependency(Dependency {
                    dependent,
                    dependency,
                    role,
                })?;
            }

            Ok(())
        })
        .expect("plate");
        let source = crate::sketch_facts::Source::read(&d).expect("snapshot");
        d.close().expect("close");
        (root, path, source)
    }

    fn begin_by(e: &mut Editor, path: &Path, source: &ExtrudeEditSource, id: ObjectId) {
        let feature = crate::commands::press_edit(source, id, ferritecad_ui::ModelEdit::Fillet);
        assert!(e.begin_radius(path, source, feature));
    }

    type Rows = Vec<Vec<rusqlite::types::Value>>;
    pub(crate) fn tables(path: &Path) -> std::collections::BTreeMap<String, (Vec<String>, Rows)> {
        let c =
            rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .expect("SQL");
        let names: Vec<String> = c
            .prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name")
            .expect("names")
            .query_map([], |r| r.get(0))
            .expect("names")
            .collect::<rusqlite::Result<_>>()
            .expect("names");
        names
            .into_iter()
            .map(|name| {
                let quoted = format!("\"{}\"", name.replace('"', "\"\""));
                let mut stmt = c
                    .prepare(&format!("SELECT rowid,* FROM {quoted} ORDER BY rowid"))
                    .or_else(|_| c.prepare(&format!("SELECT * FROM {quoted} ORDER BY 1,2")))
                    .expect("table");
                let n = stmt.column_count();
                let columns: Vec<String> = (0..n)
                    .map(|i| stmt.column_name(i).expect("column").to_owned())
                    .collect();
                let rows = stmt
                    .query_map([], |r| (0..n).map(|i| r.get(i)).collect())
                    .expect("rows")
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .expect("rows");
                (name, (columns, rows))
            })
            .collect()
    }

    /// §28F: [`plate`], dimensioned by the shipped preparation and writer
    /// with no kernel: H/V on every Line, the first Line's start fixed at
    /// (36.5, 17.75), 41 mm wide and 14.25 mm deep. Its stored corner
    /// (33, 3.25) solves to (36.5, 3.5); the stored sides allow r ≤ 6.125
    /// mm there and the solved ones r ≤ 7.125 mm.
    pub(crate) fn dimensioned() -> (tempfile::TempDir, PathBuf, ExtrudeEditSource) {
        use ferritecad_document::{
            AddLineConstraint, AddSketchConstraint, LineConstraintKind, LineEndpoint, LineLengthMm,
            SketchConstraintEdits, SketchCoordinateMm,
        };
        let (root, path, _) = plate();
        let mut d = Document::open(&path).expect("writable");
        let (sketch, lines) = d
            .objects()
            .expect("objects")
            .into_iter()
            .find_map(|o| match o.payload {
                ObjectPayload::Sketch(s) => {
                    Some((o.id, s.curves.iter().map(|c| c.id).collect::<Vec<_>>()))
                }
                _ => None,
            })
            .expect("the Sketch");
        let line = |curve, kind| AddSketchConstraint::Line(AddLineConstraint::Line { curve, kind });
        let mut add: Vec<_> = (0..4)
            .map(|i| {
                line(
                    lines[i],
                    if i % 2 == 0 {
                        LineConstraintKind::Vertical
                    } else {
                        LineConstraintKind::Horizontal
                    },
                )
            })
            .collect();
        add.push(line(
            lines[0],
            LineConstraintKind::Fixed {
                at: LineEndpoint::Start,
                x: SketchCoordinateMm::new(36.5).expect("x"),
                y: SketchCoordinateMm::new(17.75).expect("y"),
            },
        ));
        add.push(line(
            lines[1],
            LineConstraintKind::Distance(LineLengthMm::new(41.).expect("width")),
        ));
        add.push(line(
            lines[0],
            LineConstraintKind::Distance(LineLengthMm::new(14.25).expect("depth")),
        ));
        let edits = SketchConstraintEdits {
            remove: Vec::new(),
            add,
        };
        let prepared =
            ferritecad_fixtures::constraint_changes(&d, sketch, &edits).expect("prepared");
        d.write_changes(&prepared).expect("written");
        let source = crate::sketch_facts::Source::read(&d).expect("snapshot");
        d.close().expect("close");
        (root, path, source)
    }

    /// §28B: the plate of [`plate`], with a §28A Fillet on its (33, 3.25)
    /// corner written by the shipped preparation and writer, and no kernel.
    /// A radius edit mints nothing: the saved model and the command line's
    /// are the same cells but for the stamp, and the exports the same bytes.
    pub(crate) fn same_radius_publication(path: &Path, ui: &Path, peer: &Path) {
        let (ui, peer) = (ui.to_path_buf(), peer.to_path_buf());
        let (left, right) = (tables(&ui), tables(&peer));
        let original = tables(path);
        assert_eq!(
            left.keys().collect::<Vec<_>>(),
            right.keys().collect::<Vec<_>>()
        );
        for (table, (columns, rows)) in &left {
            let (their_columns, theirs) = &right[table];
            assert_eq!(columns, their_columns);
            assert_eq!(rows.len(), theirs.len(), "{table} rows");
            assert_eq!(
                rows.len(),
                original[table].1.len(),
                "{table} rows vs source"
            );
            for (l, r) in rows.iter().zip(theirs) {
                for (i, column) in columns.iter().enumerate() {
                    if table == "meta" && column == "modified_at" {
                        continue;
                    }
                    assert_eq!(l[i], r[i], "{table}.{column} differs");
                }
            }
        }
        for format in ["stl", "fbx"] {
            let mut exports = Vec::new();
            for model in [&ui, &peer] {
                let output = model.with_extension(format);
                let result = std::process::Command::new(crate::creates::tests::ferritecad())
                    .arg(format!("export-{format}"))
                    .arg(model)
                    .arg("-o")
                    .arg(&output)
                    .arg("--json")
                    .output()
                    .expect("export");
                assert!(result.status.success(), "{result:?}");
                exports.push(std::fs::read(output).expect("export bytes"));
            }
            assert_eq!(exports[0], exports[1], "worker/CLI {format} bytes");
        }
    }

    pub(crate) fn rounded(radius: f64) -> (tempfile::TempDir, PathBuf, ExtrudeEditSource) {
        let (root, path, source) = plate();
        let target = crate::feature_tests::fixture_target(&source);
        let corner = target
            .corners
            .iter()
            .find(|c| c.corner_mm == [33., 3.25])
            .expect("that corner");
        let mut d = Document::open(&path).expect("writable");
        let changes = target
            .addition(
                (EdgeFillet {
                    edges: vec![corner.reference],
                    radius_mm: radius,
                })
                .feature()
                .expect("number"),
                "Fillet",
            )
            .expect("changes");
        d.write_changes(&changes).expect("written");
        let source = crate::sketch_facts::Source::read(&d).expect("snapshot");
        d.close().expect("close");
        (root, path, source)
    }

    /// The same widget request through the app's worker and through the
    /// shipped CLI publishes one document: every SQL cell equal with no
    /// identifier mapped (nothing is minted), except each copy's own stamp,
    /// and byte-identical STL and FBX.
    #[test]
    fn native_fillet_radius_widgets_worker_and_cli_publish_the_same_part() {
        if !ferritecad_occt::is_available() {
            ferritecad_fixtures::native_dependencies(&[(false, "OCCT")]);
            return;
        }
        let (root, path, source) = rounded(2.375);
        let before = std::fs::read(&path).expect("source");
        let mut e = Editor::default();
        begin_by(
            &mut e,
            &path,
            &source,
            session_apply::selected(&source, 0).feature,
        );
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, &mut e, false);
        }
        enter(&ctx, &mut e, "New radius (mm):", "1.1875");
        e.set_session(true, true);
        click(&ctx, &mut e, "Apply");
        let mut request = e.take_apply_request().expect("widget request");
        let radius = request.changes[0]
            .expression()
            .expect("numeric form contains an expression change")
            .value();
        let feature = request.changes[0].object();

        let ui = root.path().join("worker.fcad");
        request.destination = ui.clone();
        assert!(crate::tests::apply::apply_and_save(request));
        assert!(e.active(), "the form waits for the new picture");
        let input = root.path().join("request.json");
        std::fs::write(
            &input,
            format!(r#"{{"request_version":1,"changes":[{{"kind":"set_expression","object":"{feature}","slot":{{"kind":"fillet_radius"}},"value":{radius},"unit":"mm"}}]}}"#),
        )
        .expect("input");
        let peer = root.path().join("peer.fcad");
        let out = std::process::Command::new(crate::creates::tests::ferritecad())
            .arg("edit")
            .arg(&path)
            .arg("--expect-version")
            .arg(source.version.content.to_string())
            .arg("--request")
            .arg(&input)
            .arg("-o")
            .arg(&peer)
            .arg("--json")
            .output()
            .expect("peer");
        assert!(out.status.success(), "{out:?}");

        same_radius_publication(&path, &ui, &peer);
        assert_eq!(std::fs::read(&path).expect("source"), before);
    }

    /// §28H: [`rounded`] with a second Fillet at (33, 15.5), across the 12.25
    /// mm side, written by the shipped preparation and writer.
    pub(crate) fn rounded_twice(
        r1: f64,
        r2: f64,
    ) -> (tempfile::TempDir, PathBuf, ExtrudeEditSource) {
        let (root, path, source) = rounded(r1);
        let target = crate::feature_tests::fixture_target(&source);
        let corner = *target
            .corners
            .iter()
            .find(|c| c.corner_mm == [33., 15.5])
            .expect("that corner");
        let mut d = Document::open(&path).expect("writable");
        let changes = target
            .addition(
                (EdgeFillet {
                    edges: vec![corner.reference],
                    radius_mm: r2,
                })
                .feature()
                .expect("number"),
                "Fillet",
            )
            .expect("changes");
        d.write_changes(&changes).expect("written");
        let source = crate::sketch_facts::Source::read(&d).expect("snapshot");
        d.close().expect("close");
        (root, path, source)
    }

    /// §28H: the same second-Fillet radius edit through the app's worker and
    /// through the shipped CLI publishes one document; nothing is minted.
    #[test]
    fn native_sequential_radius_worker_and_cli_publish_the_same_part() {
        if !ferritecad_occt::is_available() {
            ferritecad_fixtures::native_dependencies(&[(false, "OCCT")]);
            return;
        }
        let (root, path, source) = rounded_twice(2.375, 3.0625);
        let before = std::fs::read(&path).expect("source");
        let feature = session_apply::selected(&source, 0).feature;
        let mut e = Editor::default();
        begin_by(&mut e, &path, &source, feature);
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, &mut e, false);
        }
        enter(&ctx, &mut e, "New radius (mm):", "4.8125");
        e.set_session(true, true);
        click(&ctx, &mut e, "Apply");
        let mut request = e.take_apply_request().expect("widget request");
        assert_eq!(request.changes[0].object(), feature);
        let ui = root.path().join("worker.fcad");
        request.destination = ui.clone();
        assert!(crate::tests::apply::apply_and_save(request));
        assert!(e.active(), "the form waits for the new picture");
        let input = root.path().join("request.json");
        std::fs::write(&input, format!(r#"{{"request_version":1,"changes":[{{"kind":"set_expression","object":"{feature}","slot":{{"kind":"fillet_radius"}},"value":4.8125,"unit":"mm"}}]}}"#)).expect("input");
        let peer = root.path().join("peer.fcad");
        let out = std::process::Command::new(crate::creates::tests::ferritecad())
            .arg("edit")
            .arg(&path)
            .arg("--expect-version")
            .arg(source.version.content.to_string())
            .arg("--request")
            .arg(&input)
            .arg("-o")
            .arg(&peer)
            .arg("--json")
            .output()
            .expect("peer");
        assert!(out.status.success(), "{out:?}");
        same_radius_publication(&path, &ui, &peer);
        assert_eq!(std::fs::read(&path).expect("source"), before);
    }

    /// §28L: [`rounded`]'s plate with a Fillet at each stored corner of
    /// `spec`, in order, written by the shipped preparation and writer.
    pub(crate) fn rounded_n(
        spec: &[([f64; 2], f64)],
    ) -> (tempfile::TempDir, PathBuf, ExtrudeEditSource) {
        let (root, path, mut source) = plate();
        for (at, r) in spec {
            let target = crate::feature_tests::fixture_target(&source);
            let corner = *target
                .corners
                .iter()
                .find(|c| c.corner_mm == *at)
                .expect("a candidate corner");
            let mut d = Document::open(&path).expect("writable");
            let changes = target
                .addition(
                    (EdgeFillet {
                        edges: vec![corner.reference],
                        radius_mm: *r,
                    })
                    .feature()
                    .expect("number"),
                    "Fillet",
                )
                .expect("changes");
            d.write_changes(&changes).expect("written");
            source = crate::sketch_facts::Source::read(&d).expect("snapshot");
            d.close().expect("close");
        }
        (root, path, source)
    }
}
