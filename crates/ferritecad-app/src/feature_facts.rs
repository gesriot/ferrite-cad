// SPDX-License-Identifier: MIT
//! Stored geometry the existing forms can draw; Apply decides whether it builds.
#[cfg(test)]
use ferritecad_document::Expression;
use ferritecad_document::{
    EditChange, EndCondition, EntityReference, FeatureAddition, ObjectPayload, ObjectRecord,
    Point2, Sketch, SketchCurve, SketchGeometry,
};
use ferritecad_types::{ObjectId, Result, StableEntityId};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum CutExtent {
    Blind { depth_mm: f64 },
    ThroughAll,
}
impl CutExtent {
    pub fn blind_depth_mm(self) -> Option<f64> {
        match self {
            Self::Blind { depth_mm } => Some(depth_mm),
            Self::ThroughAll => None,
        }
    }
    #[cfg(test)]
    pub fn end(self) -> Result<EndCondition> {
        Ok(match self {
            Self::Blind { depth_mm } => EndCondition::Blind {
                distance: Expression::constant(depth_mm)?,
            },
            Self::ThroughAll => EndCondition::ThroughAll,
        })
    }
}
#[derive(Debug, Clone, Copy)]
pub(crate) struct CircularCut {
    pub center_mm: [f64; 2],
    pub radius_mm: f64,
    #[cfg(test)]
    pub extent: CutExtent,
}
impl CircularCut {
    pub fn geometry(self) -> Result<SketchGeometry> {
        Ok(SketchGeometry::Circle {
            center: Point2::new(self.center_mm[0], self.center_mm[1])?,
            radius: self.radius_mm,
        })
    }
    #[cfg(test)]
    pub fn additions(self, target: &CutTarget) -> Result<Vec<EditChange>> {
        self.additions_for(
            target,
            self.extent.end()?,
            ObjectId::new(),
            StableEntityId::new(),
            ObjectId::new(),
            ferritecad_ui::Language::English,
        )
    }
    pub fn additions_for(
        self,
        target: &CutTarget,
        end_condition: EndCondition,
        sketch: ObjectId,
        circle: StableEntityId,
        feature_id: ObjectId,
        lang: ferritecad_ui::Language,
    ) -> Result<Vec<EditChange>> {
        let payload = Sketch {
            plane: target.plane,
            curves: vec![SketchCurve {
                projection: None,
                id: circle,
                construction: false,
                geometry: self.geometry()?,
            }],
            constraints: vec![],
        };
        ObjectPayload::Sketch(payload.clone()).to_storage_bytes()?;
        let feature = FeatureAddition::Extrude {
            regions: Vec::new(),
            operation: ferritecad_document::SolidOperation::Cut,
            profile: sketch,
            end_condition,
            reversed: false,
        };
        feature
            .payload(Some(target.shown_feature))?
            .to_storage_bytes()?;
        Ok(vec![
            EditChange::AddSketch {
                object: sketch,
                name: Some(crate::language::phrases::object_prefix(lang, "Cut tool").into()),
                sketch: payload,
            },
            EditChange::AddFeature {
                object: feature_id,
                body: target.body,
                name: Some(crate::language::phrases::object_prefix(lang, "Cut").into()),
                feature,
            },
        ])
    }
    #[cfg(test)]
    pub fn changes(self, saved: &SavedCut) -> Result<Vec<EditChange>> {
        self.edit(saved, self.extent.end()?)
    }
    pub fn edit(self, saved: &SavedCut, end_condition: EndCondition) -> Result<Vec<EditChange>> {
        let mut payload = saved.sketch.clone();
        let geometry = self.geometry()?;
        payload
            .curves
            .iter_mut()
            .find(|c| c.id == saved.tool_curve)
            .expect("displayed circle exists")
            .geometry = geometry.clone();
        ObjectPayload::Sketch(payload).to_storage_bytes()?;

        let mut cut = saved.cut.clone();
        cut.end_condition = end_condition.clone();
        ObjectPayload::Extrude(cut).to_storage_bytes()?;
        Ok(vec![
            EditChange::SetCurveGeometry {
                sketch: saved.tool_sketch,
                curve: saved.tool_curve,
                geometry,
            },
            EditChange::SetEndCondition {
                object: saved.feature,
                end_condition,
            },
        ])
    }
}
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CutTarget {
    pub body: ObjectId,
    pub plane: ObjectId,
    /// The displayed history result consumed by a new Cut, including a stored rollback.
    pub shown_feature: ObjectId,
    pub boundary: Vec<[f64; 2]>,
    pub height_mm: f64,
}
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CutChoice {
    pub body: ObjectId,
    pub name: Option<String>,
    pub target: Option<CutTarget>,
    pub refusal: Option<String>,
}
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SavedCut {
    pub feature: ObjectId,
    pub tool_sketch: ObjectId,
    pub tool_curve: StableEntityId,
    pub center_mm: [f64; 2],
    pub radius_mm: f64,
    pub extent: CutExtent,
    pub target: CutTarget,
    pub previous_feature: ObjectId,
    sketch: Sketch,
    pub cut: ferritecad_document::Extrude,
}
impl std::ops::Deref for SavedCut {
    type Target = CutTarget;
    fn deref(&self) -> &CutTarget {
        &self.target
    }
}
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CutParameterChoice {
    pub feature: ObjectId,
    pub name: Option<String>,
    pub saved: Option<SavedCut>,
    pub refusal: Option<crate::language::Localized>,
}
pub(crate) use PickedEntity as PickedEdge;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PickedEntity {
    pub reference: EntityReference,
    pub description: String,
}
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EdgeTarget {
    pub body: ObjectId,
    pub previous_feature: ObjectId,
}
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct EdgeChoice {
    pub body: ObjectId,
    pub name: Option<String>,
    pub target: Option<EdgeTarget>,
    pub refusal: Option<String>,
}
impl EdgeTarget {
    #[cfg(test)]
    pub fn addition(&self, feature: FeatureAddition, name: &str) -> Result<Vec<EditChange>> {
        self.addition_for(ObjectId::new(), feature, name)
    }
    pub fn addition_for(
        &self,
        object: ObjectId,
        feature: FeatureAddition,
        name: &str,
    ) -> Result<Vec<EditChange>> {
        feature
            .payload(Some(self.previous_feature))?
            .to_storage_bytes()?;
        Ok(self.add_change(object, feature, name))
    }
    pub fn add_change(
        &self,
        object: ObjectId,
        feature: FeatureAddition,
        name: &str,
    ) -> Vec<EditChange> {
        vec![EditChange::AddFeature {
            object,
            body: self.body,
            name: Some(name.into()),
            feature,
        }]
    }
}
#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct EdgeFillet {
    pub edges: Vec<EntityReference>,
    pub radius_mm: f64,
}
#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct EdgeChamfer {
    pub edges: Vec<EntityReference>,
    pub distance_mm: f64,
}
#[cfg(test)]
impl EdgeFillet {
    pub fn feature(&self) -> Result<FeatureAddition> {
        Ok(FeatureAddition::Fillet {
            variable: None,
            edges: self.edges.clone(),
            radius_mm: Expression::constant(self.radius_mm)?,
        })
    }
}
#[cfg(test)]
impl EdgeChamfer {
    pub fn feature(&self) -> Result<FeatureAddition> {
        Ok(FeatureAddition::Chamfer {
            edges: self.edges.clone(),
            distance_mm: Expression::constant(self.distance_mm)?,
        })
    }
}

pub(crate) fn read(
    objects: &[ObjectRecord],
) -> (Vec<CutChoice>, Vec<CutParameterChoice>, Vec<EdgeChoice>) {
    let mut bodies = Vec::new();
    let mut cuts = Vec::new();
    let mut edges = Vec::new();
    for body in objects {
        let ObjectPayload::Body(b) = &body.payload else {
            continue;
        };
        let Some(shown) = b.shown_feature() else {
            continue;
        };
        edges.push(EdgeChoice {
            body: body.id,
            name: body.name.clone(),
            target: Some(EdgeTarget {
                body: body.id,
                previous_feature: shown,
            }),
            refusal: None,
        });
        let mut chain = Vec::new();
        let mut cursor = b.tip_feature;
        let mut seen = std::collections::BTreeSet::new();
        while let Some(id) = cursor {
            if !seen.insert(id) {
                break;
            }
            let Some(o) = objects.iter().find(|o| o.id == id) else {
                break;
            };
            chain.push(o);
            cursor = o.payload.previous_feature();
        }
        let Some(&base) = chain.last() else { continue };
        let (profile, height_mm) = match &base.payload {
            ObjectPayload::Extrude(e) => (
                e.profile,
                match &e.end_condition {
                    EndCondition::Blind { distance } => distance.value(),
                    EndCondition::Symmetric { distance } => distance.value() * 2.,
                    EndCondition::ThroughAll
                    | EndCondition::UpToNext
                    | EndCondition::UpToFace { .. }
                    | EndCondition::UpToVertex { .. } => 10.,
                    _ => 10.,
                },
            ),
            // Only a suggested Blind depth for the existing Cut form, never a reach limit.
            ObjectPayload::Revolve(r) => (r.profile, 10.),
            _ => continue,
        };
        let Some(sketch) = objects.iter().find_map(|o| match &o.payload {
            ObjectPayload::Sketch(s) if o.id == profile => Some(s),
            _ => None,
        }) else {
            continue;
        };
        let lines = sketch
            .curves
            .iter()
            .filter(|c| !c.construction)
            .filter_map(|c| match c.geometry {
                SketchGeometry::Line { start, end } => Some((c.id, start, end)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let target = CutTarget {
            body: body.id,
            plane: sketch.plane,
            shown_feature: shown,
            boundary: lines.iter().map(|(_, p, _)| [p.x, p.y]).collect(),
            height_mm,
        };
        bodies.push(CutChoice {
            body: body.id,
            name: body.name.clone(),
            target: Some(target.clone()),
            refusal: None,
        });
        for o in chain.into_iter().rev() {
            let ObjectPayload::Extrude(cut) = &o.payload else {
                continue;
            };
            if cut.operation != ferritecad_document::SolidOperation::Cut {
                continue;
            }
            let extent = match &cut.end_condition {
                EndCondition::Blind { distance } => CutExtent::Blind {
                    depth_mm: distance.value(),
                },
                EndCondition::ThroughAll => CutExtent::ThroughAll,
                EndCondition::Symmetric { .. } => continue,
                condition => {
                    let reason = match condition {
                        EndCondition::UpToNext
                        | EndCondition::UpToFace { .. }
                        | EndCondition::UpToVertex { .. } => {
                            crate::language::Localized::Static(crate::language::text!(
                                "this feature's end condition is edited through `edit`"
                            ))
                        }
                        _ => crate::language::Localized::Static(crate::language::text!(
                            "this end condition cannot be edited in the Cut form"
                        )),
                    };
                    cuts.push(CutParameterChoice {
                        feature: o.id,
                        name: o.name.clone(),
                        saved: None,
                        refusal: Some(reason),
                    });
                    continue;
                }
            };
            let Some(tool) = objects.iter().find_map(|o| match &o.payload {
                ObjectPayload::Sketch(s) if o.id == cut.profile => Some(s),
                _ => None,
            }) else {
                continue;
            };
            let curves = tool
                .curves
                .iter()
                .filter(|c| !c.construction)
                .collect::<Vec<_>>();
            let [curve] = curves.as_slice() else { continue };
            let SketchGeometry::Circle { center, radius } = curve.geometry else {
                continue;
            };
            cuts.push(CutParameterChoice {
                feature: o.id,
                name: o.name.clone(),
                refusal: None,
                saved: Some(SavedCut {
                    feature: o.id,
                    tool_sketch: cut.profile,
                    tool_curve: curve.id,
                    center_mm: [center.x, center.y],
                    radius_mm: radius,
                    extent,
                    target: target.clone(),
                    previous_feature: cut.previous.unwrap_or(base.id),
                    sketch: tool.clone(),
                    cut: cut.clone(),
                }),
            });
        }
    }
    (bodies, cuts, edges)
}
