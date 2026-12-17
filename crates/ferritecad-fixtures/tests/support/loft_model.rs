// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_fixtures::datum_planes::circle;
use ferritecad_fixtures::result_sets::{extrusion, rectangle};
use ferritecad_types::{ObjectId, Result, StableEntityId, Transform, Unit, Vec3};
use std::path::Path;

pub fn id(n: usize) -> ObjectId {
    format!("01970000-0000-7000-8000-{n:012x}")
        .parse()
        .expect("fixture identity")
}

pub fn curve(n: usize, i: usize) -> StableEntityId {
    StableEntityId::from_bytes(id(100 * n + i).to_bytes()).expect("curve")
}

pub fn square(n: usize, size: f64) -> Result<Sketch> {
    let r = size / 2.;
    rectangle(id(n + 1), [-r, -r], [r, r])
}

pub fn sketch(n: usize, mut sketch: Sketch) -> EditChange {
    for (i, c) in sketch.curves.iter_mut().enumerate() {
        c.id = curve(n, i);
    }
    EditChange::AddSketch {
        object: id(n),
        name: None,
        sketch,
    }
}

pub fn section(n: usize, z: f64, rotation: Transform, shape: Sketch) -> Result<[EditChange; 2]> {
    let placement = rotation.then(&Transform::from_translation(Vec3::new(0., 0., z)?)?)?;
    Ok([
        EditChange::AddDatumPlane {
            object: id(n + 1),
            name: None,
            plane: DatumPlane::Fixed { placement },
        },
        sketch(n, shape),
    ])
}

pub fn loft(profiles: &[usize], ruled: bool, operation: SolidOperation) -> EditChange {
    let feature = FeatureAddition::Loft {
        profiles: profiles.iter().copied().map(id).collect(),
        ruled,
        operation,
    };
    if operation == SolidOperation::NewBody {
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(7),
            feature_name: Some("Transition".into()),
            feature,
        }
    } else {
        EditChange::AddFeature {
            object: id(7),
            body: id(2),
            name: Some("Transition".into()),
            feature,
        }
    }
}

pub fn base(path: &Path, unit: Unit, case: &str) -> Result<Document> {
    let mut doc = Document::create_with(path, unit, Unit::Degree)?;
    let mut changes = vec![];
    let plain = Transform::IDENTITY;
    if case == "cut" {
        changes.extend(section(
            40,
            0.,
            plain,
            rectangle(id(41), [-30., -20.], [30., 20.])?,
        )?);
        changes.push(EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(3),
            feature_name: None,
            feature: extrusion(id(40), SolidOperation::NewBody, 10.)?,
        });
    }
    let lower = if case == "cone" {
        circle(id(31), [0., 0.], 10.)?
    } else {
        square(30, 20.)?
    };
    changes.extend(section(
        30,
        if case == "cut" { 10. } else { 0. },
        plain,
        lower,
    )?);
    let upper = match case {
        "cone" => circle(id(11), [0., 0.], 5.)?,
        "round" => circle(id(11), [0., 0.], 10.)?,
        "smooth" | "ruled" => square(10, 20.)?,
        "order" => square(10, 16.)?,
        _ => square(10, 10.)?,
    };
    let rotation = match case {
        "turn" => Transform::from_rotation(Vec3::Z, 45f64.to_radians())?,
        "tilt" => Transform::from_rotation(Vec3::X, 30f64.to_radians())?,
        _ => plain,
    };
    let z = match case {
        "cut" | "flat" => 0.,
        "pyramid" | "linear" => 30.,
        _ => 20.,
    };
    changes.extend(section(10, z, rotation, upper)?);
    if matches!(case, "smooth" | "ruled" | "order") {
        changes.extend(section(20, 10., plain, square(20, 10.)?)?);
    }
    doc.write_changes(&changes)?;
    Ok(doc)
}

pub fn model(path: &Path, case: &str) -> Result<Document> {
    let mut doc = base(path, Unit::Millimeter, case)?;
    let profiles: &[usize] = if matches!(case, "smooth" | "ruled" | "order") {
        &[30, 20, 10]
    } else {
        &[30, 10]
    };
    let operation = if case == "cut" {
        SolidOperation::Cut
    } else {
        SolidOperation::NewBody
    };
    doc.write_changes(&[loft(
        profiles,
        matches!(case, "ruled" | "order" | "linear"),
        operation,
    )])?;
    Ok(doc)
}
