// SPDX-License-Identifier: MIT
use crate::{DatumReference, EntityKind, Expression};
use ferritecad_types::ObjectId;
use serde::{Deserialize, Serialize};

/// Placement or scaling in model space. The angle follows the directed axis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Motion {
    Scale {
        center: ScaleCenter,
        factors: [Expression; 3],
    },
    /// Displacement along the model axes in millimetres.
    Translate {
        x: Expression,
        y: Expression,
        z: Expression,
    },
    /// Signed turn about a sketch line or a named straight edge.
    Rotate {
        axis: DatumReference,
        angle: Expression,
    },
    /// Carry the whole right-handed frame, including its origin and in-plane axes.
    Align {
        from: DatumReference,
        to: DatumReference,
    },
}

impl Motion {
    pub(crate) fn inputs(&self) -> Vec<(DatumReference, EntityKind)> {
        match self {
            Self::Scale {
                center: ScaleCenter::Point { point },
                ..
            } => vec![(*point, EntityKind::Vertex)],
            Self::Scale { .. } | Self::Translate { .. } => Vec::new(),
            Self::Rotate { axis, .. } => vec![(*axis, EntityKind::Edge)],
            Self::Align { from, to } => vec![(*from, EntityKind::Face), (*to, EntityKind::Face)],
        }
    }
}

/// One history step on the existing body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveBody {
    /// Input in the same history.
    pub previous: ObjectId,
    /// Placement relative to that result.
    pub motion: Motion,
}

/// A dynamic Body link or an explicit branch point for two independent suffixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CopySource {
    /// Follow the shown result, even when another Body consumes this tool.
    Body(ObjectId),
    /// Follow edits through this feature only.
    Feature(ObjectId),
}

impl CopySource {
    /// Object named by the saved link.
    pub fn id(self) -> ObjectId {
        match self {
            Self::Body(id) | Self::Feature(id) => id,
        }
    }

    /// The concrete feature used both for building and for name ancestry.
    pub fn result(
        self,
        objects: &std::collections::BTreeMap<ObjectId, crate::ObjectRecord>,
    ) -> Option<ObjectId> {
        match self {
            Self::Body(id) => match &objects.get(&id)?.payload {
                crate::ObjectPayload::Body(body) => body.shown_feature(),
                _ => None,
            },
            Self::Feature(id) => Some(id),
        }
    }
}

/// Root of a separate body, following another Body or one of its features.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyBody {
    /// A Body follows its displayed prefix. A feature fixes the branch point in that history.
    pub source: CopySource,
    /// Placement relative to the source.
    pub motion: Motion,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ScaleCenter {
    Origin,
    Body,
    Point { point: DatumReference },
    Coordinates { xyz: ferritecad_types::Point3 },
}

/// A percentage describes final size. Shrinkage is the fraction lost after moulding.
pub fn scale_factor(text: &str, shrinkage: bool) -> ferritecad_types::Result<Expression> {
    let text = text.trim();
    let (number, divisor) = match text.strip_suffix('%') {
        Some(percent) => (percent.trim(), 100.),
        None => (text, 1.),
    };
    if let Ok(value) = number.parse::<f64>() {
        let fraction = value / divisor;
        if shrinkage && !(0.0..1.0).contains(&fraction) {
            return Err(ferritecad_types::CadError::input(
                "Shrinkage must be between 0 and 100%, excluding 100%.",
            ));
        }
        let factor = if shrinkage {
            1. / (1. - fraction)
        } else {
            fraction
        };
        if factor > 0. && factor.is_finite() {
            return Expression::constant(factor);
        }
    } else if divisor == 1. && !shrinkage {
        return Expression::new(text, 0.);
    }
    Err(ferritecad_types::CadError::input(
        "Enter a positive scale factor or percentage.",
    ))
}
