// SPDX-License-Identifier: MIT
//! One tab's draft of ordered sources and a placement on the preceding result.
use crate::{
    feature_facts::{EdgeTarget, PickedEntity},
    sketch_facts::Source,
    sweeps::SavedNumber,
};
use ferritecad_document::{
    DocumentVersion, EditChange, EntityReference, Expression, ExpressionSlot, FeatureAddition,
    ObjectPayload, PatternAxis, PatternDirection, PatternGeometry, PatternPlane, PatternSource,
    PatternTransform,
};
use ferritecad_jobs::EditRequest;
use ferritecad_types::{CadError, ObjectId, Point3, Result, Vec3};
use ferritecad_ui::{ModelEdit, ModelKey};
use std::{
    convert::identity,
    path::{Path, PathBuf},
};

mod draw;

#[derive(Debug)]
enum Target {
    Add(EdgeTarget),
    Edit {
        object: ObjectId,
        source: PatternSource,
        geometry: PatternGeometry,
    },
}

#[derive(Debug)]
struct Number {
    text: String,
    saved: Option<SavedNumber>,
}

impl Number {
    fn new(default: &str) -> Self {
        Self {
            text: default.into(),
            saved: None,
        }
    }

    fn saved(expression: &Expression, display: f64) -> Self {
        let text = display.to_string();
        Self {
            saved: Some(SavedNumber::new(Some(expression), text.clone())),
            text,
        }
    }

    fn changed(&self, convert: fn(f64) -> f64) -> bool {
        self.saved
            .as_ref()
            .is_none_or(|n| !n.matches(&self.text, convert))
    }

    fn value(&self, convert: fn(f64) -> f64) -> Result<f64> {
        super::number(&self.text).map(convert)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Linear,
    Circular,
    Mirror,
}

#[derive(Debug)]
struct Form {
    new_feature: ObjectId,
    path: PathBuf,
    version: DocumentVersion,
    target: Target,
    whole: bool,
    features: Vec<ObjectId>,
    kind: Kind,
    // None requests a named edge. Keep the last pick while trying another direction.
    direction: Option<Vec3>,
    edge: Option<PickedEntity>,
    picker: crate::edge_selection::Picker,
    labels: crate::edge_selection::Labels,
    origin: [String; 3],
    reversed: bool,
    count: Number,
    spacing: Number,
    angle: Number,
    plane: Option<ObjectId>,
    refusal: Option<String>,
}

impl Form {
    fn source(&self) -> PatternSource {
        if self.whole {
            PatternSource::Body
        } else {
            PatternSource::Features {
                features: self.features.clone(),
            }
        }
    }

    fn reference(&self) -> Result<EntityReference> {
        self.edge
            .as_ref()
            .map(|e| e.reference)
            .ok_or_else(|| CadError::input("use a selected edge first"))
    }

    fn geometry(&self) -> Result<PatternGeometry> {
        let reversed = self.reversed;
        Ok(match self.kind {
            Kind::Linear => PatternGeometry::Linear {
                direction: match self.direction {
                    Some(Vec3 { x, y, z }) => PatternDirection::Vector { x, y, z },
                    None => PatternDirection::Edge {
                        reference: self.reference()?,
                    },
                },
                reversed,
            },
            Kind::Circular => PatternGeometry::Circular {
                axis: match self.direction {
                    Some(direction) => {
                        let [x, y, z] = &self.origin;
                        let origin =
                            Point3::new(super::number(x)?, super::number(y)?, super::number(z)?)?;
                        PatternAxis::Axis { origin, direction }
                    }
                    None => PatternAxis::Edge {
                        reference: self.reference()?,
                    },
                },
                reversed,
            },
            Kind::Mirror => PatternGeometry::Mirror {
                plane: PatternPlane::Datum {
                    object: self
                        .plane
                        .ok_or_else(|| CadError::input("select a datum plane first"))?,
                },
            },
        })
    }

    fn transform(&self) -> Result<PatternTransform> {
        let count = || Expression::constant(self.count.value(identity)?);
        Ok(match self.geometry()? {
            PatternGeometry::Linear {
                direction,
                reversed,
            } => PatternTransform::Linear {
                direction,
                reversed,
                count: count()?,
                spacing_mm: Expression::constant(self.spacing.value(identity)?)?,
            },
            PatternGeometry::Circular { axis, reversed } => PatternTransform::Circular {
                axis,
                reversed,
                count: count()?,
                angle: Expression::constant(self.angle.value(f64::to_radians)?)?,
            },
            PatternGeometry::Mirror { plane } => PatternTransform::Mirror { plane },
        })
    }

    fn edits(
        &self,
        object: ObjectId,
        source: &PatternSource,
        geometry: PatternGeometry,
    ) -> Result<Vec<EditChange>> {
        let mut changes = Vec::new();
        let same_source = match source {
            PatternSource::Body => self.whole,
            PatternSource::Features { features } => !self.whole && &self.features == features,
        };
        if !same_source {
            changes.push(EditChange::SetPatternSource {
                object,
                source: self.source(),
            });
        }
        let next = self.geometry()?;
        if next != geometry {
            changes.push(EditChange::SetPatternGeometry {
                object,
                geometry: next,
            });
        }
        if self.kind != Kind::Mirror {
            let mut slot = |field: &Number, slot, convert| -> Result<()> {
                if field.changed(convert) {
                    changes.push(EditChange::constant(object, slot, field.value(convert)?)?);
                }
                Ok(())
            };
            slot(&self.count, ExpressionSlot::PatternCount, identity)?;
            if self.kind == Kind::Linear {
                slot(&self.spacing, ExpressionSlot::PatternSpacing, identity)?;
            } else {
                slot(&self.angle, ExpressionSlot::PatternAngle, f64::to_radians)?;
            }
        }
        Ok(changes)
    }

    fn changes(&self) -> Result<Vec<EditChange>> {
        match &self.target {
            Target::Add(target) => target.addition_for(
                self.new_feature,
                FeatureAddition::Pattern {
                    source: self.source(),
                    transform: self.transform()?,
                },
                if self.kind == Kind::Mirror {
                    "Mirror"
                } else {
                    "Pattern"
                },
            ),
            Target::Edit {
                object,
                source,
                geometry,
            } => self.edits(*object, source, *geometry),
        }
    }

    fn use_edge(&mut self, mut edge: PickedEntity) {
        // Re-selecting the same meaning must not replace its diagnostic UUID.
        if let Target::Edit { geometry, .. } = self.target
            && let PatternGeometry::Linear {
                direction: PatternDirection::Edge { reference },
                ..
            }
            | PatternGeometry::Circular {
                axis: PatternAxis::Edge { reference },
                ..
            } = geometry
            && edge.reference.meaning == reference.meaning
        {
            edge.reference = reference;
        }
        self.edge = Some(edge);
        self.refusal = None;
    }
}

#[derive(Debug, Default)]
pub(crate) struct Editor {
    form: Option<Box<Form>>,
    pending: Option<EditRequest>,
    can_apply: bool,
}

impl Editor {
    pub(crate) fn active(&self) -> bool {
        self.form.is_some()
    }

    pub(crate) fn set_apply(&mut self, available: bool) {
        self.can_apply = available;
    }

    pub(crate) fn take_request(&mut self) -> Option<EditRequest> {
        self.pending.take()
    }

    pub(crate) fn input_picker(&mut self) -> Option<&mut crate::edge_selection::Picker> {
        self.form
            .as_mut()
            .filter(|f| f.kind != Kind::Mirror)
            .map(|f| &mut f.picker)
    }

    pub(crate) fn picker(&mut self) -> Option<&mut crate::edge_selection::Picker> {
        self.form
            .as_mut()
            .filter(|f| f.kind != Kind::Mirror && f.direction.is_none())
            .map(|f| &mut f.picker)
    }

    pub(crate) fn begin(
        &mut self,
        path: &Path,
        source: &Source,
        id: ObjectId,
        edit: ModelEdit,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        let Some(record) = source.objects.iter().find(|o| o.id == id) else {
            return false;
        };
        let mut kind = if edit == ModelEdit::Mirror {
            Kind::Mirror
        } else {
            Kind::Linear
        };
        let mut count = Number::new("2");
        let mut spacing = Number::new("10");
        let mut angle = Number::new("360");
        let mut direction = Some(Vec3::X);
        let mut origin = Point3::ORIGIN;
        let mut reversed = false;
        let mut plane = None;
        let mut features = Vec::new();
        let mut whole = false;
        let mut edge = None;
        let target = match &record.payload {
            ObjectPayload::Body(_) => {
                let Some(target) = source
                    .fillet_bodies
                    .iter()
                    .find(|c| c.body == id)
                    .and_then(|c| c.target.as_ref())
                else {
                    return false;
                };
                Target::Add(target.clone())
            }
            ObjectPayload::Pattern(pattern) => {
                whole = pattern.source == PatternSource::Body;
                features = pattern.features().to_vec();
                edge = pattern.edge().map(|r| PickedEntity {
                    reference: *r,
                    description: format!("{} · {}", r.meaning.producer, r.meaning.digest),
                });
                let geometry = match &pattern.transform {
                    PatternTransform::Linear {
                        direction: d,
                        reversed: r,
                        count: n,
                        spacing_mm,
                    } => {
                        kind = Kind::Linear;
                        reversed = *r;
                        count = Number::saved(n, n.value());
                        spacing = Number::saved(spacing_mm, spacing_mm.value());
                        direction = match *d {
                            PatternDirection::Vector { x, y, z } => Some(Vec3 { x, y, z }),
                            PatternDirection::Edge { .. } => None,
                        };
                        PatternGeometry::Linear {
                            direction: *d,
                            reversed,
                        }
                    }
                    PatternTransform::Circular {
                        axis,
                        reversed: r,
                        count: n,
                        angle: a,
                    } => {
                        kind = Kind::Circular;
                        reversed = *r;
                        count = Number::saved(n, n.value());
                        angle = Number::saved(a, a.value().to_degrees());
                        direction = match *axis {
                            PatternAxis::Axis {
                                origin: point,
                                direction,
                            } => {
                                origin = point;
                                Some(direction)
                            }
                            PatternAxis::Edge { .. } => None,
                        };
                        PatternGeometry::Circular {
                            axis: *axis,
                            reversed,
                        }
                    }
                    PatternTransform::Mirror { plane: p } => {
                        kind = Kind::Mirror;
                        let PatternPlane::Datum { object } = *p;
                        plane = Some(object);
                        PatternGeometry::Mirror { plane: *p }
                    }
                };
                Target::Edit {
                    object: id,
                    source: pattern.source.clone(),
                    geometry,
                }
            }
            _ => return false,
        };
        let body = match &target {
            Target::Add(target) => target.body,
            Target::Edit { .. } => source.body_of(id).unwrap_or(id),
        };
        let editing = matches!(target, Target::Edit { .. }).then_some(id);
        self.form = Some(Box::new(Form {
            new_feature: ObjectId::new(),
            path: path.into(),
            version: source.version,
            target,
            whole,
            features,
            kind,
            direction,
            edge,
            labels: crate::edge_selection::Labels::new(source),
            picker: crate::edge_selection::Picker::new(
                source.version,
                body,
                crate::edge_selection::Kind::Edge,
            )
            .editing(source, editing),
            origin: [origin.x, origin.y, origin.z].map(|v| v.to_string()),
            reversed,
            count,
            spacing,
            angle,
            plane,
            refusal: None,
        }));
        true
    }
}

#[cfg(test)]
#[path = "../../../ferritecad-fixtures/tests/support/pattern_model.rs"]
mod pattern_model;
#[cfg(test)]
#[allow(clippy::panic)]
mod tests;
