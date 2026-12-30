// SPDX-License-Identifier: MIT
use crate::{DatumPlane, DependencyRole, EntityKind, EntityReference, Selection, SketchPointRef};
use ferritecad_types::{CadError, ObjectId, Result, StableEntityId};
use serde::{Deserialize, Serialize};

/// A durable input for a construction plane. A model reference records
/// both the history position and the original producer of the name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DatumReference {
    /// The computed frame of an earlier plane.
    Plane { object: ObjectId },
    /// A curve in the solved drawing, including construction geometry.
    Curve {
        sketch: ObjectId,
        curve: StableEntityId,
    },
    /// A stored point selector in the solved drawing.
    Point {
        sketch: ObjectId,
        point: SketchPointRef,
    },
    /// A single face, edge or vertex in the requested result.
    Model {
        result: ObjectId,
        entity: EntityReference,
    },
}

/// Sketch ends follow stored direction. A model edge starts at the lesser vertex name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatumEnd {
    Start,
    End,
}

impl DatumReference {
    pub(crate) fn dependency(self) -> (ObjectId, DependencyRole) {
        match self {
            Self::Plane { object } => (object, DependencyRole::Plane),
            Self::Curve { sketch, .. } | Self::Point { sketch, .. } => {
                (sketch, DependencyRole::Profile)
            }
            Self::Model { result, .. } => (result, DependencyRole::Support),
        }
    }
}

impl DatumPlane {
    /// The expected model kind also determines the matching datum or sketch input.
    pub(crate) fn inputs(&self) -> Vec<(DatumReference, EntityKind)> {
        use EntityKind::{Edge, Face, Vertex};
        match self {
            Self::Fixed { .. } | Self::Offset { .. } | Self::Face { .. } => Vec::new(),
            Self::Tangent { surface, base, .. } => vec![(*surface, Face), (*base, Face)],
            Self::Angle { base, line, .. } => vec![(*base, Face), (*line, Edge)],
            Self::Points { points } => points.iter().map(|p| (*p, Vertex)).collect(),
            Self::Midplane { first, second } => vec![(*first, Face), (*second, Face)],
            Self::Normal { curve, .. } => vec![(*curve, Edge)],
        }
    }

    pub(crate) fn validate_inputs(&self) -> Result<()> {
        if let Self::Tangent { surface, .. } = self
            && !matches!(surface, DatumReference::Model { .. })
        {
            return Err(CadError::input(
                "a tangent plane needs one cylindrical or conical face",
            ));
        }
        validate_inputs(self.inputs(), &format!("{} plane", self.kind_name()))
    }
}

pub(crate) fn validate_inputs(
    inputs: Vec<(DatumReference, EntityKind)>,
    label: &str,
) -> Result<()> {
    use DatumReference as R;
    for (input, kind) in inputs {
        match (input, kind) {
            (R::Plane { .. }, EntityKind::Face)
            | (R::Curve { .. }, EntityKind::Edge)
            | (R::Point { .. }, EntityKind::Vertex) => {}
            (R::Model { entity, .. }, _)
                if entity.meaning.kind == kind && entity.meaning.selection == Selection::One => {}
            _ => {
                let need = match kind {
                    EntityKind::Face => "a plane or one planar face",
                    EntityKind::Edge => "a sketch curve or one edge",
                    EntityKind::Vertex => "a sketch point or one vertex",
                };
                return Err(CadError::input(format!("{label} needs {need}")));
            }
        }
    }
    Ok(())
}
