// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_fixtures::result_sets::extrusion;
use ferritecad_types::{ObjectId, Result, StableEntityId, Transform};
use std::path::Path;
pub fn id(n: usize) -> ObjectId {
    format!("01980000-0000-7000-8000-{n:012x}")
        .parse()
        .expect("fixture")
}
fn lines(plane: usize, points: &[[f64; 2]]) -> Result<Sketch> {
    let mut curves = vec![];
    for pair in points.windows(2) {
        curves.push(SketchCurve {
            id: StableEntityId::new(),
            construction: false,
            projection: None,
            geometry: SketchGeometry::Line {
                start: Point2::new(pair[0][0], pair[0][1])?,
                end: Point2::new(pair[1][0], pair[1][1])?,
            },
        });
    }
    Ok(Sketch {
        plane: id(plane),
        curves,
        constraints: vec![],
    })
}
pub fn bracket(path: &Path, slope: f64, trace: &[[f64; 2]], cylinder: bool) -> Result<()> {
    let mut d = Document::create(path)?;
    let profile = lines(
        1,
        &[
            [-5., -5.],
            [35., -5.],
            [35., 0.],
            [0., 0.],
            [35. * slope, 35.],
            [-5., 35.],
            [-5., -5.],
        ],
    )?;
    d.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(1),
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        EditChange::AddSketch {
            object: id(2),
            name: None,
            sketch: profile,
        },
        EditChange::AddBody {
            object: id(3),
            name: None,
            feature_object: id(4),
            feature_name: None,
            feature: extrusion(id(2), SolidOperation::NewBody, 20.)?,
        },
        EditChange::AddDatumPlane {
            object: id(5),
            name: None,
            plane: DatumPlane::Offset {
                from: id(1),
                distance_mm: Expression::constant(10.)?,
            },
        },
        EditChange::AddSketch {
            object: id(6),
            name: Some("Web path".into()),
            sketch: lines(5, trace)?,
        },
    ])?;
    if cylinder {
        d.write_changes(&[
            EditChange::AddDatumPlane {
                object: id(8),
                name: None,
                plane: DatumPlane::Fixed {
                    placement: Transform::from_rows([
                        [1., 0., 0., 0.],
                        [0., 0., 1., 0.],
                        [0., -1., 0., 0.],
                    ])?,
                },
            },
            EditChange::AddSketch {
                object: id(9),
                name: None,
                sketch: Sketch {
                    plane: id(8),
                    curves: vec![SketchCurve {
                        id: StableEntityId::new(),
                        projection: None,
                        construction: false,
                        geometry: SketchGeometry::Circle {
                            center: Point2::new(25., -10.)?,
                            radius: 5.,
                        },
                    }],
                    constraints: vec![],
                },
            },
            EditChange::AddFeature {
                object: id(10),
                body: id(3),
                name: None,
                feature: extrusion(id(9), SolidOperation::Add, 20.)?,
            },
        ])?;
    }
    d.close()
}
