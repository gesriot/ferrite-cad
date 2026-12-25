// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_fixtures::result_sets::{extrusion, rectangle};
use ferritecad_types::{ObjectId, Result, StableEntityId, Transform, Unit};
use std::path::Path;

pub fn id(n: usize) -> ObjectId {
    format!("01960000-0000-7000-8000-{n:012x}")
        .parse()
        .expect("fixture id")
}
pub fn centre(i: usize, x: f64, y: f64) -> Result<SketchCurve> {
    Ok(SketchCurve {
        projection: None,
        id: StableEntityId::from_bytes(id(100 + i).to_bytes())?,
        construction: false,
        geometry: SketchGeometry::Point {
            at: Point2::new(x, y)?,
        },
    })
}
pub fn plate(path: &Path, unit: Unit, z: f64, points: Vec<SketchCurve>) -> Result<Document> {
    let mut doc = Document::create_with(path, unit, Unit::Degree)?;
    let mut profile = rectangle(id(1), [0., 0.], [60., 40.])?;
    for (i, c) in profile.curves.iter_mut().enumerate() {
        c.id = StableEntityId::from_bytes(id(50 + i).to_bytes())?;
    }
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(1),
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        EditChange::AddSketch {
            object: id(4),
            name: None,
            sketch: profile,
        },
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(3),
            feature_name: None,
            feature: extrusion(id(4), SolidOperation::NewBody, 10.)?,
        },
        EditChange::AddDatumPlane {
            object: id(5),
            name: None,
            plane: DatumPlane::Offset {
                from: id(1),
                distance_mm: Expression::constant(z)?,
            },
        },
        EditChange::AddSketch {
            object: id(6),
            name: None,
            sketch: Sketch {
                plane: id(5),
                curves: points,
                constraints: vec![],
            },
        },
    ])?;
    Ok(doc)
}
pub fn add(feature: FeatureAddition) -> EditChange {
    EditChange::AddFeature {
        object: id(7),
        body: id(2),
        name: None,
        feature,
    }
}
pub fn number(n: f64) -> Expression {
    Expression::constant(n).expect("finite measure")
}
pub fn hole(case: &str) -> FeatureAddition {
    let extent = match case {
        "flat" | "drill" => HoleExtent::Blind {
            depth: number(8.),
            tip: if case == "flat" {
                HoleTip::Flat
            } else {
                HoleTip::Drill {
                    angle: number(118f64.to_radians()),
                }
            },
        },
        "through" | "ten" | "counterbore" | "countersink" => HoleExtent::ThroughAll,
        _ => unreachable!(),
    };
    let head = match case {
        "counterbore" => HoleHead::Counterbore {
            diameter: number(11.),
            depth: number(4.),
        },
        "countersink" => HoleHead::Countersink {
            diameter: number(12.),
            angle: number(90f64.to_radians()),
        },
        _ => HoleHead::Simple,
    };
    FeatureAddition::Hole {
        sketch: id(6),
        diameter: number(6.),
        reversed: false,
        extent,
        head,
    }
}
