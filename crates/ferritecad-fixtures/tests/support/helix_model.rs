// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_fixtures::datum_planes::circle;
use ferritecad_fixtures::result_sets::{extrusion, rectangle};
use ferritecad_types::{ObjectId, Result, StableEntityId, Transform, Unit};
use std::path::Path;

pub fn id(n: usize) -> ObjectId {
    format!("01980000-0000-7000-8000-{n:012x}")
        .parse()
        .expect("fixture")
}

pub fn curve(i: usize) -> StableEntityId {
    StableEntityId::from_bytes(id(100 + i).to_bytes()).expect("fixture curve")
}

pub fn section(case: &str) -> Result<Sketch> {
    let mut s = match case {
        "spring" => circle(id(11), [10., 1.], 1.)?,
        "add" | "thread" => {
            let a = Point2::new(9., 0.1)?;
            let b = Point2::new(9., 1.9)?;
            let c = Point2::new(10.2, 1.)?;
            let curves = [(a, b), (b, c), (c, a)]
                .into_iter()
                .enumerate()
                .map(|(i, (start, end))| SketchCurve {
                    projection: None,
                    id: curve(i),
                    construction: false,
                    geometry: SketchGeometry::Line { start, end },
                })
                .collect();
            Sketch {
                plane: id(11),
                curves,
                constraints: vec![],
            }
        }
        "cut" => rectangle(id(11), [11., 2.], [13., 4.])?,
        _ => rectangle(id(11), [9., 0.], [11., 2.])?,
    };
    for (i, c) in s.curves.iter_mut().enumerate() {
        c.id = curve(i);
    }
    Ok(s)
}

pub fn base(path: &Path, unit: Unit, case: &str, sketch: Sketch) -> Result<Document> {
    let mut doc = Document::create_with(path, unit, Unit::Degree)?;
    let mut changes = vec![
        EditChange::AddDatumPlane {
            object: id(11),
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::from_rows([
                    [1., 0., 0., 0.],
                    [0., 0., -1., 0.],
                    [0., 1., 0., 0.],
                ])?,
            },
        },
        EditChange::AddSketch {
            object: id(10),
            name: None,
            sketch,
        },
    ];
    if matches!(case, "cut" | "add") {
        let (r, height) = if case == "cut" { (12., 20.) } else { (9., 12.) };
        let mut disk = circle(id(21), [0., 0.], r)?;
        disk.curves[0].id = curve(20);
        changes.extend([
            EditChange::AddDatumPlane {
                object: id(21),
                name: None,
                plane: DatumPlane::Fixed {
                    placement: Transform::IDENTITY,
                },
            },
            EditChange::AddSketch {
                object: id(20),
                name: None,
                sketch: disk,
            },
            EditChange::AddBody {
                object: id(2),
                name: None,
                feature_object: id(3),
                feature_name: None,
                feature: extrusion(id(20), SolidOperation::NewBody, height)?,
            },
        ]);
    }
    doc.write_changes(&changes)?;
    Ok(doc)
}

pub fn sweep(case: &str) -> Result<EditChange> {
    let (pitch, turns) = match case {
        "thread" | "add" => (2., 5.),
        "cut" => (5., 2.),
        "quarter" | "left" | "reverse" => (5., 0.25),
        "spring" | "fraction" => (5., 2.5),
        "ten" => (5., 10.),
        "hundred" => (5., 100.),
        "one" => (5., 1.),
        _ => unreachable!("known case"),
    };
    let operation = match case {
        "cut" => SolidOperation::Cut,
        "add" => SolidOperation::Add,
        _ => SolidOperation::NewBody,
    };
    let feature = FeatureAddition::Helix {
        profile: id(10),
        axis: RevolveAxis::SketchY,
        pitch: Expression::constant(pitch)?,
        turns: Expression::constant(turns)?,
        reversed: case == "reverse",
        left_handed: case == "left",
        operation,
    };
    Ok(if operation == SolidOperation::NewBody {
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(7),
            feature_name: Some("Coil".into()),
            feature,
        }
    } else {
        EditChange::AddFeature {
            object: id(7),
            body: id(2),
            name: Some("Coil".into()),
            feature,
        }
    })
}

pub fn model(path: &Path, case: &str) -> Result<Document> {
    let mut doc = base(path, Unit::Millimeter, case, section(case)?)?;
    doc.write_changes(&[sweep(case)?])?;
    Ok(doc)
}
