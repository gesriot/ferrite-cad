// SPDX-License-Identifier: MIT
//! Derive endpoint directions from the solved neighbours of a sketch spline.
use super::{CubicSpline, add, scale};
use crate::{
    Point2 as P, SketchConstraint, SketchConstraintRule, SketchCurve, SketchGeometry as G,
    SketchPointRef, SketchPointSelector as Selector, SketchTangency,
};
use ferritecad_types::{CadError, Result};

// The index refers only to the two boundary conditions. Stored references
// always name a point, so insertion cannot silently move the joint.
fn joint(
    curves: &[SketchCurve],
    spline: SketchPointRef,
    neighbour: SketchPointRef,
) -> std::result::Result<(usize, &G), &'static str> {
    let geometry = |id| curves.iter().find(|c| c.id == id).map(|c| &c.geometry);
    let Some(G::Spline { points, closed }) = geometry(spline.curve) else {
        return Err("Select an open spline end");
    };
    if *closed {
        return Err("A closed spline has no end. Select an open spline");
    }
    let Selector::SplinePoint(id) = spline.at else {
        return Err("Use spline_point with the point ID at the spline end");
    };
    let end = [points.first(), points.last()]
        .iter()
        .position(|p| p.is_some_and(|p| p.id == id))
        .ok_or("Select the first or last point of the open spline")?;
    match geometry(neighbour.curve) {
        Some(g @ (G::Line { .. } | G::Arc { .. }))
            if matches!(neighbour.at, Selector::Start | Selector::End) =>
        {
            Ok((end, g))
        }
        _ => Err("Select the end of a line or arc beside the spline"),
    }
}

impl SketchTangency {
    /// Validate both operands before enabling a tangent joint.
    pub fn spline_end(
        curves: &[SketchCurve],
        spline: SketchPointRef,
        neighbour: SketchPointRef,
    ) -> std::result::Result<Self, &'static str> {
        joint(curves, spline, neighbour)?;
        Ok(Self::SplineEnd { spline, neighbour })
    }
}

impl SketchCurve {
    /// Fit against the same solved drawing used for the profile and display.
    pub fn fit_spline(
        &self,
        curves: &[SketchCurve],
        rules: &[SketchConstraint],
        eps: f64,
    ) -> Result<CubicSpline> {
        if let G::Bezier { poles } = self.geometry {
            self.geometry.validate()?;
            return Ok(CubicSpline {
                knots: vec![0., 1.],
                poles: poles.to_vec(),
                spans: vec![poles],
            });
        }
        let G::Spline { points, closed } = &self.geometry else {
            return Err(CadError::input("Select a spline"));
        };
        let mut directions = [None; 2];
        for rule in rules {
            let SketchConstraintRule::Tangent(SketchTangency::SplineEnd { spline, neighbour }) =
                rule.rule
            else {
                continue;
            };
            if spline.curve != self.id {
                continue;
            }
            let (end, other) = joint(curves, spline, neighbour).map_err(CadError::input)?;
            let at_start = neighbour.at == Selector::Start;
            let forward = match *other {
                G::Line { start, end } => {
                    let v = add(end, -1., start);
                    let length = (v.x * v.x + v.y * v.y).sqrt();
                    if !length.is_finite() || length <= eps {
                        return Err(CadError::input(
                            "A spline tangent needs a line of nonzero length",
                        ));
                    }
                    scale(1. / length, v)
                }
                G::Arc {
                    start_angle,
                    end_angle,
                    ..
                } => {
                    let angle = if at_start { start_angle } else { end_angle };
                    scale(
                        (end_angle - start_angle).signum(),
                        P {
                            x: -angle.sin(),
                            y: angle.cos(),
                        },
                    )
                }
                _ => unreachable!("validated neighbour"),
            };
            // Traverse the neighbour into the first point or out of the last.
            let sign = if at_start == (end == 0) { -1. } else { 1. };
            directions[end] = Some(scale(sign, forward));
        }
        let coords: Vec<_> = points.iter().map(|p| p.at).collect();
        CubicSpline::fit(&coords, *closed, eps, directions)
    }
}
