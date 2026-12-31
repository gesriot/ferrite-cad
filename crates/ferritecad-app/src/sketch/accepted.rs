// SPDX-License-Identifier: MIT
//! Sketch presentations from the accepted scene, used by viewport editing and sweep previews.
use crate::sketch_facts::Source as ExtrudeEditSource;
use ferritecad_document::DocumentVersion;
use ferritecad_scene::{CatalogueEntry, SceneItem, SketchPresentation};
use ferritecad_types::ObjectId;
use std::collections::BTreeSet;
mod profiles;

/// The scene's drawings, with the version of the reading they came from.
///
/// Held beside `edit_source` by the accepted scene and replaced with it, in the same
/// statement: both come out of one pinned reading and one rebuild (`LoadedScene`), so the
/// catalogue a form is opened from and the drawing it is handed are of one version. A form is
/// handed a drawing only when the two versions are equal.
#[derive(Debug, Default)]
pub(crate) struct Accepted {
    pub(crate) bounds: Option<([f32; 3], [f32; 3])>,
    version: Option<DocumentVersion>,
    presentations: Vec<SketchPresentation>,
    outlines: std::cell::OnceCell<profiles::Outlines>,
    projected: std::cell::RefCell<Option<profiles::Profiles>>,
    hidden_bodies: Vec<bool>,
    hidden_profiles: BTreeSet<ObjectId>,
    /// The last drawing filter uploaded for this scene, not a per-frame upload.
    pub(crate) mode_filter: Option<Option<ferritecad_types::ObjectId>>,
}

impl Accepted {
    pub(crate) fn new(
        version: Option<DocumentVersion>,
        presentations: Vec<SketchPresentation>,
    ) -> Self {
        Self {
            bounds: None,
            version,
            presentations,
            outlines: Default::default(),
            projected: Default::default(),
            hidden_bodies: Vec::new(),
            hidden_profiles: BTreeSet::new(),
            mode_filter: None,
        }
    }

    pub(crate) fn matches_version(&self, version: DocumentVersion) -> bool {
        self.version == Some(version)
    }

    pub(crate) fn presentation(
        &self,
        source: &ExtrudeEditSource,
        id: ferritecad_types::ObjectId,
    ) -> Option<&SketchPresentation> {
        self.matches_version(source.version).then_some(())?;
        self.presentations.iter().find(|p| p.sketch() == id)
    }

    pub(crate) fn identities(&self) -> Vec<ferritecad_types::ObjectId> {
        self.presentations
            .iter()
            .map(SketchPresentation::sketch)
            .collect()
    }

    // A profile shared by two histories stays visible while either body is shown.
    // The canonical sketch row alone says nothing about ownership.
    pub(crate) fn visibility(
        &mut self,
        hidden: &[bool],
        catalogue: &[CatalogueEntry],
        source: Option<&ExtrudeEditSource>,
    ) -> bool {
        if self.hidden_bodies == hidden {
            return false;
        }
        self.hidden_bodies = hidden.to_vec();
        let mut profiles = BTreeSet::new();
        if hidden.iter().any(|&h| h)
            && let Some(source) = source
        {
            let hidden_ids: BTreeSet<_> = catalogue
                .iter()
                .zip(hidden)
                .filter_map(|(entry, &off)| match entry.item {
                    SceneItem::Body(id) if off => Some(id),
                    _ => None,
                })
                .collect();
            let mut visible = BTreeSet::new();
            for row in &source.model_tree.rows {
                if let (sketch, Some(body), Some(_)) = row.id
                    && row.kind == "sketch"
                {
                    if hidden_ids.contains(&body) {
                        profiles.insert(sketch);
                    } else {
                        visible.insert(sketch);
                    }
                }
            }
            profiles.retain(|id| !visible.contains(id));
        }
        if profiles == self.hidden_profiles {
            return false;
        }
        self.hidden_profiles = profiles;
        self.projected.get_mut().take();
        true
    }

    pub(crate) fn drawings_except(
        &self,
        hidden: Option<ferritecad_types::ObjectId>,
    ) -> ferritecad_types::Result<Vec<ferritecad_viewport::SketchDrawing>> {
        self.presentations
            .iter()
            .filter(|p| Some(p.sketch()) != hidden && !self.hidden_profiles.contains(&p.sketch()))
            .map(ferritecad_scene::sketch_drawing)
            .collect()
    }

    /// The picture is kept for a version that draws the same model (§30N); the drawings are
    /// the picture's and stay, and the version they are described by moves with the facts.
    pub(crate) fn follow(&mut self, version: DocumentVersion) {
        if self.version.is_some() {
            self.version = Some(version);
        }
    }
}
