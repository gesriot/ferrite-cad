// SPDX-License-Identifier: MIT
//! Classify the complete boundary before changing the draft. Reuse the same
//! closed-loop reader that will supply Extrude after Finish.
use super::{
    Draft, Hovered, Id, Links, LiveScene, Projection, RenderSnapshot, Resolved, Selection,
    SketchCurve,
};
use ferritecad_document::Sketch;
use ferritecad_viewport::FacePickId;
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum Boundary {
    #[default]
    Outer,
    Holes,
    All,
}

impl Links {
    pub(super) fn boundary<P>(
        &self,
        scene: &LiveScene<P>,
        picture: &RenderSnapshot,
        face: FacePickId,
        lang: ferritecad_ui::Language,
    ) -> Result<Vec<Projection>, String> {
        use crate::language::tr;
        let definition = picture
            .definition_of_face(face)
            .ok_or_else(|| tr!(lang, "Pick a model face."))?;
        let mut sources = Vec::new();
        for ordinal in 0..picture.edge_count() {
            let Some(edge) = picture.edge_of(definition, ordinal) else {
                break;
            };
            if !picture.edge_bounds_face(edge, face) {
                continue;
            }
            let (kind, name, _) = self.target(scene, picture, Hovered::Edge(edge), lang)?;
            // A surviving edge can have an earlier producer than the operation
            // that trimmed it. All edges must come from the pictured result.
            let result = name.feature;
            if self.history.blocked(result) {
                return Err(tr!(lang, "The face depends on this sketch.").into());
            }
            sources.push(Projection {
                result,
                entity: kind.reference(name).reference,
            });
        }
        if sources.is_empty() {
            return Err(tr!(lang, "The face has no named boundary.").into());
        }
        Ok(sources)
    }
}

impl Boundary {
    pub(super) fn apply(
        self,
        d: &mut Draft,
        results: Vec<Resolved>,
        lang: ferritecad_ui::Language,
    ) -> Result<(), String> {
        use crate::language::tr;
        let mut curves = Vec::new();
        for (link, result) in results {
            curves.push(SketchCurve {
                id: Id::new(),
                geometry: result?,
                projection: Some(Box::new(link)),
                construction: false,
            });
        }
        let sketch = Sketch {
            plane: d.planes[d.plane].id,
            curves,
            constraints: vec![],
        };
        let profile = ferritecad_eval::profile_from_sketch(
            &sketch,
            d.sketch,
            d.frame()
                .ok_or_else(|| tr!(lang, "Choose a built plane first."))?,
        )
        .and_then(|drawing| drawing.profile)
        .map_err(|e| e.to_string())?;
        if profile.regions().len() != 1 {
            return Err(tr!(lang, "Choose one planar face with one outer boundary.").into());
        }
        let mut ids = BTreeSet::new();
        if self != Self::Holes {
            ids.extend(profile.outer().segments().iter().map(|s| s.label));
        }
        if self != Self::Outer {
            ids.extend(
                profile
                    .inner()
                    .iter()
                    .flat_map(|hole| hole.segments())
                    .map(|s| s.label),
            );
        }
        if ids.is_empty() {
            return Err(tr!(lang, "This face has no holes.").into());
        }
        let mut next = d.state.clone();
        next.selected.clear();
        for curve in sketch.curves.into_iter().filter(|c| ids.contains(&c.id)) {
            let source = curve.projection.as_ref().expect("projected edge");
            let id = if let Some(c) = next.curves.iter_mut().find(|c| {
                c.projection
                    .as_ref()
                    .is_some_and(|p| p.entity.meaning == source.entity.meaning)
            }) {
                if c.projection
                    .as_ref()
                    .is_some_and(|p| p.result != source.result)
                {
                    return Err(
                        tr!(lang, "An edge already uses a different feature result.").into(),
                    );
                }
                c.construction = false;
                c.id
            } else {
                let id = curve.id;
                next.curves.push(curve);
                id
            };
            next.selected.push(Selection::Curve(id));
        }
        if next.curves != d.state.curves {
            d.accept(next, false);
        }
        Ok(())
    }
}
