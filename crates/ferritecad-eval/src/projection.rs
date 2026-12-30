// SPDX-License-Identifier: MIT
use crate::{RebuildResult, RebuildStatus};
use ferritecad_document::{
    EntityKind, ObjectLabels, Point2, Projection, Selection, Sketch, SketchGeometry as G,
};
use ferritecad_kernel::{GeometryKernel, SketchPlane};
use ferritecad_types::{CadError, ObjectId, Point3, Result, Tolerance, Vec3};

fn project(plane: SketchPlane, p: Point3) -> Result<Point2> {
    let origin = plane.origin();
    let v = Vec3::new(p.x - origin.x, p.y - origin.y, p.z - origin.z)?;
    Point2::new(plane.x_axis().dot(v), plane.y_axis().dot(v))
}

impl RebuildResult {
    pub(crate) fn edge_reversed(
        &self,
        result: ObjectId,
        [a, b]: [ferritecad_kernel::SubShapeHandle; 2],
    ) -> std::result::Result<bool, &'static str> {
        let result = self
            .topology()
            .features
            .get(&result)
            .ok_or("the operation has no result")?;
        // A shape's traversal and native parameter direction can both change.
        // Use the same total order on endpoint names on every read.
        let na = result
            .entities
            .get(&a)
            .ok_or("the start vertex is missing")?;
        let nb = result.entities.get(&b).ok_or("the end vertex is missing")?;
        if a != b && na == nb {
            return Err("the two endpoints have ambiguous names");
        }
        Ok(na > nb)
    }

    /// Read exactly one named occurrence from its requested history position.
    pub fn project_curve(
        &self,
        kernel: &mut (impl GeometryKernel + ?Sized),
        sketch: ObjectId,
        plane: SketchPlane,
        source: Projection,
        labels: &ObjectLabels,
        tolerance: Tolerance,
    ) -> Result<G> {
        let fail = |why: &str| {
            CadError::input(format!(
                "Sketch ‘{}’ cannot project from ‘{}’ because {why}",
                labels.get(sketch),
                labels.get(source.result)
            ))
        };
        let kind = source.entity.meaning.kind;
        if !matches!(kind, EntityKind::Edge | EntityKind::Vertex)
            || source.entity.meaning.selection != Selection::One
        {
            return Err(fail("a projection needs one edge or vertex"));
        }
        if matches!(self.status(source.result), Some(RebuildStatus::Suppressed)) {
            return Err(fail("the operation is suppressed"));
        }
        let names = self.topology();
        let result = names
            .features
            .get(&source.result)
            .ok_or_else(|| fail("the operation has no result"))?;
        let missing = || {
            let split = result.ancestry.iter().any(|(name, descendants)| {
                name.digest == source.entity.meaning.digest && descendants.len() > 1
            });
            if split {
                fail(
                    "the selected entity split into several pieces – replace or detach the projection",
                )
            } else {
                fail("the selected edge or vertex is missing – replace or detach the projection")
            }
        };
        let handles = names
            .resolve(kind, sketch, source.result, &[source.entity])
            .map_err(|_| missing())?;
        let [handle] = handles.as_slice() else {
            return Err(fail("the selection is ambiguous"));
        };
        if kind == EntityKind::Vertex {
            return Ok(G::Point {
                at: project(plane, kernel.vertex_point(*handle)?)?,
            });
        }
        let edge = kernel.analytic_edge(*handle).map_err(|error| {
            if error.kind() == ferritecad_types::ErrorKind::Input {
                fail("only straight, circular and elliptical edges can be projected")
            } else {
                error
            }
        })?;
        let [a, b] = edge.ends;
        let flip = self.edge_reversed(source.result, edge.ends).map_err(fail)?;
        let start = project(plane, kernel.vertex_point(if flip { b } else { a })?)?;
        if let Some(span) = edge.ellipse {
            let e = span.project(
                plane,
                ferritecad_kernel::PlanarPoint::new(start.x, start.y)?,
                a == b,
                flip,
            )?;
            return Ok(G::Ellipse {
                center: Point2::new(e.center.x, e.center.y)?,
                semi_a: e.a,
                semi_b: e.b,
                angle: e.angle,
                trim: e.trim,
            });
        }
        if let Some(span) = edge.circle {
            if span.normal.cross(plane.normal())?.length() > tolerance.angular() {
                return Err(fail("a tilted circle or arc would project to an ellipse"));
            }
            let center = project(plane, span.center)?;
            let radius = span.radius;
            if a == b {
                return Ok(G::Circle { center, radius });
            }
            let start_angle = (start.y - center.y).atan2(start.x - center.x);
            let clockwise = (span.normal.dot(plane.normal()) < 0.) ^ flip;
            let end_angle = start_angle + if clockwise { -span.sweep } else { span.sweep };
            return Ok(G::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            });
        }
        let end = project(plane, kernel.vertex_point(if flip { a } else { b })?)?;
        if (start.x - end.x).hypot(start.y - end.y) <= tolerance.linear() {
            return Err(fail(
                "the edge is perpendicular to the sketch plane – project a vertex instead",
            ));
        }
        Ok(G::Line { start, end })
    }

    pub(crate) fn projected_drawing(
        &self,
        kernel: &mut (impl GeometryKernel + ?Sized),
        id: ObjectId,
        plane: SketchPlane,
        sketch: &Sketch,
        labels: &ObjectLabels,
        tolerance: Tolerance,
    ) -> Result<Sketch> {
        let mut drawing = sketch.clone();
        for curve in &mut drawing.curves {
            if let Some(source) = curve.projection.as_deref() {
                curve.geometry =
                    self.project_curve(kernel, id, plane, *source, labels, tolerance)?;
            }
        }
        Ok(drawing)
    }
}
