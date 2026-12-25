// SPDX-License-Identifier: MIT
#[path = "combine_model.rs"]
mod model;
use ferritecad_document::*;
use ferritecad_eval::RebuildResult;
use ferritecad_kernel::{SubShapeHandle, SubShapeKind as Kind};
use ferritecad_types::{Result, StableEntityId as Id};
pub use model::*;

pub fn cid(n: usize) -> Id {
    Id::from_bytes(id(n).to_bytes()).expect("fixture curve")
}
pub fn link(b: &RebuildResult, result: usize, h: SubShapeHandle) -> Projection {
    let name = b.topology().features[&id(result)].entities[&h];
    let kind = match h.kind() {
        Kind::Edge => EntityKind::Edge,
        Kind::Vertex => EntityKind::Vertex,
        _ => EntityKind::Face,
    };
    Projection {
        result: id(result),
        entity: EntityReference::new(ReferenceMeaning {
            producer: b.topology().producer(&name.digest).expect("named producer"),
            kind,
            digest: name.digest,
            selection: Selection::One,
        }),
    }
}
pub fn add(
    sketch: usize,
    n: usize,
    source: Projection,
    geometry: SketchGeometry,
    construction: bool,
) -> EditChange {
    EditChange::AddCurve {
        sketch: id(sketch),
        curve: SketchCurve {
            id: cid(n),
            construction,
            projection: Some(Box::new(source)),
            geometry,
        },
    }
}
pub fn sketch(n: usize, plane: usize) -> EditChange {
    EditChange::AddSketch {
        object: id(n),
        name: Some(format!("Guide {n}")),
        sketch: Sketch {
            plane: id(plane),
            curves: vec![],
            constraints: vec![],
        },
    }
}
pub fn depth(feature: usize, value: f64) -> Result<EditChange> {
    Ok(EditChange::SetExpression {
        object: id(feature),
        slot: ExpressionSlot::ExtrudeDistance,
        expression: Expression::constant(value)?,
    })
}
