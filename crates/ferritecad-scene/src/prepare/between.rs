// SPDX-License-Identifier: MIT
//! Read the same placed definition as the picture, without keeping import
//! handles in a snapshot or turning a transient partition into a durable name.
use super::*;
use ferritecad_kernel::{Between, LocatedElement, SubShapeHandle, SubShapeKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementRef {
    Datum {
        object: ferritecad_types::ObjectId,
        axis: bool,
    },

    Native(ferritecad_eval::MeasureTarget),
    /// Index within one kind of partition of this immutable source, zero based.
    Step {
        occurrence: OccurrenceId,
        part: Option<(SubShapeKind, usize)>,
    },
}

fn binding(mesh: &Mesh, kind: SubShapeKind, index: usize) -> Option<SubShapeHandle> {
    match kind {
        SubShapeKind::Face => Some(mesh.faces.get(index)?.face),
        SubShapeKind::Edge => Some(mesh.edges.as_ref()?.ranges.get(index)?.edge),
        SubShapeKind::Vertex => Some(
            mesh.topological_vertices
                .as_ref()?
                .ranges
                .get(index)?
                .vertex,
        ),
        _ => None,
    }
}

/// Use the accepted rebuild for native elements. Reopen a requested STEP source
/// just once, even for two occurrences. Mesh partitions only identify handles:
/// the distance calculation receives no triangles or vertex coordinates.
pub fn measure_between<K: GeometryKernel>(
    document: &Document,
    built: &RebuildResult,
    kernel: &mut K,
    mut read_step: impl FnMut(&mut K, &[u8]) -> Result<Import>,
    targets: [ElementRef; 2],
    params: &TessellationParams,
    context: &OperationContext,
) -> Result<Between> {
    inspect_elements(
        Some(document),
        built,
        kernel,
        &mut read_step,
        targets,
        params,
        context,
        |k, p| k.measure_between(p, context),
    )
}

/// Resolve references for the duration of a synchronous read on the owner.
#[allow(
    clippy::too_many_arguments,
    reason = "same inputs as measure_between and a scoped reader"
)]
pub fn inspect_elements<K: GeometryKernel, T, const N: usize>(
    document: Option<&Document>,
    built: &RebuildResult,
    kernel: &mut K,
    mut read_step: impl FnMut(&mut K, &[u8]) -> Result<Import>,
    targets: [ElementRef; N],
    params: &TessellationParams,
    context: &OperationContext,
    read: impl FnOnce(&mut K, [LocatedElement; N]) -> Result<T>,
) -> Result<T> {
    context.check_cancelled()?;
    let mut imported = Vec::new();
    let result = (|| {
        let mut elements = [None; N];
        for (slot, target) in targets.iter().enumerate() {
            if let ElementRef::Native(target) = target {
                elements[slot] = Some(built.locate(*target)?);
            }
        }
        if targets.iter().any(|t| matches!(t, ElementRef::Step { .. })) {
            let document =
                document.ok_or_else(|| CadError::input("missing STEP source document"))?;
            for object in document.objects()? {
                let ObjectPayload::ImportedStep(step) = object.payload else {
                    continue;
                };
                let indices = targets.map(|target| match target {
                    ElementRef::Step { occurrence, .. } => step
                        .scene
                        .instances
                        .iter()
                        .position(|i| i.occurrence == occurrence),
                    _ => None,
                });
                if indices == [None; N] {
                    continue;
                }
                context.check_cancelled()?;
                let placements = world_placements(&step.scene)?;
                let mut reader = Reader {
                    kernel: &mut *kernel,
                    read: &mut read_step,
                };
                let reading = document.reopen_step_import(object.id, &mut reader)?;
                imported.extend(reading.scene.shapes());
                let mut meshes = BTreeMap::new();
                for (slot, index) in indices.into_iter().enumerate() {
                    let Some(index) = index else { continue };
                    let ElementRef::Step { part, .. } = targets[slot] else {
                        unreachable!()
                    };
                    let key = &step.scene.instances[index].definition;
                    let shape = reading
                        .scene
                        .definitions
                        .iter()
                        .find(|d| &d.key == key)
                        .ok_or_else(|| CadError::input("missing STEP definition"))?
                        .shape;
                    let part = if let Some((kind, n)) = part {
                        let mesh = match meshes.entry(shape) {
                            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                            std::collections::btree_map::Entry::Vacant(e) => {
                                e.insert(kernel.tessellate(shape, params, context)?)
                            }
                        };
                        Some(binding(mesh, kind, n).ok_or_else(|| {
                            CadError::input("no such element in this STEP definition")
                        })?)
                    } else {
                        None
                    };
                    elements[slot] = Some(LocatedElement {
                        shape,
                        part,
                        world: placements[index],
                    });
                }
            }
        }
        for (i, target) in targets.iter().enumerate() {
            if let ElementRef::Datum { object, axis } = *target {
                let (p, d) = if axis {
                    let (p, d) = built
                        .datum_axis(object)
                        .ok_or_else(|| CadError::input("Select a built axis."))?;
                    (p, Some(d))
                } else {
                    (
                        built
                            .datum_point(object)
                            .ok_or_else(|| CadError::input("Select a built point."))?,
                        None,
                    )
                };
                let interval = d
                    .map(|dir| extent(built, kernel, p, dir, &targets, &elements))
                    .transpose()?;
                elements[i] = Some(datum_element(
                    kernel,
                    p,
                    d.zip(interval),
                    context,
                    &mut imported,
                )?);
            }
        }
        if elements.iter().any(Option::is_none) {
            return Err(CadError::input("the STEP occurrence is missing"));
        };
        context.check_cancelled()?;
        read(kernel, elements.map(|e| e.expect("all slots resolved")))
    })();
    for shape in imported.into_iter().rev() {
        kernel.release(shape);
    }
    result
}

// Clip an infinite line only outside all possible closest points. For
// two unbounded lines include the common perpendicular explicitly.
fn extent<K: GeometryKernel>(
    built: &RebuildResult,
    kernel: &mut K,
    p: ferritecad_types::Point3,
    d: ferritecad_types::Vec3,
    targets: &[ElementRef],
    elements: &[Option<LocatedElement>],
) -> Result<[f64; 2]> {
    use ferritecad_types::Vec3;
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let mut include = |s: f64| {
        lo = lo.min(s);
        hi = hi.max(s);
    };
    for (t, element) in targets.iter().zip(elements) {
        if let ElementRef::Datum { object, axis } = *t {
            let (q, other) = if axis {
                let (q, v) = built
                    .datum_axis(object)
                    .ok_or_else(|| CadError::input("The axis is missing."))?;
                (q, Some(v))
            } else {
                (
                    built
                        .datum_point(object)
                        .ok_or_else(|| CadError::input("The point is missing."))?,
                    None,
                )
            };
            let gap = Vec3::new(q.x - p.x, q.y - p.y, q.z - p.z)?;
            include(gap.dot(d));
            if let Some(v) = other {
                let n = d.cross(v)?;
                if n.length() > 1e-12 {
                    include(gap.cross(v)?.dot(n) / n.dot(n));
                }
            }
        } else if let Some(e) = element {
            let origin = e.world.apply_to_point(ferritecad_types::Point3::ORIGIN)?;
            let shift = Vec3::new(origin.x - p.x, origin.y - p.y, origin.z - p.z)?.dot(d);
            let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(|a| e.world.apply_to_vector(a));
            let local = Vec3::new(x?.dot(d), y?.dot(d), z?.dot(d))?;
            for s in kernel.projected_bounds(e.shape, local.normalized()?)? {
                include(shift + s * local.length());
            }
        }
    }
    Ok([lo - 1., hi + 1.])
}

// Use an actual vertex or straight edge for the same exact distance
// query as a pick. The temporary carrier is owned only by this read.
fn datum_element<K: GeometryKernel>(
    kernel: &mut K,
    p: ferritecad_types::Point3,
    axis: Option<(ferritecad_types::Vec3, [f64; 2])>,
    context: &OperationContext,
    owned: &mut Vec<ferritecad_kernel::ShapeHandle>,
) -> Result<LocatedElement> {
    use ferritecad_kernel::{
        ExtrudeExtent, ExtrudeRequest, FacePlane, PlanarPoint as P, Profile, ProfileLoop,
        ProfileSegment, SegmentGeometry,
    };
    use ferritecad_types::{Point3, StableEntityId, Vec3};
    let (v, [near, far]) = axis.unwrap_or((Vec3::Z, [0., 1.]));
    let origin = Point3::new(p.x + near * v.x, p.y + near * v.y, p.z + near * v.z)?;
    let frame = FacePlane::new(origin, v)?.sketch_plane(context.tolerance())?;
    let frame = ferritecad_kernel::SketchPlane::new(origin, frame.x_axis(), v)?;
    let corners = [P::ORIGIN, P::new(1., 0.)?, P::new(1., 1.)?, P::new(0., 1.)?];
    let segments = (0..4)
        .map(|i| {
            Ok(ProfileSegment::new(
                StableEntityId::new(),
                SegmentGeometry::line(corners[i], corners[(i + 1) % 4])?,
            ))
        })
        .collect::<Result<_>>()?;
    let profile = Profile::new(frame, ProfileLoop::new(segments)?, vec![])?;
    let shape = kernel
        .extrude(
            &ExtrudeRequest::new(profile, ExtrudeExtent::blind(far - near)?, false),
            context,
        )?
        .shape;
    owned.push(shape);
    let topology = kernel.shape_topology(shape)?;
    for vertex in topology.entities(SubShapeKind::Vertex) {
        let q = kernel.vertex_point(vertex)?;
        if (q.x - origin.x).hypot(q.y - origin.y).hypot(q.z - origin.z)
            > context.tolerance().linear()
        {
            continue;
        }
        let mut part = vertex;
        if axis.is_some() {
            let mut edge = None;
            for e in topology.entities(SubShapeKind::Edge) {
                if kernel.analytic_edge(e)?.ends.contains(&vertex)
                    && kernel.pattern_axis(e, false)?.1.dot(v).abs() > 1. - 1e-12
                {
                    edge = Some(e);
                    break;
                }
            }
            part = edge.ok_or_else(|| CadError::kernel("Cannot locate the axis."))?;
        }
        return Ok(LocatedElement {
            shape,
            part: Some(part),
            world: Default::default(),
        });
    }
    Err(CadError::kernel("Cannot locate the datum point."))
}
