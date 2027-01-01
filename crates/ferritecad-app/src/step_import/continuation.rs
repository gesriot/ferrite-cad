// SPDX-License-Identifier: MIT
//! Continue a command only on the part and face the user picked.
use super::{Editor, Form, Operation, Reading};
use crate::{edge_selection::Kind, sketch, sketch_facts::Source};
use ferritecad_document::{CopySource, DocumentVersion, EditChange};
use ferritecad_scene::{SceneItem, Selection};
use ferritecad_types::{ObjectId, OccurrenceId};
use ferritecad_ui::ModelEdit;
use ferritecad_viewport::{Camera, EdgePickId, VertexPickId};

#[derive(Debug, Clone, Copy)]
pub(crate) enum Next {
    Sketch,
    Hole,
    Profile(crate::sweeps::Kind),
    Faces(ModelEdit),
    Repeat(ModelEdit),
    Fillet,
    Chamfer,
    Move,
    Copy,
    Split,
    Combine,
    Cut,
}

fn request() -> egui::Id {
    egui::Id::new("STEP part command")
}

impl Next {
    pub(crate) fn choose(self, ui: &egui::Ui, label: &'static str) {
        ui.ctx()
            .data_mut(|d| d.insert_temp(request(), Some((self, label))));
        ui.close_kind(egui::UiKind::Menu);
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Picked {
    version: DocumentVersion,
    import: ObjectId,
    occurrence: OccurrenceId,
    camera: Camera,
    pixel: [u32; 2],
    scale: f32,
}

impl Editor {
    pub(crate) fn clear_pick(&mut self) {
        self.picked = None;
    }

    pub(crate) fn pick(
        &mut self,
        source: &Source,
        occurrence: Option<OccurrenceId>,
        camera: Camera,
        pixel: [u32; 2],
        scale: f32,
    ) {
        self.tree.pick(source, occurrence);
        self.picked = self.tree.available().map(|(import, occurrence)| Picked {
            version: source.version,
            import,
            occurrence,
            camera,
            pixel,
            scale,
        });
    }

    pub(crate) fn offer(
        &mut self,
        ctx: &egui::Context,
        source: Option<&Source>,
    ) -> Result<(), String> {
        let Some((next, label)) = ctx.data_mut(|d| {
            d.remove_temp::<Option<(Next, &'static str)>>(request())
                .flatten()
        }) else {
            return Ok(());
        };
        let lang = ferritecad_ui::Language::of(ctx);
        let picked = self
            .picked
            .filter(|p| Some(p.version) == source.map(|s| s.version))
            .ok_or_else(|| {
                crate::language::tr!(lang, "Click a face on an unconverted STEP part first.")
            })?;
        let change = ferritecad_jobs::part_body(picked.import, picked.occurrence);
        let EditChange::AddBody { object: body, .. } = change else {
            unreachable!()
        };
        let mut form = Form::new(Operation::One, Some(picked.version));
        let mut reading = Reading::default();
        reading.batch.changes.push(change);
        form.reading = Some(reading);
        form.resume = Some(Resume::Part {
            next,
            label,
            picked,
            body,
        });
        self.form = Some(Box::new(form));
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Resume {
    Part {
        next: Next,
        label: &'static str,
        picked: Picked,
        body: ObjectId,
    },
    Drawing {
        next: Next,
        body: ObjectId,
        sketch: ObjectId,
    },
}

impl Resume {
    pub(crate) fn pending(editor: &sketch::Editor) -> Option<Self> {
        editor
            .step
            .form
            .as_ref()
            .and_then(|f| f.resume)
            .or(editor.viewport.resume)
    }

    pub(crate) fn open(
        self,
        renderer: &mut crate::Renderer,
        scene: &mut crate::LiveScene<crate::PreparedSnapshot>,
        editor: &mut sketch::Editor,
        lang: ferritecad_ui::Language,
    ) -> Result<(), String> {
        use crate::language::tr;
        let source = scene
            .edit_source
            .as_ref()
            .ok_or_else(|| tr!(lang, "Open the converted part first."))?;
        let path = scene
            .document
            .as_deref()
            .ok_or_else(|| tr!(lang, "Open the converted document first."))?;
        let opened = match self {
            Self::Drawing { next, body, sketch } => {
                let object = source
                    .objects
                    .iter()
                    .find(|o| o.id == sketch)
                    .ok_or_else(|| tr!(lang, "Finish the face sketch first."))?;
                match next {
                    Next::Hole => {
                        crate::holes::available(source, object, lang)?;
                        editor.holes.begin_on(path, source, sketch, body, lang)
                    }
                    Next::Profile(kind) => {
                        crate::sweeps::available(source, object, lang)?;
                        editor
                            .sweeps
                            .begin_with(path, source, &scene.sketches, sketch, kind, lang)
                    }
                    _ => unreachable!(),
                }
            }
            Self::Part {
                next, picked, body, ..
            } => {
                // Pick IDs belong to one picture only. Recast the original ray
                // and require the new, unique body before using any names.
                let [x, y] = picked.pixel;
                let (hit, _) = renderer
                    .placed_hit(
                        &scene.prepared,
                        &picked.camera,
                        &scene.visibility,
                        x,
                        y,
                        picked.scale,
                    )
                    .map_err(|e| e.to_string())?;
                let snapshot = scene.prepared.snapshot();
                let missing = tr!(
                    lang,
                    "Could not identify the same face. Select a face on the new body."
                );
                let index = snapshot.definition(hit.definition()).ok_or(missing)?;
                if !matches!(scene.catalogue.get(index).map(|c|&c.item),Some(SceneItem::Body(id)) if *id == body)
                {
                    return Err(missing.into());
                }
                scene.selection = Selection::at(
                    hit.definition(),
                    hit.face(),
                    EdgePickId::NOTHING,
                    VertexPickId::NOTHING,
                    snapshot,
                    &scene.faces,
                    &scene.edges,
                    &scene.vertices,
                );
                let Selection::Face(face) = &scene.selection else {
                    return Err(missing.into());
                };
                match next {
                    Next::Sketch | Next::Hole | Next::Profile(_) => {
                        let name = Kind::Face.unique(face.meanings(), lang)?;
                        let frame = face
                            .sketch_plane()
                            .ok_or_else(|| tr!(lang, "Select a planar face for a sketch."))?;
                        let opened = editor.viewport.begin_face(
                            path,
                            source,
                            name.feature,
                            Kind::Face.reference(name).reference,
                            frame,
                            lang,
                        );
                        if opened && !matches!(next, Next::Sketch) {
                            editor.viewport.after_face(next, body);
                        }
                        opened
                    }
                    Next::Faces(edit) => {
                        let name = Kind::Face.unique(face.meanings(), lang)?;
                        editor.shells.begin_selected(
                            path,
                            source,
                            body,
                            Some(Kind::Face.reference(name)),
                            edit,
                        )
                    }
                    Next::Fillet | Next::Chamfer => {
                        let edge = match crate::selection_at(
                            hit,
                            snapshot,
                            &scene.faces,
                            &scene.edges,
                            &scene.vertices,
                        ) {
                            Selection::Edge(edge) => Some(
                                Kind::Edge.reference(Kind::Edge.unique(edge.meanings(), lang)?),
                            ),
                            _ => None,
                        };
                        if matches!(next, Next::Fillet) {
                            editor.fillets.begin_selected(path, source, body, edge)
                        } else {
                            editor.chamfers.begin_selected(path, source, body, edge)
                        }
                    }
                    Next::Move => editor.placement.begin(path, source, body, None, lang),
                    Next::Copy => editor.placement.begin(
                        path,
                        source,
                        body,
                        Some(CopySource::Body(body)),
                        lang,
                    ),
                    Next::Split => editor.split.begin(path, source, body, lang),
                    Next::Combine => editor.combine.begin(path, source, Some(body), lang),
                    Next::Cut => editor.cuts.begin(path, source, body),
                    Next::Repeat(edit) => editor.patterns.begin(path, source, body, edit),
                }
            }
        };
        opened
            .then_some(())
            .ok_or_else(|| "Cannot start this command on the converted part.".into())
    }
}
