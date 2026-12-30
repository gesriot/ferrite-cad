// SPDX-License-Identifier: MIT
//! Resolve a modelling command once, against the scene that owns this frame.
#[cfg(test)]
pub(crate) mod tests;

use super::Availability;
use crate::{
    edge_selection::Kind,
    sketch::Editor,
    sketch_facts::{SketchStart, Source},
    workspace::Scene,
};
use ferritecad_document::ObjectPayload;
use ferritecad_kernel::SketchPlane;
use ferritecad_scene::{CatalogueEntry, EntityMeaning, SceneItem, Selection};
use ferritecad_types::ObjectId;
use ferritecad_ui::{ModelEdit, ModelKey, ModelNavigation};
use ferritecad_viewport::RenderSnapshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    NewSketch,
    Plane,
    Sketch,
    Loft,
    Sweep,
    Extrude,
    Revolve,
    Helix,
    Hole,
    Fillet,
    Chamfer,
    Shell,
    Draft,
    DeleteFaces,
    MoveFaces,
    Cut,
    Combine,
    Move,
    Copy,
    Split,
    Pattern,
    Mirror,
    Parameters,
}

use Tool::*;

const PROFILES: &[Tool] = &[Loft, Sweep, Helix];
const BODIES: &[Tool] = &[Combine, Move, Copy, Split, DeleteFaces, MoveFaces];
const GROUPS: &[&[Tool]] = &[
    &[NewSketch, Sketch, Plane],
    &[Extrude, Revolve],
    PROFILES,
    &[Hole, Fillet, Chamfer, Shell, Draft, Cut],
    BODIES,
    &[Pattern, Mirror],
    &[Parameters],
];

impl Tool {
    fn label(self) -> &'static str {
        match self {
            NewSketch => ModelEdit::NewSketch.label(),
            Plane => "Plane…",
            Sketch => ModelEdit::Sketch.label(),
            Extrude => ModelEdit::Extrude.label(),
            Revolve => ModelEdit::Revolve.label(),
            Sweep => ModelEdit::Sweep.label(),
            Loft => ModelEdit::Loft.label(),
            Helix => ModelEdit::Helix.label(),
            Hole => "Hole…",
            Fillet => "Fillet…",
            Chamfer => "Chamfer…",
            Shell => ModelEdit::Shell.label(),
            Draft => ModelEdit::Draft.label(),
            DeleteFaces => ModelEdit::DeleteFaces.label(),
            MoveFaces => ModelEdit::MoveFaces.label(),
            Cut => "Cut…",
            Combine => "Combine…",
            Move => "Move…",
            Copy => "Copy…",
            Split => "Split…",
            Pattern => ModelEdit::Pattern.label(),
            Mirror => ModelEdit::Mirror.label(),
            Parameters => "Parameters…",
        }
    }
}

/// The owner comes from the displayed definition, even for an older producer.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) enum Pick<'a> {
    #[default]
    None,
    Other,
    Body(ObjectId),
    Face(ObjectId, &'a [EntityMeaning], Option<SketchPlane>),
    Edge(ObjectId, &'a [EntityMeaning]),
}

impl<'a> Pick<'a> {
    pub(crate) fn read(
        selection: &'a Selection,
        catalogue: &[CatalogueEntry],
        snapshot: &RenderSnapshot,
    ) -> Self {
        if matches!(selection, Selection::Nothing) {
            return Self::None;
        }
        let owner = selection
            .owning_definition(snapshot)
            .and_then(|i| catalogue.get(i));
        let Some(SceneItem::Body(body)) = owner.map(|entry| &entry.item) else {
            return Self::Other;
        };
        match selection {
            Selection::Face(face) => Self::Face(*body, face.meanings(), face.sketch_plane()),
            Selection::Edge(edge) => Self::Edge(*body, edge.meanings()),
            Selection::Vertex(_) | Selection::Definition(_) => Self::Body(*body),
            Selection::Nothing => Self::None,
        }
    }
}

pub(crate) struct Context<'frame, 'a> {
    scene: &'frame Scene<'a>,
    idle: Availability,
    row: Option<ModelKey>,
    pick: Pick<'a>,
}

#[derive(Debug, PartialEq)]
enum Start<'a> {
    Drawing(Option<ObjectId>),
    Plane,
    Face(&'a EntityMeaning, SketchPlane),
    Edit(ObjectId),
    Sweep(ObjectId, crate::sweeps::Kind),
    Hole(ObjectId),
    Fillet(ObjectId, Option<&'a EntityMeaning>),
    Chamfer(ObjectId, Option<&'a EntityMeaning>),
    Faces(ObjectId, Option<&'a EntityMeaning>, ModelEdit),
    Cut(ObjectId),
    Combine(Option<ObjectId>),
    Place(ObjectId, Option<ferritecad_document::CopySource>),
    Split(ObjectId),
    Repeat(ObjectId, ModelEdit),
    Table,
}

impl<'frame, 'a> Context<'frame, 'a> {
    pub(crate) fn new(
        scene: &'frame Scene<'a>,
        navigation: Option<&ModelNavigation>,
        idle: Availability,
    ) -> Self {
        let picture = navigation.is_some_and(|nav| nav.picture);
        Self {
            scene,
            idle,
            row: navigation.filter(|_| !picture).and_then(|nav| nav.selected),
            pick: if picture { scene.pick } else { Pick::None },
        }
    }

    fn sketch(&self, source: &Source) -> Result<ObjectId, String> {
        // A first Finish leaves no selected row. A unique sketch needs no extra click.
        let mut sketches = source
            .objects
            .iter()
            .filter(|o| matches!(o.payload, ObjectPayload::Sketch(_)));
        if let Some(key) = self.row {
            if sketches.any(|o| o.id == key.0) {
                return Ok(key.0);
            }
        } else if matches!(self.pick, Pick::None)
            && let Some(sketch) = sketches.next()
            && sketches.next().is_none()
        {
            return Ok(sketch.id);
        }
        Err("Select a sketch in the model tree.".into())
    }

    fn body(&self, source: &Source) -> Result<ObjectId, String> {
        let body = match self.pick {
            Pick::Face(id, ..) | Pick::Edge(id, _) | Pick::Body(id) => id,
            Pick::None | Pick::Other => self
                .row
                .and_then(|key| super::history_body(source, key))
                .map(|(id, _)| id)
                .ok_or("Select a body, a feature or geometry on the body.")?,
        };
        Ok(body)
    }

    fn resolve(&self, tool: Tool) -> Result<Start<'a>, String> {
        let source = self
            .scene
            .edit_source
            .ok_or("Open or create a document first.")?;
        if self.scene.document.is_none() {
            return Err("Wait for the current document to open.".into());
        }
        super::editing_available(source, self.idle)?;
        match tool {
            NewSketch => {
                if let Pick::Face(_, names, frame) = self.pick {
                    let name = Kind::Face.unique(names)?;
                    return Ok(Start::Face(
                        name,
                        frame.ok_or("Select a planar face for a sketch.")?,
                    ));
                }
                let plane = self.row.map(|k| k.0).filter(|id| {
                    source
                        .objects
                        .iter()
                        .any(|o| o.id == *id && matches!(o.payload, ObjectPayload::DatumPlane(_)))
                });
                Ok(Start::Drawing(plane))
            }
            Parameters => Ok(Start::Table),
            Plane => Ok(Start::Plane),
            Move | Copy | Split => {
                let id = self.body(source)?;
                let link = (tool == Copy).then_some(match self.row {
                    Some((feature, Some(_), None)) => {
                        ferritecad_document::CopySource::Feature(feature)
                    }
                    _ => ferritecad_document::CopySource::Body(id),
                });
                if !matches!(link, Some(ferritecad_document::CopySource::Feature(_)))
                    && !source.objects.iter().any(|o| o.id == id && matches!(&o.payload, ObjectPayload::Body(b) if b.shown_feature().is_some())) {
                    return Err("Select a Body with a solid.".into());
                }
                if tool == Split {
                    Ok(Start::Split(id))
                } else {
                    Ok(Start::Place(id, link))
                }
            }
            Combine => Ok(Start::Combine(self.body(source).ok())),
            Sketch | Extrude | Revolve | Loft | Sweep | Helix | Hole => {
                let id = self.sketch(source)?;
                let accepted = self.scene.sketches.ok_or("Wait for the current drawing.")?;
                if !accepted.matches_version(source.version) {
                    return Err("Wait for the current drawing.".into());
                }
                if tool == Sketch && matches!(source.sketch_start(id), Some(SketchStart::Stored(_)))
                {
                    return Ok(Start::Edit(id));
                }
                if accepted.presentation(source, id).is_none() {
                    return Err("Select a built sketch with a drawing.".into());
                }
                if tool == Sketch {
                    return Ok(Start::Edit(id));
                }
                let object = source
                    .objects
                    .iter()
                    .find(|o| o.id == id)
                    .expect("selected sketch");
                if tool == Hole {
                    crate::holes::available(source, object)?;
                    return Ok(Start::Hole(id));
                }
                crate::sweeps::available(source, object)?;
                let kind = if tool == Loft {
                    crate::sweeps::Kind::Loft
                } else if tool == Sweep {
                    crate::sweeps::Kind::Sweep
                } else if tool == Helix {
                    crate::sweeps::Kind::Helix
                } else if tool == Extrude {
                    crate::sweeps::Kind::Extrude
                } else {
                    crate::sweeps::Kind::Revolve
                };
                Ok(Start::Sweep(id, kind))
            }
            Cut => {
                let id = self.body(source)?;
                let choice = source
                    .cut_bodies
                    .iter()
                    .find(|c| c.body == id)
                    .ok_or("Select a body that supports a circular cut.")?;
                if let Some(reason) = &choice.refusal {
                    return Err(reason.clone());
                }
                Ok(Start::Cut(id))
            }
            Fillet | Chamfer | Shell | Draft | DeleteFaces | MoveFaces | Pattern | Mirror => {
                let id = self.body(source)?;
                let choices = if tool == Chamfer {
                    &source.chamfer_bodies
                } else {
                    &source.fillet_bodies
                };
                let missing = "Select a body with a built solid.";
                let choice = choices.iter().find(|c| c.body == id).ok_or(missing)?;
                if let Some(reason) = &choice.refusal {
                    return Err(reason.clone());
                }
                if choice.target.is_none()
                    || !source
                        .model_tree
                        .rows
                        .iter()
                        .any(|r| r.id.0 == id && r.solid_count.is_some_and(|n| n > 0))
                {
                    return Err(missing.into());
                }
                match tool {
                    Fillet | Chamfer => {
                        let edge = match self.pick {
                            Pick::Edge(_, names) => Some(Kind::Edge.unique(names)?),
                            _ => None,
                        };
                        Ok(if tool == Fillet {
                            Start::Fillet(id, edge)
                        } else {
                            Start::Chamfer(id, edge)
                        })
                    }
                    Shell | Draft | DeleteFaces | MoveFaces => {
                        let face = match self.pick {
                            Pick::Face(_, names, _) => Some(Kind::Face.unique(names)?),
                            _ => None,
                        };
                        Ok(Start::Faces(
                            id,
                            face,
                            match tool {
                                DeleteFaces => ModelEdit::DeleteFaces,
                                MoveFaces => ModelEdit::MoveFaces,
                                Draft => ModelEdit::Draft,
                                _ => ModelEdit::Shell,
                            },
                        ))
                    }
                    _ => Ok(Start::Repeat(
                        id,
                        if tool == Mirror {
                            ModelEdit::Mirror
                        } else {
                            ModelEdit::Pattern
                        },
                    )),
                }
            }
        }
    }

    pub(crate) fn bar(&self, ui: &mut egui::Ui) -> Option<Press<'a>> {
        let mut pressed = None;
        ferritecad_ui::modelling_bar(ui, |ui| {
            for (i, group) in GROUPS.iter().enumerate() {
                if *group == PROFILES || *group == BODIES {
                    let (label, hint) = if *group == PROFILES {
                        ("Profiles", "Loft, Sweep or Helix")
                    } else {
                        (
                            "Bodies",
                            "Combine, move, copy or split bodies. Delete or move faces.",
                        )
                    };
                    let menu = ui.menu_button(label, |ui| {
                        self.buttons(ui, group, &mut pressed);
                        if pressed.is_some() {
                            ui.close();
                        }
                    });
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new(("top button", label)), menu.response.rect)
                    });
                    menu.response.on_hover_text(hint);
                    continue;
                }
                if i != 0 {
                    ui.separator();
                }
                self.buttons(ui, group, &mut pressed);
            }
        });
        pressed
    }

    pub(crate) fn menu(&self, ui: &mut egui::Ui) -> Option<Press<'a>> {
        let tools: &[Tool] = match self.pick {
            Pick::Edge(..) => &[Fillet, Chamfer],
            Pick::Face(..) => &[NewSketch, Shell, Draft, DeleteFaces, MoveFaces],
            _ => return None,
        };
        let mut pressed = None;
        self.buttons(ui, tools, &mut pressed);
        ui.separator();
        pressed
    }

    fn buttons(&self, ui: &mut egui::Ui, tools: &[Tool], pressed: &mut Option<Press<'a>>) {
        for &tool in tools {
            let answer = self.resolve(tool);
            let button = ui.add_enabled(
                answer.is_ok(),
                egui::Button::new(tool.label()).wrap_mode(egui::TextWrapMode::Extend),
            );
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new(("top button", tool.label())), button.rect)
            });
            if answer.is_err()
                && button.contains_pointer()
                && matches!(tool, Extrude | Revolve | Sweep | Loft | Helix)
                && let Some(source) = self.scene.edit_source
                && let Ok(id) = self.sketch(source)
            {
                crate::references::problem(ui, id);
            }
            let refused = answer.is_err()
                && ui.is_enabled()
                && button.contains_pointer()
                && ui.input(|input| input.pointer.primary_clicked());
            if refused && let Err(reason) = &answer {
                button.show_tooltip_text(reason);
            }
            if button.clicked() || refused {
                *pressed = Some(Press(answer));
            } else {
                match answer {
                    Err(reason) => {
                        button.on_disabled_hover_text(reason);
                    }
                    Ok(Start::Fillet(id, _) | Start::Chamfer(id, _) | Start::Cut(id)) => {
                        button.on_hover_ui(|ui| {
                            if let Some(source) = self.scene.edit_source {
                                ui.label(format!("Body {}", source.object_name(id)));
                            }
                        });
                    }
                    _ => {}
                }
            }
        }
    }
}

/// A response belongs to this frame only. Both surfaces consume the same resolved input.
pub(crate) struct Press<'a>(Result<Start<'a>, String>);

impl Press<'_> {
    pub(crate) fn open(self, scene: &Scene<'_>, editor: &mut Editor) -> Result<(), String> {
        let start = self.0?;
        let path = scene.document.expect("resolved path");
        let source = scene.edit_source.expect("resolved document");
        let opened = match start {
            Start::Drawing(plane) => editor.viewport.begin_new(path, source, plane),
            Start::Face(name, frame) => editor.viewport.begin_face(
                path,
                source,
                name.feature,
                Kind::Face.reference(name).reference,
                frame,
            ),
            Start::Edit(id) => {
                editor
                    .viewport
                    .begin_with(path, source, scene.sketches.expect("drawing"), id)
            }
            Start::Hole(id) => editor.holes.begin(path, source, id),
            Start::Sweep(id, kind) => {
                editor
                    .sweeps
                    .begin_with(path, source, scene.sketches.expect("drawing"), id, kind)
            }
            Start::Fillet(body, edge) => editor.fillets.begin_selected(
                path,
                source,
                body,
                edge.map(|name| Kind::Edge.reference(name)),
            ),
            Start::Chamfer(body, edge) => editor.chamfers.begin_selected(
                path,
                source,
                body,
                edge.map(|name| Kind::Edge.reference(name)),
            ),
            Start::Faces(body, face, edit) => editor.shells.begin_selected(
                path,
                source,
                body,
                face.map(|name| Kind::Face.reference(name)),
                edit,
            ),
            Start::Cut(body) => editor.cuts.begin(path, source, body),
            Start::Repeat(body, edit) => editor.patterns.begin(path, source, body, edit),
            Start::Table => editor.parameters.begin(source),
            Start::Plane => editor.planes.begin(path, source, None),
            Start::Place(body, link) => editor.placement.begin(path, source, body, link),
            Start::Split(body) => editor.split.begin(path, source, body),
            Start::Combine(body) => editor.combine.begin(path, source, body),
        };
        opened
            .then_some(())
            .ok_or_else(|| "Close the open form before starting another command.".into())
    }
}
