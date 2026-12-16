// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_eval::rebuild_cold;
use ferritecad_fixtures::datum_planes::{circle, sweep_face};
use ferritecad_fixtures::result_sets::{extrusion, rectangle};
use ferritecad_kernel::{NamingInput, OperationContext};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Result, StableEntityId, Transform, Unit};
use std::path::Path;

pub fn id(n: usize) -> ObjectId {
    format!("01970000-0000-7000-8000-{n:012x}")
        .parse()
        .expect("fixture identity")
}

pub fn number(n: f64) -> Expression {
    Expression::constant(n).expect("finite measure")
}

pub struct Blank {
    pub doc: Document,
    pub walls: Vec<EntityReference>,
    pub top: EntityReference,
}

pub fn stock(path: &Path, unit: Unit, cylinder: bool) -> Result<Blank> {
    let mut doc = Document::create_with(path, unit, Unit::Degree)?;
    let mut sketch = if cylinder {
        circle(id(1), [0., 0.], 10.)?
    } else {
        rectangle(id(1), [0., 0.], [60., 40.])?
    };
    let mut curves = vec![];
    for (i, c) in sketch.curves.iter_mut().enumerate() {
        c.id = StableEntityId::from_bytes(id(50 + i).to_bytes())?;
        curves.push(c.id);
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
            sketch,
        },
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(3),
            feature_name: None,
            feature: extrusion(id(4), SolidOperation::NewBody, 10.)?,
        },
    ])?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let top = sweep_face(&b, &mut k, id(3), NamingInput::Cap { end: true })?;
    let bottom = sweep_face(&b, &mut k, id(3), NamingInput::Cap { end: false })?;
    let walls = curves
        .into_iter()
        .map(|c| sweep_face(&b, &mut k, id(3), NamingInput::Curve(c)))
        .collect::<Result<_>>()?;
    b.release_all(&mut k);
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(5),
            name: None,
            plane: DatumPlane::Offset {
                from: id(1),
                distance_mm: number(0.),
            },
        },
        EditChange::AddDatumPlane {
            object: id(6),
            name: None,
            plane: DatumPlane::Face {
                result: id(3),
                face: bottom,
                offset_mm: number(0.),
            },
        },
    ])?;
    Ok(Blank { doc, walls, top })
}

pub fn draft(
    faces: Vec<EntityReference>,
    plane: ObjectId,
    reversed: bool,
    angle: Expression,
) -> EditChange {
    EditChange::AddFeature {
        object: id(7),
        body: id(2),
        name: None,
        feature: FeatureAddition::Draft {
            faces,
            plane,
            reversed,
            angle,
        },
    }
}

pub fn five() -> Expression {
    number(5f64.to_radians())
}

pub fn volume_at(degrees: f64) -> f64 {
    let t = 10. * degrees.to_radians().tan();
    10. / 6. * (2400. + (60. - 2. * t) * (40. - 2. * t) + 4. * (60. - t) * (40. - t))
}
