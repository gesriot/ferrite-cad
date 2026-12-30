// SPDX-License-Identifier: MIT
//! Constraint references follow surviving points. In particular, an old
//! end and a newly cut end can share a selector but have different meanings.
use super::cuts::Piece;
use super::geometry::Path;
use crate::{
    Sketch, SketchConstraint, SketchConstraintRule as Rule, SketchGeometry as Geometry,
    SketchPointRef as Point, SketchPointSelector as At, SketchSegmentRef as Segment,
    SketchTangency,
};
use ferritecad_types::StableEntityId as Id;
use std::collections::BTreeSet;

pub(super) fn transfer(
    sketch: &mut Sketch,
    drawing: &Sketch,
    id: Id,
    pieces: &[Piece],
    eps: f64,
) -> (Vec<Id>, BTreeSet<Id>) {
    let mut removed = Vec::new();
    let mut released = BTreeSet::new();
    sketch.constraints.retain_mut(|constraint| {
        let points = constraint.rule.points();
        let curves = constraint.rule.curves();
        if !points.iter().any(|p| p.curve == id) && !curves.contains(&id) {
            return true;
        }
        if rewrite(&mut constraint.rule, drawing, id, pieces, eps).is_some() {
            return true;
        }
        removed.push(constraint.id);
        released.extend(curves);
        released.extend(points.into_iter().map(|p| p.curve));
        false
    });
    for piece in pieces {
        for (at, contact) in [(At::Start, piece.start), (At::End, piece.end)] {
            let Some(hit) = contact else {
                continue;
            };
            let point = Point::new(piece.curve.id, at);
            let rule = match hit.end {
                Some(end) => Rule::Coincident {
                    a: point,
                    b: Point::new(hit.target, end),
                },
                None => Rule::PointOnCurve {
                    point,
                    curve: hit.target,
                },
            };
            sketch.constraints.push(SketchConstraint {
                id: Id::new(),
                rule,
            });
        }
    }
    (removed, released)
}

fn rewrite(rule: &mut Rule, drawing: &Sketch, id: Id, pieces: &[Piece], eps: f64) -> Option<()> {
    if let Rule::Reference { measurement } = rule {
        let mut measured = measurement.measure(&drawing.curves).ok()?;
        rewrite(&mut measured, drawing, id, pieces, eps)?;
        *measurement = measured.measurement()?;
        return Some(());
    }
    let first = pieces.first()?.curve.id;
    let remap = |p: &mut Point| {
        if p.curve == id {
            p.curve = match p.at {
                At::Start => pieces.iter().find(|piece| piece.start.is_none())?.curve.id,
                At::End => pieces.iter().find(|piece| piece.end.is_none())?.curve.id,
                At::Center | At::AxisA | At::AxisB | At::OppositeA | At::OppositeB => first,
                At::At | At::SplinePoint(_) => return None,
            };
        }
        Some(())
    };
    match rule {
        Rule::Radius { curve, .. } => *curve = first,
        Rule::RadiusDifference {
            source: curve_a,
            copy: curve_b,
            ..
        }
        | Rule::Tangent(SketchTangency::Curves { curve_a, curve_b }) => {
            if *curve_a == id {
                *curve_a = first;
            }
            if *curve_b == id {
                *curve_b = first;
            }
        }
        Rule::PointLineDistance { point, line, .. } if *line == id => {
            // Splitting preserves direction. Follow the perpendicular foot
            // when it lands on the second piece, otherwise keep the first.
            *line = first;
            if let Some(last) = pieces.get(1) {
                let path = Path::new(&last.curve.geometry, eps)?;
                if path.contains(path.projection(position(drawing, *point, eps)?)) {
                    *line = last.curve.id;
                }
            }
        }
        Rule::PointOnCurve { point, curve } if *curve == id => {
            // A support extends beyond both pieces. Prefer the piece that
            // still contains the other point, then the original support.
            *curve = first;
            if let Some(last) = pieces.get(1) {
                let p = position(drawing, *point, eps)?;
                let path = Path::new(&last.curve.geometry, eps)?;
                if path.parameter(p, eps).is_some_and(|t| path.contains(t)) {
                    *curve = last.curve.id;
                }
            }
        }
        _ => {}
    }
    map_points(rule, remap)
}

/// Move references without losing the direction of a segment or the
/// distinction between a named point and its supporting curve.
pub(super) fn map_points(rule: &mut Rule, remap: impl Fn(&mut Point) -> Option<()>) -> Option<()> {
    let segment = |s: &mut Segment| {
        remap(&mut s.from)?;
        remap(&mut s.to)
    };
    match rule {
        Rule::Reference { measurement } => match measurement {
            crate::ReferenceDimension::Distance { a, b } => {
                remap(a)?;
                remap(b)?;
            }
            crate::ReferenceDimension::DirectedAngle { a, b } => {
                segment(a)?;
                segment(b)?;
            }
            crate::ReferenceDimension::PointLineDistance { point, .. } => remap(point)?,
            _ => {}
        },
        Rule::Fixed { point, .. } => remap(point)?,
        Rule::Coincident { a, b }
        | Rule::Distance { a, b, .. }
        | Rule::Horizontal { a, b }
        | Rule::Vertical { a, b }
        | Rule::Tangent(
            SketchTangency::Ends { a, b }
            | SketchTangency::SplineEnd {
                spline: a,
                neighbour: b,
            },
        ) => {
            remap(a)?;
            remap(b)?;
        }
        Rule::EqualLength { a, b }
        | Rule::Parallel { a, b }
        | Rule::Perpendicular { a, b }
        | Rule::Collinear { a, b }
        | Rule::DirectedAngle { a, b, .. } => {
            segment(a)?;
            segment(b)?;
        }
        Rule::Symmetric { a, b, axis } => {
            remap(a)?;
            remap(b)?;
            segment(axis)?;
        }
        Rule::Midpoint { point, segment: s } => {
            remap(point)?;
            segment(s)?;
        }
        Rule::PointLineDistance { point, .. } | Rule::PointOnCurve { point, .. } => remap(point)?,
        Rule::Radius { .. }
        | Rule::RadiusDifference { .. }
        | Rule::Pattern { .. }
        | Rule::Tangent(SketchTangency::Curves { .. }) => {}
    }
    Some(())
}

fn position(drawing: &Sketch, point: Point, eps: f64) -> Option<crate::Point2> {
    let geometry = &drawing
        .curves
        .iter()
        .find(|c| c.id == point.curve)?
        .geometry;
    match (geometry, point.at) {
        (Geometry::Ellipse { .. }, s) => geometry.ellipse_point(s),
        (Geometry::Spline { points, .. }, At::SplinePoint(id)) => {
            points.iter().find(|p| p.id == id).map(|p| p.at)
        }
        (Geometry::Point { at }, At::At) => Some(*at),
        (Geometry::Circle { center, .. } | Geometry::Arc { center, .. }, At::Center) => {
            Some(*center)
        }
        (Geometry::Line { start, .. }, At::Start) => Some(*start),
        (Geometry::Line { end, .. }, At::End) => Some(*end),
        (Geometry::Arc { .. }, At::Start | At::End) => {
            let path = Path::new(geometry, eps)?;
            Some(path.point(if point.at == At::Start {
                0.
            } else {
                path.length
            }))
        }
        _ => None,
    }
}
