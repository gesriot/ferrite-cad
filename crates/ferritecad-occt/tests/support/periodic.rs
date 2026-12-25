// SPDX-License-Identifier: MIT
use crate::path_model::curve;
use ferritecad_document::{Point2, SketchCurve, SketchGeometry, SplinePoint};

pub fn periodic() -> SketchCurve {
    let points = [(0., 0.), (-10., 10.), (-20., 0.), (-10., -10.)]
        .into_iter()
        .enumerate()
        .map(|(i, (x, y))| SplinePoint {
            id: curve(70 + i),
            at: Point2 { x, y },
        })
        .collect();
    SketchCurve {
        projection: None,
        id: curve(20),
        construction: false,
        geometry: SketchGeometry::Spline {
            points,
            closed: true,
        },
    }
}

pub fn quarter_length() -> f64 {
    // Four equal chords. The first cubic has control points
    // (0,0), (0,5), (-5,10), (-10,10). All quarters have equal length.
    let n = 16384;
    (0..n)
        .map(|i| {
            let t = (i as f64 + 0.5) / n as f64;
            (15. * t * (2. - t)).hypot(15. * (1. - t * t))
        })
        .sum::<f64>()
        / n as f64
}
