// SPDX-License-Identifier: MIT
//! Resolve a modelling command once, against the scene that owns this frame.
#[cfg(test)]
pub(crate) mod tests;

mod target;
use super::Availability;
use crate::{
    edge_selection::Kind,
    sketch::Editor,
    sketch_facts::{SketchStart, Source},
    workspace::Scene,
};
use ferritecad_document::ObjectPayload;
use ferritecad_jobs::basic_shapes::{Shape, Support};
use ferritecad_kernel::SketchPlane;
use ferritecad_scene::{CatalogueEntry, EntityMeaning, SceneItem, Selection};
use ferritecad_types::ObjectId;
use ferritecad_ui::{ModelEdit, ModelKey, ModelNavigation};
use ferritecad_viewport::RenderSnapshot;
pub(crate) use target::Target;

use crate::language::{Language, phrases, text, tr};
use crate::ribbon::{self, Command, Group, Icon, Tile};
use crate::step_import::Next;

// One entry per command. Resolution stays exhaustive over the same variants.
macro_rules! tools {
    ($($group:literal => [$($tool:ident($name:expr, $icon:ident, $help:literal, $key:literal)),+ $(,)?]),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Tool { $($($tool,)+)+ }
        use Tool::*;
        const GROUPS: &[Group<Tool>] = &[$(Group(text!($group), &[$($tool,)+]),)+];
        impl Tool {
            pub(crate) fn command(self) -> Command {
                match self { $($($tool => Command::new($name, Icon::$icon, text!($help), $key),)+)+ }
            }
            #[cfg(test)]
            fn label(self) -> &'static str { self.command().name.en }
        }
    };
}

tools! {
    "Sketches" => [
        NewSketch(ModelEdit::NewSketch.text(), Sketch, "Start a sketch on a plane or a selected planar face.", "K"),
        Sketch(ModelEdit::Sketch.text(), Edit, "Edit the geometry and dimensions of a sketch.", ""),
        Plane(text!("Plane…"), Plane, "Create a reference plane, axis or point.", ""),
    ],
    "Create" => [
        Extrude(ModelEdit::Extrude.text(), Extrude, "Extend a profile in a straight line.", "E"),
        Revolve(ModelEdit::Revolve.text(), Revolve, "Turn a profile around an axis.", "R"),
        Rib(text!("Rib…"), Rib, "Make a reinforcing web from an open sketch between walls.", ""),
        Boss(text!("Boss…"), Boss, "Build solid or hollow posts at sketch points.", ""),
        Text(text!("Text…"), Text, "Emboss or engrave text on the selected planar face.", ""),
        Hole(text!("Hole…"), Hole, "Make holes at sketch points.", "H"),
        Sweep(ModelEdit::Sweep.text(), Sweep, "Carry a section along a path.", ""),
        Pipe(text!("Pipe…"), Pipe, "Bend a tube, rod or sketch section through points or along edges.", ""),
        Loft(ModelEdit::Loft.text(), Loft, "Join a series of profiles into a solid.", ""),
        Helix(ModelEdit::Helix.text(), Helix, "Sweep a section along a helix.", ""),
    ],
    "Modify" => [
        Fillet(text!("Fillet…"), Fillet, "Round edges on a body.", "F"),
        Chamfer(text!("Chamfer…"), Chamfer, "Bevel edges on a body.", "C"),
        Shell(ModelEdit::Shell.text(), Shell, "Hollow a body and set its wall thickness.", "W"),
        Draft(ModelEdit::Draft.text(), Draft, "Tilt faces by a draft angle.", ""),
        Cut(text!("Cut…"), Cut, "Remove material with a circular cut.", ""),
    ],
    "Repeat" => [
        Pattern(ModelEdit::Pattern.text(), Pattern, "Repeat a feature or body in a pattern.", ""),
        Mirror(ModelEdit::Mirror.text(), Mirror, "Reflect a feature or body across a plane.", ""),
    ],
    "Bodies" => [
        Combine(text!("Combine…"), Combine, "Join, subtract or intersect bodies.", ""),
        Move(text!("Move…"), Move, "Translate or rotate a body.", "M"),
        Scale(text!("Scale…"), Scale, "Resize a body or compensate for shrinkage.", ""),
        Copy(text!("Copy…"), Copy, "Place a copy of a body or feature.", ""),
        Split(text!("Split…"), Split, "Divide a body with a plane.", ""),
        Keep(text!("Keep solid pieces"), Keep, "Keep all solids or the piece containing a selected face.", ""),
    ],
    "Faces" => [
        Thread(ModelEdit::Thread.text(), Thread, "Thread a shaft or a hole on a cylindrical face.", ""),
        Lip(ModelEdit::Lip.text(), Lip, "Add a lip to a wall and cut a matching groove in the lid.", ""),
        Snap(ModelEdit::Snap.text(), Snap, "Add a hook and a matching window or ledge on another body.", ""),
        Joint(ModelEdit::Joint.text(), Joint, "Add fingers and matching sockets to two plate ends.", ""),
        Grid(ModelEdit::Grid.text(), Grid, "Cut a grid of openings in a flat face.", ""),
        MoveFaces(ModelEdit::MoveFaces.text(), MoveFaces, "Push or pull faces of a body along their normals.", "Q"),
        DeleteFaces(ModelEdit::DeleteFaces.text(), DeleteFaces, "Remove a hole, a pocket or a round and close the gap.", ""),
    ],
    "Reference" => [
        Axis(text!("Axis…"), Axis, "Construct an axis for rotations and patterns.", ""),
        Point(text!("Point…"), DatumPoint, "Construct a point for paths and reference geometry.", ""),
    ],
    "Data" => [Parameters(text!("Parameters…"), Parameters, "View and edit named parameters.", "")],
    // Last, so a narrow window drops the names of these self-evident icons first.
    "Shapes" => [
        Block(text!("Box…"), Block, "Set the length, width and height of a box.", ""),
        Cylinder(text!("Cylinder…"), Cylinder, "Extrude a circle to a given height.", ""),
        Sphere(text!("Sphere…"), Sphere, "Turn a semicircle about its diameter.", ""),
        Cone(text!("Cone…"), Cone, "Set the base radius and height of a cone.", ""),
        Torus(text!("Torus…"), Torus, "Set the major radius and tube radius of a ring.", ""),
    ],
}

pub(crate) fn tools() -> impl Iterator<Item = Tool> {
    GROUPS.iter().flat_map(|group| group.1.iter().copied())
}

pub(crate) fn has_key(c: char) -> bool {
    tools().any(|tool| tool.command().matches_key(c))
}

/// The owner comes from the displayed definition, even for an older producer.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) enum Pick<'a> {
    #[default]
    None,
    Other,
    Linked(&'a ferritecad_document::ComponentSource),
    Body(ObjectId),
    Face(
        ObjectId,
        &'a [EntityMeaning],
        Option<SketchPlane>,
        Option<([f32; 3], [f32; 3])>,
    ),
    Edge(ObjectId, &'a [EntityMeaning]),
}

impl<'a> Pick<'a> {
    fn on_placed_body(self, source: &Source) -> bool {
        let (Self::Face(id, ..), Some(assembly)) = (self, &source.assembly) else {
            return false;
        };
        assembly.components.iter().any(|c| {
            matches!(c.source, ferritecad_document::ComponentSource::LocalBody { body } if body == id)
        })
    }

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
            Selection::Face(face) => Self::Face(
                *body,
                face.meanings(),
                face.sketch_plane(),
                snapshot.local_face_bounds(face.face()),
            ),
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
    lang: Language,
}

#[derive(Debug, PartialEq)]
enum Start<'a> {
    Basic(Shape, Support, SketchPlane),
    Drawing(Option<ObjectId>),
    Plane,
    Face(&'a EntityMeaning, SketchPlane),
    HoleFace(ObjectId, &'a EntityMeaning, SketchPlane),
    Lettering(ObjectId, &'a EntityMeaning, SketchPlane),
    Edit(ObjectId),
    Sweep(ObjectId, crate::sweeps::Kind),
    Pipe,
    Rib(ObjectId),
    Boss(ObjectId),
    Hole(ObjectId),
    Fillet(ObjectId, Option<&'a EntityMeaning>),
    Chamfer(ObjectId, Option<&'a EntityMeaning>),
    Faces(ObjectId, Option<&'a EntityMeaning>, ModelEdit),
    Cut(ObjectId),
    Combine(Option<ObjectId>),
    Place(ObjectId, Option<ferritecad_document::CopySource>),
    Split(ObjectId),
    /// The body and the row selected in its history, if any.
    Repeat(ObjectId, ModelEdit, Option<ObjectId>),
    Table,
    Keep,
    Choose(Tool, Option<String>),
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
            lang: Language::English,
        }
    }

    pub(crate) fn with_language(mut self, lang: Language) -> Self {
        self.lang = lang;
        self
    }

    fn err(&self, message: String) -> String {
        phrases::translate_refusal(self.lang, &message).into_owned()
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
        Err(tr!(self.lang, "Select a sketch in the model tree.").into())
    }

    fn body(&self, source: &Source) -> Result<ObjectId, String> {
        let body = match self.pick {
            Pick::Face(id, ..) | Pick::Edge(id, _) | Pick::Body(id) => id,
            Pick::None | Pick::Other | Pick::Linked(_) => self
                .row
                .and_then(|key| super::history_body(source, key))
                .map(|(id, _)| id)
                .ok_or(tr!(
                    self.lang,
                    "Select a body, a feature or geometry on the body."
                ))?,
        };
        if self.scene.hidden(body) {
            return Err(tr!(self.lang, "Show this body or choose a visible body.").into());
        }
        Ok(body)
    }

    fn resolve_input(&self, tool: Tool) -> Result<Start<'a>, String> {
        let lang = self.lang;
        let source = self
            .scene
            .edit_source
            .ok_or(tr!(lang, "Open or create a document first."))?;
        if self.scene.document.is_none() {
            return Err(tr!(lang, "Wait for the current document to open.").into());
        }
        super::editing_available(source, self.idle).map_err(|e| self.err(e))?;
        match tool {
            Keep => {
                if source.objects.iter().any(|o| {
                    matches!(&o.payload, ObjectPayload::Body(b) if b.shown_feature().is_some())
                        || matches!(o.payload, ObjectPayload::KeepSolids(_))
                }) {
                    Ok(Start::Keep)
                } else {
                    Err(tr!(lang, "Create a solid body first.").into())
                }
            }
            Block | Cylinder | Sphere | Cone | Torus => {
                if !ferritecad_eval::solver_available() {
                    return Err(tr!(lang, "Driving dimensions need a sketch solver.").into());
                }
                let shape = match tool {
                    Block => Shape::Box,
                    Cylinder => Shape::Cylinder,
                    Sphere => Shape::Sphere,
                    Cone => Shape::Cone,
                    _ => Shape::Torus,
                };
                if let Pick::Face(body, names, Some(frame), _) = self.pick {
                    let name = Kind::Face.unique(names).map_err(|e| self.err(e))?;
                    let face = Kind::Face.reference(name).reference;
                    return Ok(Start::Basic(
                        shape,
                        Support::Face {
                            body,
                            result: name.feature,
                            face,
                        },
                        frame,
                    ));
                }
                if let Some((id, ..)) = self.row
                    && source
                        .objects
                        .iter()
                        .any(|o| o.id == id && matches!(o.payload, ObjectPayload::DatumPlane(_)))
                {
                    let frame = source
                        .datum_planes
                        .iter()
                        .find(|p| p.0 == id)
                        .ok_or(tr!(lang, "Select a built plane."))?
                        .1;
                    return Ok(Start::Basic(shape, Support::Plane(id), frame));
                }
                Ok(Start::Basic(shape, Support::XY, SketchPlane::world_xy()))
            }
            Text => {
                let Pick::Face(body, names, Some(frame), _) = self.pick else {
                    return Err(tr!(lang, "Select a planar face for text.").into());
                };
                if self.scene.hidden(body) {
                    return Err(tr!(lang, "Show this body or click a visible face.").into());
                }
                Ok(Start::Lettering(
                    body,
                    Kind::Face.unique(names).map_err(|e| self.err(e))?,
                    frame,
                ))
            }
            NewSketch => {
                if let Pick::Face(id, names, frame, _) = self.pick {
                    if self.scene.hidden(id) {
                        return Err(tr!(lang, "Show this body or click a visible face.").into());
                    }
                    let name = Kind::Face.unique(names).map_err(|e| self.err(e))?;
                    return Ok(Start::Face(
                        name,
                        frame.ok_or(tr!(lang, "Select a planar face for a sketch."))?,
                    ));
                }
                let plane = self.row.map(|k| k.0).filter(|id| {
                    source
                        .objects
                        .iter()
                        .any(|o| o.id == *id && matches!(o.payload, ObjectPayload::DatumPlane(_)))
                });
                Ok(match plane {
                    Some(_) => Start::Drawing(plane),
                    None => Start::Choose(NewSketch, None),
                })
            }
            Parameters => Ok(Start::Table),
            Pipe => Ok(Start::Pipe),
            Plane | Axis | Point => Ok(Start::Plane),
            Move | Scale | Copy | Split => {
                let id = self.body(source)?;
                let link = (tool == Copy).then_some(match self.row {
                    Some((feature, Some(_), None)) => {
                        ferritecad_document::CopySource::Feature(feature)
                    }
                    _ => ferritecad_document::CopySource::Body(id),
                });
                if !matches!(link, Some(ferritecad_document::CopySource::Feature(_)))
                    && !source.objects.iter().any(|o| o.id == id && matches!(&o.payload, ObjectPayload::Body(b) if b.shown_feature().is_some())) {
                    return Err(tr!(lang, "Select a Body with a solid.").into());
                }
                if tool == Split {
                    Ok(Start::Split(id))
                } else {
                    Ok(Start::Place(id, link))
                }
            }
            Combine => Ok(Start::Combine(self.body(source).ok())),
            Hole if self.pick.on_placed_body(source) => {
                let Pick::Face(body, names, Some(frame), _) = self.pick else {
                    return Err(tr!(lang, "Select a planar face for a sketch.").into());
                };
                if self.scene.hidden(body) {
                    return Err(tr!(lang, "Show this body or click a visible face.").into());
                }
                Ok(Start::HoleFace(
                    body,
                    Kind::Face.unique(names).map_err(|e| self.err(e))?,
                    frame,
                ))
            }
            Sketch | Extrude | Revolve | Loft | Sweep | Helix | Rib | Boss | Hole => {
                let id = self.sketch(source)?;
                let accepted = self
                    .scene
                    .sketches
                    .ok_or(tr!(lang, "Wait for the current drawing."))?;
                if !accepted.matches_version(source.version) {
                    return Err(tr!(lang, "Wait for the current drawing.").into());
                }
                if tool == Sketch && matches!(source.sketch_start(id), Some(SketchStart::Stored(_)))
                {
                    return Ok(Start::Edit(id));
                }
                if accepted.presentation(source, id).is_none() {
                    return Err(tr!(lang, "Select a built sketch with a drawing.").into());
                }
                if tool == Sketch {
                    return Ok(Start::Edit(id));
                }
                let object = source
                    .objects
                    .iter()
                    .find(|o| o.id == id)
                    .expect("selected sketch");
                if tool == Rib {
                    crate::rib::available(source, object).map_err(|e| self.err(e))?;
                    return Ok(Start::Rib(id));
                }
                if tool == Boss {
                    crate::boss::available(source, object).map_err(|e| self.err(e))?;
                    return Ok(Start::Boss(id));
                }
                if tool == Hole {
                    crate::holes::available(source, object).map_err(|e| self.err(e))?;
                    return Ok(Start::Hole(id));
                }
                crate::sweeps::available(source, object).map_err(|e| self.err(e))?;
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
                    .ok_or(tr!(lang, "Select a body that supports a circular cut."))?;
                if let Some(reason) = &choice.refusal {
                    return Err(self.err(reason.clone()));
                }
                Ok(Start::Cut(id))
            }
            Fillet | Chamfer | Shell | Draft | DeleteFaces | MoveFaces | Thread | Lip | Snap
            | Joint | Grid | Pattern | Mirror => {
                let id = self.body(source)?;
                let choices = if tool == Chamfer {
                    &source.chamfer_bodies
                } else {
                    &source.fillet_bodies
                };
                let missing = tr!(lang, "Select a body with a built solid.");
                let choice = choices.iter().find(|c| c.body == id).ok_or(missing)?;
                if let Some(reason) = &choice.refusal {
                    return Err(self.err(reason.clone()));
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
                            Pick::Edge(_, names) => {
                                Some(Kind::Edge.unique(names).map_err(|e| self.err(e))?)
                            }
                            _ => None,
                        };
                        Ok(if tool == Fillet {
                            Start::Fillet(id, edge)
                        } else {
                            Start::Chamfer(id, edge)
                        })
                    }
                    Shell | Draft | DeleteFaces | MoveFaces | Thread | Lip | Snap | Joint
                    | Grid => {
                        let face = match self.pick {
                            Pick::Face(_, names, ..) => {
                                Some(Kind::Face.unique(names).map_err(|e| self.err(e))?)
                            }
                            _ => None,
                        };
                        Ok(Start::Faces(
                            id,
                            face,
                            match tool {
                                DeleteFaces => ModelEdit::DeleteFaces,
                                Thread => ModelEdit::Thread,
                                Lip => ModelEdit::Lip,
                                Snap => ModelEdit::Snap,
                                Joint => ModelEdit::Joint,
                                Grid => ModelEdit::Grid,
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
                        self.row.map(|key| key.0),
                    )),
                }
            }
        }
    }

    pub(crate) fn reason(&self, tool: Tool) -> Option<String> {
        if self.after_make_body(tool).is_some() {
            None
        } else {
            self.resolve(tool).err()
        }
    }

    pub(crate) fn launch(&self, ui: &egui::Ui, tool: Tool) -> Option<Press<'a>> {
        if let Some(next) = self.after_make_body(tool) {
            next.choose(ui, tool.command().name.get(self.lang));
            return None;
        }
        Some(Press(self.resolve(tool), tool, self.lang))
    }

    pub(crate) fn bar(&self, ui: &mut egui::Ui) -> Option<Press<'a>> {
        let mut pressed = None;
        // The form of a plane also starts an axis or a point. Leave their
        // group out where it would cost another one its names.
        let mut groups = GROUPS.to_vec();
        if !ribbon::all_named(ui, GROUPS, Tool::command) {
            groups.retain(|g| !g.1.contains(&Axis));
        }
        // A window of any width names the sketches, features and rounds.
        let named = if ribbon::compact_captions_fit(ui, &groups, Tool::command) {
            groups.len()
        } else if ui.available_width() >= 1240. {
            5
        } else {
            3
        };
        ribbon::strip(ui, named, &groups, Tool::command, |ui, tool, tile| {
            self.button(ui, tool, tile, &mut pressed);
        });
        pressed
    }

    pub(crate) fn menu(&self, ui: &mut egui::Ui) -> Option<Press<'a>> {
        let tools: &[Tool] = match self.pick {
            Pick::Edge(..) => &[Fillet, Chamfer],
            Pick::Face(..) => &[
                NewSketch,
                Text,
                Shell,
                Draft,
                DeleteFaces,
                MoveFaces,
                Thread,
                Lip,
                Snap,
                Joint,
                Grid,
            ],
            _ => return None,
        };
        let mut pressed = None;
        for &tool in tools {
            self.button(ui, tool, Tile::Menu, &mut pressed);
        }
        ui.separator();
        pressed
    }

    /// A command on a STEP part that is not a body yet makes the body first.
    fn after_make_body(&self, tool: Tool) -> Option<Next> {
        use crate::sweeps::Kind as Profile;
        if !matches!(self.pick, Pick::Other)
            || self.scene.document.is_none()
            || super::editing_available(self.scene.edit_source?, self.idle).is_err()
        {
            return None;
        }
        Some(match tool {
            NewSketch => Next::Sketch,
            Hole => Next::Hole,
            Extrude => Next::Profile(Profile::Extrude),
            Revolve => Next::Profile(Profile::Revolve),
            Loft => Next::Profile(Profile::Loft),
            Sweep => Next::Profile(Profile::Sweep),
            Helix => Next::Profile(Profile::Helix),
            Shell => Next::Faces(ModelEdit::Shell),
            Draft => Next::Faces(ModelEdit::Draft),
            DeleteFaces => Next::Faces(ModelEdit::DeleteFaces),
            Thread => Next::Faces(ModelEdit::Thread),
            Lip => Next::Faces(ModelEdit::Lip),
            Snap => Next::Faces(ModelEdit::Snap),
            Joint => Next::Faces(ModelEdit::Joint),
            Grid => Next::Faces(ModelEdit::Grid),
            MoveFaces => Next::Faces(ModelEdit::MoveFaces),
            Fillet => Next::Fillet,
            Chamfer => Next::Chamfer,
            Pattern => Next::Repeat(ModelEdit::Pattern),
            Mirror => Next::Repeat(ModelEdit::Mirror),
            Move => Next::Move,
            Copy => Next::Copy,
            Split => Next::Split,
            Combine => Next::Combine,
            Cut => Next::Cut,
            Axis | Point | Scale | Pipe | Text | Keep | Plane | Sketch | Parameters | Rib
            | Boss | Block | Cylinder | Sphere | Cone | Torus => {
                return None;
            }
        })
    }

    fn button(&self, ui: &mut egui::Ui, tool: Tool, tile: Tile, pressed: &mut Option<Press<'a>>) {
        let lang = Language::from_ui(ui);
        if let Some(next) = self.after_make_body(tool) {
            let command = tool.command();
            let detail = Some(tr!(
                lang,
                "Make a body first, then continue on this STEP part."
            ));
            if command.button(ui, tile, None, false, detail).clicked() {
                next.choose(ui, command.name.get(lang));
            }
            return;
        }
        let answer = self.resolve(tool);
        let body = match &answer {
            Ok(
                Start::Fillet(id, _)
                | Start::Chamfer(id, _)
                | Start::Cut(id)
                | Start::Faces(id, ..)
                | Start::Place(id, _)
                | Start::Combine(Some(id))
                | Start::Split(id)
                | Start::Repeat(id, ..),
            ) => Some(*id),
            _ => None,
        };
        let detail = body
            .zip(self.scene.edit_source)
            .map(|(id, source)| phrases::body_target(lang, source.object_name(id)));
        let button = tool.command().button(
            ui,
            tile,
            answer.as_ref().err().map(String::as_str),
            false,
            detail.as_deref(),
        );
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
            *pressed = Some(Press(answer, tool, lang));
            if matches!(tile, Tile::Menu) && button.clicked() {
                ui.close_kind(egui::UiKind::Menu);
            }
        }
    }
}

/// A response belongs to this frame only. Both surfaces consume the same resolved input.
pub(crate) struct Press<'a>(Result<Start<'a>, String>, Tool, Language);

impl Press<'_> {
    pub(crate) fn open(self, scene: &Scene<'_>, editor: &mut Editor) -> Result<(), String> {
        let lang = self.2;
        let start = self.0?;
        let path = scene.document.expect("resolved path");
        let source = scene.edit_source.expect("resolved document");
        if !matches!(start, Start::Choose(..)) {
            editor.assembly.follow_pick(source, scene.pick);
        }
        let opened = match start {
            Start::Basic(shape, support, frame) => {
                let bounds = match scene.pick {
                    Pick::Face(_, _, _, bounds) if matches!(support, Support::Face { .. }) => {
                        bounds
                    }
                    _ => None,
                };
                editor
                    .shapes
                    .begin(path, source, shape, support, frame, bounds)
            }
            Start::Drawing(plane) => editor.viewport.begin_new_in(path, source, plane, lang),
            Start::HoleFace(body, name, frame) => {
                let opened = editor.viewport.begin_face_in(
                    path,
                    source,
                    name.feature,
                    Kind::Face.reference(name).reference,
                    frame,
                    lang,
                );
                if opened {
                    editor.viewport.after_face(Next::Hole, body);
                }
                opened
            }
            Start::Lettering(body, name, frame) => {
                let opened = editor.viewport.begin_face_in(
                    path,
                    source,
                    name.feature,
                    Kind::Face.reference(name).reference,
                    frame,
                    lang,
                );
                if opened {
                    editor.viewport.face_text(body);
                }
                opened
            }
            Start::Face(name, frame) => editor.viewport.begin_face_in(
                path,
                source,
                name.feature,
                Kind::Face.reference(name).reference,
                frame,
                lang,
            ),
            Start::Edit(id) => {
                editor
                    .viewport
                    .begin_with(path, source, scene.sketches.expect("drawing"), id)
            }
            Start::Rib(id) => editor.rib.begin(path, source, id),
            Start::Boss(id) => editor.boss.begin(path, source, id),
            Start::Hole(id) => editor.holes.begin(path, source, id),
            Start::Sweep(id, kind) => {
                let opened = editor.sweeps.begin_with(
                    path,
                    source,
                    scene.sketches.expect("drawing"),
                    id,
                    kind,
                );
                if opened
                    && let Some((_, curve)) =
                        editor.region.take().filter(|(sketch, _)| *sketch == id)
                {
                    editor.sweeps.region(curve);
                }
                opened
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
            Start::Repeat(body, edit, row) => editor
                .patterns
                .begin_selected(path, source, body, edit, row),
            Start::Choose(tool, problem) => {
                editor.target = Some(Target::new(tool, problem));
                true
            }
            Start::Keep => editor.keep_solids.choose(),
            Start::Table => editor.parameters.begin(source),
            Start::Pipe => editor.pipe.begin(path, source, None),
            Start::Plane if self.1 == Axis || self.1 == Point => {
                editor.planes.construct(path, source, self.1 == Axis)
            }
            Start::Plane => editor.planes.begin(path, source, None),
            Start::Place(body, _) if self.1 == Scale => editor.placement.scale(path, source, body),
            Start::Place(body, link) => editor.placement.begin(path, source, body, link),
            Start::Split(body) => editor.split.begin(path, source, body),
            Start::Combine(body) => editor.combine.begin(path, source, body),
        };
        if opened {
            editor.opened_command = Some(self.1);
            editor.focus_number =
                editor.target.is_none() && matches!(self.1, Shell | Extrude | Rib | Helix | Hole);
        }
        opened
            .then_some(())
            .ok_or_else(|| tr!(lang, "Close the open form before starting another command.").into())
    }
}
