// SPDX-License-Identifier: MIT
use ferritecad_document::ObjectPayload;
use ferritecad_kernel::SketchPlane;
use ferritecad_types::{ObjectId, Result};

/// The accepted drawing, or the built datum frame for editing stored curves.
pub(crate) enum SketchStart {
    Built,
    Stored(SketchPlane),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Source {
    facts: ferritecad_document::ExtrudeEditSource,
    /// Sketch identities that have a drawing in the accepted scene.
    pub built_sketches: Vec<ObjectId>,
    /// Resolved datum frames from that same rebuild; never recomputed by a form.
    pub datum_planes: Vec<(ObjectId, ferritecad_kernel::SketchPlane)>,
    /// Accepted rebuild explanations for built sketches that cannot supply a sweep profile.
    pub profile_failures: Vec<(ObjectId, String)>,
    /// Solver reports paired with the accepted drawing, including on a checkpoint rename.
    pub sketch_reports: Vec<(ObjectId, ferritecad_eval::SketchSolveReport)>,
    pub conflicts: Vec<crate::sketch_conflicts::Conflict>,
    pub cut_bodies: Vec<crate::feature_facts::CutChoice>,
    pub cut_features: Vec<crate::feature_facts::CutParameterChoice>,
    pub fillet_bodies: Vec<crate::feature_facts::EdgeChoice>,
    pub chamfer_bodies: Vec<crate::feature_facts::EdgeChoice>,
}
impl std::ops::Deref for Source {
    type Target = ferritecad_document::ExtrudeEditSource;
    fn deref(&self) -> &Self::Target {
        &self.facts
    }
}
impl std::ops::DerefMut for Source {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.facts
    }
}
impl Source {
    pub(crate) fn body_label(&self, id: ObjectId) -> String {
        self.distinct_label(id, |p| matches!(p, ObjectPayload::Body(_)))
    }

    pub(crate) fn sketch_label(&self, id: ObjectId) -> String {
        self.distinct_label(id, |p| matches!(p, ObjectPayload::Sketch(_)))
    }

    fn distinct_label(&self, id: ObjectId, same_kind: impl Fn(&ObjectPayload) -> bool) -> String {
        let name = self
            .objects
            .iter()
            .find(|o| o.id == id)
            .and_then(|o| o.name.as_deref())
            .unwrap_or("Unnamed");
        // UUIDv7 starts with a timestamp shared by objects created in quick succession.
        let suffix = |id: ObjectId| id.as_uuid().as_u128() & 0xffff_ffff;
        let mut duplicate = false;
        for other in self.objects.iter().filter(|other| {
            other.id != id
                && same_kind(&other.payload)
                && other.name.as_deref().unwrap_or("Unnamed") == name
        }) {
            if suffix(other.id) == suffix(id) {
                return format!("{name} – {id}");
            }
            duplicate = true;
        }
        if duplicate {
            format!("{name} – {:08x}", suffix(id))
        } else {
            name.to_owned()
        }
    }

    pub(crate) fn sketch_start(&self, id: ObjectId) -> Option<SketchStart> {
        if self.refusal.is_some() {
            return None;
        }
        if self.built_sketches.contains(&id) {
            return Some(SketchStart::Built);
        }
        let object = self.objects.iter().find(|object| object.id == id)?;
        let ObjectPayload::Sketch(sketch) = &object.payload else {
            return None;
        };
        self.datum_planes
            .iter()
            .find(|(plane, _)| *plane == sketch.plane)
            .map(|(_, frame)| SketchStart::Stored(*frame))
    }

    #[cfg(test)]
    pub(crate) fn read(document: &ferritecad_document::Document) -> Result<Self> {
        ferritecad_document::ExtrudeEditSource::read(document).map(Self::from)
    }
}
pub(crate) fn read(path: &std::path::Path) -> Result<Source> {
    ferritecad_jobs::read_extrude_source(path).map(Source::from)
}

impl From<ferritecad_document::ExtrudeEditSource> for Source {
    fn from(mut facts: ferritecad_document::ExtrudeEditSource) -> Self {
        // The document's numeric_form_refusal remains the only literal check.
        // A window offers its text editor; the document and CLI keep their wording.
        for slot in &mut facts.expression_slots {
            if slot.refusal.is_some() {
                slot.refusal = Some(crate::numeric::EXPRESSION_REFUSAL.into());
            }
        }
        let (cut_bodies, cut_features, fillet_bodies) = crate::feature_facts::read(&facts.objects);
        Self {
            chamfer_bodies: fillet_bodies.clone(),
            cut_bodies,
            cut_features,
            fillet_bodies,
            facts,
            conflicts: Vec::new(),
            sketch_reports: Vec::new(),
            built_sketches: Vec::new(),
            datum_planes: Vec::new(),
            profile_failures: Vec::new(),
        }
    }
}
