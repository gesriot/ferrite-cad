// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_fixtures::result_sets::{extrusion, rectangle};
use ferritecad_types::{ObjectId, Result, StableEntityId, Transform, Unit};
use std::path::Path;

pub fn id(n: usize) -> ObjectId {
    format!("01980000-0000-7000-8000-{n:012x}")
        .parse()
        .expect("fixture")
}

pub fn base(path: &Path) -> Result<Document> {
    let mut d = Document::create_with(path, Unit::Millimeter, Unit::Degree)?;
    d.write_changes(&[EditChange::AddDatumPlane {
        object: id(1),
        name: None,
        plane: DatumPlane::Fixed {
            placement: Transform::IDENTITY,
        },
    }])?;
    Ok(d)
}

pub fn body(n: usize, mut sketch: Sketch, feature: FeatureAddition) -> [EditChange; 2] {
    for (i, c) in sketch.curves.iter_mut().enumerate() {
        c.id = StableEntityId::from_bytes(id(100 * n + i).to_bytes()).expect("curve");
    }
    [
        EditChange::AddSketch {
            object: id(n + 1),
            name: None,
            sketch,
        },
        EditChange::AddBody {
            object: id(n),
            name: Some(format!("Part {n}")),
            feature_object: id(n + 2),
            feature_name: None,
            feature,
        },
    ]
}
pub fn block(n: usize, x: f64, width: f64, height: f64) -> Result<[EditChange; 2]> {
    Ok(body(
        n,
        rectangle(id(1), [x, 0.], [x + width, 10.])?,
        extrusion(id(n + 1), SolidOperation::NewBody, height)?,
    ))
}
pub fn combine(target: usize, tools: &[usize], operation: SolidOperation) -> EditChange {
    EditChange::AddFeature {
        object: id(target + 3),
        body: id(target),
        name: Some(format!("Join {target}")),
        feature: FeatureAddition::Combine {
            tools: tools.iter().copied().map(id).collect(),
            operation,
            keep_tools: false,
        },
    }
}
