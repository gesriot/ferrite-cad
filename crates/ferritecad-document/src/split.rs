// SPDX-License-Identifier: MIT
use crate::DatumReference;
use ferritecad_types::ObjectId;
use serde::{Deserialize, Serialize};

/// Material to retain after cutting with the directed plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitSide {
    /// Every part, including solids untouched by the cut.
    Both,
    /// The half-space along the normal.
    Positive,
    /// The half-space opposite the normal.
    Negative,
}

/// A through cut with a datum plane or the supporting plane of a flat face.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplitBody {
    /// Input result in this history.
    pub previous: ObjectId,
    /// Oriented reference including the model history position for a face.
    pub plane: DatumReference,
    /// Which side remains visible and available for subsequent features.
    pub side: SplitSide,
}
