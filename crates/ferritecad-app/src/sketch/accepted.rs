// SPDX-License-Identifier: MIT
//! Sketch presentations from the accepted scene, used by viewport editing and sweep previews.
use crate::sketch_facts::Source as ExtrudeEditSource;
use ferritecad_document::DocumentVersion;
use ferritecad_scene::SketchPresentation;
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

    pub(crate) fn drawings_except(
        &self,
        hidden: Option<ferritecad_types::ObjectId>,
    ) -> ferritecad_types::Result<Vec<ferritecad_viewport::SketchDrawing>> {
        self.presentations
            .iter()
            .filter(|p| Some(p.sketch()) != hidden)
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
