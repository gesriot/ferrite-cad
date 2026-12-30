// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_fixtures::result_sets::rectangle;
use ferritecad_types::{ObjectId, Result, StableEntityId, Transform, Unit};
use std::path::Path;
pub fn id(n: usize) -> ObjectId {
    format!("01980000-0000-7000-8000-{n:012x}")
        .parse()
        .expect("fixture")
}
pub fn side(n: usize) -> StableEntityId {
    StableEntityId::from_bytes(id(100 + n).to_bytes()).expect("shaft side")
}
pub fn section(r: f64, top: f64) -> Result<Sketch> {
    let mut sketch = rectangle(id(1), [0., -20.], [r, 20.])?;
    for (i, c) in sketch.curves.iter_mut().enumerate() {
        c.id = side(i);
        if let SketchGeometry::Line { start, end } = &mut c.geometry {
            if i == 1 {
                end.x = top;
            }
            if i == 2 {
                start.x = top;
            }
        }
    }
    Ok(sketch)
}
pub fn shaft(path: &Path, placement: Transform, unit: Unit, top: f64) -> Result<Document> {
    let mut d = Document::create_with(path, unit, Unit::Degree)?;
    d.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(1),
            name: None,
            plane: DatumPlane::Fixed { placement },
        },
        EditChange::AddSketch {
            object: id(2),
            name: None,
            sketch: section(15., top)?,
        },
        EditChange::AddBody {
            object: id(3),
            name: None,
            feature_object: id(4),
            feature_name: None,
            feature: FeatureAddition::Revolve {
                profile: id(2),
                operation: SolidOperation::NewBody,
                regions: vec![],
                axis: RevolveAxis::SketchY,
                extent: RevolveExtent::FullTurn,
            },
        },
    ])?;
    Ok(d)
}
pub fn resize(r: f64) -> Result<Vec<EditChange>> {
    Ok(section(r, r)?
        .curves
        .into_iter()
        .map(|c| EditChange::SetCurveGeometry {
            sketch: id(2),
            curve: c.id,
            geometry: c.geometry,
        })
        .collect())
}
pub fn slot(plane: DatumPlane) -> Result<Vec<EditChange>> {
    Ok(vec![
        EditChange::AddDatumPlane {
            object: id(5),
            name: None,
            plane,
        },
        EditChange::AddSketch {
            object: id(6),
            name: None,
            sketch: rectangle(id(5), [-3., -10.], [3., 10.])?,
        },
        EditChange::AddFeature {
            object: id(7),
            body: id(3),
            name: Some("Keyway".into()),
            feature: FeatureAddition::Extrude {
                profile: id(6),
                operation: SolidOperation::Cut,
                reversed: true,
                regions: vec![],
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(4.)?,
                },
            },
        },
    ])
}
