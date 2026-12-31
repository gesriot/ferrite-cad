// SPDX-License-Identifier: MIT
//! A foot below XY and an upright wall along Y.
use crate::{
    datum_planes::sweep_face,
    result_sets::{extrusion, rectangle},
};
use ferritecad_document::*;
use ferritecad_kernel::{GeometryKernel, NamingInput, OperationContext};
use ferritecad_types::{ObjectId, Result, StableEntityId, Transform};

pub fn id(n: usize) -> ObjectId {
    format!("01960000-0000-7000-8000-{n:012x}")
        .parse()
        .expect("fixture")
}
pub fn stock(doc: &mut Document, thickness: f64, height: f64) -> Result<()> {
    let mut foot = extrusion(id(4), SolidOperation::NewBody, 3.)?;
    if let FeatureAddition::Extrude { reversed, .. } = &mut foot {
        *reversed = true
    }
    let mut wall = rectangle(id(1), [0., -20.], [thickness, 20.])?;
    wall.curves[3].id = StableEntityId::from_bytes(id(503).to_bytes())?;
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
            sketch: rectangle(id(1), [-14., -20.], [6., 20.])?,
        },
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(3),
            feature_name: None,
            feature: foot,
        },
        EditChange::AddSketch {
            object: id(5),
            name: None,
            sketch: wall,
        },
        EditChange::AddBody {
            object: id(6),
            name: None,
            feature_object: id(7),
            feature_name: None,
            feature: extrusion(id(5), SolidOperation::NewBody, height)?,
        },
    ])?;
    Ok(())
}

pub fn faces(doc: &Document, k: &mut impl GeometryKernel) -> Result<[EntityReference; 2]> {
    let built = ferritecad_eval::rebuild_cold(doc, k, &OperationContext::default())?;
    let result = (|| {
        Ok([
            sweep_face(&built, k, id(3), NamingInput::Cap { end: false })?,
            sweep_face(
                &built,
                k,
                id(7),
                NamingInput::Curve(StableEntityId::from_bytes(id(503).to_bytes())?),
            )?,
        ])
    })();
    built.release_all(k);
    result
}

pub fn dimensions() -> SnapDimensions {
    let n = |v| Expression::constant(v).expect("finite");
    SnapDimensions {
        x: n(0.),
        y: n(0.),
        direction: n(0.),
        length: n(10.),
        width: n(5.),
        thickness: n(1.5),
        reach: n(1.),
        entry: n(30_f64.to_radians()),
        release: n(60_f64.to_radians()),
        clearance: n(0.2),
        count: n(1.),
        pitch: n(10.),
    }
}
pub fn pair(
    [a, b]: [EntityReference; 2],
    style: SnapStyle,
    dimensions: SnapDimensions,
) -> [EditChange; 2] {
    [
        EditChange::AddFeature {
            body: id(2),
            object: id(8),
            name: None,
            feature: FeatureAddition::Hook {
                faces: vec![a],
                style,
                dimensions: Box::new(dimensions),
            },
        },
        EditChange::AddFeature {
            body: id(6),
            object: id(9),
            name: None,
            feature: FeatureAddition::Catch {
                faces: vec![b],
                hook: id(8),
            },
        },
    ]
}
