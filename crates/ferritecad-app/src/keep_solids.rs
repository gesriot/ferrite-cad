// SPDX-License-Identifier: MIT
use crate::sketch_facts::Source;
use ferritecad_document::{
    EditChange, EntityKind, EntityReference, FeatureAddition, KeepSelection, ObjectPayload,
    ReferenceMeaning, Selection,
};
use ferritecad_jobs::EditRequest;
use ferritecad_types::ObjectId;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy)]
enum PickError {
    NoDocument,
    NoVersion,
    StaleScene,
    NoFace,
    AmbiguousFace,
}

impl PickError {
    fn text(self, lang: ferritecad_ui::Language) -> &'static str {
        use crate::language::tr;
        match self {
            Self::NoDocument => tr!(lang, "no open document"),
            Self::NoVersion => tr!(lang, "the scene has no document version"),
            Self::StaleScene => tr!(
                lang,
                "the scene is older than the document; wait for the current scene"
            ),
            Self::NoFace => tr!(lang, "select a named face in the viewport first"),
            Self::AmbiguousFace => tr!(
                lang,
                "this face has no single stored meaning; the piece cannot be selected individually through this witness. Choose another face or All"
            ),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Commands {
    choosing: bool,
    editing: Option<ObjectId>,
    selected: Option<Result<EntityReference, PickError>>,
    ready: bool,
    pending: Option<EditRequest>,
    refusal: Option<PickError>,
}

impl Commands {
    pub(crate) fn choose(&mut self) -> bool {
        self.choosing = true;
        self.refusal = None;
        true
    }

    pub(crate) fn begin(&mut self, object: ObjectId) -> bool {
        self.editing = Some(object);
        self.refusal = None;
        true
    }

    pub(crate) fn editing(&self) -> bool {
        self.choosing || self.editing.is_some()
    }

    pub(crate) fn update(
        &mut self,
        scene: &crate::LiveScene<crate::PreparedSnapshot>,
        sessions: &crate::sessions::Sessions,
        ready: bool,
    ) {
        self.ready = ready;
        self.selected = Some((|| {
            let current = sessions.export_source().ok_or(PickError::NoDocument)?;
            let shown = scene.edit_source.as_ref().ok_or(PickError::NoVersion)?;
            if shown.version != current.version() {
                return Err(PickError::StaleScene);
            }
            let ferritecad_scene::Selection::Face(face) = &scene.selection else {
                return Err(PickError::NoFace);
            };
            let [meaning] = face.meanings() else {
                return Err(PickError::AmbiguousFace);
            };
            Ok(EntityReference::new(ReferenceMeaning {
                producer: meaning.producer,
                kind: EntityKind::Face,
                digest: meaning.digest,
                selection: Selection::One,
            }))
        })());
    }

    pub(crate) fn take_request(&mut self) -> Option<EditRequest> {
        self.pending.take()
    }

    fn request(
        &mut self,
        path: &Path,
        source: &Source,
        target: Target,
        all: bool,
        lang: ferritecad_ui::Language,
    ) {
        let selection = if all {
            KeepSelection::All
        } else {
            match self.selected {
                Some(Ok(face)) => KeepSelection::ContainingFaces(vec![face]),
                Some(Err(reason)) => {
                    self.refusal = Some(reason);
                    return;
                }
                None => {
                    self.refusal = Some(PickError::NoFace);
                    return;
                }
            }
        };
        self.pending = Some(EditRequest {
            source: path.to_path_buf(),
            expected: source.version,
            changes: vec![match target {
                Target::Body(body) => EditChange::AddFeature {
                    object: ObjectId::new(),
                    body,
                    name: Some(crate::language::phrases::object_prefix(lang, "Keep solids").into()),
                    feature: FeatureAddition::KeepSolids { selection },
                },
                Target::Feature(object) => EditChange::SetKeepSelection { object, selection },
            }],
            destination: PathBuf::new(),
        });
        self.refusal = None;
    }

    fn buttons(&mut self, ui: &mut egui::Ui, path: &Path, source: &Source, target: Target) {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.add_enabled_ui(self.ready && source.refusal.is_none(), |ui| {
            ui.horizontal(|ui| {
                if ui.button(tr!(lang, "Keep selected piece")).clicked() {
                    self.request(path, source, target, false, lang);
                }
                if ui.button(tr!(lang, "All")).clicked() {
                    self.request(path, source, target, true, lang);
                }
            });
        });
    }

    pub(crate) fn draw(&mut self, ui: &mut egui::Ui, path: Option<&Path>, source: Option<&Source>) {
        let (Some(path), Some(source)) = (path, source) else {
            return;
        };
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        if let Some(id) = self.editing {
            ui.heading(tr!(lang, "Edit kept solids"));
            crate::references::inputs(ui, source, id);
            ui.label(source.object_name(id));
            self.buttons(ui, path, source, Target::Feature(id));
            if let Some(reason) = self.refusal {
                ui.colored_label(ui.visuals().error_fg_color, reason.text(lang));
            }
            if ui
                .add_enabled(self.ready, egui::Button::new(tr!(lang, "Cancel")))
                .clicked()
            {
                self.editing = None;
                self.refusal = None;
            }
            return;
        }
        if !self.choosing {
            return;
        }
        ui.heading(tr!(lang, "Keep solid pieces"));
        if ui
            .add_enabled(self.ready, egui::Button::new(tr!(lang, "Cancel")))
            .clicked()
        {
            self.choosing = false;
            self.refusal = None;
            return;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label(tr!(
                lang,
                "Select a face, then keep its containing solid. All restores the full set."
            ));
            ui.small(tr!(
                lang,
                "A piece without an unambiguous face witness cannot be selected individually."
            ));
            let kept: std::collections::HashSet<_> = source
                .objects
                .iter()
                .filter_map(|object| {
                    matches!(object.payload, ObjectPayload::KeepSolids(_)).then_some(object.id)
                })
                .collect();
            let mut notes = std::collections::HashMap::new();
            for row in &source.model_tree.rows {
                notes.entry(row.id.0).or_insert(row.note.as_str());
            }
            let rows = ferritecad_ui::ScrollRows::clipped(ui);
            let keep = rows.button_size(ui, tr!(lang, "Keep selected piece"));
            let all = rows.button_size(ui, tr!(lang, "All"));
            let gap = ui.spacing().item_spacing;
            let buttons = egui::vec2(keep.x + gap.x + all.x, keep.y.max(all.y));
            for object in &source.objects {
                let (target, label) = match &object.payload {
                    ObjectPayload::Body(body) => {
                        let Some(shown) = body.shown_feature() else {
                            continue;
                        };
                        if kept.contains(&shown) {
                            continue;
                        }
                        (Target::Body(object.id), tr!(lang, "Body"))
                    }
                    ObjectPayload::KeepSolids(_) => (
                        Target::Feature(object.id),
                        crate::language::phrases::object_prefix(lang, "Keep solids"),
                    ),
                    _ => continue,
                };
                let title = format!("{label} {}", source.object_name(object.id));
                let mut size = ferritecad_ui::ScrollRows::label_size(ui, title.as_str());
                let note = notes
                    .get(&object.id)
                    .copied()
                    .map(|note| crate::language::phrases::model_tree_note(lang, note));
                if let Some(note) = &note {
                    let small = ferritecad_ui::ScrollRows::label_size(
                        ui,
                        egui::RichText::new(note.as_ref()).small(),
                    );
                    size = egui::vec2(size.x.max(small.x), size.y + gap.y + small.y);
                }
                size = egui::vec2(size.x.max(buttons.x), size.y + gap.y + buttons.y);
                if !rows.group_row(ui, size) {
                    continue;
                }
                ui.push_id(object.id, |ui| {
                    ui.label(title);
                    if let Some(note) = &note {
                        ui.small(note.as_ref());
                    }
                    self.buttons(ui, path, source, target);
                });
            }
            if let Some(reason) = self.refusal {
                ui.colored_label(ui.visuals().error_fg_color, reason.text(lang));
            }
            ui.small(tr!(
                lang,
                "Changes remain unsaved until Save or Save As. Undo/Redo restores the selection."
            ));
        });
    }
}

#[derive(Clone, Copy)]
enum Target {
    Body(ObjectId),
    Feature(ObjectId),
}

#[cfg(test)]
#[allow(clippy::panic, reason = "widget witnesses fail at the missing control")]
mod tests {
    use super::*;

    #[test]
    fn rolled_back_body_offers_all_at_the_shown_result_despite_a_later_keep_feature() {
        let (_root, path, _) = crate::cuts::tests::session_apply::fixture(1);
        let mut doc = ferritecad_document::Document::open(&path).expect("document");
        let body = ferritecad_fixtures::feature_changes::body(&doc).expect("Body");
        let (base, _, _) =
            ferritecad_fixtures::feature_changes::base_profile(&doc, body).expect("base");
        let tip = ObjectId::new();
        doc.write_changes(&[
            EditChange::AddFeature {
                object: tip,
                body,
                name: Some("Keep solids".into()),
                feature: FeatureAddition::KeepSolids {
                    selection: KeepSelection::All,
                },
            },
            EditChange::SetRollback {
                object: body,
                feature: Some(base),
            },
        ])
        .expect("marked Body ending in KeepSolids");
        let source = Source::read(&doc).expect("facts");
        let ctx = egui::Context::default();
        let mut commands = Commands {
            ready: true,
            ..Default::default()
        };
        assert!(commands.choose());
        let mut draw = |events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| commands.draw(ui, Some(&path), Some(&source)),
            );
            output.textures_delta.clear();
            output
        };
        let label = |output: &egui::FullOutput, text: &str| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => {
                        Some(egui::Rect::from_min_size(t.pos, t.galley.size()).center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing widget {text}"))
        };
        let click = |at| {
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                },
            ]
        };
        label(&draw(vec![]), "Keep solid pieces");
        let mut output = draw(vec![]);
        for _ in 0..4 {
            output = draw(vec![]);
        }
        label(&output, &format!("Body {}", source.object_name(body)));
        draw(click(label(&output, "All")));
        let request = commands.take_request().expect("All for the Body");
        let inserted = request.changes[0].object();
        assert!(matches!(&request.changes[..], [EditChange::AddFeature {
            body: target, feature: FeatureAddition::KeepSolids { selection: KeepSelection::All }, ..
        }] if *target == body));
        doc.write_changes(&request.changes).expect("insert All");
        assert_eq!(
            doc.object(inserted)
                .expect("read")
                .expect("inserted")
                .payload
                .previous_feature(),
            Some(base)
        );
        let ObjectPayload::Body(saved) = doc.object(body).expect("read").expect("Body").payload
        else {
            unreachable!("Body")
        };
        assert_eq!(saved.rollback, Some(inserted));
        assert_eq!(saved.tip_feature, Some(tip));
    }
}
