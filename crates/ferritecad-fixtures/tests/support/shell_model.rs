// SPDX-License-Identifier: MIT
use ferritecad_document::{DatumPlane, Document, EditChange, EntityReference, SolidOperation};
use ferritecad_eval::rebuild_cold;
use ferritecad_fixtures::datum_planes::{circle, sweep_face};
use ferritecad_fixtures::result_sets::{extrusion, rectangle};
use ferritecad_kernel::{NamingInput, OperationContext};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Result, StableEntityId, Transform};

/// Fixed feature and curve identities make semantic names comparable across machines.
pub fn id(n: usize) -> ObjectId {
    format!("01930000-0000-7000-8000-{n:012x}")
        .parse()
        .expect("fixture identity")
}

#[derive(Clone, Copy)]
pub enum Blank {
    Box,
    Cylinder,
}

pub struct Model {
    pub document: Document,
    pub body: ObjectId,
    pub base: ObjectId,
    pub top: EntityReference,
    pub side: EntityReference,
    pub bottom: EntityReference,
}

impl Model {
    pub fn new(path: &std::path::Path, kernel: &mut OcctKernel, blank: Blank) -> Result<Self> {
        Self::with_document(Document::create(path)?, kernel, blank)
    }

    pub fn with_document(
        document: Document,
        kernel: &mut OcctKernel,
        blank: Blank,
    ) -> Result<Self> {
        let plane = id(1);
        let profile = match blank {
            Blank::Cylinder => circle(plane, [0., 0.], 10.)?,
            Blank::Box => rectangle(plane, [0., 0.], [40., 30.])?,
        };
        Self::prism(document, kernel, profile, 20.)
    }

    pub fn prism(
        mut document: Document,
        kernel: &mut OcctKernel,
        mut profile: ferritecad_document::Sketch,
        height: f64,
    ) -> Result<Self> {
        let plane = profile.plane;
        let body = id(2);
        let base = id(3);
        let sketch = id(4);
        for (i, c) in profile.curves.iter_mut().enumerate() {
            c.id = StableEntityId::from_bytes(id(10 + i).to_bytes())?;
        }
        let curve = profile.curves[0].id;
        document.write_changes(&[
            EditChange::AddDatumPlane {
                object: plane,
                name: None,
                plane: DatumPlane::Fixed {
                    placement: Transform::IDENTITY,
                },
            },
            EditChange::AddSketch {
                object: sketch,
                name: None,
                sketch: profile,
            },
            EditChange::AddBody {
                object: body,
                name: None,
                feature_object: base,
                feature_name: None,
                feature: extrusion(sketch, SolidOperation::NewBody, height)?,
            },
        ])?;
        let initial = rebuild_cold(&document, kernel, &OperationContext::default())?;
        let top = sweep_face(&initial, kernel, base, NamingInput::Cap { end: true })?;
        let bottom = sweep_face(&initial, kernel, base, NamingInput::Cap { end: false })?;
        let side = sweep_face(&initial, kernel, base, NamingInput::Curve(curve))?;
        initial.release_all(kernel);
        Ok(Self {
            document,
            body,
            base,
            top,
            side,
            bottom,
        })
    }
}
