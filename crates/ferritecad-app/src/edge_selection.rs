// SPDX-License-Identifier: MIT
//! Durable viewport picks shared by the edge and face lists.
use crate::feature_facts::PickedEntity;
use ferritecad_document::{
    DocumentVersion, EntityKind, EntityReference, ReferenceMeaning, Selection,
};
use ferritecad_scene::EntityMeaning;
use ferritecad_viewport::Marked;

#[derive(Clone, Copy)]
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

    fn missing(self) -> &'static str {
        match self {
            Self::Edge => "select an edge in the viewport first",
            Self::Face => "select a face in the viewport first",
            Self::Vertex => "select a vertex in the viewport first",
        }
    }

    /// Resolve one name only in the picture bound to the document being edited.
    pub(crate) fn pick(
        self,
        shown: Option<DocumentVersion>,
        current: Option<DocumentVersion>,
        meanings: Option<&[EntityMeaning]>,
    ) -> Result<PickedEntity, String> {
        let current = current.ok_or("no open document")?;
        let shown = shown.ok_or("the scene has no document version")?;
        if shown != current {
            return Err("the scene is older than the document; wait for the current scene".into());
        }
        Ok(self.reference(self.unique(meanings.ok_or(self.missing())?)?))
    }

    pub(crate) fn unique(self, names: &[EntityMeaning]) -> Result<&EntityMeaning, String> {
        let [meaning] = names else {
            return Err(format!(
                "the selected {} has no single stored meaning",
                self.entity().as_str()
            ));
        };
        Ok(meaning)
    }

    /// Allocate a fresh use of the chosen name only when it enters an editor.
    pub(crate) fn reference(self, meaning: &EntityMeaning) -> PickedEntity {
        PickedEntity {
            reference: EntityReference::new(ReferenceMeaning {
                producer: meaning.producer,
                kind: self.entity(),
                digest: meaning.digest,
                selection: Selection::One,
            }),
            description: meaning.description.clone(),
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
    let current = sessions.export_source().map(|s| s.version());
    let shown = scene.edit_source.as_ref().map(|s| s.version);
    let snapshot = scene.prepared.snapshot();
    let marked = scene.selection.marked();
    let selected = Kind::Edge.pick(
        shown,
        current,
        match marked {
            Marked::Edge(edge) => Some(scene.edges.of(edge, snapshot)),
            _ => None,
        },
    );
    if editor.shells.active() {
        editor
            .shells
            .update(shown, current, marked, &scene.faces, snapshot);
    }
    editor.patterns.set_selected(&selected);
    let selected = matches!(marked, Marked::Edge(_)).then_some(selected);
    if editor.fillets.active() {
        editor
            .fillets
            .update_vertex(shown, current, marked, &scene.vertices, snapshot);
    }
    editor.fillets.set_selected(selected.clone());
    editor.chamfers.set_selected(selected);
    editor
        .fillets
        .set_session(can_begin, apply[0], sessions.dirty());
    editor
        .chamfers
        .set_session(can_begin, apply[1], sessions.dirty());
    editor.fillets.set_add(add[0]);
    editor.chamfers.set_add(add[1]);
}

/// Freeze producer labels with the version the form edits.
#[derive(Debug, Clone)]
pub(crate) struct Labels(std::collections::BTreeMap<ferritecad_types::ObjectId, String>);

impl Labels {
    pub(crate) fn new(source: &crate::sketch_facts::Source) -> Self {
        Self(
            source
                .objects
                .iter()
                .map(|o| {
                    (
                        o.id,
                        o.name.clone().unwrap_or_else(|| {
                            o.payload
                                .kind()
                                .map_or("Unnamed", |kind| kind.label())
                                .to_owned()
                        }),
                    )
                })
                .collect(),
        )
    }
    pub(crate) fn describe(&self, entry: &PickedEntity) -> String {
        let m = entry.reference.meaning;
        let name = self
            .0
            .get(&m.producer)
            .map_or("Unknown feature", String::as_str);
        format!("{name} · {} {:.6}", m.kind.as_str(), m.digest.to_string())
    }
}

/// Returns whether the list changed. A rejected addition keeps its reason.
pub(crate) fn draw(
    ui: &mut egui::Ui,
    kind: Kind,
    entries: &mut Vec<PickedEntity>,
    selected: Option<&Result<PickedEntity, String>>,
    refusal: &mut Option<String>,
    labels: &Labels,
) -> bool {
    let mut changed = false;
    let noun = kind.entity().as_str();
    let (add, remove) = match kind {
        Kind::Edge => ("Add selected edge", "Remove edge"),
        Kind::Face => ("Add selected face", "Remove face"),
        Kind::Vertex => ("Add selected vertex", "Remove vertex"),
    };
    // Keep the button under the pointer when the hint disappears.
    let hint = match kind {
        Kind::Face => "Click a face in the viewport",
        Kind::Vertex => "Click a vertex in the viewport",
        Kind::Edge => "Click an edge in the viewport",
    };
    ui.add_visible(
        selected.is_none(),
        egui::Label::new(egui::RichText::new(hint).small()),
    );
    if ui
        .add_enabled(selected.is_some(), egui::Button::new(add))
        .clicked()
    {
        match selected {
            Some(Ok(picked)) => {
                if entries
                    .iter()
                    .any(|saved| saved.reference.meaning == picked.reference.meaning)
                {
                    *refusal = Some(format!("this {noun} meaning is already in the list"));
                } else {
                    entries.push(picked.clone());
                    changed = true;
                    *refusal = None;
                }
            }
            Some(Err(reason)) => *refusal = Some(reason.clone()),
            None => *refusal = Some(kind.missing().into()),
        }
    }
    let mut removed = None;
    for (index, entry) in entries.iter().enumerate() {
        let description = labels.describe(entry);
        ui.horizontal(|ui| {
            if !matches!(kind, Kind::Face) {
                ui.label(&description);
            }
            if ui.push_id(index, |ui| ui.button(remove)).inner.clicked() {
                removed = Some(index);
            }
            if matches!(kind, Kind::Face) {
                ui.add(egui::Label::new(&description).truncate())
                    .on_hover_text(&description);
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
