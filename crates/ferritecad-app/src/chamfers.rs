// SPDX-License-Identifier: MIT
//! Draft fields over stored geometry; the shared transaction judges Apply.
#[cfg(test)]
use crate::feature_facts::EdgeChamfer;
use crate::feature_facts::{EdgeChoice as ChamferChoice, PickedEdge};
use crate::operation::{Action, Panel, message};
use crate::sketch_facts::Source as ExtrudeEditSource;
use ferritecad_document::{DocumentVersion, ExpressionSlotValue};
use ferritecad_jobs::EditRequest;
#[cfg(test)]
use ferritecad_types::CadError;
use ferritecad_types::{ObjectId, Result};
use std::path::{Path, PathBuf};

/// Selected viewport meanings and the typed amount, before transaction validation.
#[derive(Debug, Clone, Default, PartialEq)]
struct Typed {
    edges: Vec<PickedEdge>,
    distance: String,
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
    choice: ChamferChoice,
    typed: Typed,
    refusal: Option<String>,
}

impl Draft {
    fn chamfer(
        &self,
        typed: &Typed,
        lang: ferritecad_ui::Language,
    ) -> Result<Vec<ferritecad_document::EditChange>> {
        let distance_mm = self
            .inputs
            .value(&typed.distance, self.inputs.length(), None)?;
        let feature = ferritecad_document::FeatureAddition::Chamfer {
            edges: typed.edges.iter().map(|edge| edge.reference).collect(),
            distance_mm,
        };
        let name = crate::language::phrases::object_prefix(lang, "Chamfer");
        self.choice
            .target
            .as_ref()
            .expect("form has target")
            .addition_for(self.new_feature, feature, name)
    }
}

/// A new distance for the saved Chamfer, as typed. The edge is the saved one
/// and is shown, never chosen: this form cannot retarget the Chamfer.
#[derive(Debug, Clone)]
struct DistanceDraft {
    body: ObjectId,
    label: String,
    source: PathBuf,
    version: DocumentVersion,
    inputs: crate::quantity::Inputs,
    choice: ExpressionSlotValue,
    typed: String,
    refusal: Option<String>,
}

impl DistanceDraft {
    fn changes(&self) -> Result<Vec<ferritecad_document::EditChange>> {
        let old = &self.choice.expression;
        let value = self
            .inputs
            .value(&self.typed, self.inputs.length(), Some(old))?;
        if &value == old {
            return Ok(vec![]);
        }
        if self.choice.refusal.is_none() {
            self.choice.validate(value.value())?;
        }
        Ok(vec![crate::quantity::change(
            self.choice.object,
            self.choice.slot,
            old,
            value,
        )])
    }
}

#[derive(Debug, Default)]
pub(crate) struct Editor {
    draft: Option<Draft>,
    distance: Option<DistanceDraft>,
    /// §30H: the distance the user asked to apply to the open document.
    pending_apply: Option<EditRequest>,
    /// §30K: the new Chamfer the Add form asked to add to the open document.
    pending_add: Option<EditRequest>,
    /// Whether the window's `can_add_chamfer` allows the Add form's own Add now.
    can_add: bool,
    can_begin_distance: bool,
    can_apply: bool,
    outcome: crate::sessions::Outcome<String>,
    dismissed: bool,
}

impl Editor {
    pub(crate) fn size(&mut self) -> Option<crate::size_handles::Field<'_>> {
        use crate::size_handles::{Anchor, Field};
        let (anchor, text, unit, refusal, saved) = if let Some(d) = &mut self.draft {
            let edge = d.picker.edge(d.typed.edges.last()?.reference.meaning)?;
            (
                Anchor::Edge(edge),
                &mut d.typed.distance,
                d.inputs.length(),
                &mut d.refusal,
                None,
            )
        } else {
            let d = self.distance.as_mut()?;
            (
                Anchor::Body(d.body, 1.),
                &mut d.typed,
                d.inputs.length(),
                &mut d.refusal,
                Some(&d.choice.expression),
            )
        };
        Some(Field {
            label: crate::language::text!("Distance"),
            anchor,
            text,
            unit,
            saved,
            refusal: Some(refusal),
        })
    }

    pub(crate) fn picker(&mut self) -> Option<&mut crate::edge_selection::Picker> {
        self.draft.as_mut().map(|d| &mut d.picker)
    }

    pub(crate) fn active(&self) -> bool {
        self.draft.is_some() || self.distance.is_some()
    }
    pub(crate) fn dismiss(&mut self) {
        let availability = self.session();
        let add = self.can_add;
        *self = Self::default();
        self.set_session(availability.0, availability.1);
        self.can_add = add;
    }
    pub(crate) fn editing_distance(&self) -> bool {
        self.distance.is_some() && self.draft.is_none()
    }
    /// §30K: the Add form is open (not the distance edit of a saved Chamfer).
    pub(crate) fn adding(&self) -> bool {
        self.draft.is_some() && self.distance.is_none()
    }
    /// What the window's `can_add_chamfer` says, each frame.
    pub(crate) fn set_add(&mut self, can_add: bool) {
        self.can_add = can_add;
    }
    pub(crate) fn add_session(&self) -> bool {
        self.can_add
    }
    /// §30K: the new Chamfer the user asked to add to the open document.
    pub(crate) fn take_add_request(&mut self) -> Option<EditRequest> {
        self.pending_add.take()
    }
    pub(crate) fn set_session(&mut self, can_begin: bool, can_apply: bool) {
        self.can_begin_distance = can_begin;
        self.can_apply = can_apply;
    }
    pub(crate) fn session(&self) -> (bool, bool) {
        (self.can_begin_distance, self.can_apply)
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

    /// Begin changing the distance of the saved Chamfer. The form opens on the
    /// stored distance.
    pub(crate) fn begin_distance(
        &mut self,
        path: &Path,
        source: &ExtrudeEditSource,
        feature: ObjectId,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        let Some(choice) = source.expression_slot(
            feature,
            ferritecad_document::ExpressionSlot::ChamferDistance,
        ) else {
            return false;
        };
        let typed = crate::quantity::text(&choice.expression, source.sketch_units.length_unit());
        self.distance = Some(DistanceDraft {
            body: source.body_of(feature).unwrap_or(feature),
            label: source.object_name(feature).to_owned(),
            source: path.to_path_buf(),
            version: source.version,
            typed,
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
            .chamfer_bodies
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

    fn draw_distance(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        preview: &mut crate::sketch::Preview,
    ) {
        let Some(draft) = &mut self.distance else {
            return;
        };
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let panel = Panel::fields(ui, tr!(lang, "Edit Chamfer distance"), running, |ui| {
            ui.label(&draft.label);
            ui.small(format!(
                "{} {}",
                tr!(lang, "Saved value"),
                draft.inputs.units.length(draft.choice.expression.value())
            ));
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{} ({}):",
                    tr!(lang, "New distance"),
                    draft.inputs.length()
                ));
                if ui
                    .add(ferritecad_ui::number(
                        egui::TextEdit::singleline(&mut draft.typed)
                            .id_salt("chamfer-new-distance")
                            .desired_width(86.),
                    ))
                    .changed()
                {
                    draft.refusal = None;
                    self.dismissed = true;
                }
            });
        });
        let valid = draft.changes();
        let differs = valid.as_ref().is_ok_and(|v| !v.is_empty());
        let action = panel.finish(
            ui,
            preview,
            draft.version,
            &valid,
            self.can_apply && differs,
            |ui| {
                if let Err(error) = &valid {
                    if !draft.typed.trim().is_empty() {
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
                        "This is the stored distance: there is nothing to apply."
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
                self.pending_apply = Some(EditRequest {
                    source: draft.source.clone(),
                    expected: draft.version,
                    changes: valid.expect("validated distance"),
                    destination: PathBuf::new(),
                });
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
        if self.distance.is_some() {
            self.draw_distance(ui, running, preview);
            return;
        }
        let Some(draft) = &mut self.draft else {
            return;
        };
        let Some(_) = &draft.choice.target else {
            return;
        };
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        draft.picker.begin_frame();
        let panel = Panel::fields(ui, tr!(lang, "Chamfer selected edges"), running, |ui| {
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
                    tr!(lang, "Distance"),
                    draft.inputs.length()
                ));
                if ui
                    .add(ferritecad_ui::number(
                        egui::TextEdit::singleline(&mut draft.typed.distance)
                            .id_salt("chamfer-distance")
                            .desired_width(86.),
                    ))
                    .changed()
                {
                    draft.refusal = None;
                    self.dismissed = true;
                }
            });
        });
        let valid = draft.chamfer(&draft.typed, lang);
        let action = panel.finish(
            ui,
            preview,
            draft.version,
            &valid,
            self.can_add && valid.is_ok(),
            |ui| {
                if !draft.typed.distance.trim().is_empty()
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
#[allow(clippy::panic)]
pub(crate) mod tests {
    pub(crate) mod add_session;
    pub(crate) mod session_apply;
    use super::*;
    use ferritecad_document::Document;

    fn run(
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
    fn frame(ctx: &egui::Context, e: &mut Editor, running: bool) -> egui::FullOutput {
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
    fn find(out: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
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
    fn click(ctx: &egui::Context, e: &mut Editor, label: &str) {
        click_while(ctx, e, label, false);
    }
    fn painted(out: &egui::FullOutput, label: &str) -> bool {
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains(label)))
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
    fn distance(ctx: &egui::Context, e: &mut Editor, value: &str) {
        enter(ctx, e, "Distance (mm):", value);
    }
    fn new_distance(ctx: &egui::Context, e: &mut Editor, value: &str) {
        enter(ctx, e, "New distance (mm):", value);
    }
    /// [`crate::fillets::tests::plate`] with one Chamfer at its corner
    /// (33, 3.25), written by the shipped preparation and writer, no kernel.
    pub(crate) fn chamfered(distance_mm: f64) -> (tempfile::TempDir, PathBuf, ExtrudeEditSource) {
        let (root, path, source) = crate::fillets::tests::plate();
        let target = crate::feature_tests::fixture_target(&source);
        let corner = target
            .corners
            .iter()
            .find(|c| c.corner_mm == [33., 3.25])
            .expect("that corner");
        let mut d = Document::open(&path).expect("writable");
        let changes = target
            .addition(
                (EdgeChamfer {
                    edges: vec![corner.reference],
                    distance_mm,
                })
                .feature()
                .expect("number"),
                "Chamfer",
            )
            .expect("changes");
        d.write_changes(&changes).expect("written");
        let source = crate::sketch_facts::Source::read(&d).expect("snapshot");
        d.close().expect("close");
        (root, path, source)
    }
}
