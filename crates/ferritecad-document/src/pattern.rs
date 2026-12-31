// SPDX-License-Identifier: MIT
use crate::{EntityReference, Expression, ObjectPayload, SolidOperation};
use ferritecad_types::{CadError, ObjectId, Point3, Result, Vec3};
use ferritecad_types::{Refusal, Spelling};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Repeat tools in list order, or fuse copies of the preceding solid set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PatternSource {
    Features { features: Vec<ObjectId> },
    Body,
}

/// Linear direction in document coordinates or on the preceding result.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PatternDirection<R = EntityReference> {
    Vector { x: f64, y: f64, z: f64 },
    Datum { object: ObjectId },
    Edge { reference: R },
}

/// Axis through a point in millimetres, or derived from a line or circle.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PatternAxis<R = EntityReference> {
    Axis { origin: Point3, direction: Vec3 },
    Datum { object: ObjectId },
    Edge { reference: R },
}

/// A face plane is referenced through a face datum.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PatternPlane {
    Datum { object: ObjectId },
}

/// Independent row offset in a two-direction linear pattern.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatternRows {
    pub direction: Vec3,
    pub reversed: bool,
    pub count: Expression,
    pub spacing_mm: Expression,
}

/// Placement of copies after instance zero. Count includes the original.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PatternTransform {
    AlongCurve(Box<CurvePattern>),
    Linear {
        direction: PatternDirection,
        reversed: bool,
        count: Expression,
        spacing_mm: Expression,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        second: Option<Box<PatternRows>>,
    },
    Circular {
        axis: PatternAxis,
        reversed: bool,
        count: Expression,
        angle: Expression,
    },
    Mirror {
        plane: PatternPlane,
    },
}

/// Placement edit preserving both the transform kind and its expressions.
#[derive(Debug, Clone, PartialEq)]
pub enum PatternGeometry {
    AlongCurve(Box<CurvePattern>),
    Linear {
        direction: PatternDirection,
        reversed: bool,
    },
    Circular {
        axis: PatternAxis,
        reversed: bool,
    },
    Mirror {
        plane: PatternPlane,
    },
}

/// One history step applying transformed copies to the preceding solid set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pattern {
    /// Result before the first operation.
    pub previous: ObjectId,
    /// Original tools or the entire predecessor.
    pub source: PatternSource,
    /// Placement relative to each original.
    pub transform: PatternTransform,
}

impl Pattern {
    /// Source features, empty for a whole-body operation.
    pub fn features(&self) -> &[ObjectId] {
        match &self.source {
            PatternSource::Features { features } => features,
            PatternSource::Body => &[],
        }
    }
    /// Edge selected on the predecessor, if any.
    pub fn edge(&self) -> Option<&EntityReference> {
        match &self.transform {
            PatternTransform::Linear {
                direction: PatternDirection::Edge { reference },
                ..
            }
            | PatternTransform::Circular {
                axis: PatternAxis::Edge { reference },
                ..
            } => Some(reference),
            _ => None,
        }
    }
    pub fn rows(&self) -> Option<&PatternRows> {
        match &self.transform {
            PatternTransform::Linear { second, .. } => second.as_deref(),
            _ => None,
        }
    }

    /// Total number of placements, including the original.
    pub fn count(&self) -> f64 {
        self.columns() * self.rows().map_or(1., |r| r.count.value())
    }

    /// Number along the first direction.
    pub fn columns(&self) -> f64 {
        match &self.transform {
            PatternTransform::Linear { count, .. } | PatternTransform::Circular { count, .. } => {
                count.value()
            }
            PatternTransform::AlongCurve(c) => c.count.as_ref().map_or(2., Expression::value),
            PatternTransform::Mirror { .. } => 2.,
        }
    }
    pub(crate) fn structure(&self) -> Result<()> {
        if let PatternSource::Features { features } = &self.source {
            if features.is_empty() {
                return Err(CadError::input(
                    "a pattern needs at least one source feature",
                ));
            }
            let mut seen = BTreeSet::new();
            for id in features {
                if !seen.insert(id) {
                    return Err(CadError::input(format!("duplicate pattern source {id}")));
                }
            }
        }
        if let Some(r) = self.guide() {
            crate::datum::validate_inputs(vec![(r, crate::EntityKind::Edge)], "Pattern")?;
        }
        if let PatternTransform::AlongCurve(c) = &self.transform
            && (!matches!(
                c.path,
                crate::DatumReference::Curve { .. } | crate::DatumReference::Model { .. }
            ) || c.count.is_none() && c.spacing_mm.is_none()
                || c.skipped.contains(&0)
                || c.skipped.iter().any(|k| *k >= 1000)
                || c.skipped.windows(2).any(|w| w[0] >= w[1]))
        {
            return Err(CadError::input(
                "Choose a curve and a count or spacing. List skipped copies once in increasing order.",
            ));
        }
        if let Some(r) = self.edge() {
            crate::entity_reference::validate_edges(&[*r])?;
        }
        Ok(())
    }
    pub(crate) fn dimensions(&self) -> Result<()> {
        if let PatternTransform::AlongCurve(c) = &self.transform
            && (c.offset_mm.value() < 0. || c.spacing_mm.as_ref().is_some_and(|s| s.value() <= 0.))
        {
            return Err(CadError::input(
                "Use a nonnegative start offset and positive spacing.",
            ));
        }
        let n = self.columns();
        if let Some(rows) = self.rows() {
            let m = rows.count.value();
            if !(2.0..=1000.0).contains(&m) || m.fract() != 0. || n * m > 1000. {
                return Err(CadError::input(
                    "use at least two rows and at most 1000 instances in total",
                ));
            }
            if !(rows.spacing_mm.value() > 0. && rows.spacing_mm.value().is_finite()) {
                return Err(CadError::input(
                    "second spacing must be positive and finite",
                ));
            }
            rows.direction.normalized()?;
        }
        if !(2.0..=1000.0).contains(&n) || n.fract() != 0. {
            return Err(CadError::input(
                "pattern count must be an integer from 2 to 1000",
            ));
        }
        match &self.transform {
            PatternTransform::Linear { spacing_mm, .. }
                if !spacing_mm.value().is_finite() || spacing_mm.value() <= 0. =>
            {
                Err(CadError::input(
                    "pattern spacing must be positive and finite",
                ))
            }
            PatternTransform::Circular { angle, .. }
                if !(angle.value() > 0. && angle.value() <= std::f64::consts::TAU) =>
            {
                Err(CadError::invalid(
                    Refusal::new("pattern angle must be greater than 0 and at most ")
                        .number(360., Spelling::Degrees),
                ))
            }
            _ => Ok(()),
        }
    }
    pub(crate) fn check_sources<'a>(
        &self,
        get: impl Fn(ObjectId) -> Option<&'a ObjectPayload>,
    ) -> Result<()> {
        for id in self.features() {
            Self::check_source(self.previous, *id, &get)?;
        }
        if let PatternTransform::Mirror {
            plane: PatternPlane::Datum { object },
        } = self.transform
            && !matches!(get(object), Some(ObjectPayload::DatumPlane(_)))
        {
            return Err(CadError::input(format!(
                "mirror plane {object} must be a datum plane"
            )));
        }
        Ok(())
    }

    /// Share the document's tool and history checks with the source picker.
    pub fn check_source<'a>(
        previous: ObjectId,
        id: ObjectId,
        get: impl Fn(ObjectId) -> Option<&'a ObjectPayload>,
    ) -> Result<()> {
        let mut earlier = BTreeSet::new();
        let mut next = Some(previous);
        let op = match get(id) {
            Some(ObjectPayload::Extrude(e)) => e.operation,
            Some(ObjectPayload::Revolve(r)) => r.operation,
            Some(ObjectPayload::Pipe(p)) => p.operation,
            Some(ObjectPayload::Hole(_)) => SolidOperation::Cut,
            Some(ObjectPayload::Rib(_) | ObjectPayload::Boss(_)) => SolidOperation::Add,
            Some(ObjectPayload::Fillet(_) | ObjectPayload::Chamfer(_)) => {
                return Err(CadError::input(
                    "Fillet and Chamfer need result edges. Repeat the Hole first, then select the copied rims.",
                ));
            }
            _ => {
                return Err(CadError::input(format!(
                    "pattern source {id} must be an Extrude, Revolve, Hole, Rib or Boss"
                )));
            }
        };
        if op == SolidOperation::NewBody {
            return Err(CadError::input(format!(
                "pattern source {id} cannot use NewBody"
            )));
        }
        while let Some(step) = next {
            if step == id {
                return Ok(());
            }
            if !earlier.insert(step) {
                break;
            }
            next = get(step).and_then(ObjectPayload::previous_feature);
        }
        Err(CadError::input(format!(
            "pattern source {id} must precede the pattern in the same Body"
        )))
    }
    pub(crate) fn replace_geometry(&mut self, geometry: PatternGeometry) -> Result<()> {
        match (&mut self.transform, geometry) {
            (PatternTransform::AlongCurve(old), PatternGeometry::AlongCurve(new)) => *old = new,
            (
                PatternTransform::Linear {
                    direction,
                    reversed,
                    ..
                },
                PatternGeometry::Linear {
                    direction: d,
                    reversed: r,
                },
            ) => (*direction, *reversed) = (d, r),
            (
                PatternTransform::Circular { axis, reversed, .. },
                PatternGeometry::Circular {
                    axis: a,
                    reversed: r,
                },
            ) => (*axis, *reversed) = (a, r),
            (PatternTransform::Mirror { plane }, PatternGeometry::Mirror { plane: p }) => {
                *plane = p
            }
            _ => {
                return Err(CadError::input(
                    "changing pattern kind requires replacing the feature",
                ));
            }
        }
        Ok(())
    }
}

/// Exactly two of count, spacing and the remaining length determine the stations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CurvePattern {
    pub path: crate::DatumReference,
    pub reversed: bool,
    pub tangent: bool,
    pub offset_mm: Expression,
    pub count: Option<Expression>,
    pub spacing_mm: Option<Expression>,
    pub skipped: Vec<u16>,
}

impl Pattern {
    pub(crate) fn guide(&self) -> Option<crate::DatumReference> {
        match &self.transform {
            PatternTransform::AlongCurve(c) => Some(c.path),
            PatternTransform::Linear {
                direction: PatternDirection::Datum { object },
                ..
            }
            | PatternTransform::Circular {
                axis: PatternAxis::Datum { object },
                ..
            } => Some(crate::DatumReference::Axis { object: *object }),
            _ => None,
        }
    }
}
