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
    pub closed_cuts: std::collections::BTreeSet<ObjectId>,
    facts: ferritecad_document::ExtrudeEditSource,
    pub mass: ferritecad_eval::MassReport,
    pub bounds: Option<([f32; 3], [f32; 3])>,
    /// First tree occurrence for selecting a consumed sketch from the drawing.
    pub profiles: std::collections::HashMap<ObjectId, ferritecad_ui::ModelKey>,
    pub index: std::sync::Arc<crate::references::Index>,
    pub consumers: crate::combine::Consumers,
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
    pub(crate) fn cut_warning(
        &self,
        id: ObjectId,
        lang: ferritecad_ui::Language,
    ) -> Option<String> {
        self.closed_cuts
            .contains(&id)
            .then(|| crate::language::phrases::closed_cut_warning(lang, self.object_name(id)))
    }
    pub(crate) fn mark_closed_cuts(&mut self, ids: std::collections::BTreeSet<ObjectId>) {
        self.closed_cuts = ids;
        for id in &self.closed_cuts {
            let warning = self
                .cut_warning(*id, ferritecad_ui::Language::English)
                .expect("closed cut");
            for row in &mut self.facts.model_tree.rows {
                if row.id.0 == *id {
                    row.name = format!("⚠ {}", row.name);
                    let details = row.input_hint.as_deref().unwrap_or(&row.note);
                    row.input_hint = Some(format!("{warning}\n{details}"));
                }
            }
        }
    }

    pub(crate) fn object_name(&self, id: ObjectId) -> &str {
        self.model_tree.labels.get(id)
    }

    /// The Body whose history holds this feature. The stored parent is only
    /// a presentation hint, and a feature added by an edit has none.
    pub(crate) fn body_of(&self, feature: ObjectId) -> Option<ObjectId> {
        self.model_tree.rows.iter().find_map(|row| match row.id {
            (id, body, None) if id == feature => body,
            _ => None,
        })
    }

    /// Only a sketch on the face itself has a known material side.
    pub(crate) fn face_body(&self, sketch: ObjectId) -> Option<ObjectId> {
        let payload = |id| self.objects.iter().find(|o| o.id == id).map(|o| &o.payload);
        let ObjectPayload::Sketch(drawing) = payload(sketch)? else {
            return None;
        };
        let ObjectPayload::DatumPlane(ferritecad_document::DatumPlane::Face {
            result,
            offset_mm,
            ..
        }) = payload(drawing.plane)?
        else {
            return None;
        };
        if offset_mm.value() != 0. {
            return None;
        }
        self.body_of(*result)
    }

    pub(crate) fn open_path(&self, sketch: ObjectId) -> bool {
        self.objects.iter().any(|o| match &o.payload {
            ObjectPayload::Rib(rib) => rib.sketch == sketch,
            ObjectPayload::Sweep(sweep) => sweep.path == sketch,
            _ => false,
        })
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
        let (cut_bodies, cut_features, fillet_bodies) = crate::feature_facts::read(&facts.objects);
        Self {
            closed_cuts: Default::default(),
            chamfer_bodies: fillet_bodies.clone(),
            cut_bodies,
            cut_features,
            fillet_bodies,
            consumers: crate::combine::Consumers::read(&mut facts),
            profiles: facts
                .model_tree
                .rows
                .iter()
                .rev()
                .filter(|r| r.id.2.is_some() && r.kind == "sketch")
                .map(|r| (r.id.0, r.id))
                .collect(),
            bounds: None,
            facts,
            conflicts: Vec::new(),
            sketch_reports: Vec::new(),
            built_sketches: Vec::new(),
            datum_planes: Vec::new(),
            mass: Default::default(),
            profile_failures: Vec::new(),
            index: Default::default(),
        }
    }
}
