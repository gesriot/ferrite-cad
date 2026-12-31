// SPDX-License-Identifier: MIT
use crate::path_model;
use ferritecad_document::*;
use ferritecad_fixtures::{
    datum_planes::circle,
    result_sets::{extrusion, rectangle},
};
use ferritecad_types::{Result, Transform};
pub use path_model::id;
use std::{
    f64::consts::{FRAC_PI_2 as Q, PI},
    path::Path,
};

pub fn profile(case: usize, width: f64, r: f64) -> Result<Sketch> {
    use path_model::{arc, line};
    let mut s = match case {
        0 => {
            let mut s = circle(id(1), [0., 0.], 18.)?;
            s.curves
                .extend(circle(id(1), [0., 0.], 18. - width)?.curves);
            s
        }
        1 => {
            let mut s = rectangle(id(1), [-30., -20.], [30., 20.])?;
            s.curves.extend(
                rectangle(
                    id(1),
                    [-30. + width, -20. + width],
                    [30. - width, 20. - width],
                )?
                .curves,
            );
            s
        }
        2 => {
            let mut s = rectangle(id(1), [-30., -20.], [30., 20.])?;
            s.curves.clear();
            for (i, d) in [(0, 0.), (10, width)] {
                let x = 30. - r;
                let y = 20. - r;
                let a = r - d;
                s.curves.extend([
                    line(i, [x + a, -y], [x + a, y]),
                    arc(i + 1, x, y, a, 0., Q),
                    line(i + 2, [x, y + a], [-x, y + a]),
                    arc(i + 3, -x, y, a, Q, PI),
                    line(i + 4, [-x - a, y], [-x - a, -y]),
                    arc(i + 5, -x, -y, a, PI, PI + Q),
                    line(i + 6, [-x, -y - a], [x, -y - a]),
                    arc(i + 7, x, -y, a, -Q, 0.),
                ]);
            }
            s
        }
        _ => {
            let x = 30. - width;
            let y = 20. - width;
            let points = [
                [4., -20.],
                [30., -20.],
                [30., 20.],
                [-30., 20.],
                [-30., -20.],
                [-4., -20.],
                [-4., -y],
                [-x, -y],
                [-x, y],
                [x, y],
                [x, -y],
                [4., -y],
            ];
            let mut s = path_model::chain(
                (0..points.len())
                    .map(|i| line(i, points[i], points[(i + 1) % points.len()]))
                    .collect(),
            );
            s.plane = id(1);
            s
        }
    };
    for (i, c) in s.curves.iter_mut().enumerate() {
        c.id = path_model::curve(i);
    }
    Ok(s)
}

pub fn stock(path: &Path, sketch: Sketch) -> Result<Document> {
    with_lid(path, sketch, rectangle(id(1), [-31., -21.], [31., 21.])?)
}

pub fn with_lid(path: &Path, sketch: Sketch, mut lid: Sketch) -> Result<Document> {
    let mut doc = Document::create(path)?;
    let mut base = extrusion(id(2), SolidOperation::NewBody, 10.)?;
    if let FeatureAddition::Extrude { reversed, .. } = &mut base {
        *reversed = true;
    }
    for (i, c) in lid.curves.iter_mut().enumerate() {
        c.id = path_model::curve(50 + i);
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
            object: id(2),
            name: None,
            sketch,
        },
        EditChange::AddBody {
            object: id(3),
            name: None,
            feature_object: id(4),
            feature_name: None,
            feature: base,
        },
        EditChange::AddSketch {
            object: id(5),
            name: None,
            sketch: lid,
        },
        EditChange::AddBody {
            object: id(6),
            name: None,
            feature_object: id(7),
            feature_name: None,
            feature: extrusion(id(5), SolidOperation::NewBody, 5.)?,
        },
    ])?;
    Ok(doc)
}
