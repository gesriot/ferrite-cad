// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_types::{ObjectId, Result, StableEntityId, Transform, Unit};
use std::{
    f64::consts::{FRAC_PI_2 as Q, PI, TAU},
    path::Path,
};

pub fn id(n: usize) -> ObjectId {
    format!("01980000-0000-7000-8000-{n:012x}")
        .parse()
        .expect("fixture")
}
pub fn curve(n: usize) -> StableEntityId {
    StableEntityId::from_bytes(id(100 + n).to_bytes()).expect("fixture")
}
pub fn square(x: f64) -> Result<Sketch> {
    let mut s = ferritecad_fixtures::result_sets::rectangle(id(11), [x - 1., -1.], [x + 1., 1.])?;
    for (i, c) in s.curves.iter_mut().enumerate() {
        c.id = curve(i);
    }
    Ok(s)
}
pub fn line(i: usize, a: [f64; 2], b: [f64; 2]) -> SketchCurve {
    SketchCurve {
        projection: None,
        id: curve(i),
        construction: false,
        geometry: SketchGeometry::Line {
            start: Point2 { x: a[0], y: a[1] },
            end: Point2 { x: b[0], y: b[1] },
        },
    }
}
pub fn arc(i: usize, x: f64, y: f64, r: f64, start: f64, end: f64) -> SketchCurve {
    SketchCurve {
        projection: None,
        id: curve(i),
        construction: false,
        geometry: SketchGeometry::Arc {
            center: Point2 { x, y },
            radius: r,
            start_angle: start,
            end_angle: end,
        },
    }
}
pub fn chain(curves: Vec<SketchCurve>) -> Sketch {
    Sketch {
        plane: id(21),
        curves,
        constraints: vec![],
    }
}
pub fn bend(r: f64) -> Sketch {
    chain(vec![
        line(10, [0., 0.], [0., 10.]),
        arc(11, -r, 10., r, 0., Q),
        line(12, [-r, 10. + r], [-r - 10., 10. + r]),
    ])
}
pub fn ring() -> Sketch {
    let mut s = bend(10.);
    s.curves.extend([
        arc(13, -20., 10., 10., Q, PI),
        line(14, [-30., 10.], [-30., 0.]),
        arc(15, -20., 0., 10., PI, PI + Q),
        line(16, [-20., -10.], [-10., -10.]),
        arc(17, -10., 0., 10., -Q, 0.),
    ]);
    s
}
pub fn quarter(r: f64) -> Sketch {
    chain(vec![arc(11, -r, 0., r, 0., TAU / 4.)])
}
pub fn sketch(n: usize, s: Sketch) -> EditChange {
    EditChange::AddSketch {
        object: id(n),
        name: Some(format!("Sketch {n}")),
        sketch: s,
    }
}
pub fn base(path: &Path, section: Sketch, spine: Sketch, placement: Transform) -> Result<Document> {
    base_with_unit(path, section, spine, placement, Unit::Millimeter)
}

pub fn base_with_unit(
    path: &Path,
    section: Sketch,
    spine: Sketch,
    placement: Transform,
    unit: Unit,
) -> Result<Document> {
    let mut doc = Document::create_with(path, unit, Unit::Degree)?;
    let xz = Transform::from_rows([[1., 0., 0., 0.], [0., 0., -1., 0.], [0., 1., 0., 0.]])?;
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(11),
            name: None,
            plane: DatumPlane::Fixed { placement },
        },
        EditChange::AddDatumPlane {
            object: id(21),
            name: None,
            plane: DatumPlane::Fixed {
                placement: xz.then(&placement)?,
            },
        },
        sketch(10, section),
        sketch(20, spine),
    ])?;
    Ok(doc)
}
pub fn sweep(operation: SolidOperation, reversed: bool) -> EditChange {
    let feature = FeatureAddition::Sweep {
        profile: id(10),
        path: id(20),
        reversed,
        operation,
    };
    let name = Some("Rail".into());
    if operation == SolidOperation::NewBody {
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(7),
            feature_name: name,
            feature,
        }
    } else {
        EditChange::AddFeature {
            object: id(7),
            body: id(2),
            name,
            feature,
        }
    }
}

pub fn polyline(points: &[[f64; 2]]) -> Sketch {
    chain(
        points
            .windows(2)
            .enumerate()
            .map(|(i, p)| line(10 + i, p[0], p[1]))
            .collect(),
    )
}

pub fn frame(width: f64, height: f64) -> Sketch {
    polyline(&[
        [0., 0.],
        [0., height],
        [-width, height],
        [-width, 0.],
        [0., 0.],
    ])
}
