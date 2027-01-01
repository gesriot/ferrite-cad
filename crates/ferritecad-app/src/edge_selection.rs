// SPDX-License-Identifier: MIT
//! Durable viewport picks shared by the edge and face lists.
use crate::feature_facts::PickedEntity;
use ferritecad_document::{
    DocumentVersion, EntityKind, EntityReference, ReferenceMeaning, Selection,
};
use ferritecad_scene::EntityMeaning;
use ferritecad_types::ObjectId;
use ferritecad_viewport::{Hovered, Marked, PickId, RenderSnapshot};
use std::collections::BTreeMap;
pub(crate) mod chains;
mod details;
mod history;
pub(crate) mod paint;
pub(crate) use history::History;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Edge,
    Face,
    Vertex,
}

impl Kind {
    fn entity(self) -> EntityKind {
        match self {
            Self::Edge => EntityKind::Edge,
            Self::Face => EntityKind::Face,
            Self::Vertex => EntityKind::Vertex,
        }
    }

    fn missing(self, lang: ferritecad_ui::Language) -> &'static str {
        use crate::language::tr;
        match self {
            Self::Edge => tr!(lang, "select an edge in the viewport first"),
            Self::Face => tr!(lang, "select a face in the viewport first"),
            Self::Vertex => tr!(lang, "select a vertex in the viewport first"),
        }
    }

    /// Resolve one name only in the picture bound to the document being edited.
    pub(crate) fn pick(
        self,
        shown: Option<DocumentVersion>,
        current: Option<DocumentVersion>,
        meanings: Option<&[EntityMeaning]>,
        lang: ferritecad_ui::Language,
    ) -> Result<PickedEntity, String> {
        use crate::language::tr;
        let current = current.ok_or_else(|| tr!(lang, "no open document"))?;
        let shown = shown.ok_or_else(|| tr!(lang, "the scene has no document version"))?;
        if shown != current {
            return Err(tr!(
                lang,
                "the scene is older than the document; wait for the current scene"
            )
            .into());
        }
        Ok(self.reference(self.unique(meanings.ok_or(self.missing(lang))?, lang)?))
    }

    pub(crate) fn unique(
        self,
        names: &[EntityMeaning],
        lang: ferritecad_ui::Language,
    ) -> Result<&EntityMeaning, String> {
        let [meaning] = names else {
            return Err(match (lang, self) {
                (ferritecad_ui::Language::English, _) => format!(
                    "the selected {} has no single stored meaning",
                    self.entity().as_str()
                ),
                (ferritecad_ui::Language::Russian, Self::Edge) => {
                    "у выбранного ребра нет однозначного сохранённого имени".into()
                }
                (ferritecad_ui::Language::Russian, Self::Face) => {
                    "у выбранной грани нет однозначного сохранённого имени".into()
                }
                (ferritecad_ui::Language::Russian, Self::Vertex) => {
                    "у выбранной вершины нет однозначного сохранённого имени".into()
                }
            });
        };
        Ok(meaning)
    }

    /// Allocate a fresh use of the chosen name only when it enters an editor.
    pub(crate) fn reference(self, meaning: &EntityMeaning) -> PickedEntity {
        PickedEntity {
            reference: EntityReference::new(self.meaning(meaning)),
            description: meaning.description.clone(),
        }
    }
    pub(crate) fn meaning(self, meaning: &EntityMeaning) -> ReferenceMeaning {
        ReferenceMeaning {
            producer: meaning.producer,
            kind: self.entity(),
            digest: meaning.digest,
            selection: Selection::One,
        }
    }
}

pub(crate) fn update(
    editor: &mut crate::sketch::Editor,
    scene: &crate::LiveScene<crate::PreparedSnapshot>,
    sessions: &crate::sessions::Sessions,
    can_begin: bool,
    keep_ready: bool,
    apply: [bool; 2],
    add: [bool; 2],
) {
    editor.keep_solids.update(scene, sessions, keep_ready);
    editor.split.bind(&scene.catalogue);
    editor.combine.bind(
        &scene.catalogue,
        scene.hovered.definition(scene.prepared.snapshot()),
    );
    let fillet = editor.fillets.feature();
    let whole = editor.preview.whole;
    if let Some(picker) = editor.picker() {
        picker.view_only = whole;
        if whole {
            picker.pending.clear();
            picker.pointer = Hovered::Nothing;
        } else if picker.blocked.is_none() {
            picker.bind(scene, sessions.export_source().map(|s| s.version()));
            if let Some(feature) = fillet {
                picker.bind_rounds(feature, sessions.displayed_trial());
            }
        }
    }
    editor.shells.bind_stock(scene, scene.prepared.snapshot());
    editor.fillets.set_session(can_begin, apply[0]);
    editor.chamfers.set_session(can_begin, apply[1]);
    editor.fillets.set_add(add[0]);
    editor.chamfers.set_add(add[1]);
}

/// Freeze producer labels with the version the form edits.
#[derive(Debug, Clone)]
pub(crate) struct Labels(ferritecad_document::ObjectLabels);

impl Labels {
    pub(crate) fn new(source: &crate::sketch_facts::Source) -> Self {
        Self(source.model_tree.labels.clone())
    }
    pub(crate) fn describe(&self, entry: &PickedEntity) -> String {
        self.0.reference(entry.reference)
    }
}

impl crate::sketch::Editor {
    pub(crate) fn input_picker(&mut self) -> Option<&mut Picker> {
        self.fillets
            .picker()
            .or_else(|| self.boss.picker())
            .or_else(|| self.shells.picker())
            .or_else(|| self.patterns.input_picker())
    }

    pub(crate) fn picker(&mut self) -> Option<&mut Picker> {
        self.fillets
            .picker()
            .or_else(|| self.chamfers.picker())
            .or_else(|| self.boss.picker())
            .or_else(|| self.step.picker())
            .or_else(|| self.shells.picker())
            .or_else(|| self.patterns.picker())
    }
}

pub(crate) type Ray = ([f64; 3], [f64; 3]);
type Choice = Result<PickedEntity, String>;

/// A draft owns its input, including the keyboard cursor. The index belongs
/// only to the accepted snapshot and never follows the preview picture.
#[derive(Debug, Clone)]
pub(crate) struct Picker {
    pub(crate) target: Option<crate::feature_input::Target>,
    pub(crate) blocked: Option<String>,
    version: DocumentVersion,
    body: ObjectId,
    primary: Kind,
    pub(crate) vertex: bool,
    picture: Option<PickId>,
    suggestions: Option<Vec<Vec<ReferenceMeaning>>>,
    outlines: BTreeMap<(usize, u32), Vec<[u32; 2]>>,
    face_owners: Option<BTreeMap<ReferenceMeaning, ObjectId>>,
    names: BTreeMap<ReferenceMeaning, Marked>,
    choices: [Vec<ReferenceMeaning>; 3],
    cursor: [usize; 3],
    /// Clicks since the last drawn frame, in order. A slow frame can bring several.
    pending: Vec<(Kind, Choice)>,
    face_click: Option<(EntityReference, Ray)>,
    groups: Vec<(chains::Batch, Option<Marked>)>,
    pointer: Hovered,
    hot: Option<Marked>,
    marks: Vec<Marked>,
    stale: bool,
    view_only: bool,
    lang: ferritecad_ui::Language,
    rounds: Option<Rounds>,
}

/// Only names cross the boundary between the picker and a preview.
/// The two pictures have independent, transient pick IDs.
#[derive(Clone, Debug)]
struct Rounds {
    picture: Option<PickId>,
    faces: Vec<(
        ferritecad_viewport::EdgePickId,
        ferritecad_viewport::FacePickId,
    )>,
}

impl Picker {
    pub(crate) fn bind_rounds(
        &mut self,
        feature: ObjectId,
        trial: Option<&ferritecad_scene::LoadedScene>,
    ) {
        let Some(trial) = trial else {
            self.rounds = None;
            return;
        };
        let snapshot = &trial.snapshot;
        let picture = snapshot.pick_of(0);
        if self.rounds.as_ref().is_some_and(|r| r.picture == picture) {
            return;
        }
        let mut faces = Vec::new();
        if let Some(index) = trial.catalogue.iter().position(
            |row| matches!(row.item, ferritecad_scene::SceneItem::Body(id) if id == self.body),
        ) {
            let inputs: BTreeMap<_, _> = self
                .names
                .iter()
                .filter_map(|(meaning, mark)| {
                    let Marked::Edge(edge) = mark else {
                        return None;
                    };
                    Some((
                        ferritecad_scene::fillet_face_digest(feature, meaning.digest),
                        *edge,
                    ))
                })
                .collect();
            for ordinal in 0..snapshot.meshes()[index].face_count() {
                if let Some(face) = snapshot.face_of(index, ordinal)
                    && let [name] = trial.faces.of(face, snapshot)
                    && let Some(&edge) = inputs.get(&name.digest)
                {
                    faces.push((edge, face));
                }
            }
        }
        self.rounds = Some(Rounds { picture, faces });
    }

    #[cfg(test)]
    pub(crate) fn highlighted(&self) -> Option<Marked> {
        self.hot
    }

    #[cfg(test)]
    pub(crate) fn round_for_test(
        &self,
        meaning: ReferenceMeaning,
    ) -> Option<(
        ferritecad_viewport::EdgePickId,
        ferritecad_viewport::FacePickId,
    )> {
        let mark = self.names.get(&meaning)?;
        self.rounds
            .as_ref()?
            .faces
            .iter()
            .copied()
            .find(|(edge, _)| *mark == Marked::Edge(*edge))
    }

    pub(crate) fn round_input(
        &self,
        snapshot: &RenderSnapshot,
        hit: crate::Hit,
    ) -> Option<Hovered> {
        let rounds = self
            .rounds
            .as_ref()
            .filter(|r| !self.view_only && r.picture == snapshot.pick_of(0))?;
        let mut adjacent = None;
        for &(edge, face) in &rounds.faces {
            if hit.face() == face {
                return Some(Hovered::Edge(edge));
            }
            if snapshot.edge_bounds_face(hit.edge(), face) {
                adjacent = Some(Hovered::Edge(edge));
            }
        }
        adjacent
    }

    pub(crate) fn body(&self) -> ObjectId {
        self.body
    }

    pub(crate) fn mark(&mut self, meaning: ReferenceMeaning) {
        if let Some(mark) = self.names.get(&meaning) {
            self.marks.push(*mark);
        }
    }

    pub(crate) fn new(version: DocumentVersion, body: ObjectId, primary: Kind) -> Self {
        Self {
            version,
            body,
            primary,
            target: None,
            blocked: None,
            vertex: false,
            picture: None,
            suggestions: None,
            outlines: Default::default(),
            face_owners: None,
            names: Default::default(),
            choices: Default::default(),
            cursor: [0; 3],
            pending: Vec::new(),
            face_click: None,
            groups: Vec::new(),
            pointer: Hovered::Nothing,
            hot: None,
            marks: Vec::new(),
            stale: false,
            view_only: false,
            lang: ferritecad_ui::Language::English,
            rounds: None,
        }
    }

    pub(crate) fn across_bodies(mut self, enabled: bool) -> Self {
        self.face_owners = enabled.then(BTreeMap::new);
        self
    }
    pub(crate) fn face_owner(&self, face: ReferenceMeaning) -> Option<ObjectId> {
        self.face_owners.as_ref()?.get(&face).copied()
    }
    pub(crate) fn suggest_details(mut self, enabled: bool) -> Self {
        self.suggestions = enabled.then(Vec::new);
        self
    }

    pub(crate) fn editing(
        mut self,
        source: &crate::sketch_facts::Source,
        feature: Option<ObjectId>,
    ) -> Self {
        self.target = feature.map(|id| crate::feature_input::Target::new(source, self.body, id));
        self
    }

    pub(crate) fn block(&mut self, reason: String) {
        self.blocked = Some(reason);
        if let Some(groups) = &mut self.suggestions {
            groups.clear();
        }
        self.names.clear();
        self.choices.iter_mut().for_each(Vec::clear);
        self.outlines.clear();
        self.pending.clear();
        self.picture = None;
    }

    pub(crate) fn set_lang(&mut self, lang: ferritecad_ui::Language) {
        self.lang = lang;
    }

    pub(crate) fn status(&self, ui: &mut egui::Ui) {
        if self.view_only {
            return;
        }
        let lang = ferritecad_ui::Language::from_ui(ui);
        if let Some(target) = self.target {
            ui.small(target.hint(lang));
        }
        if let Some(text) = &self.blocked {
            ui.label(text);
        }
    }

    fn bind(
        &mut self,
        scene: &crate::LiveScene<crate::PreparedSnapshot>,
        current: Option<DocumentVersion>,
    ) {
        self.bind_snapshot(scene, scene.prepared.snapshot(), current);
    }

    pub(crate) fn bind_snapshot<P>(
        &mut self,
        scene: &crate::LiveScene<P>,
        snapshot: &RenderSnapshot,
        current: Option<DocumentVersion>,
    ) {
        self.pointer = scene.hovered;
        self.stale = current != Some(self.version)
            || scene.edit_source.as_ref().map(|s| s.version) != current;
        let picture = snapshot.pick_of(0);
        if self.stale || self.picture != picture {
            self.rounds = None;
            if !self.pending.is_empty() {
                self.pending = vec![(self.primary, Err(Self::stale_msg(self.lang).into()))];
            }
            if let Some(groups) = &mut self.suggestions {
                groups.clear();
            }
            self.names.clear();
            self.outlines.clear();
            if let Some(owners) = &mut self.face_owners {
                owners.clear();
            }
            self.choices.iter_mut().for_each(Vec::clear);
            self.picture = None;
        }
        if self.stale || self.picture.is_some() {
            return;
        }
        self.picture = picture;
        // Index each named entity once on opening the form, not for every motion.
        for (definition, entry) in scene.catalogue.iter().enumerate() {
            let ferritecad_scene::SceneItem::Body(body) = entry.item else {
                continue;
            };
            if self.face_owners.is_none() && body != self.body {
                continue;
            }
            let Some(mesh) = snapshot.meshes().get(definition) else {
                continue;
            };
            if self.primary == Kind::Face {
                self.index_body_faces(snapshot, definition, &scene.faces, body);
            } else {
                self.index_edges(snapshot, definition, &scene.edges);
                for i in 0..mesh.corner_count().unwrap_or_default() {
                    if let Some(id) = snapshot.vertex_of(definition, i) {
                        self.index(
                            Kind::Vertex,
                            Marked::Vertex(id),
                            scene.vertices.of(id, snapshot),
                        );
                    }
                }
            }
        }
    }

    pub(crate) fn index_edges(
        &mut self,
        snapshot: &RenderSnapshot,
        definition: usize,
        edges: &ferritecad_scene::EdgeNames,
    ) {
        let mesh = &snapshot.meshes()[definition];
        for i in 0..mesh.edge_count().unwrap_or_default() {
            if let Some(id) = snapshot.edge_of(definition, i) {
                self.index(Kind::Edge, Marked::Edge(id), edges.of(id, snapshot));
            }
        }
    }

    pub(crate) fn index_body_faces(
        &mut self,
        snapshot: &RenderSnapshot,
        definition: usize,
        faces: &ferritecad_scene::FaceNames,
        body: ObjectId,
    ) {
        let first = self.choices[Kind::Face as usize].len();
        self.index_faces(snapshot, definition, faces);
        if let Some(owners) = &mut self.face_owners {
            for &name in &self.choices[Kind::Face as usize][first..] {
                owners.insert(name, body);
            }
        }
    }

    pub(crate) fn index_faces(
        &mut self,
        snapshot: &RenderSnapshot,
        definition: usize,
        faces: &ferritecad_scene::FaceNames,
    ) {
        let mesh = &snapshot.meshes()[definition];
        // Boundary pairs already belong to one face in the packed mesh.
        for pair in mesh.line_indices().as_chunks::<2>().0 {
            let face = mesh.faces_of_vertices()[pair[0] as usize];
            self.outlines
                .entry((definition, face))
                .or_default()
                .push([pair[0], pair[1]]);
        }
        if let Some(groups) = &mut self.suggestions {
            for group in details::groups(mesh)
                .into_iter()
                .filter(|g| g.faces.len() > 1)
            {
                let names: Option<Vec<_>> = group
                    .faces
                    .into_iter()
                    .map(|i| {
                        let id = snapshot.face_of(definition, i)?;
                        Kind::Face
                            .unique(faces.of(id, snapshot), ferritecad_ui::Language::English)
                            .ok()
                            .map(|name| Kind::Face.meaning(name))
                    })
                    .collect();
                if let Some(names) = names {
                    groups.push(names);
                }
            }
        }
        for i in 0..mesh.face_count() {
            if let Some(id) = snapshot.face_of(definition, i) {
                self.index(Kind::Face, Marked::Face(id), faces.of(id, snapshot));
            }
        }
    }

    fn index(&mut self, kind: Kind, mark: Marked, names: &[EntityMeaning]) {
        if let [name] = names {
            let key = kind.meaning(name);
            self.names.insert(key, mark);
            self.choices[kind as usize].push(key);
        }
    }

    fn stale_msg(lang: ferritecad_ui::Language) -> &'static str {
        crate::language::tr!(
            lang,
            "The document changed. Reopen this form to pick geometry."
        )
    }

    pub(crate) fn owns(
        &self,
        hit: Hovered,
        scene: &crate::LiveScene<crate::PreparedSnapshot>,
    ) -> bool {
        let snapshot = scene.prepared.snapshot();
        let (kind, names, mark) = match hit {
            Hovered::Edge(id) => (Kind::Edge, scene.edges.of(id, snapshot), Marked::Edge(id)),
            Hovered::Face(id) => (Kind::Face, scene.faces.of(id, snapshot), Marked::Face(id)),
            Hovered::Vertex(id) => (
                Kind::Vertex,
                scene.vertices.of(id, snapshot),
                Marked::Vertex(id),
            ),
            _ => return false,
        };
        matches!(names,[name] if self.names.get(&kind.meaning(name)) == Some(&mark))
    }

    pub(crate) fn mismatch(
        &self,
        hit: Hovered,
        lang: ferritecad_ui::Language,
    ) -> Option<&'static str> {
        use crate::language::tr;
        match (self.primary, hit) {
            (Kind::Face, Hovered::Face(_))
            | (Kind::Edge, Hovered::Edge(_))
            | (Kind::Vertex, Hovered::Vertex(_)) => None,
            (_, Hovered::Vertex(_)) if self.vertex => None,
            (Kind::Edge, _) if self.vertex => Some(tr!(lang, "Click an edge or its start vertex.")),
            (Kind::Edge, _) => Some(tr!(lang, "Click edges on this body.")),
            (Kind::Face, _) => Some(tr!(lang, "Click faces on this body.")),
            (Kind::Vertex, _) => Some(tr!(lang, "Click a start vertex.")),
        }
    }

    pub(crate) fn named_faces(
        &self,
    ) -> impl Iterator<Item = (ReferenceMeaning, ferritecad_viewport::FacePickId)> + '_ {
        self.choices[Kind::Face as usize]
            .iter()
            .filter_map(|&key| Some((key, self.face(key)?)))
    }

    pub(crate) fn ray(&self, face: EntityReference) -> Option<Ray> {
        self.face_click
            .filter(|(f, _)| *f == face)
            .map(|(_, ray)| ray)
    }

    #[cfg(test)]
    pub(crate) fn click(
        &mut self,
        scene: &crate::LiveScene<crate::PreparedSnapshot>,
        current: Option<DocumentVersion>,
        mark: Marked,
    ) {
        self.click_at(scene, scene.prepared.snapshot(), current, mark, None);
    }

    /// Bind the ray to this use of the name. Keyboard choices have no pixel.
    pub(crate) fn click_at<P>(
        &mut self,
        scene: &crate::LiveScene<P>,
        snapshot: &RenderSnapshot,
        current: Option<DocumentVersion>,
        mark: Marked,
        ray: Option<Ray>,
    ) {
        let shown = scene.edit_source.as_ref().map(|s| s.version);
        if self.view_only || self.blocked.is_some() {
            return;
        }
        let mut kind = self.primary;
        let lang = self.lang;
        let choice = (|| {
            use crate::language::tr;
            if shown != current
                || current != Some(self.version)
                || self.picture != snapshot.pick_of(0)
            {
                return Err(Self::stale_msg(lang).into());
            }
            let names = match mark {
                Marked::Nothing => {
                    return Err(tr!(lang, "Click the model to choose geometry.").into());
                }
                Marked::Vertex(id) if self.vertex || kind == Kind::Vertex => {
                    kind = Kind::Vertex;
                    scene.vertices.of(id, snapshot)
                }
                Marked::Edge(id) if kind == Kind::Edge => scene.edges.of(id, snapshot),
                Marked::Face(id) if kind == Kind::Face => scene.faces.of(id, snapshot),
                _ => {
                    return Err(match kind {
                        Kind::Edge if self.vertex => {
                            tr!(lang, "Choose an edge or its start vertex.")
                        }
                        Kind::Edge => tr!(lang, "Choose an edge on the original body."),
                        Kind::Face => tr!(lang, "Choose a face on the original body."),
                        Kind::Vertex => tr!(lang, "Choose the start vertex."),
                    }
                    .into());
                }
            };
            let item = kind.pick(shown, current, Some(names), lang)?;
            if self.names.get(&item.reference.meaning) != Some(&mark) {
                return Err(tr!(lang, "Choose geometry on this body.").into());
            }
            if kind == Kind::Face {
                self.face_click = ray.map(|r| (item.reference, r));
            }
            Ok(item)
        })();
        self.receive(kind, choice);
    }

    pub(crate) fn receive(&mut self, kind: Kind, choice: Choice) {
        self.pending.push((kind, choice));
    }

    pub(crate) fn begin_frame(&mut self) {
        self.marks.clear();
        self.hot = None;
    }

    /// Tab focuses this hint. Browse the accepted names with the arrows.
    pub(crate) fn input(&mut self, ui: &mut egui::Ui, kind: Kind) -> Vec<Choice> {
        let lang = ferritecad_ui::Language::from_ui(ui);
        self.lang = lang;
        if self.view_only || self.blocked.is_some() {
            return Vec::new();
        }
        use crate::language::tr;
        use egui::{Key, Modifiers};
        let label = match kind {
            Kind::Edge => tr!(lang, "Click an edge in the viewport"),
            Kind::Face => tr!(lang, "Click a face in the viewport"),
            Kind::Vertex => tr!(lang, "Click the start vertex in the viewport"),
        };
        let response = ui
            .add(egui::Label::new(label).sense(egui::Sense::focusable_noninteractive()))
            .on_hover_text(tr!(
                lang,
                "Tab to focus. Left and Right browse. Enter or Space selects or removes."
            ));
        let clicks: Vec<_> = self
            .pending
            .extract_if(.., |(k, _)| *k == kind)
            .map(|(_, pick)| pick)
            .collect();
        if !clicks.is_empty() || !response.has_focus() || !ui.is_enabled() {
            return clicks;
        }
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            )
        });
        let (back, next, select) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowLeft),
                i.consume_key(Modifiers::NONE, Key::ArrowRight),
                i.consume_key(Modifiers::NONE, Key::Enter)
                    || i.consume_key(Modifiers::NONE, Key::Space),
            )
        });
        let options = &self.choices[kind as usize];
        if options.is_empty() {
            let reason = if self.stale {
                Self::stale_msg(lang)
            } else {
                tr!(lang, "No named geometry available.")
            };
            return select.then(|| Err(reason.to_owned())).into_iter().collect();
        }
        let index = &mut self.cursor[kind as usize];
        *index = (*index + options.len() + usize::from(next) - usize::from(back)) % options.len();
        let meaning = options[*index];
        self.hot = Some(self.names[&meaning]);
        ui.small(format!(
            "{} / {}   {}",
            *index + 1,
            options.len(),
            tr!(lang, "Left or Right to browse, Enter to choose")
        ));
        select
            .then(|| {
                Ok(PickedEntity {
                    reference: EntityReference::new(meaning),
                    description: kind.entity().as_str().to_owned(),
                })
            })
            .into_iter()
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn highlight(&self) -> Option<Marked> {
        self.hot
    }

    pub(crate) fn edge(&self, edge: ReferenceMeaning) -> Option<ferritecad_viewport::EdgePickId> {
        if self.stale || self.blocked.is_some() || self.view_only {
            return None;
        }
        match self.names.get(&edge)? {
            Marked::Edge(id) => Some(*id),
            _ => None,
        }
    }

    pub(crate) fn face(&self, face: ReferenceMeaning) -> Option<ferritecad_viewport::FacePickId> {
        if self.stale || self.blocked.is_some() {
            return None;
        }
        match self.names.get(&face)? {
            Marked::Face(id) => Some(*id),
            _ => None,
        }
    }

    // Only highlight a unique, complete geometry label in this input picture.
    // The part name alone can refer to several different faces.
    pub(crate) fn obstruction(&mut self, labels: &Labels, message: &str) {
        let Some((_, tail)) = message.split_once("cannot move past ") else {
            return;
        };
        let mut matches = self.names.iter().filter_map(|(key, mark)| {
            let name = labels.0.geometry(key.producer, key.kind, key.digest)?;
            tail.strip_prefix(name)?.starts_with(':').then_some(*mark)
        });
        if let Some(one) = matches.next()
            && matches.next().is_none()
        {
            self.hot = Some(one);
        }
    }

    pub(crate) fn direct(
        &mut self,
        ui: &mut egui::Ui,
        entries: &mut Vec<PickedEntity>,
        refusal: &mut Option<String>,
        labels: &Labels,
        page: &mut usize,
    ) -> bool {
        let mut changed = consume(ui, Kind::Face, entries, self, refusal);
        if changed {
            *page = entries.len().saturating_sub(1)
        }
        let picked = |key: &ReferenceMeaning| entries.iter().any(|e| e.reference.meaning == *key);
        let suggestion = self
            .suggestions
            .iter()
            .flatten()
            .find(|g| g.iter().any(picked) && !g.iter().all(picked));
        let lang = ferritecad_ui::Language::from_ui(ui);
        if let Some(group) = suggestion {
            let label = match lang {
                ferritecad_ui::Language::English => {
                    format!("Select group ({} faces)", group.len())
                }
                ferritecad_ui::Language::Russian => {
                    let word = match ferritecad_ui::plural_ru(group.len() as u64) {
                        ferritecad_ui::PluralRu::One => "грань",
                        ferritecad_ui::PluralRu::Few => "грани",
                        ferritecad_ui::PluralRu::Many => "граней",
                    };
                    format!("Выбрать группу ({} {word})", group.len())
                }
            };
            let suggest = ui.button(label);
            if suggest.hovered() || suggest.has_focus() {
                self.marks
                    .extend(group.iter().filter_map(|m| self.names.get(m).copied()));
            }
            if suggest.clicked() {
                for &meaning in group {
                    if !entries.iter().any(|e| e.reference.meaning == meaning) {
                        entries.push(PickedEntity {
                            reference: EntityReference::new(meaning),
                            description: String::new(),
                        });
                    }
                }
                changed = true;
            }
        }
        if entries.is_empty() {
            return changed;
        }
        *page = (*page).min(entries.len() - 1);
        let mut remove = false;
        ui.horizontal(|ui| {
            if entries.len() > 1 {
                if ui.button("‹").clicked() {
                    *page = (*page + entries.len() - 1) % entries.len()
                }
                ui.label(format!("{} / {}", *page + 1, entries.len()));
                if ui.button("›").clicked() {
                    *page = (*page + 1) % entries.len()
                }
            }
            remove = ui
                .button(crate::language::tr!(lang, "Remove face"))
                .clicked();
        });
        if remove {
            entries.remove(*page);
            changed = true;
        }
        if changed {
            *refusal = None
        }
        for (i, item) in entries.iter().enumerate() {
            if i == (*page).min(entries.len() - 1) {
                self.row(ui, item, labels.describe(item));
            } else if let Some(mark) = self.names.get(&item.reference.meaning) {
                self.marks.push(*mark)
            }
        }
        changed
    }

    pub(crate) fn row(&mut self, ui: &mut egui::Ui, item: &PickedEntity, text: String) {
        let mark = self
            .names
            .get(&item.reference.meaning)
            .copied()
            .filter(|_| !self.view_only);
        let pointer = match self.pointer {
            Hovered::Edge(id) => Some(Marked::Edge(id)),
            Hovered::Face(id) => Some(Marked::Face(id)),
            Hovered::Vertex(id) => Some(Marked::Vertex(id)),
            _ => None,
        };
        let active = mark.is_some() && (mark == pointer || mark == self.hot);
        let response = crate::references::row(ui, &text, active);
        if response.clicked()
            && !self.stale
            && let Some(mark) = mark
        {
            crate::references::zoom(ui, mark);
        }
        if let Some(mark) = mark {
            self.marks.push(mark);
            if response.hovered() || active {
                self.hot = Some(mark);
            }
        }
    }
}

/// Every click is consumed once, before both preview and Apply read the list.
fn consume(
    ui: &mut egui::Ui,
    kind: Kind,
    entries: &mut Vec<PickedEntity>,
    picker: &mut Picker,
    refusal: &mut Option<String>,
) -> bool {
    let mut changed = false;
    for choice in picker.input(ui, kind) {
        match choice {
            Ok(item) => {
                toggle(entries, item);
                *refusal = None;
                changed = true;
            }
            Err(reason) => *refusal = Some(reason),
        }
    }
    changed |= picker.expand(kind, entries, refusal);
    let lang = ferritecad_ui::Language::from_ui(ui);
    ui.horizontal(|ui| {
        ui.label(match lang {
            ferritecad_ui::Language::English => format!("{} selected", entries.len()),
            ferritecad_ui::Language::Russian => format!("Выбрано: {}", entries.len()),
        });
        if ui
            .add_enabled(
                !entries.is_empty(),
                egui::Button::new(crate::language::tr!(lang, "Clear")),
            )
            .clicked()
        {
            entries.clear();
            *refusal = None;
            changed = true;
        }
    });
    changed
}

pub(crate) fn draw(
    ui: &mut egui::Ui,
    kind: Kind,
    entries: &mut Vec<PickedEntity>,
    picker: &mut Picker,
    refusal: &mut Option<String>,
    labels: &Labels,
) -> bool {
    let lang = ferritecad_ui::Language::from_ui(ui);
    let mut changed = consume(ui, kind, entries, picker, refusal);
    let mut removed = None;
    for (index, entry) in entries.iter().enumerate() {
        ui.horizontal(|ui| {
            let label = match kind {
                Kind::Edge => crate::language::tr!(lang, "Remove edge"),
                Kind::Face => crate::language::tr!(lang, "Remove face"),
                Kind::Vertex => crate::language::tr!(lang, "Remove vertex"),
            };
            let button = ui.push_id(index, |ui| ui.button(label)).inner;
            if button.clicked() {
                removed = Some(index);
            }
            let text = labels.describe(entry);
            let text = if kind == Kind::Edge {
                format!("{}. {text}", index + 1)
            } else {
                text
            };
            picker.row(ui, entry, text);
            if button.hovered() {
                picker.hot = picker.names.get(&entry.reference.meaning).copied();
            }
        });
    }
    if let Some(index) = removed {
        entries.remove(index);
        *refusal = None;
        changed = true;
    }
    changed
}

fn toggle(entries: &mut Vec<PickedEntity>, item: PickedEntity) {
    if let Some(i) = entries
        .iter()
        .position(|e| e.reference.meaning == item.reference.meaning)
    {
        entries.remove(i);
    } else {
        entries.push(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Key, RawInput};

    #[test]
    fn tab_and_arrows_choose_and_remove_an_edge_without_a_mouse() {
        let (_dir, path, src) = crate::fillets::tests::session_apply::fixture(0);
        let mut form = crate::fillets::Editor::default();
        assert!(form.begin(&path, &src, src.fillet_bodies[0].body));
        let picker = form.picker().expect("picker");
        let ctx = egui::Context::default();
        let mut list = Vec::new();
        let points = [[33., 3.25], [-4.5, 15.5]];
        let names = points.map(|point| {
            crate::feature_tests::fixture_corner(&src, point)
                .reference
                .meaning
        });
        for name in names {
            picker.names.insert(name, Marked::Nothing);
            picker.choices[Kind::Edge as usize].push(name);
        }
        let labels = Labels::new(&src);
        let mut send = |key: Option<Key>| {
            let events = key
                .into_iter()
                .map(|key| Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                })
                .collect();
            let mut output = ctx.run_ui(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    picker.begin_frame();
                    draw(ui, Kind::Edge, &mut list, picker, &mut None, &labels);
                },
            );
            output.textures_delta.clear();
            list.iter().map(|v| v.reference.meaning).collect::<Vec<_>>()
        };
        send(None);
        send(Some(Key::Tab));
        send(None);
        send(Some(Key::ArrowRight));
        assert_eq!(send(Some(Key::Enter)), [names[1]]);
        assert_eq!(send(None), [names[1]]);
        assert!(send(Some(Key::Space)).is_empty());
        send(Some(Key::ArrowLeft));
        assert_eq!(send(Some(Key::Enter)), [names[0]]);
    }

    #[test]
    fn two_clicks_before_a_frame_both_change_the_list() {
        let (_dir, path, src) = crate::fillets::tests::session_apply::fixture(0);
        let mut form = crate::fillets::Editor::default();
        assert!(form.begin(&path, &src, src.fillet_bodies[0].body));
        let picker = form.picker().expect("picker");
        let labels = Labels::new(&src);
        let [a, b] = [[33., 3.25], [-4.5, 15.5]].map(|point| PickedEntity {
            reference: crate::feature_tests::fixture_corner(&src, point).reference,
            description: String::new(),
        });
        let mut list = Vec::new();
        let ctx = egui::Context::default();
        for (clicks, left) in [
            (vec![&a, &b], vec![&a, &b]),
            (vec![&a, &a], vec![&b, &a]),
            (vec![&b, &a], vec![]),
        ] {
            for item in clicks {
                picker.receive(Kind::Edge, Ok(item.clone()));
            }
            let mut output = ctx.run_ui(RawInput::default(), |ui| {
                draw(ui, Kind::Edge, &mut list, picker, &mut None, &labels);
            });
            output.textures_delta.clear();
            assert_eq!(
                list.iter().map(|v| v.reference.meaning).collect::<Vec<_>>(),
                left.iter().map(|v| v.reference.meaning).collect::<Vec<_>>()
            );
        }
    }
}
