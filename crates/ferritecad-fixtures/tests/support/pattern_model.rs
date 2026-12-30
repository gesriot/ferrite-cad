// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_fixtures::{
    datum_planes::circle,
    result_sets::{extrusion, rectangle},
};
use ferritecad_types::{ObjectId, Result, StableEntityId, Transform};
use std::path::Path;

pub fn id(n: usize) -> ObjectId {
    format!("01960000-0000-7000-8000-{n:012x}")
        .parse()
        .expect("fixture identity")
}
pub fn sketch(n: usize, mut sketch: Sketch) -> Result<EditChange> {
    for (i, c) in sketch.curves.iter_mut().enumerate() {
        c.id = StableEntityId::from_bytes(id(n * 100 + i).to_bytes())?;
    }
    Ok(EditChange::AddSketch {
        object: id(n),
        name: None,
        sketch,
    })
}
pub fn add(n: usize, feature: FeatureAddition) -> EditChange {
    EditChange::AddFeature {
        object: id(n),
        body: id(2),
        name: None,
        feature,
    }
}
pub fn pattern(transform: PatternTransform, source: PatternSource) -> EditChange {
    add(8, FeatureAddition::Pattern { source, transform })
}
pub fn row(count: f64, pitch: f64) -> Result<EditChange> {
    Ok(pattern(
        PatternTransform::Linear {
            second: None,
            direction: PatternDirection::Vector {
                x: 2.,
                y: 0.,
                z: 0.,
            },
            reversed: false,
            count: Expression::constant(count)?,
            spacing_mm: Expression::constant(pitch)?,
        },
        PatternSource::Features {
            features: vec![id(6)],
        },
    ))
}
pub fn base(doc: &mut Document, profile: Sketch, height: f64) -> Result<()> {
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(1),
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        sketch(4, profile)?,
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(3),
            feature_name: None,
            feature: extrusion(id(4), SolidOperation::NewBody, height)?,
        },
    ])?;
    Ok(())
}
pub fn drill(doc: &mut Document, center: [f64; 2], r: f64) -> Result<()> {
    doc.write_changes(&[
        sketch(5, circle(id(1), center, r)?)?,
        add(
            6,
            FeatureAddition::Extrude {
                profile: id(5),
                regions: vec![],
                operation: SolidOperation::Cut,
                reversed: false,
                end_condition: EndCondition::ThroughAll,
            },
        ),
    ])?;
    Ok(())
}
pub fn plate(path: &Path, width: f64) -> Result<Document> {
    let mut doc = Document::create(path)?;
    base(&mut doc, rectangle(id(1), [0., 0.], [width, 40.])?, 10.)?;
    drill(&mut doc, [10., 20.], 3.)?;
    Ok(doc)
}
