// SPDX-License-Identifier: MIT
//! Two coplanar plates meeting on the YZ plane.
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
pub fn stock(doc: &mut Document, thickness: f64, span: f64) -> Result<()> {
    let mut left = rectangle(id(1), [-20., -span / 2.], [0., span / 2.])?;
    left.curves[1].id = StableEntityId::from_bytes(id(401).to_bytes())?;
    let mut wall = rectangle(id(1), [0., -span / 2.], [20., span / 2.])?;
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
            sketch: left,
        },
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(3),
            feature_name: None,
            feature: extrusion(id(4), SolidOperation::NewBody, thickness)?,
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
            feature: extrusion(id(5), SolidOperation::NewBody, thickness)?,
        },
    ])?;
    Ok(())
}

pub fn faces(doc: &Document, k: &mut impl GeometryKernel) -> Result<[EntityReference; 2]> {
    let built = ferritecad_eval::rebuild_cold(doc, k, &OperationContext::default())?;
    let result = (|| {
        Ok([
            sweep_face(
                &built,
                k,
                id(3),
                NamingInput::Curve(StableEntityId::from_bytes(id(401).to_bytes())?),
            )?,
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

pub fn dimensions() -> JointDimensions {
    let n = |x| Expression::constant(x).expect("finite");
    JointDimensions {
        count: n(4.),
        width: n(0.),
        clearance: n(0.2),
        radius: n(0.5),
    }
}
pub fn pair([a, b]: [EntityReference; 2], dimensions: JointDimensions) -> [EditChange; 2] {
    [
        EditChange::AddFeature {
            body: id(2),
            object: id(8),
            name: None,
            feature: FeatureAddition::Fingers {
                faces: vec![a],
                dimensions: Box::new(dimensions),
            },
        },
        EditChange::AddFeature {
            body: id(6),
            object: id(9),
            name: None,
            feature: FeatureAddition::Sockets {
                faces: vec![b],
                fingers: id(8),
            },
        },
    ]
}
