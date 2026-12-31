// SPDX-License-Identifier: MIT
//! Evaluate against the named result at the requested history position
//! and the solved drawing, never a mesh or the sketch's stored seed.
use crate::{PresentedCurve, RebuildResult, RebuildStatus};
use ferritecad_document::{
    DatumEnd, DatumPlane, DatumReference as Source, EntityKind, Point2, SketchGeometry as G,
    SketchPointSelector as At,
};
use ferritecad_kernel::{
    FacePlane, GeometryKernel, OperationContext, PlanarPoint, SketchPlane, SubShapeHandle,
};
use ferritecad_types::Refusal;
use ferritecad_types::{CadError, ObjectId, Point3, Result, StableEntityId, Transform, Vec3};

fn vector(a: Point3, b: Point3) -> Result<Vec3> {
    Vec3::new(b.x - a.x, b.y - a.y, b.z - a.z)
}

fn translate(a: Point3, by: Vec3, d: f64) -> Result<Point3> {
    Point3::new(a.x + d * by.x, a.y + d * by.y, a.z + d * by.z)
}

fn model(plane: SketchPlane, p: Point2) -> Result<Point3> {
    plane.to_model(PlanarPoint::new(p.x, p.y)?)
}

fn arc_point(center: Point2, radius: f64, angle: f64) -> Result<Point2> {
    Point2::new(
        center.x + radius * angle.cos(),
        center.y + radius * angle.sin(),
    )
}

fn point(c: &PresentedCurve, at: At) -> Result<Point2> {
    match (c.geometry(), at) {
        (g @ G::Ellipse { .. }, s) => {
            return g
                .ellipse_point(s)
                .ok_or_else(|| CadError::input("Choose a point on the ellipse."));
        }
        (G::Point { at }, At::At) => return Ok(*at),
        (G::Bezier { poles }, At::Start) => return Ok(poles[0]),
        (G::Bezier { poles }, At::End) => return Ok(poles[3]),
        (G::Line { start, .. }, At::Start) => return Ok(*start),
        (G::Line { end, .. }, At::End) => return Ok(*end),
        (G::Circle { center, .. } | G::Arc { center, .. }, At::Center) => return Ok(*center),
        (
            G::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            },
            At::Start | At::End,
        ) => {
            return arc_point(
                *center,
                *radius,
                if at == At::Start {
                    *start_angle
                } else {
                    *end_angle
                },
            );
        }
        (G::Spline { points, .. }, At::SplinePoint(id)) => {
            if let Some(p) = points.iter().find(|p| p.id == id) {
                return Ok(p.at);
            }
        }
        _ => {}
    }
    Err(CadError::input(format!(
        "the sketch curve has no {} point",
        at.as_str()
    )))
}

struct Axis {
    origin: Point3,
    tangent: Vec3,
    // Between the two ends of a straight line, zero for any other curve.
    length: f64,
    // A sketch supplies a persistent binormal even for a straight line.
    binormal: Option<Vec3>,
}

struct Inputs<'a, K: ?Sized> {
    state: &'a RebuildResult,
    object: ObjectId,
    kernel: &'a mut K,
    context: &'a OperationContext,
}

impl<K: GeometryKernel + ?Sized> Inputs<'_, K> {
    fn entity(&self, input: Source, kind: EntityKind) -> Result<SubShapeHandle> {
        let Source::Model { result, entity } = input else {
            return Err(CadError::input("this support needs a model reference"));
        };
        if matches!(self.state.status(result), Some(RebuildStatus::Suppressed)) {
            return Err(CadError::input("the supporting operation is suppressed"));
        }
        let names = self.state.topology();
        let handles = names
            .resolve(kind, self.object, result, &[entity])
            .map_err(|source| {
                let count = names
                    .features
                    .get(&result)
                    .and_then(|f| {
                        f.ancestry
                            .iter()
                            .find(|(name, _)| name.digest == entity.meaning.digest)
                    })
                    .map_or(0, |(_, set)| set.len());
                let failure = match count {
                    0 => "is missing".to_owned(),
                    1 => "does not match its saved producer".to_owned(),
                    _ => format!("split into {count} pieces"),
                };
                CadError::input_because(
                    format!(
                        "the selected {} {failure} – replace the reference",
                        kind.as_str()
                    ),
                    source,
                )
            })?;
        let [handle] = handles.as_slice() else {
            return Err(CadError::input(format!(
                "expected one {}, found {}",
                kind.as_str(),
                handles.len()
            )));
        };
        Ok(*handle)
    }

    fn plane(&mut self, input: Source) -> Result<SketchPlane> {
        if let Source::Plane { object } = input {
            return self
                .state
                .plane(object)
                .ok_or_else(|| CadError::input("the source plane was not built"));
        }
        let h = self.entity(input, EntityKind::Face)?;
        self.kernel
            .support_plane(&[h], self.context)?
            .sketch_plane(self.context.tolerance())
    }

    fn drawing(
        &self,
        sketch: ObjectId,
        id: StableEntityId,
    ) -> Result<(SketchPlane, &PresentedCurve)> {
        let drawing = self
            .state
            .sketch_presentation(sketch)
            .ok_or_else(|| CadError::input("the supporting sketch was not built"))?;
        let c = drawing
            .curves()
            .iter()
            .find(|c| c.id() == id)
            .ok_or_else(|| CadError::input("the selected sketch curve is missing"))?;
        Ok((drawing.plane(), c))
    }

    fn point(&mut self, input: Source) -> Result<Point3> {
        if let Source::DatumPoint { object } = input {
            return self
                .state
                .datum_point(object)
                .ok_or_else(|| CadError::input("The selected point is missing."));
        }
        if let Source::Point { sketch, point: p } = input {
            let (plane, c) = self.drawing(sketch, p.curve)?;
            return model(plane, point(c, p.at)?);
        }
        let h = self.entity(input, EntityKind::Vertex)?;
        self.kernel.vertex_point(h)
    }

    fn axis(&mut self, input: Source, end: Option<DatumEnd>) -> Result<Axis> {
        if let Source::Axis { object } = input {
            let (origin, tangent) = self
                .state
                .datum_axis(object)
                .ok_or_else(|| CadError::input("The selected axis is missing."))?;
            return Ok(Axis {
                origin,
                tangent,
                length: f64::INFINITY,
                binormal: None,
            });
        }
        let last = end == Some(DatumEnd::End);
        if let Source::Curve { sketch, curve } = input {
            let (plane, c) = self.drawing(sketch, curve)?;
            let at = if last { At::End } else { At::Start };
            let mut length = 0.;
            let (p, dx, dy) = match c.geometry() {
                G::Line { start, end } => {
                    let (dx, dy) = (end.x - start.x, end.y - start.y);
                    length = dx.hypot(dy);
                    (point(c, at)?, dx, dy)
                }
                _ if end.is_none() => {
                    return Err(CadError::input("the rotation axis needs a straight line"));
                }
                G::Arc {
                    start_angle,
                    end_angle,
                    ..
                } => {
                    let a = if last { end_angle } else { start_angle };
                    let sign = (end_angle - start_angle).signum();
                    (point(c, at)?, -sign * a.sin(), sign * a.cos())
                }
                G::Bezier { .. } | G::Spline { closed: false, .. } => {
                    let poles = &c
                        .spline()
                        .ok_or_else(|| CadError::input("the spline has no tangent"))?
                        .poles;
                    let i = if last { poles.len() - 2 } else { 0 };
                    let (a, b) = (poles[i], poles[i + 1]);
                    (if last { b } else { a }, b.x - a.x, b.y - a.y)
                }
                G::Spline { closed: true, .. } => {
                    return Err(CadError::input("a closed spline has no endpoint tangent"));
                }
                _ => return Err(CadError::input("choose a curve with two distinct ends")),
            };
            let (x, y) = (plane.x_axis(), plane.y_axis());
            let tangent = Vec3::new(
                x.x * dx + y.x * dy,
                x.y * dx + y.y * dy,
                x.z * dx + y.z * dy,
            )?
            .normalized()
            .map_err(|_| CadError::input("the curve has no tangent at the selected end"))?;
            return Ok(Axis {
                origin: model(plane, p)?,
                tangent,
                length,
                binormal: Some(plane.normal()),
            });
        }
        let h = self.entity(input, EntityKind::Edge)?;
        let Source::Model { result, .. } = input else {
            unreachable!("resolved a model edge")
        };
        let edge = self.kernel.analytic_edge(h)?;
        if edge.ellipse.is_some() {
            return Err(CadError::input(
                "Choose a line or circular arc for this axis.",
            ));
        }
        let [mut a, mut b] = edge.ends;
        let flip = self
            .state
            .edge_reversed(result, edge.ends)
            .map_err(CadError::input)?;
        if a == b {
            return Err(CadError::input("the edge has no distinct endpoints"));
        }
        if flip {
            std::mem::swap(&mut a, &mut b);
        }
        let (a, b) = (self.kernel.vertex_point(a)?, self.kernel.vertex_point(b)?);
        let origin = if last { b } else { a };
        if let Some(circle) = edge.circle {
            if end.is_none() {
                return Err(CadError::input("the rotation axis needs a straight edge"));
            }
            let n = if flip {
                Vec3::new(-circle.normal.x, -circle.normal.y, -circle.normal.z)?
            } else {
                circle.normal
            };
            return Ok(Axis {
                origin,
                tangent: n.cross(vector(circle.center, origin)?)?.normalized()?,
                length: 0.,
                binormal: Some(n),
            });
        }
        let along = vector(a, b)?;
        Ok(Axis {
            origin,
            tangent: along.normalized()?,
            length: along.length(),
            binormal: None,
        })
    }

    fn frame(&mut self, datum: &DatumPlane) -> Result<SketchPlane> {
        let tol = self.context.tolerance();
        match *datum {
            DatumPlane::Tangent {
                surface,
                base,
                ref angle,
            } => {
                let face = self.entity(surface, EntityKind::Face)?;
                let reference = self.plane(base)?.normal();
                self.kernel
                    .tangent_plane(face, reference, angle.value(), self.context)
            }
            DatumPlane::Angle {
                base,
                line,
                ref angle,
            } => {
                let base = self.plane(base)?;
                let axis = self.axis(line, None)?;
                let x = axis.tangent;
                let n = base.normal();
                let tilt = n.dot(x).abs().atan2(n.cross(x)?.length());
                // The ends of a short edge carry the rounding of their
                // coordinates. The far end lies in the base plane as well
                // as the near one if it is within the linear tolerance.
                if tilt > tol.angular() && tilt * axis.length > tol.linear() {
                    return Err(CadError::invalid(
                        Refusal::new("the axis is ")
                            .degrees(tilt.to_degrees())
                            .then(" out of parallel with the base plane"),
                    ));
                }
                let gap = vector(base.origin(), axis.origin)?.dot(n).abs();
                if gap > tol.linear() {
                    return Err(CadError::invalid(
                        Refusal::new("the axis is ")
                            .mm(gap)
                            .then(" from the base plane – choose a line in it"),
                    ));
                }
                let normal = Transform::from_rotation(x, angle.value())?.apply_to_vector(n)?;
                SketchPlane::new(axis.origin, x, normal)
            }
            DatumPlane::Points { ref points } => {
                let [a, b, c] = **points;
                let a = self.point(a)?;
                let ab = vector(a, self.point(b)?)?;
                if ab.length() <= tol.linear() {
                    return Err(CadError::invalid(
                        Refusal::new("the first two points are ")
                            .mm(ab.length())
                            .then(" apart"),
                    ));
                }
                let x = ab.normalized()?;
                let n = x.cross(vector(a, self.point(c)?)?)?;
                if n.length() <= tol.linear() {
                    return Err(CadError::invalid(
                        Refusal::new("the three points are collinear (third point ")
                            .mm(n.length())
                            .then(" from the line)"),
                    ));
                }
                SketchPlane::new(a, x, n)
            }
            DatumPlane::Midplane { first, second } => {
                let a = self.plane(first)?;
                let b = self.plane(second)?;
                let (u, v) = (a.normal(), b.normal());
                // Rounding leaves about 1e-17 between perpendicular normals.
                // Its sign must not choose the bisector.
                let sign = if u.dot(v) < -tol.angular() { -1. } else { 1. };
                let sum = Vec3::new(u.x + sign * v.x, u.y + sign * v.y, u.z + sign * v.z)?;
                // Project the first origin onto the equal-distance plane.
                let d = sign * vector(a.origin(), b.origin())?.dot(v) / sum.length();
                let n = sum.normalized()?;
                SketchPlane::new(translate(a.origin(), n, d)?, a.x_axis(), n)
            }
            DatumPlane::Normal { curve, end } => {
                let axis = self.axis(curve, Some(end))?;
                let n = axis.tangent;
                let x = match axis.binormal {
                    Some(b) => b.cross(n)?,
                    None => FacePlane::new(axis.origin, n)?.sketch_plane(tol)?.x_axis(),
                };
                SketchPlane::new(axis.origin, x, n)
            }
            _ => unreachable!("ordinary planes are evaluated directly"),
        }
    }
}

pub(super) fn evaluate(
    state: &RebuildResult,
    object: ObjectId,
    datum: &DatumPlane,
    kernel: &mut (impl GeometryKernel + ?Sized),
    context: &OperationContext,
) -> Result<SketchPlane> {
    Inputs {
        state,
        object,
        kernel,
        context,
    }
    .frame(datum)
}

pub(crate) fn cutting_plane(
    state: &RebuildResult,
    object: ObjectId,
    source: Source,
    kernel: &mut (impl GeometryKernel + ?Sized),
    context: &OperationContext,
) -> Result<SketchPlane> {
    Inputs {
        state,
        object,
        kernel,
        context,
    }
    .plane(source)
}

/// Resolve references at their saved history position before cache lookup.
pub(crate) fn motion(
    state: &RebuildResult,
    object: ObjectId,
    input: ObjectId,
    motion: &ferritecad_document::Motion,
    kernel: &mut (impl GeometryKernel + ?Sized),
    context: &OperationContext,
) -> Result<Transform> {
    use ferritecad_document::Motion;
    let mut inputs = Inputs {
        state,
        object,
        kernel,
        context,
    };
    match *motion {
        Motion::Scale {
            center,
            ref factors,
        } => {
            use ferritecad_document::ScaleCenter;
            let p = match center {
                ScaleCenter::Origin => Point3::ORIGIN,
                ScaleCenter::Point { point } => inputs.point(point)?,
                ScaleCenter::Coordinates { xyz } => xyz,
                ScaleCenter::Body => {
                    let shape = state
                        .shape(input)
                        .ok_or_else(|| CadError::input("Select a built body."))?;
                    let ferritecad_kernel::Measurement::Body {
                        centre: [x, y, z], ..
                    } = inputs.kernel.measure(shape, None)?
                    else {
                        return Err(CadError::kernel("The body has no centre of mass."));
                    };
                    Point3::new(x, y, z)?
                }
            };
            let [x, y, z] = factors.each_ref().map(|e| e.value());
            if x <= 0. || y <= 0. || z <= 0. {
                return Err(CadError::input("Scale factors must be positive."));
            }
            Transform::from_rows([
                [x, 0., 0., (1. - x) * p.x],
                [0., y, 0., (1. - y) * p.y],
                [0., 0., z, (1. - z) * p.z],
            ])
        }
        Motion::Translate {
            ref x,
            ref y,
            ref z,
        } => Transform::from_translation(Vec3::new(x.value(), y.value(), z.value())?),
        Motion::Rotate { axis, ref angle } => {
            let axis = inputs.axis(axis, None)?;
            let p = axis.origin;
            Transform::from_translation(Vec3::new(-p.x, -p.y, -p.z)?)?
                .then(&Transform::from_rotation(axis.tangent, angle.value())?)?
                .then(&Transform::from_translation(Vec3::new(p.x, p.y, p.z)?)?)
        }
        Motion::Align { from, to } => {
            let a = inputs.plane(from)?;
            let b = inputs.plane(to)?;
            // Express the model in the source frame, then use the destination basis.
            let p = a.origin();
            let v = Vec3::new(p.x, p.y, p.z)?;
            let local = Transform::from_rows(
                [a.x_axis(), a.y_axis(), a.normal()].map(|d| [d.x, d.y, d.z, -d.dot(v)]),
            )?;
            let (x, y, z, o) = (b.x_axis(), b.y_axis(), b.normal(), b.origin());
            local.then(&Transform::from_rows([
                [x.x, y.x, z.x, o.x],
                [x.y, y.y, z.y, o.y],
                [x.z, y.z, z.z, o.z],
            ])?)
        }
    }
}

pub(crate) fn path_point(
    state: &RebuildResult,
    object: ObjectId,
    source: Source,
    kernel: &mut (impl GeometryKernel + ?Sized),
    context: &OperationContext,
) -> Result<Point3> {
    let mut inputs = Inputs {
        state,
        object,
        kernel,
        context,
    };
    if let Source::Model { entity, .. } = source
        && entity.meaning.kind == EntityKind::Edge
    {
        let edge = inputs.entity(source, EntityKind::Edge)?;
        return inputs
            .kernel
            .analytic_edge(edge)?
            .circle
            .map(|c| c.center)
            .ok_or_else(|| CadError::input("Choose a circular edge for its centre"));
    }
    inputs.point(source)
}

// The identity of the support determines the sense even if two picks
// are exchanged. Ignore the transient identity of the selection itself.
fn point_key(
    input: Source,
) -> (
    ObjectId,
    Option<ferritecad_document::SketchPointRef>,
    Option<ferritecad_document::ReferenceMeaning>,
) {
    match input {
        Source::Point { sketch, point } => (sketch, Some(point), None),
        Source::Model { result, entity } => (result, None, Some(entity.meaning)),
        Source::DatumPoint { object } => (object, None, None),
        _ => unreachable!("validated point support"),
    }
}

pub(crate) fn axis(
    state: &RebuildResult,
    object: ObjectId,
    definition: &ferritecad_document::DatumAxis,
    kernel: &mut (impl GeometryKernel + ?Sized),
    context: &OperationContext,
) -> Result<(Point3, Vec3)> {
    use ferritecad_document::DatumAxis as D;
    let mut inputs = Inputs {
        state,
        object,
        kernel,
        context,
    };
    match *definition {
        D::Points { first, second } => {
            let (mut a, mut b) = (inputs.point(first)?, inputs.point(second)?);
            if point_key(first) > point_key(second) {
                std::mem::swap(&mut a, &mut b);
            }
            let v = vector(a, b)?;
            if v.length() <= context.tolerance().linear() {
                return Err(CadError::input("The axis needs two distinct points."));
            }
            Ok((a, v.normalized()?))
        }
        D::Planes { first, second } => {
            let a = inputs.plane(first)?;
            let b = inputs.plane(second)?;
            let line = a.normal().cross(b.normal())?;
            if line.length() <= context.tolerance().angular() {
                return Err(CadError::input(
                    "Parallel planes do not define a unique axis.",
                ));
            }
            let step = line.normalized()?.cross(a.normal())?;
            let dist = vector(a.origin(), b.origin())?.dot(b.normal()) / step.dot(b.normal());
            Ok((translate(a.origin(), step, dist)?, line.normalized()?))
        }
        D::Normal { point, plane } => Ok((inputs.point(point)?, inputs.plane(plane)?.normal())),
        D::Cylinder { face } => {
            let h = inputs.entity(face, EntityKind::Face)?;
            let ferritecad_kernel::Measurement::Face {
                radius: Some(radius),
                ..
            } = inputs.kernel.measure(h.shape(), Some(h))?
            else {
                return Err(CadError::input("Select a cylindrical face."));
            };
            // The tangent frame uses the underlying cylinder even for a
            // trimmed face. Its Y direction follows the cylinder axis.
            let frame = inputs
                .kernel
                .tangent_plane(h, Vec3::X, 0., context)
                .or_else(|_| inputs.kernel.tangent_plane(h, Vec3::Y, 0., context))?;
            Ok((
                translate(frame.origin(), frame.normal(), -radius)?,
                frame.y_axis(),
            ))
        }
    }
}

pub(crate) fn position(
    state: &RebuildResult,
    object: ObjectId,
    definition: &ferritecad_document::DatumPoint,
    kernel: &mut (impl GeometryKernel + ?Sized),
    context: &OperationContext,
) -> Result<Point3> {
    use ferritecad_document::DatumPoint as D;
    let mut inputs = Inputs {
        state,
        object,
        kernel,
        context,
    };
    match *definition {
        D::Coordinates { ref xyz } => Point3::new(xyz[0].value(), xyz[1].value(), xyz[2].value()),
        D::Vertex { vertex } => inputs.point(vertex),
        D::Center {
            circle: Source::Curve { sketch, curve },
        } => {
            let (plane, c) = inputs.drawing(sketch, curve)?;
            let (G::Circle { center, .. } | G::Arc { center, .. }) = c.geometry() else {
                return Err(CadError::input("Select a circle or circular arc."));
            };
            model(plane, *center)
        }
        D::Center { circle } => {
            let edge = inputs.entity(circle, EntityKind::Edge)?;
            inputs
                .kernel
                .analytic_edge(edge)?
                .circle
                .map(|c| c.center)
                .ok_or_else(|| CadError::input("Select a circular edge."))
        }
        D::Intersection { axis, plane } => {
            let line = inputs.axis(axis, None)?;
            let plane = inputs.plane(plane)?;
            let n = plane.normal();
            let cosine = line.tangent.dot(n);
            if cosine.abs() <= context.tolerance().angular() {
                return Err(CadError::input("The axis is parallel to the plane."));
            }
            translate(
                line.origin,
                line.tangent,
                vector(line.origin, plane.origin())?.dot(n) / cosine,
            )
        }
    }
}
