// SPDX-License-Identifier: MIT
//! One command catalogue for existing model objects.

pub(crate) mod bar;

#[cfg(test)]
mod tests;

use crate::sketch_facts::Source as ExtrudeEditSource;
use ferritecad_document::{
    Document, DocumentVersion, EditChange, ObjectKind, ObjectPayload, PatternTransform,
};
use ferritecad_types::{ObjectId, Result};
use ferritecad_ui::{ModelAction, ModelCommand, ModelEdit, ModelKey};

use crate::{
    Loads, creates::Creates, exports::Exports, sessions::Sessions, sketch::accepted::Accepted,
    tabs::Tabs,
};

/// An open Parameters form defers the operation guard until the command is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Idle,
    /// An open form with the ordinary foreground-operation answer still to check.
    Parameters {
        operation: Result<(), &'static str>,
    },
}

/// One answer shared by the command catalogue and all of its surfaces.
pub(crate) type Availability = Result<Access, &'static str>;

impl Access {
    /// Applying the open form uses the same operation answer as its catalogue routes.
    pub(crate) fn operation(self) -> Result<(), &'static str> {
        match self {
            Self::Idle => Ok(()),
            Self::Parameters { operation } => operation,
        }
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "one availability answer over the existing window owners"
)]
pub(crate) fn availability(
    creates: &Creates,
    sessions: &Sessions,
    tabs: &Tabs,
    loads: &Loads,
    exports: &Exports,
    input: &ferritecad_ui::ViewportInput,
    confirming: bool,
) -> Availability {
    if confirming {
        return Err("Delete or Cancel the pending deletion before another command.");
    }
    let parameters = creates.sketch.parameters.active();
    if creates.sketch.saved_object_open() && !parameters {
        return Err("Apply or Cancel the open form before opening another editor.");
    }
    let operation = if !crate::can_leave_tab(creates, loads, exports, sessions, input)
        || tabs.quitting()
        || tabs.closing_form()
        || !sessions.takes_form_apply()
    {
        Err("Finish the current operation, New, dialog or gesture before editing.")
    } else {
        Ok(())
    };
    if parameters {
        Ok(Access::Parameters { operation })
    } else {
        operation.map(|()| Access::Idle)
    }
}

/// Only genuinely supported routes of this accepted catalogue, by UUID.
pub(crate) fn actions(source: &ExtrudeEditSource, key: ModelKey) -> Vec<ModelEdit> {
    let Some(row) = source.model_tree.rows.iter().find(|row| row.id == key) else {
        return Vec::new();
    };
    if source.refusal.is_some() {
        return Vec::new();
    }
    let id = key.0;
    let mut out = Vec::new();
    let payload = source
        .objects
        .iter()
        .find(|o| o.id == id)
        .map(|o| &o.payload);
    match payload {
        Some(ObjectPayload::Extrude(_)) => out.push(ModelEdit::EditExtrude),
        Some(ObjectPayload::Revolve(_)) => out.push(ModelEdit::EditRevolve),
        Some(ObjectPayload::Body(_)) if row.solid_count.is_some_and(|n| n > 0) => {
            out.extend([
                ModelEdit::Shell,
                ModelEdit::Thread,
                ModelEdit::Lip,
                ModelEdit::Snap,
                ModelEdit::Joint,
                ModelEdit::Grid,
                ModelEdit::MoveFaces,
                ModelEdit::DeleteFaces,
                ModelEdit::Draft,
                ModelEdit::Pattern,
                ModelEdit::Mirror,
            ]);
        }
        Some(ObjectPayload::Pattern(pattern)) => out.push(match pattern.transform {
            PatternTransform::Mirror { .. } => ModelEdit::EditMirror,
            PatternTransform::AlongCurve(_)
            | PatternTransform::Linear { .. }
            | PatternTransform::Circular { .. } => ModelEdit::EditPattern,
        }),
        Some(ObjectPayload::Loft(_)) => out.push(ModelEdit::EditLoft),
        Some(ObjectPayload::MoveBody(ferritecad_document::MoveBody {
            motion: ferritecad_document::Motion::Scale { .. },
            ..
        })) => out.push(ModelEdit::EditScale),
        Some(ObjectPayload::MoveBody(_)) => out.push(ModelEdit::EditMove),
        Some(ObjectPayload::CopyBody(_)) => out.push(ModelEdit::EditCopy),
        Some(ObjectPayload::SplitBody(_)) => out.push(ModelEdit::EditSplit),
        Some(ObjectPayload::Combine(_)) => out.push(ModelEdit::EditCombine),
        Some(ObjectPayload::Pipe(_)) => out.push(ModelEdit::EditPipe),
        Some(ObjectPayload::Sweep(_)) => out.push(ModelEdit::EditSweep),
        Some(ObjectPayload::Helix(_)) => out.push(ModelEdit::EditHelix),
        Some(ObjectPayload::KeepSolids(_)) => out.push(ModelEdit::EditKeepSolids),
        Some(ObjectPayload::Rib(_)) => out.push(ModelEdit::EditRib),
        Some(ObjectPayload::Boss(_)) => out.push(ModelEdit::EditBoss),
        Some(ObjectPayload::Hole(_)) => out.push(ModelEdit::EditHole),
        Some(ObjectPayload::Shell(_)) => out.push(ModelEdit::EditShell),
        Some(ObjectPayload::Thread(_)) => out.push(ModelEdit::EditThread),
        Some(ObjectPayload::Lip(_)) => out.push(ModelEdit::EditLip),
        Some(ObjectPayload::Hook(_)) => out.push(ModelEdit::EditHook),
        Some(ObjectPayload::Fingers(_)) => out.push(ModelEdit::EditFingers),
        Some(ObjectPayload::Grid(_)) => out.push(ModelEdit::EditGrid),
        Some(ObjectPayload::Groove(_)) => out.push(ModelEdit::EditGroove),
        Some(ObjectPayload::Catch(_)) => out.push(ModelEdit::EditCatch),
        Some(ObjectPayload::Sockets(_)) => out.push(ModelEdit::EditSockets),
        Some(ObjectPayload::MoveFaces(_)) => out.push(ModelEdit::EditMoveFaces),
        Some(ObjectPayload::DeleteFaces(_)) => out.push(ModelEdit::EditDeleteFaces),
        Some(ObjectPayload::Draft(_)) => out.push(ModelEdit::EditDraft),
        Some(ObjectPayload::Fillet(_)) => out.push(ModelEdit::Fillet),
        Some(ObjectPayload::Parameter(_)) => out.push(ModelEdit::Parameters),
        Some(ObjectPayload::DatumAxis(_) | ObjectPayload::DatumPoint(_)) => {
            out.push(ModelEdit::EditPlane)
        }
        Some(ObjectPayload::DatumPlane(plane)) => {
            out.push(ModelEdit::NewSketch);
            if !matches!(plane, ferritecad_document::DatumPlane::Fixed { .. }) {
                out.push(ModelEdit::EditPlane);
            }
        }
        _ => {}
    }
    match source.sketch_start(id) {
        Some(crate::sketch_facts::SketchStart::Built) => {
            out.extend([
                ModelEdit::Sketch,
                ModelEdit::Extrude,
                ModelEdit::Revolve,
                ModelEdit::Loft,
                ModelEdit::Sweep,
                ModelEdit::Helix,
            ]);
        }
        Some(crate::sketch_facts::SketchStart::Stored(_)) => out.push(ModelEdit::Sketch),
        None => {}
    }
    if source
        .cut_features
        .iter()
        .any(|c| c.feature == id && c.refusal.is_none() && c.saved.is_some())
    {
        out.push(ModelEdit::Cut);
    }
    if source
        .expression_slot(id, ferritecad_document::ExpressionSlot::ChamferDistance)
        .is_some()
    {
        out.push(ModelEdit::Chamfer);
    }
    out
}

fn open_editor(
    asked: ModelAction,
    source: &ExtrudeEditSource,
    accepted: &Accepted,
    creates: &mut Creates,
    path: &std::path::Path,
    lang: ferritecad_ui::Language,
) -> bool {
    let id = asked.row.0;
    let opened = match asked.edit {
        ModelEdit::EditMove | ModelEdit::EditScale | ModelEdit::EditCopy => {
            creates.sketch.placement.edit(path, source, id)
        }
        ModelEdit::EditSplit => creates.sketch.split.edit(path, source, id),
        ModelEdit::EditCombine => creates.sketch.combine.edit(path, source, id),
        ModelEdit::EditPipe => creates.sketch.pipe.begin(path, source, Some(id)),
        ModelEdit::EditPlane => creates.sketch.planes.begin(path, source, Some(id)),
        ModelEdit::Sketch => creates
            .sketch
            .viewport
            .begin_with(path, source, accepted, id),
        ModelEdit::Extrude => creates.sketch.sweeps.begin_with(
            path,
            source,
            accepted,
            id,
            crate::sweeps::Kind::Extrude,
        ),
        ModelEdit::Revolve => creates.sketch.sweeps.begin_with(
            path,
            source,
            accepted,
            id,
            crate::sweeps::Kind::Revolve,
        ),
        ModelEdit::Sweep => {
            creates
                .sketch
                .sweeps
                .begin_with(path, source, accepted, id, crate::sweeps::Kind::Sweep)
        }
        ModelEdit::Loft => {
            creates
                .sketch
                .sweeps
                .begin_with(path, source, accepted, id, crate::sweeps::Kind::Loft)
        }
        ModelEdit::Helix => {
            creates
                .sketch
                .sweeps
                .begin_with(path, source, accepted, id, crate::sweeps::Kind::Helix)
        }
        ModelEdit::EditExtrude
        | ModelEdit::EditRevolve
        | ModelEdit::EditLoft
        | ModelEdit::EditSweep
        | ModelEdit::EditHelix => creates
            .sketch
            .sweeps
            .begin_edit(path, source, accepted, asked.row),
        ModelEdit::EditKeepSolids => creates.sketch.keep_solids.begin(id),
        ModelEdit::EditRib => creates.sketch.rib.edit(path, source, asked.row),
        ModelEdit::EditBoss => creates.sketch.boss.edit(path, source, asked.row),
        ModelEdit::EditHole => creates.sketch.holes.edit(path, source, asked.row),
        ModelEdit::Shell
        | ModelEdit::EditShell
        | ModelEdit::Draft
        | ModelEdit::EditDraft
        | ModelEdit::DeleteFaces
        | ModelEdit::EditDeleteFaces
        | ModelEdit::Thread
        | ModelEdit::EditThread
        | ModelEdit::Lip
        | ModelEdit::Snap
        | ModelEdit::Joint
        | ModelEdit::Grid
        | ModelEdit::EditLip
        | ModelEdit::EditHook
        | ModelEdit::EditFingers
        | ModelEdit::EditGrid
        | ModelEdit::EditGroove
        | ModelEdit::EditCatch
        | ModelEdit::EditSockets
        | ModelEdit::MoveFaces
        | ModelEdit::EditMoveFaces => creates
            .sketch
            .shells
            .begin_selected(path, source, id, None, asked.edit),
        ModelEdit::Pattern | ModelEdit::Mirror | ModelEdit::EditPattern | ModelEdit::EditMirror => {
            creates.sketch.patterns.begin(path, source, id, asked.edit)
        }
        ModelEdit::NewSketch => creates
            .sketch
            .viewport
            .begin_new_in(path, source, Some(id), lang),
        ModelEdit::Parameters => creates.sketch.parameters.begin(source),
        ModelEdit::Cut => creates.sketch.cuts.begin_edit(path, source, id),
        ModelEdit::Fillet => creates.sketch.fillets.begin_radius(path, source, id),
        ModelEdit::Chamfer => creates.sketch.chamfers.begin_distance(path, source, id),
    };
    if opened {
        creates.sketch.focus_number = matches!(
            asked.edit,
            ModelEdit::EditExtrude
                | ModelEdit::EditRib
                | ModelEdit::EditShell
                | ModelEdit::EditHole
        );
    }
    if opened
        && !matches!(
            asked.edit,
            ModelEdit::Shell | ModelEdit::Draft | ModelEdit::Pattern | ModelEdit::Mirror
        )
        && let Some(body) = source.body_of(id)
    {
        let target = crate::feature_input::Target::new(source, body, id);
        creates.sketch.preview.set_step(target);
    }
    opened
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    Edit(ModelEdit),
    Rename,
    Delete,
    DeleteWithDependents,
    Suppress,
    Unsuppress,
    Rollback,
    RollToEnd,
}

pub(crate) type Action = ModelAction<Command>;

#[derive(Debug)]
pub(crate) struct Menu {
    tab: u64,
    epoch: u64,
    row: Option<ModelKey>,
    position: egui::Pos2,
}
impl Menu {
    pub(crate) fn new(
        sessions: &Sessions,
        tabs: &mut Tabs,
        row: impl Into<Option<ModelKey>>,
        position: egui::Pos2,
    ) -> Self {
        Self {
            tab: sessions.tab().key(),
            epoch: tabs.model_navigation(sessions.tab()).epoch,
            row: row.into(),
            position,
        }
    }
    pub(crate) fn current(&self, tab: u64, nav: &ferritecad_ui::ModelNavigation) -> bool {
        self.tab == tab && self.epoch == nav.epoch
    }

    pub(crate) fn draw(
        &self,
        ctx: &egui::Context,
        source: &ExtrudeEditSource,
        idle: Availability,
        tools: impl FnOnce(&mut egui::Ui),
    ) -> (Option<Action>, bool) {
        let lang = ferritecad_ui::Language::of(ctx);
        let mut asked = None;
        let mut close = false;
        let area = egui::Area::new(egui::Id::new("model entity commands"))
            .order(egui::Order::Foreground)
            .fixed_pos(self.position)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    tools(ui);
                    if let Some(row) = self.row
                        && let Some(edit) =
                            ferritecad_ui::model_commands(ui, &offers_in(source, row, idle, lang))
                    {
                        asked = Some(ModelAction {
                            tab: self.tab,
                            epoch: self.epoch,
                            row,
                            edit,
                        });
                    }
                    close = ui
                        .button(crate::language::tr!(lang, "Close menu"))
                        .clicked();
                });
            });
        // Dismissed as any menu is: by a click outside it or by Escape.
        close |= area.response.clicked_elsewhere()
            || ctx.input(|input| input.key_pressed(egui::Key::Escape));
        (asked, close)
    }
}

pub(crate) fn picked_row(
    source: &ExtrudeEditSource,
    selection: &ferritecad_scene::Selection,
    catalogue: &[ferritecad_scene::CatalogueEntry],
    snapshot: &ferritecad_viewport::RenderSnapshot,
) -> std::result::Result<Option<ModelKey>, String> {
    use ferritecad_scene::{SceneItem, Selection};
    let meanings = match selection {
        Selection::Nothing => return Ok(None),
        Selection::Definition(_) => &[][..],
        Selection::Face(face) => face.meanings(),
        Selection::Edge(edge) => edge.meanings(),
        Selection::Vertex(vertex) => vertex.meanings(),
    };
    let entry = selection
        .owning_definition(snapshot)
        .and_then(|i| catalogue.get(i))
        .ok_or("The selection belongs to an older picture.")?;
    let (object, body) = match &entry.item {
        SceneItem::Body(body) => (producer(meanings)?, Some(*body)),
        SceneItem::Imported(reference) => {
            let mut imports = source.objects.iter().filter(|o| {
                matches!(
                    &o.payload, ferritecad_document::ObjectPayload::ImportedStep(step)
                        if step.source == reference.source()
                )
            });
            let object = imports
                .next()
                .ok_or("The selected import is no longer in the document.")?;
            if imports.next().is_some() {
                return Err(
                    "Several import objects own this source; the tree selection is unchanged."
                        .into(),
                );
            }
            (object.id, None)
        }
    };
    source
        .model_tree
        .rows
        .iter()
        .find(|r| r.id == (object, body, None))
        .map(|r| Some(r.id))
        .ok_or_else(|| "The producer is not in the displayed model tree.".into())
}

fn producer(meanings: &[ferritecad_scene::EntityMeaning]) -> std::result::Result<ObjectId, String> {
    match meanings {
        [meaning] => Ok(meaning.producer),
        [] => Err(
            "The selected entity has no stored meaning; the tree selection is unchanged.".into(),
        ),
        _ => {
            Err("The selected entity has several meanings; the tree selection is unchanged.".into())
        }
    }
}

pub(crate) fn select_row(
    source: &ExtrudeEditSource,
    navigation: &mut ferritecad_ui::ModelNavigation,
    row: ModelKey,
) {
    let row = if row.1.is_none() {
        source.profiles.get(&row.0).copied().unwrap_or(row)
    } else {
        row
    };
    navigation.selected = Some(row);
    navigation.collapsed.remove(&row);
    let mut parent = source
        .model_tree
        .rows
        .iter()
        .find(|r| r.id == row)
        .and_then(|r| r.parent);
    while let Some(key) = parent {
        navigation.collapsed.remove(&key);
        parent = source
            .model_tree
            .rows
            .iter()
            .find(|r| r.id == key)
            .and_then(|r| r.parent);
    }
}

#[derive(Debug, Default)]
pub(crate) struct Chosen {
    pub(crate) recent: Option<std::path::PathBuf>,
    pub(crate) example: Option<crate::start_page::Example>,
    pub(crate) window: ferritecad_ui::Chosen,
    pub(crate) model: Option<Action>,
    /// One text field submitted by the Parameters form this frame.
    pub(crate) parameter: Option<crate::parameters::Request>,
    pub(crate) tool_refusal: Option<String>,
    pub(crate) confirm_delete: Option<bool>,
}
impl std::ops::Deref for Chosen {
    type Target = ferritecad_ui::Chosen;
    fn deref(&self) -> &Self::Target {
        &self.window
    }
}
impl std::ops::DerefMut for Chosen {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.window
    }
}

impl Command {
    #[cfg(test)]
    fn label(self) -> &'static str {
        self.label_in(ferritecad_ui::Language::English)
    }

    fn label_in(self, lang: ferritecad_ui::Language) -> &'static str {
        match self {
            Self::Edit(edit) => edit.label_in(lang),
            Self::Rename => crate::language::tr!(lang, "Rename…"),
            Self::Delete => crate::language::tr!(lang, "Delete"),
            Self::DeleteWithDependents => crate::language::tr!(lang, "Delete with dependents…"),
            Self::Suppress => crate::language::tr!(lang, "Suppress"),
            Self::Unsuppress => crate::language::tr!(lang, "Unsuppress"),
            Self::Rollback => crate::language::tr!(lang, "Roll back to here"),
            Self::RollToEnd => crate::language::tr!(lang, "Roll to end"),
        }
    }
    fn shortcuts(self) -> &'static [egui::KeyboardShortcut] {
        const DELETE: [egui::KeyboardShortcut; 2] = [
            egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::Delete),
            egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::Backspace),
        ];
        match self {
            Self::Delete => &DELETE,
            Self::Rename => {
                const RENAME: egui::KeyboardShortcut =
                    egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::F2);
                &[RENAME]
            }
            Self::Edit(edit) if !matches!(edit, ModelEdit::Cut) => {
                const EDIT: egui::KeyboardShortcut =
                    egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::Enter);
                &[EDIT]
            }
            Self::Edit(_)
            | Self::DeleteWithDependents
            | Self::Suppress
            | Self::Unsuppress
            | Self::Rollback
            | Self::RollToEnd => &[],
        }
    }
    fn access(
        self,
        source: &ExtrudeEditSource,
        key: Option<ModelKey>,
        idle: Availability,
    ) -> std::result::Result<(), String> {
        if let Access::Parameters { operation } = idle.map_err(str::to_owned)? {
            if !matches!(self, Self::Delete | Self::DeleteWithDependents)
                || !source.objects.iter().any(|o| {
                    Some(o.id) == key.map(|key| key.0)
                        && o.payload.kind() == Some(ObjectKind::Parameter)
                })
            {
                return Err("Close the Parameters form before another command.".into());
            }
            operation.map_err(str::to_owned)?;
        }
        if let Some(reason) = &source.refusal {
            return Err(reason.clone());
        }
        Ok(())
    }
    fn available(
        self,
        source: &ExtrudeEditSource,
        key: ModelKey,
        idle: Availability,
    ) -> std::result::Result<(), String> {
        self.access(source, Some(key), idle)?;
        let row = source
            .model_tree
            .rows
            .iter()
            .find(|r| r.id == key)
            .ok_or("This object is no longer in the displayed model.")?;
        let object = source
            .objects
            .iter()
            .find(|o| o.id == row.id.0)
            .ok_or("This object is no longer in the document.")?;
        match self {
            Self::Edit(edit) => {
                if matches!(
                    edit,
                    ModelEdit::Extrude
                        | ModelEdit::Revolve
                        | ModelEdit::Loft
                        | ModelEdit::Sweep
                        | ModelEdit::Helix
                ) {
                    crate::sweeps::available(source, object)?;
                }
                if matches!(
                    edit,
                    ModelEdit::EditExtrude | ModelEdit::EditRevolve | ModelEdit::EditHelix
                ) {
                    crate::sweeps::edit_available(source, object)?;
                }
                if !actions(source, key).contains(&edit) {
                    return Err("This editor is unavailable for the selected object.".into());
                }
            }
            Self::Rename | Self::Delete | Self::DeleteWithDependents => {}
            Self::Suppress | Self::Unsuppress => {
                if !object.payload.kind().is_some_and(|k| k.is_feature()) || key.1.is_none() {
                    return Err("Only a feature in a Body history can be suppressed.".into());
                }
                if (self == Self::Unsuppress) != object.suppressed {
                    return Err(if object.suppressed {
                        "This feature is already suppressed."
                    } else {
                        "This feature is not suppressed."
                    }
                    .into());
                }
            }
            Self::Rollback => {
                if !object.payload.kind().is_some_and(ObjectKind::is_feature) || key.1.is_none() {
                    return Err("Only a feature in a Body history can be rolled back to.".into());
                }
                let (_, body) = history_body(source, key)
                    .ok_or("Only a feature in a Body history can be rolled back to.")?;
                if body.shown_feature() == Some(object.id) {
                    return Err("The Body already shows this feature.".into());
                }
                if body.tip_feature == Some(object.id) {
                    return Err("This feature ends the history; use Roll to end.".into());
                }
            }
            Self::RollToEnd => {
                let (_, body) = history_body(source, key)
                    .ok_or("Only a Body or a feature in its history can roll to the end.")?;
                if body.rollback.is_none() {
                    return Err("This Body is not rolled back.".into());
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn editing_available(
    source: &ExtrudeEditSource,
    idle: Availability,
) -> std::result::Result<(), String> {
    Command::Edit(ModelEdit::NewSketch).access(source, None, idle)
}

fn history_body(
    source: &ExtrudeEditSource,
    row: ModelKey,
) -> Option<(ObjectId, &ferritecad_document::Body)> {
    let id = match row {
        (_, Some(body), None) => body,
        (object, None, None) => object,
        (_, _, Some(_)) => return None,
    };
    source
        .objects
        .iter()
        .find_map(|object| match &object.payload {
            ferritecad_document::ObjectPayload::Body(body) if object.id == id => Some((id, body)),
            _ => None,
        })
}

#[cfg(test)]
pub(crate) fn offers(
    source: &ExtrudeEditSource,
    row: ModelKey,
    idle: Availability,
) -> Vec<ModelCommand<Command>> {
    offers_in(source, row, idle, ferritecad_ui::Language::English)
}

pub(crate) fn offers_in(
    source: &ExtrudeEditSource,
    row: ModelKey,
    idle: Availability,
    lang: ferritecad_ui::Language,
) -> Vec<ModelCommand<Command>> {
    if source
        .model_tree
        .rows
        .iter()
        .find(|entry| entry.id == row)
        .is_some_and(|entry| matches!(entry.kind.as_str(), "Assembly" | "Instance" | "Mate"))
    {
        return Vec::new();
    }
    actions(source, row)
        .into_iter()
        .filter(|edit| {
            if *edit == ModelEdit::Parameters && matches!(idle, Ok(Access::Parameters { .. })) {
                return false;
            }
            matches!(
                edit,
                ModelEdit::Sketch
                    | ModelEdit::Parameters
                    | ModelEdit::EditExtrude
                    | ModelEdit::EditRevolve
                    | ModelEdit::EditLoft
                    | ModelEdit::EditMove
                    | ModelEdit::EditScale
                    | ModelEdit::EditCopy
                    | ModelEdit::EditSplit
                    | ModelEdit::EditCombine
                    | ModelEdit::EditPlane
                    | ModelEdit::EditPipe
                    | ModelEdit::EditSweep
                    | ModelEdit::EditHelix
                    | ModelEdit::EditPattern
                    | ModelEdit::EditMirror
                    | ModelEdit::EditKeepSolids
                    | ModelEdit::EditRib
                    | ModelEdit::EditBoss
                    | ModelEdit::EditHole
                    | ModelEdit::EditShell
                    | ModelEdit::EditThread
                    | ModelEdit::EditLip
                    | ModelEdit::EditHook
                    | ModelEdit::EditFingers
                    | ModelEdit::EditGrid
                    | ModelEdit::EditGroove
                    | ModelEdit::EditCatch
                    | ModelEdit::EditSockets
                    | ModelEdit::EditMoveFaces
                    | ModelEdit::EditDeleteFaces
                    | ModelEdit::EditDraft
                    | ModelEdit::Cut
                    | ModelEdit::Fillet
                    | ModelEdit::Chamfer
            )
        })
        .map(Command::Edit)
        .chain([
            Command::Rename,
            Command::Delete,
            Command::DeleteWithDependents,
            Command::Suppress,
            Command::Unsuppress,
            Command::Rollback,
            Command::RollToEnd,
        ])
        .map(|command| ModelCommand {
            command,
            label: command.label_in(lang),
            shortcuts: command.shortcuts(),
            available: command
                .available(source, row, idle)
                .map_err(|e| crate::language::phrases::translate_refusal(lang, &e).into_owned()),
        })
        .collect()
}

#[derive(Debug)]
pub(crate) struct Confirmation {
    action: Action,
    version: DocumentVersion,
    objects: Vec<(ObjectId, String, String)>,
}

impl Confirmation {
    // The dependency graph also supplies the names for the refusal. Only the
    // explicit cascade command can ever submit more than one deletion.
    pub(crate) fn check_delete(
        asked: Action,
        launch: Launch,
        sessions: &Sessions,
    ) -> std::result::Result<Launch, String> {
        if asked.edit == Command::Delete
            && let Launch::Apply(version, _) = &launch
        {
            let snapshot = sessions.export_source().ok_or("The document has closed.")?;
            let confirmation =
                Self::read(asked, snapshot.path(), *version).map_err(|e| e.to_string())?;
            if confirmation.objects.len() > 1 {
                return Ok(Launch::Confirm(confirmation));
            }
        }
        Ok(launch)
    }

    fn read(action: Action, path: &std::path::Path, version: DocumentVersion) -> Result<Self> {
        let doc = Document::open_read_only(path)?;
        let labels = ferritecad_document::ObjectLabels::new(&doc.objects()?);
        let objects = doc
            .dependent_closure(action.row.0)?
            .into_iter()
            .map(|id| {
                let row = doc.object(id)?.expect("closure contains stored objects");
                Ok((
                    id,
                    labels.get(id).to_owned(),
                    row.payload.display_kind().to_owned(),
                ))
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            action,
            version,
            objects,
        })
    }
    pub(crate) fn draw(&self, ui: &mut egui::Ui) -> Option<bool> {
        let lang = ferritecad_ui::Language::from_ui(ui);
        if self.action.edit == Command::Delete {
            let target = self.action.row.0;
            let name = self
                .objects
                .iter()
                .find(|row| row.0 == target)
                .map_or(crate::language::tr!(lang, "this object"), |row| {
                    row.1.as_str()
                });
            ui.heading(crate::language::phrases::cannot_delete(lang, name));
            ui.label(crate::language::tr!(
                lang,
                "The following operations need it:"
            ));
            for (_, label, _) in self.objects.iter().filter(|row| row.0 != target) {
                ui.label(label);
            }
            if ui
                .button(Command::DeleteWithDependents.label_in(lang))
                .clicked()
            {
                return Some(true);
            }
            return ui
                .button(crate::language::tr!(lang, "Cancel"))
                .clicked()
                .then_some(false);
        }
        ui.heading(crate::language::tr!(lang, "Delete with dependents"));
        let count = self.objects.len();
        ui.label(crate::language::phrases::delete_objects_question(
            lang, count,
        ));
        for (_, name, kind) in &self.objects {
            let shown_kind = ferritecad_ui::i18n::model_kind(kind, lang);
            ui.label(format!("{name} · {shown_kind}"));
        }
        let mut answer = None;
        ui.horizontal(|ui| {
            if ui.button(crate::language::tr!(lang, "Delete")).clicked() {
                answer = Some(true);
            }
            if ui.button(crate::language::tr!(lang, "Cancel")).clicked() {
                answer = Some(false);
            }
        });
        answer
    }
    pub(crate) fn finish(
        self,
        delete: bool,
        source: Option<&ExtrudeEditSource>,
        sessions: &Sessions,
        tabs: &Tabs,
        idle: Availability,
    ) -> std::result::Result<Option<(DocumentVersion, Vec<EditChange>)>, String> {
        if !delete {
            return Ok(None);
        }
        if self.action.edit != Command::DeleteWithDependents {
            return Err("Confirm deletion with dependents first.".into());
        }
        let source = source.ok_or("The deletion belongs to an older document view.")?;
        self.action.edit.available(source, self.action.row, idle)?;
        current_action(self.action, self.version, sessions, tabs)?;
        Ok(Some((
            self.version,
            self.objects
                .into_iter()
                .map(|(object, _, _)| EditChange::RemoveObject { object })
                .collect(),
        )))
    }
}

fn current_action(
    asked: Action,
    version: DocumentVersion,
    sessions: &Sessions,
    tabs: &Tabs,
) -> std::result::Result<(), String> {
    if asked.tab != sessions.tab().key()
        || !tabs.model_addressed(sessions.tab(), asked)
        || sessions
            .export_source()
            .is_none_or(|s| s.version() != version)
    {
        return Err("The command belongs to an older document view.".into());
    }
    Ok(())
}

pub(crate) enum Launch {
    Opened(bool),
    Confirm(Confirmation),
    Apply(DocumentVersion, Vec<EditChange>),
}

#[cfg(test)]
#[allow(
    clippy::too_many_arguments,
    reason = "route through the existing window owners"
)]
pub(crate) fn launch(
    asked: Action,
    source: &ExtrudeEditSource,
    accepted: &Accepted,
    creates: &mut Creates,
    sessions: &Sessions,
    tabs: &Tabs,
    loads: &Loads,
    exports: &Exports,
    input: &ferritecad_ui::ViewportInput,
    confirming: bool,
) -> std::result::Result<Launch, String> {
    launch_in(
        asked,
        source,
        accepted,
        creates,
        sessions,
        tabs,
        loads,
        exports,
        input,
        confirming,
        ferritecad_ui::Language::English,
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "route through the existing window owners"
)]
pub(crate) fn launch_in(
    asked: Action,
    source: &ExtrudeEditSource,
    accepted: &Accepted,
    creates: &mut Creates,
    sessions: &Sessions,
    tabs: &Tabs,
    loads: &Loads,
    exports: &Exports,
    input: &ferritecad_ui::ViewportInput,
    confirming: bool,
    lang: ferritecad_ui::Language,
) -> std::result::Result<Launch, String> {
    let idle = availability(creates, sessions, tabs, loads, exports, input, confirming);
    asked.edit.available(source, asked.row, idle)?;
    current_action(asked, source.version, sessions, tabs)?;
    match asked.edit {
        Command::Edit(edit) => Ok(Launch::Opened(open_editor(
            ModelAction {
                tab: asked.tab,
                epoch: asked.epoch,
                row: asked.row,
                edit,
            },
            source,
            accepted,
            creates,
            sessions.export_source().expect("checked document").path(),
            lang,
        ))),
        Command::Rename => {
            let path = sessions.export_source().expect("checked document");
            Ok(Launch::Opened(creates.sketch.begin_rename(
                path.path(),
                source,
                asked.row.0,
            )))
        }
        Command::DeleteWithDependents => {
            let snapshot = sessions.export_source().expect("checked document");
            Confirmation::read(asked, snapshot.path(), source.version)
                .map(Launch::Confirm)
                .map_err(|e| e.to_string())
        }
        Command::Delete => Ok(Launch::Apply(
            source.version,
            vec![EditChange::RemoveObject {
                object: asked.row.0,
            }],
        )),
        Command::Suppress | Command::Unsuppress => Ok(Launch::Apply(
            source.version,
            vec![EditChange::SetSuppressed {
                object: asked.row.0,
                suppressed: asked.edit == Command::Suppress,
            }],
        )),
        Command::Rollback | Command::RollToEnd => Ok(Launch::Apply(
            source.version,
            vec![EditChange::SetRollback {
                object: history_body(source, asked.row).expect("available Body").0,
                feature: (asked.edit == Command::Rollback).then_some(asked.row.0),
            }],
        )),
    }
}

impl crate::App {
    /// Choose under the pointer. Open a menu only on a fresh hit. A body may
    /// own the entity even when no single producer can address a tree row.
    ///
    /// One offscreen frame at the camera the window is already using, because
    /// identities are not written on the path a window takes: paying for them
    /// on every frame would be paying continuously for something wanted when
    /// somebody clicks.
    pub(crate) fn choose_at(&mut self, x: f32, y: f32, context: bool) {
        let selected = self.creates.sketch.other.take();
        if !context && selected.is_none() && self.creates.sketch.other.consume_release() {
            return;
        }
        if self.creates.sketch.viewport.active() {
            return;
        }
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let can_pick = !self.sessions.busy() && !self.creates.running();
        if let Some(target) = &mut self.creates.sketch.target
            && target.sketch()
        {
            if !context && can_pick {
                let id = live.scene.sketches.pick(
                    self.input.camera(),
                    [x.into(), y.into()],
                    live.egui.pixels_per_point(),
                );
                self.creates.sketch.region = id.and_then(|(id, curve)| curve.map(|c| (id, c)));
                target.drawing(id.map(|(id, _)| id));
                self.input.request_redraw();
            }
            return;
        }
        if self.creates.sketch.sweeps.choosing_path() {
            if !context && can_pick {
                self.creates.sketch.sweeps.pick(
                    self.input.camera(),
                    egui::pos2(x, y),
                    live.egui.pixels_per_point(),
                );
                self.input.request_redraw();
            }
            return;
        }
        let pipe = self.creates.sketch.pipe.active();
        let planes = self.creates.sketch.planes.active();
        let idle = !self.creates.sketch.active();
        let combining = self.creates.sketch.combine.active();
        let splitting = self.creates.sketch.split.active();
        let placing = self.creates.sketch.placement.active();
        if (pipe || planes || combining || placing || splitting) && (context || !can_pick) {
            return;
        }
        // A plane form uses Shift to prefer sketch geometry over a model edge.
        let picking = pipe
            || planes
            || combining
            || placing
            || splitting
            || self.creates.sketch.picker().is_some();
        let input = live.feature_input.active();
        let measuring = !context && !picking && !input && !self.creates.sketch.assembly.mating();
        if (context && (live.preview.is_some() || input) && !picking) || (input && !picking) {
            return;
        }
        // Rounded rather than truncated, and refused outside the picture: a
        // pointer position is a float in window coordinates and the frame is a
        // grid of pixels.
        let (Ok(x), Ok(y)) = (
            u32::try_from(x.round() as i64),
            u32::try_from(y.round() as i64),
        ) else {
            return;
        };
        let shift = self.modifiers.shift_key();
        if measuring && let Some((picture, visibility)) = &live.preview {
            // During calculation the previous image can still be on screen.
            // Only an installed, matching candidate has geometry to ask.
            let Some(scene) = self.sessions.displayed_trial() else {
                return;
            };
            let Ok((hit, draw)) = live.renderer.placed_hit(
                picture,
                self.input.camera(),
                visibility,
                x,
                y,
                live.egui.pixels_per_point(),
            ) else {
                return;
            };
            let target = crate::dimension::target(
                self.creates.sketch.other.filter(hit),
                draw,
                picture.snapshot(),
                &scene.catalogue,
                &scene.faces,
                &scene.edges,
                &scene.vertices,
            );
            let nav = self.tabs.model_navigation(self.sessions.tab());
            self.sessions.measure_pick(target, shift, nav);
            nav.picture = true;
            self.input.request_redraw();
            return;
        }
        if self.creates.sketch.preview.whole {
            return;
        }
        let other = &mut self.creates.sketch.other;
        if context {
            let at = self.input.region().window((x as f32, y as f32));
            other.context(egui::pos2(at.0, at.1) / live.egui.pixels_per_point());
        }
        let (hit, draw) = if let Some(chosen) = selected {
            chosen
        } else {
            match Self::sample_at(live, &self.input, x as f32, y as f32) {
                Ok((hit, draw)) => {
                    let sample = other.filter(hit);
                    if other.misses_filter(sample) {
                        return;
                    }
                    (sample, draw)
                }
                // A failed pick chooses nothing and changes nothing. The model is
                // still on screen and still correct; the click simply went
                // unanswered.
                Err(error) => {
                    crate::journal::report(format_args!("ferritecad: {error}"));
                    return;
                }
            }
        };

        if can_pick
            && !(context && self.creates.sketch.assembly.mating())
            && (idle
                || self.creates.sketch.assembly.mating()
                || self.creates.sketch.target.is_some())
            && live
                .scene
                .edit_source
                .as_ref()
                .is_some_and(|s| s.assembly.is_some())
        {
            let snapshot = live.scene.prepared.snapshot();
            let selection = crate::selection_at(
                hit,
                snapshot,
                &live.scene.faces,
                &live.scene.edges,
                &live.scene.vertices,
            );
            let nav = self.tabs.model_navigation(self.sessions.tab());
            if self.creates.sketch.assembly.pick(
                &live.scene,
                draw,
                &selection,
                snapshot,
                nav,
                &live.egui,
            ) && !context
                && self.creates.sketch.target.is_none()
            {
                live.scene.selection = selection;
                self.input.request_redraw();
                return;
            }
        }

        if !context && can_pick && self.creates.sketch.patterns.sketch_input().is_some() {
            let at = egui::pos2(x as f32, y as f32);
            if let Some(index) = self.creates.sketch.planes.marker(at) {
                self.creates.sketch.patterns.toggle(index);
                self.input.request_redraw();
                return;
            }
            if (shift || !matches!(hit.hovered(), crate::Hovered::Edge(_)))
                && let Some(r) = self.creates.sketch.planes.curve(at)
            {
                self.creates.sketch.patterns.sketch_curve(r);
                self.input.request_redraw();
                return;
            }
        }
        let datum = live.scene.edit_source.as_ref().and_then(|source| {
            self.creates.sketch.planes.datum_at(
                egui::pos2(x as f32, y as f32),
                self.tabs.model_navigation(self.sessions.tab()),
                source,
            )
        });
        if placing
            && let Some(
                ferritecad_document::DatumReference::Axis { object }
                | ferritecad_document::DatumReference::DatumPoint { object },
            ) = datum
        {
            self.creates.sketch.placement.row(object);
            self.input.request_redraw();
            return;
        }
        if !context
            && can_pick
            && !shift
            && idle
            && datum.is_none()
            && hit.definition() == crate::PickId::NOTHING
            && let Some(source) = &live.scene.edit_source
            && let Some((id, curve)) = live.scene.sketches.pick(
                self.input.camera(),
                [x.into(), y.into()],
                live.egui.pixels_per_point(),
            )
        {
            let nav = self.tabs.model_navigation(self.sessions.tab());
            self.creates.sketch.region = curve.map(|c| (id, c));
            select_row(source, nav, (id, None, None));
            nav.picture = false;
            nav.clear_measurement = true;
            live.scene.selection = ferritecad_scene::Selection::Nothing;
            self.input.request_redraw();
            return;
        }
        if pipe {
            let model = live.feature_input.scene(&live.scene);
            let at = egui::pos2(x as f32, y as f32);
            let point = datum.or_else(|| self.creates.sketch.planes.pipe_point(at));
            self.creates.sketch.pipe.click(
                model,
                model.prepared.snapshot(),
                hit.hovered(),
                point,
                shift,
                at,
                self.input.camera(),
                live.egui.pixels_per_point(),
            );
            self.input.request_redraw();
            return;
        }
        if splitting {
            let model = live.feature_input.scene(&live.scene);
            let hit = hit.hovered();
            let extra = self.creates.sketch.planes.split_input(
                egui::pos2(x as f32, y as f32),
                hit,
                self.tabs.model_navigation(self.sessions.tab()),
            );
            self.creates
                .sketch
                .split
                .click(model, model.prepared.snapshot(), hit, extra);
            self.input.request_redraw();
            return;
        }
        if placing {
            let model = live.feature_input.scene(&live.scene);
            let hit = hit.hovered();
            let extra = self.creates.sketch.planes.placement_input(
                egui::pos2(x as f32, y as f32),
                hit,
                shift,
                self.tabs.model_navigation(self.sessions.tab()),
            );
            self.creates
                .sketch
                .placement
                .click(model, model.prepared.snapshot(), hit, extra);
            self.input.request_redraw();
            return;
        }
        if !context
            && (planes || idle)
            && self.creates.sketch.planes.click(
                &live.scene,
                live.scene.prepared.snapshot(),
                hit.hovered(),
                egui::pos2(x as f32, y as f32),
                self.modifiers.shift_key(),
                self.tabs.model_navigation(self.sessions.tab()),
            )
        {
            if idle {
                let nav = self.tabs.model_navigation(self.sessions.tab());
                if let Some((object, ..)) = nav.selected
                    && let Some(source) = &live.scene.edit_source
                    && (source.axes.contains_key(&object) || source.points.contains_key(&object))
                {
                    self.sessions.measure_pick(
                        Some(ferritecad_scene::ElementRef::Datum {
                            object,
                            axis: source.axes.contains_key(&object),
                        }),
                        shift,
                        nav,
                    );
                } else {
                    nav.clear_measurement = true;
                }
                live.scene.selection = ferritecad_scene::Selection::Nothing;
            }
            self.input.request_redraw();
            return;
        }
        if idle
            && !context
            && let Some(source) = live.scene.edit_source.as_ref()
        {
            let occurrence = draw.and_then(|index| {
                live.scene
                    .faces
                    .occurrence(index, live.scene.prepared.snapshot())
            });
            self.creates.sketch.step.pick(
                source,
                occurrence.filter(|_| hit.face() != ferritecad_viewport::FacePickId::NOTHING),
                *self.input.camera(),
                [x, y],
                live.egui.pixels_per_point(),
            );
        }
        let at = self.input.region().window((x as f32, y as f32));
        let at = egui::pos2(at.0, at.1) / live.egui.pixels_per_point();
        let model = live.feature_input.scene(&live.scene);
        if can_pick
            && self.creates.sketch.group_click(
                model,
                (
                    crate::selection_at(
                        hit,
                        model.prepared.snapshot(),
                        &model.faces,
                        &model.edges,
                        &model.vertices,
                    )
                    .marked(),
                    hit.face(),
                ),
                at,
                context,
                shift,
            )
        {
            self.input.request_redraw();
            return;
        }
        let picker = self.creates.sketch.picker();
        if combining {
            let scene = live.feature_input.scene(&live.scene);
            let snapshot = scene.prepared.snapshot();
            let selection =
                crate::selection_at(hit, snapshot, &scene.faces, &scene.edges, &scene.vertices);
            if let Some(i) = selection.owning_definition(snapshot) {
                self.creates.sketch.combine.click(i);
                self.input.request_redraw();
            }
            return;
        }
        if live.feature_input.active() {
            // Input identities must never become an accepted tree selection.
            if can_pick && let Some(picker) = picker {
                let scene = live.feature_input.scene(&live.scene);
                let selection = crate::selection_at(
                    hit,
                    scene.prepared.snapshot(),
                    &scene.faces,
                    &scene.edges,
                    &scene.vertices,
                );
                picker.click_at(
                    scene,
                    scene.prepared.snapshot(),
                    self.sessions.export_source().map(|s| s.version()),
                    selection.marked(),
                    self.input.camera().pixel_ray([x.into(), y.into()]),
                );
                self.input.request_redraw();
            }
            return;
        }
        if !context && let Some(target) = &mut self.creates.sketch.target {
            if can_pick {
                let scene = &mut live.scene;
                scene.selection = crate::selection_at(
                    hit,
                    scene.prepared.snapshot(),
                    &scene.faces,
                    &scene.edges,
                    &scene.vertices,
                );
                target.picture();
                let nav = self.tabs.model_navigation(self.sessions.tab());
                nav.picture = true;
                nav.clear_measurement = true;
                self.input.request_redraw();
            }
            return;
        }
        let snapshot = live.scene.prepared.snapshot();
        let target = crate::dimension::target(
            hit,
            draw,
            snapshot,
            &live.scene.catalogue,
            &live.scene.faces,
            &live.scene.edges,
            &live.scene.vertices,
        );
        let nav = self.tabs.model_navigation(self.sessions.tab());
        if self.sessions.measure_pick(target, measuring && shift, nav) {
            nav.picture = true;
            self.input.request_redraw();
            return;
        }
        live.scene.selection = crate::selection_at(
            hit,
            snapshot,
            &live.scene.faces,
            &live.scene.edges,
            &live.scene.vertices,
        );
        self.input.request_redraw();
        if !context
            && let Some(picker) = self.creates.sketch.picker()
            && can_pick
        {
            picker.click_at(
                &live.scene,
                snapshot,
                self.sessions.export_source().map(|s| s.version()),
                live.scene.selection.marked(),
                self.input.camera().pixel_ray([x.into(), y.into()]),
            );
        }
        let Some(source) = live.scene.edit_source.as_ref() else {
            return;
        };
        self.tabs.model_navigation(self.sessions.tab()).picture = true;
        // The section identifies the body itself. It has no feature or
        // topology name to resolve through the normal producer lookup.
        let body = if hit.face() == ferritecad_viewport::FacePickId::NOTHING {
            snapshot.definition(hit.definition()).and_then(|i| {
                match live.scene.catalogue.get(i)?.item {
                    ferritecad_scene::SceneItem::Body(id) => Some((id, None, None)),
                    _ => None,
                }
            })
        } else {
            None
        };
        let row = match body.map_or_else(
            || {
                picked_row(
                    source,
                    &live.scene.selection,
                    &live.scene.catalogue,
                    snapshot,
                )
            },
            |key| Ok(Some(key)),
        ) {
            Ok(Some(row)) => {
                select_row(source, self.tabs.model_navigation(self.sessions.tab()), row);
                Some(row)
            }
            Ok(None) => return,
            Err(reason) => {
                self.sessions.status = reason;
                None
            }
        };
        if context
            && (row.is_some()
                || matches!(
                    live.scene.selection,
                    ferritecad_scene::Selection::Face(_) | ferritecad_scene::Selection::Edge(_)
                ))
        {
            let at = self.input.region().window((x as f32, y as f32));
            self.model_menu = Some(Menu::new(
                &self.sessions,
                &mut self.tabs,
                row,
                egui::pos2(at.0, at.1) / live.egui.pixels_per_point(),
            ));
        }
    }
    pub(crate) fn run_model_command(&mut self, asked: Action) {
        let Some(live) = &self.live else {
            return;
        };
        let Some(source) = &live.scene.edit_source else {
            return;
        };
        match launch_in(
            asked,
            source,
            &live.scene.sketches,
            &mut self.creates,
            &self.sessions,
            &self.tabs,
            &self.loads,
            &self.exports,
            &self.input,
            self.model_confirmation.is_some(),
            ferritecad_ui::Language::of(&live.egui),
        )
        .and_then(|launch| Confirmation::check_delete(asked, launch, &self.sessions))
        {
            Ok(Launch::Opened(true)) => self.sessions.status.clear(),
            Ok(Launch::Opened(false)) => {
                self.sessions.status = "The selected editor could not be opened.".into();
            }
            Ok(Launch::Confirm(confirmation)) => {
                self.sessions.status.clear();
                self.model_confirmation = Some(confirmation);
            }
            Ok(Launch::Apply(expected, changes)) => self.apply_model_changes(expected, changes),
            Err(reason) => self.sessions.status = reason,
        }
        self.input.request_redraw();
    }
    fn apply_model_changes(&mut self, expected: DocumentVersion, changes: Vec<EditChange>) {
        let proxy = self.proxy.clone();
        self.sessions
            .apply(expected, changes, move |generation, result| {
                let _ = proxy.send_event(crate::AppEvent::Applied {
                    generation,
                    result: Box::new(result),
                });
            });
    }
    pub(crate) fn confirm_model_deletion(&mut self, delete: bool) {
        let Some(mut confirmation) = self.model_confirmation.take() else {
            return;
        };
        if delete && confirmation.action.edit == Command::Delete {
            confirmation.action.edit = Command::DeleteWithDependents;
            self.model_confirmation = Some(confirmation);
            self.input.request_redraw();
            return;
        }
        let source = self
            .live
            .as_ref()
            .and_then(|live| live.scene.edit_source.as_ref());
        let idle = availability(
            &self.creates,
            &self.sessions,
            &self.tabs,
            &self.loads,
            &self.exports,
            &self.input,
            false,
        );
        match confirmation.finish(delete, source, &self.sessions, &self.tabs, idle) {
            Ok(Some((expected, changes))) => self.apply_model_changes(expected, changes),
            Ok(None) => {}
            Err(reason) => self.sessions.status = reason,
        }
        self.input.request_redraw();
    }
}

#[cfg(test)]
pub(crate) use tests::press_edit;
