// SPDX-License-Identifier: MIT
//! Trim and extend operate on the solved drawing. A curve released from
//! a removed rule starts from its last visible geometry.
mod cuts;
mod geometry;
mod transfer;

use crate::{EditChange, Sketch, SketchGeometry as Geometry};
use ferritecad_types::{CadError, Result, StableEntityId};
use geometry::{Path, distance};

/// One trim or extension, including the change in freedom of the whole sketch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurveEditReport {
    pub sketch_id: ferritecad_types::ObjectId,
    pub curve_id: StableEntityId,
    pub removed_constraints: Vec<StableEntityId>,
    pub written_curves: Vec<StableEntityId>,
    pub degrees_of_freedom_before: usize,
    pub degrees_of_freedom_after: usize,
}

// With no rules, every independent coordinate is free and no native solve runs.
fn solved_drawing(sketch: &Sketch, solved: Option<(Sketch, usize)>) -> Result<(Sketch, usize)> {
    if let Some(result) = solved {
        return Ok(result);
    }
    if !sketch.constraints.is_empty() {
        return Err(CadError::unsupported(
            "trim and extend require a sketch solver for constrained geometry",
        ));
    }
    let free = sketch
        .curves
        .iter()
        .map(|curve| match curve.geometry {
            Geometry::Point { .. } => 2,
            Geometry::Line { .. } => 4,
            Geometry::Circle { .. } => 3,
            Geometry::Arc { .. } => 5,
        })
        .sum();
    Ok((sketch.clone(), free))
}

impl EditChange {
    pub(crate) fn edit_curve(
        &self,
        sketch: &Sketch,
        eps: f64,
        mut solve: impl FnMut(&Sketch) -> Result<Option<(Sketch, usize)>>,
    ) -> Result<(Sketch, CurveEditReport)> {
        let id = match self {
            Self::TrimCurve { curve, .. } | Self::ExtendCurve { curve, .. } => *curve,
            _ => unreachable!("expected a trim or extension"),
        };
        sketch.validate()?;
        let (mut drawing, degrees_of_freedom_before) = solved_drawing(sketch, solve(sketch)?)?;
        let index = drawing
            .curves
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| CadError::input(format!("sketch has no curve {id}")))?;
        let curve = &drawing.curves[index];
        let path = Path::new(&curve.geometry, eps)
            .ok_or_else(|| CadError::input("choose a nondegenerate line, circle or arc"))?;
        let hits = cuts::hits(&drawing, id, path, eps);
        let pieces = match *self {
            Self::TrimCurve { point, .. } => cuts::trim(curve, path, point, hits, eps)?,
            Self::ExtendCurve { end, .. } => cuts::extend(curve, path, end, hits, eps)?,
            _ => unreachable!(),
        };
        let mut edited = sketch.clone();
        let (removed_constraints, released) =
            transfer::transfer(&mut edited, &drawing, id, &pieces, eps);
        // Do this before splicing. Only the subject can change identity or
        // ordering, and its replacement pieces already use solved geometry.
        let mut written_curves = Vec::new();
        for (saved, shown) in edited.curves.iter_mut().zip(&drawing.curves) {
            if saved.id == id {
                written_curves.extend(pieces.iter().map(|p| p.curve.id));
            } else if released.contains(&saved.id) {
                saved.geometry.clone_from(&shown.geometry);
                written_curves.push(saved.id);
            }
        }
        edited
            .curves
            .splice(index..=index, pieces.iter().map(|p| p.curve.clone()));
        drawing
            .curves
            .splice(index..=index, pieces.into_iter().map(|p| p.curve));
        edited.validate()?;
        let (actual, degrees_of_freedom_after) = solved_drawing(&edited, solve(&edited)?)?;
        for (expected, found) in drawing.curves.iter().zip(&actual.curves) {
            if !matches_geometry(&expected.geometry, &found.geometry, eps) {
                return Err(CadError::input(format!(
                    "the edit would move curve {} when solved",
                    expected.id
                )));
            }
        }
        Ok((
            edited,
            CurveEditReport {
                sketch_id: self.object(),
                curve_id: id,
                removed_constraints,
                written_curves,
                degrees_of_freedom_before,
                degrees_of_freedom_after,
            },
        ))
    }
}

// Endpoints alone cannot distinguish complementary arcs. Check the middle
// of the sweep too, allowing either angle to wrap at the seam.
fn matches_geometry(a: &Geometry, b: &Geometry, eps: f64) -> bool {
    use Geometry::*;
    match (a, b) {
        (Point { at: a }, Point { at: b }) => distance(*a, *b) <= eps,
        (Line { start: a, end: b }, Line { start: c, end: d }) => {
            distance(*a, *c) <= eps && distance(*b, *d) <= eps
        }
        (
            Circle {
                center: a,
                radius: r,
            },
            Circle {
                center: b,
                radius: s,
            },
        ) => distance(*a, *b) <= eps && (r - s).abs() <= eps,
        (
            Arc {
                center: p,
                radius: r,
                ..
            },
            Arc {
                center: q,
                radius: s,
                ..
            },
        ) => {
            let (Some(u), Some(v)) = (Path::new(a, eps), Path::new(b, eps)) else {
                return a == b;
            };
            distance(*p, *q) <= eps
                && (r - s).abs() <= eps
                && [0., 0.5, 1.]
                    .into_iter()
                    .all(|t| distance(u.point(t * u.length), v.point(t * v.length)) <= eps)
        }
        _ => false,
    }
}
