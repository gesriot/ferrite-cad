// SPDX-License-Identifier: MIT
use crate::{DatumReference, EntityKind, Expression, SolidOperation};
use ferritecad_types::{CadError, ObjectId, Result, StableEntityId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A bend belongs to a persistent station, independent of its position in the list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathPoint {
    pub id: StableEntityId,
    /// A sketch point, vertex or circular edge centre. Coordinates are offsets when set.
    pub anchor: Option<DatumReference>,
    pub xyz: [Expression; 3],
    pub radius: Option<Expression>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SpacePath {
    Points {
        points: Vec<PathPoint>,
        radius: Expression,
        #[serde(default)]
        closed: bool,
    },
    /// Expand both ends of a seed along unique tangent continuations.
    Edges {
        seed: DatumReference,
        #[serde(default)]
        reversed: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PipeSection<E = Expression> {
    Round { diameter: E, thickness: E },
    Sketch { profile: ObjectId },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pipe {
    pub section: PipeSection,
    pub path: SpacePath,
    pub operation: SolidOperation,
    pub previous: Option<ObjectId>,
}

impl Pipe {
    pub(crate) fn references(&self) -> Vec<DatumReference> {
        match &self.path {
            SpacePath::Points { points, .. } => points.iter().filter_map(|p| p.anchor).collect(),
            SpacePath::Edges { seed, .. } => vec![*seed],
        }
    }

    pub(crate) fn validate_path(&self) -> Result<()> {
        if let SpacePath::Points { points, closed, .. } = &self.path {
            let count = if *closed { 3 } else { 2 };
            if points.len() < count {
                return Err(CadError::input(format!(
                    "Pipe needs at least {count} path points"
                )));
            }
            let mut seen = BTreeSet::new();
            for (i, p) in points.iter().enumerate() {
                if !seen.insert(p.id) {
                    return Err(CadError::input(format!(
                        "Vertex {} repeats a point ID",
                        i + 1
                    )));
                }
            }
        }
        for source in self.references() {
            let kind = match (&self.path, source) {
                (SpacePath::Edges { .. }, DatumReference::Model { .. }) => EntityKind::Edge,
                (SpacePath::Points { .. }, DatumReference::Model { entity, .. })
                    if entity.meaning.kind == EntityKind::Edge =>
                {
                    EntityKind::Edge
                }
                (SpacePath::Points { .. }, _) => EntityKind::Vertex,
                _ => return Err(CadError::input("Select one model edge for Pipe")),
            };
            crate::datum::validate_inputs(vec![(source, kind)], "Pipe")?;
        }
        Ok(())
    }
}
