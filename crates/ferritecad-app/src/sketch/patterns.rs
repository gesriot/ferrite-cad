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
use ferritecad_types::Unit;
use ferritecad_types::{CadError, ObjectId, Point3, Result, Vec3};
use ferritecad_ui::{ModelEdit, ModelKey};
use std::path::{Path, PathBuf};

mod along;
mod draw;
use along::Mode;
use ferritecad_document::{CurvePattern, DatumReference as Ref};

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

    fn saved(expression: &Expression, unit: Unit) -> Self {
        let text = crate::quantity::text(expression, unit);
        Self {
            saved: Some(SavedNumber::new(Some(expression), text.clone())),
            text,
        }
    }

    fn value(&self, inputs: &crate::quantity::Inputs, unit: Unit) -> Result<Expression> {
        inputs.value(
            &self.text,
            unit,
            self.saved.as_ref().and_then(SavedNumber::expression),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Along,
    Linear,
    Circular,
    Mirror,
}

#[derive(Debug)]
struct Form {
    axis: Option<ObjectId>,
    guide: Option<Ref>,
    mode: Mode,
    offset: Number,
    tangent: bool,
    skipped: Vec<u16>,
    history: crate::edge_selection::History,
    read: Option<along::Read>,
    inputs: crate::quantity::Inputs,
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
    rows: bool,
    row_axis: Vec3,
    row_reversed: bool,
    row_count: Number,
    row_spacing: Number,
    saved_rows: Option<Box<ferritecad_document::PatternRows>>,
    previous: ObjectId,
    angle: Number,
    plane: Option<ObjectId>,
    initial_state: String,
    refusal: Option<String>,
}

impl Form {
    fn input_state(&self) -> String {
        format!(
            "{:?}|{}|{:?}|{:?}|{:?}|{:?}|{}|{:?}|{:?}|{}|{:?}|{}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{}|{:?}",
            self.kind,
            self.whole,
            self.features,
            self.direction,
            self.edge.as_ref().map(|e| e.reference.meaning),
            self.origin,
            self.reversed,
            self.count,
            self.spacing,
            self.rows,
            self.row_axis,
            self.row_reversed,
            self.row_count,
            self.row_spacing,
            self.angle,
            self.plane,
            self.axis,
            self.guide,
            self.mode,
            self.offset,
            self.tangent,
            self.skipped,
        )
    }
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
            Kind::Along => PatternGeometry::AlongCurve(Box::new(CurvePattern {
                path: self
                    .guide
                    .ok_or_else(|| CadError::input("Pick a sketch curve or model edge."))?,
                reversed,
                tangent: self.tangent,
                offset_mm: self.offset.value(&self.inputs, self.inputs.length())?,
                count: (self.mode != Mode::Pitch)
                    .then(|| self.count.value(&self.inputs, Unit::Unitless))
                    .transpose()?,
                spacing_mm: (self.mode != Mode::Count)
                    .then(|| self.spacing.value(&self.inputs, self.inputs.length()))
                    .transpose()?,
                skipped: self.skipped.clone(),
            })),

            Kind::Linear => PatternGeometry::Linear {
                direction: if let Some(object) = self.axis {
                    PatternDirection::Datum { object }
                } else {
                    match self.direction {
                        Some(Vec3 { x, y, z }) => PatternDirection::Vector { x, y, z },
                        None => PatternDirection::Edge {
                            reference: self.reference()?,
                        },
                    }
                },
                reversed,
            },
            Kind::Circular => PatternGeometry::Circular {
                axis: if let Some(object) = self.axis {
                    PatternAxis::Datum { object }
                } else {
                    match self.direction {
                        Some(direction) => {
                            let field = |i: usize| {
                                let unit = self.inputs.length();
                                if let Target::Edit {
                                    geometry:
                                        PatternGeometry::Circular {
                                            axis: PatternAxis::Axis { origin, .. },
                                            ..
                                        },
                                    ..
                                } = &self.target
                                {
                                    let old = [origin.x, origin.y, origin.z][i];
                                    if self.origin[i] == crate::quantity::shown(old, unit) {
                                        return Ok(old);
                                    }
                                }
                                crate::quantity::number(&self.origin[i], unit)
                            };
                            let origin = Point3::new(field(0)?, field(1)?, field(2)?)?;
                            PatternAxis::Axis { origin, direction }
                        }
                        None => PatternAxis::Edge {
                            reference: self.reference()?,
                        },
                    }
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

    fn second(&self) -> Result<Option<Box<ferritecad_document::PatternRows>>> {
        if !self.rows {
            return Ok(None);
        }
        Ok(Some(Box::new(ferritecad_document::PatternRows {
            direction: self.row_axis,
            reversed: self.row_reversed,
            count: self.row_count.value(&self.inputs, Unit::Unitless)?,
            spacing_mm: self.row_spacing.value(&self.inputs, self.inputs.length())?,
        })))
    }

    fn transform(&self) -> Result<PatternTransform> {
        let count = || self.count.value(&self.inputs, Unit::Unitless);
        Ok(match self.geometry()? {
            PatternGeometry::Linear {
                direction,
                reversed,
            } => PatternTransform::Linear {
                second: self.second()?,
                direction,
                reversed,
                count: count()?,
                spacing_mm: self.spacing.value(&self.inputs, self.inputs.length())?,
            },
            PatternGeometry::Circular { axis, reversed } => PatternTransform::Circular {
                axis,
                reversed,
                count: count()?,
                angle: self.angle.value(&self.inputs, self.inputs.angle())?,
            },
            PatternGeometry::AlongCurve(c) => PatternTransform::AlongCurve(c),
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
        if self.kind == Kind::Linear {
            let second = self.second()?;
            if self.saved_rows != second {
                changes.push(EditChange::SetPatternSecond { object, second });
            }
        }
        if !matches!(self.kind, Kind::Mirror | Kind::Along) {
            let mut slot = |field: &Number, slot: ExpressionSlot| -> Result<()> {
                let old = field
                    .saved
                    .as_ref()
                    .and_then(SavedNumber::expression)
                    .expect("stored pattern slot");
                let new = field.value(
                    &self.inputs,
                    crate::quantity::unit(self.inputs.units, slot.dimension()),
                )?;
                if old != &new {
                    changes.push(crate::quantity::change(object, slot, old, new));
                }
                Ok(())
            };
            slot(&self.count, ExpressionSlot::PatternCount)?;
            if self.kind == Kind::Linear {
                slot(&self.spacing, ExpressionSlot::PatternSpacing)?;
            } else {
                slot(&self.angle, ExpressionSlot::PatternAngle)?;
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
            } => self.edits(*object, source, geometry.clone()),
        }
    }

    fn use_edge(&mut self, mut edge: PickedEntity) {
        // Re-selecting the same meaning must not replace its diagnostic UUID.
        if let Target::Edit { geometry, .. } = &self.target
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
            edge.reference = *reference;
        }
        if self.kind == Kind::Along {
            self.guide = Some(Ref::Model {
                result: self.previous,
                entity: edge.reference,
            });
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

    pub(crate) fn has_input(&self) -> bool {
        self.form
            .as_ref()
            .is_some_and(|f| f.input_state() != f.initial_state)
    }

    pub(crate) fn is_mirror(&self) -> bool {
        self.form.as_ref().is_some_and(|f| f.kind == Kind::Mirror)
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
            .filter(|f| f.kind != Kind::Mirror && f.direction.is_none() && f.axis.is_none())
            .map(|f| &mut f.picker)
    }

    /// Start with the selected row as the source: a feature that can be
    /// repeated, or the whole body.
    pub(crate) fn begin_selected(
        &mut self,
        path: &Path,
        source: &Source,
        body: ObjectId,
        edit: ModelEdit,
        row: Option<ObjectId>,
    ) -> bool {
        if !self.begin(path, source, body, edit) {
            return false;
        }
        if let Some(row) = row
            && let Some(form) = &mut self.form
        {
            if row == body {
                form.whole = true;
            } else if form.check(source, row).is_ok() {
                form.features.push(row);
            }
        }
        true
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
        let mut spacing = Number::new(&crate::quantity::shown(
            10.,
            source.sketch_units.length_unit(),
        ));
        let mut angle = Number::new(&crate::quantity::shown(
            std::f64::consts::TAU,
            source.sketch_units.angle_unit(),
        ));
        let mut direction = Some(Vec3::X);
        let mut origin = Point3::ORIGIN;
        let mut reversed = false;
        let mut plane = None;
        let mut features = Vec::new();
        let mut whole = false;
        let mut edge = None;
        let mut saved_rows = None;
        let mut datum = None;
        let mut guide = None;
        let mut mode = Mode::Count;
        let mut offset = Number::new("0");
        let mut tangent = false;
        let mut skipped = vec![];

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
                    description: source.model_tree.labels.reference(*r),
                });
                let geometry = match &pattern.transform {
                    PatternTransform::Linear {
                        direction: d,
                        reversed: r,
                        count: n,
                        spacing_mm,
                        second,
                    } => {
                        saved_rows = second.clone();
                        kind = Kind::Linear;
                        reversed = *r;
                        count = Number::saved(n, Unit::Unitless);
                        spacing = Number::saved(spacing_mm, source.sketch_units.length_unit());
                        direction = match *d {
                            PatternDirection::Vector { x, y, z } => Some(Vec3 { x, y, z }),
                            PatternDirection::Datum { object } => {
                                datum = Some(object);
                                None
                            }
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
                        count = Number::saved(n, Unit::Unitless);
                        angle = Number::saved(a, source.sketch_units.angle_unit());
                        direction = match *axis {
                            PatternAxis::Axis {
                                origin: point,
                                direction,
                            } => {
                                origin = point;
                                Some(direction)
                            }
                            PatternAxis::Datum { object } => {
                                datum = Some(object);
                                None
                            }
                            PatternAxis::Edge { .. } => None,
                        };
                        PatternGeometry::Circular {
                            axis: *axis,
                            reversed,
                        }
                    }
                    PatternTransform::AlongCurve(c) => {
                        kind = Kind::Along;
                        guide = Some(c.path);
                        direction = None;
                        reversed = c.reversed;
                        tangent = c.tangent;
                        skipped = c.skipped.clone();
                        offset = Number::saved(&c.offset_mm, source.sketch_units.length_unit());
                        if let Some(n) = &c.count {
                            count = Number::saved(n, Unit::Unitless);
                        }
                        if let Some(e) = &c.spacing_mm {
                            spacing = Number::saved(e, source.sketch_units.length_unit());
                        }
                        mode = match (&c.count, &c.spacing_mm) {
                            (None, _) => Mode::Pitch,
                            (_, None) => Mode::Count,
                            _ => Mode::Both,
                        };
                        PatternGeometry::AlongCurve(c.clone())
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
        let previous = match &target {
            Target::Add(t) => t.previous_feature,
            Target::Edit { .. } => record
                .payload
                .previous_feature()
                .expect("pattern predecessor"),
        };
        let unit = source.sketch_units.length_unit();
        let new_feature = editing.unwrap_or_else(ObjectId::new);
        let mut form = Form {
            previous,
            rows: saved_rows.is_some(),
            row_axis: saved_rows.as_ref().map_or(Vec3::Y, |r| r.direction),
            row_reversed: saved_rows.as_ref().is_some_and(|r| r.reversed),
            row_count: saved_rows.as_ref().map_or_else(
                || Number::new("2"),
                |r| Number::saved(&r.count, Unit::Unitless),
            ),
            row_spacing: saved_rows.as_ref().map_or_else(
                || Number::new(&crate::quantity::shown(10., unit)),
                |r| Number::saved(&r.spacing_mm, unit),
            ),
            saved_rows,
            inputs: source.inputs(),
            new_feature,
            axis: datum,
            guide,
            mode,
            offset,
            tangent,
            skipped,
            history: crate::edge_selection::History::before(source, new_feature),
            read: None,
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
            origin: [origin.x, origin.y, origin.z]
                .map(|v| crate::quantity::shown(v, source.sketch_units.length_unit())),
            reversed,
            count,
            spacing,
            angle,
            plane,
            initial_state: String::new(),
            refusal: None,
        };
        form.initial_state = form.input_state();
        self.form = Some(Box::new(form));
        true
    }
}

#[cfg(test)]
#[path = "../../../ferritecad-fixtures/tests/support/pattern_model.rs"]
pub(crate) mod pattern_model;
#[cfg(test)]
#[allow(clippy::panic)]
mod tests;
