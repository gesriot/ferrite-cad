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
    Edge { reference: R },
}

/// Axis through a point in millimetres, or derived from a line or circle.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PatternAxis<R = EntityReference> {
    Axis { origin: Point3, direction: Vec3 },
    Edge { reference: R },
}

/// A face plane is referenced through a face datum.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PatternPlane {
    Datum { object: ObjectId },
}

/// Placement of copies after instance zero. Count includes the original.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PatternTransform {
    Linear {
        direction: PatternDirection,
        reversed: bool,
        count: Expression,
        spacing_mm: Expression,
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
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PatternGeometry {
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
    /// Number of instances, including the source.
    pub fn count(&self) -> f64 {
        match &self.transform {
            PatternTransform::Linear { count, .. } | PatternTransform::Circular { count, .. } => {
                count.value()
            }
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
        if let Some(r) = self.edge() {
            crate::entity_reference::validate_edges(&[*r])?;
        }
        Ok(())
    }
    pub(crate) fn dimensions(&self) -> Result<()> {
        let n = self.count();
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
        let mut earlier = BTreeSet::new();
        let mut next = Some(self.previous);
        while let Some(id) = next {
            if !earlier.insert(id) {
                break;
            }
            next = get(id).and_then(ObjectPayload::previous_feature);
        }
        for id in self.features() {
            let op = match get(*id) {
                Some(ObjectPayload::Extrude(e)) => e.operation,
                Some(ObjectPayload::Revolve(r)) => r.operation,
                _ => {
                    return Err(CadError::input(format!(
                        "pattern source {id} must be an Extrude or Revolve"
                    )));
                }
            };
            if op == SolidOperation::NewBody {
                return Err(CadError::input(format!(
                    "pattern source {id} cannot use NewBody"
                )));
            }
            if !earlier.contains(id) {
                return Err(CadError::input(format!(
                    "pattern source {id} must precede the pattern in the same Body"
                )));
            }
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
    pub(crate) fn replace_geometry(&mut self, geometry: PatternGeometry) -> Result<()> {
        match (&mut self.transform, geometry) {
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
