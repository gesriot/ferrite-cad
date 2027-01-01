// SPDX-License-Identifier: MIT
//! Direct evaluation of assembly components, named anchors, mate trees and degrees of freedom.

use std::collections::BTreeMap;

use ferritecad_document::{
    Assembly, AssemblyComponent, AssemblyMate, ComponentSource, Document, EntityKind, MateAnchor,
    MateKind, ObjectPayload, ObjectRecord, ReferenceMeaning, invert_rigid, orthonormalize_rigid,
};
use ferritecad_kernel::{
    GeometryKernel, Measurement, OperationContext, ShapeHandle, SubShapeHandle, SubShapeKind,
};
use ferritecad_topology::ModelNaming;
use ferritecad_types::{
    CadError, CanonicalHasher, ContentHash, Material, ObjectId, OccurrenceId, Point3, Result,
    Tolerance, Transform, Vec3,
};

use crate::cold::RebuildResult;
use crate::rebuild_cold;

/// A right-handed orthonormal frame `(O, x, y, z)` in component-local coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnchorFrame {
    pub origin: Point3,
    pub x: Vec3,
    pub y: Vec3,
    pub z: Vec3,
}

impl AnchorFrame {
    /// Builds a canonical right-handed frame from an origin and primary axis `z`.
    ///
    /// Uses the same X/Y projection rule as `FacePlane::sketch_plane` so planar
    /// faces and circle/axis anchors share one deterministic tangent convention.
    pub fn from_origin_and_z(origin: Point3, z: Vec3, tolerance: Tolerance) -> Result<Self> {
        let z = z.normalized()?;
        let angle = z.cross(Vec3::X)?.length().atan2(z.dot(Vec3::X).abs());
        let seed = if angle <= tolerance.angular() {
            Vec3::Y
        } else {
            Vec3::X
        };
        let dot = seed.dot(z);
        let x =
            Vec3::new(seed.x - dot * z.x, seed.y - dot * z.y, seed.z - dot * z.z)?.normalized()?;
        let y = z.cross(x)?.normalized()?;
        Ok(Self { origin, x, y, z })
    }

    /// Rigid transform mapping anchor-local coordinates into component-local coordinates.
    pub fn to_transform(self) -> Result<Transform> {
        Transform::from_rows([
            [self.x.x, self.y.x, self.z.x, self.origin.x],
            [self.x.y, self.y.y, self.z.y, self.origin.y],
            [self.x.z, self.y.z, self.z.z, self.origin.z],
        ])
    }
}

/// Cache key for a component-local anchor frame, independent of diagnostic UUIDs.
pub(crate) type AnchorCacheKey = (ContentHash, u8, ReferenceMeaning);

fn anchor_tag(anchor: MateAnchor) -> u8 {
    match anchor {
        MateAnchor::CircleCenter { .. } => 0,
        MateAnchor::Face { .. } => 1,
        MateAnchor::Axis { .. } => 2,
        MateAnchor::Point { .. } => 3,
    }
}

/// Evaluated state of one reusable assembly component.
#[derive(Debug, Clone)]
pub struct EvaluatedComponent {
    pub id: ObjectId,
    pub name: String,
    pub shape: Option<ShapeHandle>,
    pub shown_feature: Option<ObjectId>,
    pub key: Option<ContentHash>,
    pub material: Option<Material>,
    pub colour: Option<[f64; 3]>,
    /// Standalone naming graph for external `.fcad` or STEP definition components.
    /// `None` for local document bodies, which use the parent `RebuildResult::topology()`.
    pub external_naming: Option<ModelNaming>,
    pub error: Option<String>,
}

/// Solved world placement and remaining degrees of freedom of one assembly instance.
#[derive(Debug, Clone)]
pub struct EvaluatedInstance {
    pub id: OccurrenceId,
    pub component: ObjectId,
    pub name: String,
    pub grounded: bool,
    pub visible: bool,
    pub parent: Option<OccurrenceId>,
    pub parent_mate: Option<ObjectId>,
    pub world: Transform,
    pub grounded_tree: bool,
    /// Exact world-space remaining degrees of freedom (`0..=6`).
    pub remaining_dof: u8,
    /// World-space primary axis `(origin, unit_direction)` of the driving mate, when present.
    pub mate_axis: Option<(Point3, Vec3)>,
}

/// Evaluation outcome of one mate.
#[derive(Debug, Clone)]
pub struct EvaluatedMate {
    pub id: ObjectId,
    pub name: String,
    pub kind: MateKind,
    pub first_frame: Option<AnchorFrame>,
    pub second_frame: Option<AnchorFrame>,
    pub error: Option<String>,
}

/// Complete evaluated assembly carried by [`RebuildResult`].
#[derive(Debug, Clone)]
pub struct EvaluatedAssembly {
    pub id: ObjectId,
    pub name: String,
    pub components: BTreeMap<ObjectId, EvaluatedComponent>,
    pub instances: BTreeMap<OccurrenceId, EvaluatedInstance>,
    pub instance_order: Vec<OccurrenceId>,
    pub mates: BTreeMap<ObjectId, EvaluatedMate>,
    pub(crate) anchor_cache: BTreeMap<AnchorCacheKey, AnchorFrame>,
}

impl EvaluatedAssembly {
    pub fn instance(&self, id: OccurrenceId) -> Option<&EvaluatedInstance> {
        self.instances.get(&id)
    }

    pub fn component(&self, id: ObjectId) -> Option<&EvaluatedComponent> {
        self.components.get(&id)
    }
}

/// Relative transform `M` mapping second anchor-local coordinates into first anchor-local
/// coordinates (`W_second = W_first * M`).
pub fn mate_relative_transform(mate: &AssemblyMate) -> Result<Transform> {
    let both_oriented = mate.first.anchor.is_oriented() && mate.second.anchor.is_oriented();
    let oppose = if both_oriented {
        !mate.flipped
    } else {
        mate.flipped
    };
    let align = if oppose {
        // 180-degree rotation about anchor X: x -> +x, y -> -y, z -> -z (det = +1).
        Transform::from_rows([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, -1.0, 0.0, 0.0],
            [0.0, 0.0, -1.0, 0.0],
        ])?
    } else {
        Transform::IDENTITY
    };
    let spin = Transform::from_rotation(Vec3::Z, mate.angle_rad)?;
    let shift =
        Transform::from_translation(Vec3::new(mate.slide_x_mm, mate.slide_y_mm, mate.offset_mm)?)?;
    align.then(&spin)?.then(&shift)
}

/// Computes the child instance's world placement from its parent's world placement and mate.
pub fn solve_child_placement(
    parent_world: &Transform,
    first_frame: AnchorFrame,
    second_frame: AnchorFrame,
    mate: &AssemblyMate,
    traversed_forward: bool,
) -> Result<Transform> {
    let m = mate_relative_transform(mate)?;
    let f1 = first_frame.to_transform()?;
    let f2 = second_frame.to_transform()?;
    let raw = if traversed_forward {
        // T_second = T_first * F_first * M * F_second^-1
        invert_rigid(&f2)?.then(&m)?.then(&f1)?.then(parent_world)?
    } else {
        // T_first = T_second * F_second * M^-1 * F_first^-1
        invert_rigid(&f1)?
            .then(&invert_rigid(&m)?)?
            .then(&f2)?
            .then(parent_world)?
    };
    orthonormalize_rigid(&raw)
}

/// Rank of the 6-row spatial twist Jacobian in world space (`0..=6`).
///
/// Each entry `(origin, unit_axis, is_rotation)` represents one scalar translational
/// or rotational joint along the ancestor chain from ground.
pub fn spatial_dof_rank(target: Point3, twists: &[(Point3, Vec3, bool)]) -> u8 {
    if twists.is_empty() {
        return 0;
    }
    let scale = twists
        .iter()
        .map(|(p, _, _)| {
            let dx = p.x - target.x;
            let dy = p.y - target.y;
            let dz = p.z - target.z;
            dx.hypot(dy).hypot(dz)
        })
        .fold(1.0f64, f64::max);

    let mut cols: Vec<[f64; 6]> = Vec::with_capacity(twists.len());
    for &(p, u, is_rot) in twists {
        if is_rot {
            let rx = (p.x - target.x) / scale;
            let ry = (p.y - target.y) / scale;
            let rz = (p.z - target.z) / scale;
            cols.push([
                ry * u.z - rz * u.y,
                rz * u.x - rx * u.z,
                rx * u.y - ry * u.x,
                u.x,
                u.y,
                u.z,
            ]);
        } else {
            cols.push([u.x, u.y, u.z, 0.0, 0.0, 0.0]);
        }
    }

    // Build 6 x k row matrix and compute rank via Gaussian elimination with partial pivoting.
    let k = cols.len();
    let mut mat = vec![vec![0.0f64; k]; 6];
    for (c, col) in cols.iter().enumerate() {
        for r in 0..6 {
            mat[r][c] = col[r];
        }
    }
    let mut rank = 0usize;
    for col in 0..k {
        if rank == 6 {
            break;
        }
        let mut best_row = rank;
        let mut best_val = mat[rank][col].abs();
        for (r, row) in mat.iter().enumerate().skip(rank + 1) {
            let v = row[col].abs();
            if v > best_val {
                best_val = v;
                best_row = r;
            }
        }
        if best_val <= 1.0e-9 {
            continue;
        }
        mat.swap(rank, best_row);
        let pivot = mat[rank][col];
        let pivot_row = mat[rank].clone();
        for row in mat.iter_mut().skip(rank + 1) {
            let factor = row[col] / pivot;
            if factor.abs() > 0.0 {
                for (cell, &p_val) in row.iter_mut().zip(pivot_row.iter()).skip(col) {
                    *cell -= factor * p_val;
                }
            }
        }
        rank += 1;
    }
    rank as u8
}

fn canonical_edge_reversed(
    naming: &ModelNaming,
    shown: ObjectId,
    [a, b]: [SubShapeHandle; 2],
) -> Result<bool> {
    let feature = naming
        .features
        .get(&shown)
        .ok_or_else(|| CadError::topology("component result has no naming table"))?;
    let na = feature
        .entities
        .get(&a)
        .ok_or_else(|| CadError::topology("edge start vertex is unnamed"))?;
    let nb = feature
        .entities
        .get(&b)
        .ok_or_else(|| CadError::topology("edge end vertex is unnamed"))?;
    if a != b && na == nb {
        return Err(CadError::topology(
            "straight edge endpoints have ambiguous names",
        ));
    }
    Ok(na > nb)
}

#[allow(clippy::too_many_arguments)]
fn resolve_anchor_frame<K: GeometryKernel + ?Sized>(
    mate: &AssemblyMate,
    instance_name: &str,
    component: &EvaluatedComponent,
    anchor: MateAnchor,
    doc_topology: &ModelNaming,
    kernel: &mut K,
    context: &OperationContext,
    old_cache: Option<&BTreeMap<AnchorCacheKey, AnchorFrame>>,
    next_cache: &mut BTreeMap<AnchorCacheKey, AnchorFrame>,
) -> Result<AnchorFrame> {
    let fail = |reason: String| {
        CadError::topology(format!(
            "Mate '{}' on '{}' ({}): {reason} – replace the anchor reference",
            mate.name, instance_name, component.name
        ))
    };

    if let Some(err) = &component.error {
        return Err(CadError::topology(format!(
            "Mate '{}' on '{}' ({}): component failed to build ({err})",
            mate.name, instance_name, component.name
        )));
    }
    let Some(shown) = component.shown_feature else {
        return Err(fail("component has no built geometry".to_owned()));
    };
    let Some(comp_key) = component.key else {
        return Err(fail("component has no built result key".to_owned()));
    };

    let entity = anchor.entity();
    let cache_key = (comp_key, anchor_tag(anchor), entity.meaning);
    if let Some(&frame) = next_cache
        .get(&cache_key)
        .or_else(|| old_cache.and_then(|c| c.get(&cache_key)))
    {
        next_cache.insert(cache_key, frame);
        return Ok(frame);
    }

    let naming = component.external_naming.as_ref().unwrap_or(doc_topology);
    let handles = naming
        .resolve(entity.meaning.kind, mate.id, shown, &[entity])
        .map_err(|_| {
            let count = naming
                .features
                .get(&shown)
                .and_then(|f| {
                    f.ancestry
                        .iter()
                        .find(|(name, _)| name.digest == entity.meaning.digest)
                })
                .map_or(0, |(_, set)| set.len());
            let detail = match count {
                0 => format!("named {} is missing", entity.meaning.kind.as_str()),
                1 => format!(
                    "named {} does not match its saved producer",
                    entity.meaning.kind.as_str()
                ),
                n => format!(
                    "named {} split into {n} pieces",
                    entity.meaning.kind.as_str()
                ),
            };
            fail(detail)
        })?;
    let [handle] = handles.as_slice() else {
        return Err(fail(format!(
            "expected 1 {}, found {}",
            entity.meaning.kind.as_str(),
            handles.len()
        )));
    };
    let handle = *handle;

    let tol = context.tolerance();
    let frame = match anchor {
        MateAnchor::Face { .. } => {
            let fp = kernel
                .support_plane(&[handle], context)
                .map_err(|e| fail(format!("face is not planar ({e})")))?;
            let sp = fp.sketch_plane(tol)?;
            AnchorFrame {
                origin: sp.origin(),
                x: sp.x_axis(),
                y: sp.y_axis(),
                z: sp.normal(),
            }
        }
        MateAnchor::CircleCenter { .. } => {
            resolve_circle_frame(handle, naming, shown, kernel, context, &fail)?
        }
        MateAnchor::Axis { entity } => {
            if entity.meaning.kind == EntityKind::Face {
                resolve_cylinder_axis_frame(handle, naming, shown, kernel, context, &fail)?
            } else {
                let edge = kernel
                    .analytic_edge(handle)
                    .map_err(|e| fail(format!("edge has no analytic geometry ({e})")))?;
                if edge.circle.is_some() {
                    resolve_circle_frame(handle, naming, shown, kernel, context, &fail)?
                } else if edge.ellipse.is_some() {
                    return Err(fail(
                        "axis anchor requires a straight or circular edge".to_owned(),
                    ));
                } else {
                    let [mut a, mut b] = edge.ends;
                    if a == b {
                        return Err(fail("straight edge has no distinct endpoints".to_owned()));
                    }
                    if canonical_edge_reversed(naming, shown, edge.ends)
                        .map_err(|e| fail(e.to_string()))?
                    {
                        std::mem::swap(&mut a, &mut b);
                    }
                    let pa = kernel.vertex_point(a)?;
                    let pb = kernel.vertex_point(b)?;
                    let dir = Vec3::new(pb.x - pa.x, pb.y - pa.y, pb.z - pa.z)?
                        .normalized()
                        .map_err(|_| fail("zero-length straight edge".to_owned()))?;
                    let mid = Point3::new(
                        0.5 * (pa.x + pb.x),
                        0.5 * (pa.y + pb.y),
                        0.5 * (pa.z + pb.z),
                    )?;
                    AnchorFrame::from_origin_and_z(mid, dir, tol)?
                }
            }
        }
        MateAnchor::Point { .. } => {
            let origin = kernel.vertex_point(handle)?;
            AnchorFrame {
                origin,
                x: Vec3::X,
                y: Vec3::Y,
                z: Vec3::Z,
            }
        }
    };

    next_cache.insert(cache_key, frame);
    Ok(frame)
}

fn resolve_circle_frame<K: GeometryKernel + ?Sized>(
    edge: SubShapeHandle,
    naming: &ModelNaming,
    shown: ObjectId,
    kernel: &mut K,
    context: &OperationContext,
    fail: &impl Fn(String) -> CadError,
) -> Result<AnchorFrame> {
    let analytic = kernel
        .analytic_edge(edge)
        .map_err(|e| fail(format!("edge is not circular ({e})")))?;
    let Some(circle) = analytic.circle else {
        return Err(fail("selected edge is not circular".to_owned()));
    };
    let circle_dir = circle.normal.normalized()?;
    // Prefer the outward material normal of a unique incident planar face so
    // hole rims and screw shoulders have canonical outward directions.
    let mut planar_normal: Option<Vec3> = None;
    let mut planar_conflict = false;
    if let Some(feature) = naming.features.get(&shown)
        && let Some(adj_faces) = feature.topology.adjacent_faces.get(&edge)
    {
        for &face in adj_faces {
            if face.kind() != SubShapeKind::Face {
                continue;
            }
            if let Ok(fp) = kernel.support_plane(&[face], context) {
                let n = fp.normal();
                if n.dot(circle_dir).abs() >= 1.0 - 1.0e-5 {
                    match planar_normal {
                        None => planar_normal = Some(n),
                        Some(prev) if prev.dot(n) >= 1.0 - 1.0e-5 => {}
                        Some(_) => planar_conflict = true,
                    }
                }
            }
        }
    }
    let z = match (planar_normal, planar_conflict) {
        (Some(n), false) => n,
        _ => circle_dir,
    };
    AnchorFrame::from_origin_and_z(circle.center, z, context.tolerance())
}

fn resolve_cylinder_axis_frame<K: GeometryKernel + ?Sized>(
    face: SubShapeHandle,
    naming: &ModelNaming,
    shown: ObjectId,
    kernel: &mut K,
    context: &OperationContext,
    fail: &impl Fn(String) -> CadError,
) -> Result<AnchorFrame> {
    // The thread tool deliberately picks its start by dominant coordinate.
    // Use the directed V axis of the named surface instead. It follows a
    // rigid history edit, including a half turn through the XY plane.
    let frame = kernel
        .tangent_plane(face, Vec3::X, 0.0, context)
        .or_else(|_| kernel.tangent_plane(face, Vec3::Y, 0.0, context))
        .map_err(|e| fail(format!("cannot read cylinder axis ({e})")))?;
    let mut axis = frame.y_axis();
    // A bore can have the opposite surface parameterisation to its shaft.
    // Prefer the outward direction of an end cap or the inward direction
    // of a start cap. Never choose an end by a world coordinate.
    if let Some(feature) = naming.feature(shown) {
        let mut signs = std::collections::BTreeSet::new();
        for (edge, adjacent) in &feature.topology.adjacent_faces {
            if edge.kind() != SubShapeKind::Edge || !adjacent.contains(&face) {
                continue;
            }
            for other in adjacent {
                if *other != face
                    && let Some(name) = feature.entities.get(other)
                    && let Some(end) = naming.cap_end(*name)
                    && let Ok(plane) = kernel.support_plane(&[*other], context)
                {
                    let dot = plane.normal().dot(axis);
                    if dot.abs() > 1. - 1e-7 {
                        signs.insert((dot > 0.) != end);
                    }
                }
            }
        }
        if signs.len() == 1 && signs.contains(&true) {
            axis = Vec3::new(-axis.x, -axis.y, -axis.z)?;
        }
    }
    if let Ok(cyl) = kernel.thread_cylinder(face) {
        let raw_axis = Vec3::new(cyl.axis[0], cyl.axis[1], cyl.axis[2])?.normalized()?;
        let distance = if axis.dot(raw_axis) < 0.0 {
            cyl.length
        } else {
            0.0
        };
        let origin = Point3::new(
            cyl.origin[0] + raw_axis.x * distance,
            cyl.origin[1] + raw_axis.y * distance,
            cyl.origin[2] + raw_axis.z * distance,
        )?;
        return AnchorFrame::from_origin_and_z(origin, axis, context.tolerance());
    }
    let Measurement::Face {
        radius: Some(radius),
        ..
    } = kernel
        .measure(face.shape(), Some(face))
        .map_err(|e| fail(format!("cannot measure cylindrical face ({e})")))?
    else {
        return Err(fail(
            "axis face anchor requires a cylindrical face".to_owned(),
        ));
    };
    let n = frame.normal();
    let o = frame.origin();
    let origin = Point3::new(o.x - radius * n.x, o.y - radius * n.y, o.z - radius * n.z)?;
    AnchorFrame::from_origin_and_z(origin, axis, context.tolerance())
}

fn component_cache_key(
    comp: &AssemblyComponent,
    objects: &BTreeMap<ObjectId, ObjectRecord>,
    identity: &ferritecad_kernel::KernelIdentity,
    tolerance: Tolerance,
) -> Option<ContentHash> {
    let mut h = CanonicalHasher::new("eval.assembly.component");
    h.algorithm_version(1);
    identity.feed(&mut h);
    tolerance.feed(&mut h);
    h.bytes(&comp.id.to_bytes());
    match &comp.source {
        ComponentSource::LocalBody { .. } => None,
        ComponentSource::StepDefinition {
            import,
            definition_key,
            retained,
        } => {
            let ObjectPayload::ImportedStep(step) = &objects.get(import)?.payload else {
                return None;
            };
            h.field("step").hash(&step.source_hash).str(definition_key);
            for (&no, &(src_hash, orig)) in retained {
                h.u64(u64::from(no)).hash(&src_hash).u64(u64::from(orig));
            }
            Some(h.finish())
        }
        ComponentSource::ExternalPart {
            source_hash, body, ..
        } => {
            h.field("external")
                .hash(source_hash)
                .bytes(&body.to_bytes());
            Some(h.finish())
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_assembly<K: GeometryKernel + ?Sized>(
    document: &Document,
    assembly: &Assembly,
    objects: &BTreeMap<ObjectId, ObjectRecord>,
    kernel: &mut K,
    old_assembly: Option<&EvaluatedAssembly>,
    identity: &ferritecad_kernel::KernelIdentity,
    context: &OperationContext,
    state: &mut RebuildResult,
) -> Result<EvaluatedAssembly> {
    let mut out = EvaluatedAssembly {
        id: assembly.id,
        name: assembly.name.clone(),
        components: BTreeMap::new(),
        instances: BTreeMap::new(),
        instance_order: Vec::new(),
        mates: BTreeMap::new(),
        anchor_cache: BTreeMap::new(),
    };

    let tree = match assembly.analyze_tree() {
        Ok(tree) => tree,
        Err(error) => {
            state.record_assembly_failure(assembly.id, error);
            return Ok(out);
        }
    };

    let mut step_parts_cache: BTreeMap<ObjectId, BTreeMap<String, ShapeHandle>> = BTreeMap::new();
    let mut step_temp_shapes: Vec<ShapeHandle> = Vec::new();

    // 1. Evaluate or reuse every component definition.
    for comp in &assembly.components {
        context.check_cancelled()?;
        let evaluated = match &comp.source {
            ComponentSource::LocalBody { body } => {
                let mut err = None;
                let mut shown_feature = None;
                let mut material = None;
                let mut shape = None;
                let mut key = None;
                if let Some(record) = objects.get(body)
                    && let ObjectPayload::Body(b) = &record.payload
                {
                    material = b.material.clone();
                    shown_feature = b.shown_feature();
                    if state.is_degraded_body(*body) {
                        err = Some(format!(
                            "Component '{}': body '{}' is degraded",
                            comp.name,
                            record.name.as_deref().unwrap_or("Body")
                        ));
                    } else if let Some(s) = state.shape(*body) {
                        shape = Some(s);
                        key = shown_feature
                            .and_then(|f| state.result_key(f))
                            .or_else(|| state.result_key(*body));
                    } else {
                        err = Some(format!(
                            "Component '{}': body '{}' has no built shape",
                            comp.name,
                            record.name.as_deref().unwrap_or("Body")
                        ));
                    }
                } else {
                    err = Some(format!("Component '{}': missing body {body}", comp.name));
                }
                EvaluatedComponent {
                    id: comp.id,
                    name: comp.name.clone(),
                    shape,
                    shown_feature,
                    key,
                    material,
                    colour: None,
                    external_naming: None,
                    error: err,
                }
            }
            ComponentSource::StepDefinition {
                import,
                definition_key,
                retained,
            } => {
                let key = component_cache_key(comp, objects, identity, context.tolerance());
                if let (Some(k), Some(prev)) = (
                    key,
                    old_assembly.and_then(|old| old.components.get(&comp.id)),
                ) && prev.key == Some(k)
                    && prev.error.is_none()
                    && prev.shape.is_some()
                {
                    prev.clone()
                } else {
                    evaluate_step_component(
                        document,
                        comp,
                        *import,
                        definition_key,
                        retained,
                        key,
                        objects,
                        kernel,
                        context,
                        state,
                        &mut step_parts_cache,
                        &mut step_temp_shapes,
                    )
                }
            }
            ComponentSource::ExternalPart {
                source,
                source_hash,
                source_byte_len,
                body,
                ..
            } => {
                let key = component_cache_key(comp, objects, identity, context.tolerance());
                if let (Some(k), Some(prev)) = (
                    key,
                    old_assembly.and_then(|old| old.components.get(&comp.id)),
                ) && prev.key == Some(k)
                    && prev.error.is_none()
                    && prev.shape.is_some()
                {
                    prev.clone()
                } else {
                    evaluate_external_component(
                        document,
                        comp,
                        *source,
                        *source_hash,
                        *source_byte_len,
                        *body,
                        key,
                        kernel,
                        context,
                        state,
                    )
                }
            }
        };
        if let Some(msg) = &evaluated.error {
            state.record_assembly_failure(comp.id, CadError::topology(msg.clone()));
        }
        out.components.insert(comp.id, evaluated);
    }

    for shape in step_temp_shapes {
        kernel.release(shape);
    }

    // 2. Resolve mate anchors (reusing cached anchor frames when components did not change).
    let inst_map: BTreeMap<OccurrenceId, &ferritecad_document::AssemblyInstance> =
        assembly.instances.iter().map(|i| (i.id, i)).collect();
    let mate_map: BTreeMap<ObjectId, &AssemblyMate> =
        assembly.mates.iter().map(|m| (m.id, m)).collect();
    let old_anchors = old_assembly.map(|old| &old.anchor_cache);

    for mate in &assembly.mates {
        context.check_cancelled()?;
        let inst_a = inst_map[&mate.first.instance];
        let inst_b = inst_map[&mate.second.instance];
        let comp_a = &out.components[&inst_a.component];
        let comp_b = &out.components[&inst_b.component];

        let first = resolve_anchor_frame(
            mate,
            &inst_a.name,
            comp_a,
            mate.first.anchor,
            state.topology(),
            kernel,
            context,
            old_anchors,
            &mut out.anchor_cache,
        );
        let second = resolve_anchor_frame(
            mate,
            &inst_b.name,
            comp_b,
            mate.second.anchor,
            state.topology(),
            kernel,
            context,
            old_anchors,
            &mut out.anchor_cache,
        );
        match (first, second) {
            (Ok(f1), Ok(f2)) => {
                out.mates.insert(
                    mate.id,
                    EvaluatedMate {
                        id: mate.id,
                        name: mate.name.clone(),
                        kind: mate.kind,
                        first_frame: Some(f1),
                        second_frame: Some(f2),
                        error: None,
                    },
                );
            }
            (Err(e), _) | (_, Err(e)) => {
                let message = e.to_string();
                state.record_assembly_failure(mate.id, e);
                out.mates.insert(
                    mate.id,
                    EvaluatedMate {
                        id: mate.id,
                        name: mate.name.clone(),
                        kind: mate.kind,
                        first_frame: None,
                        second_frame: None,
                        error: Some(message),
                    },
                );
            }
        }
    }

    // 3. Direct tree evaluation of world placements and spatial DOF.
    let mut path_twists: BTreeMap<OccurrenceId, Vec<(Point3, Vec3, bool)>> = BTreeMap::new();
    for node in &tree.order {
        let inst = inst_map[&node.instance];
        let (world, mate_axis, twists) = match (node.parent, node.parent_mate) {
            (None, _) => (inst.placement, None, Vec::new()),
            (Some(parent_id), Some(mate_id)) => {
                let parent_world = out.instances[&parent_id].world;
                let mate = mate_map[&mate_id];
                let eval_mate = &out.mates[&mate_id];
                if let (Some(f1), Some(f2)) = (eval_mate.first_frame, eval_mate.second_frame) {
                    let world =
                        solve_child_placement(&parent_world, f1, f2, mate, node.traversed_forward)?;
                    let first_world = if node.traversed_forward {
                        parent_world
                    } else {
                        world
                    };
                    let w1 = f1.to_transform()?.then(&first_world)?;
                    let origin_w = w1.apply_to_point(Point3::ORIGIN)?;
                    let x_w = w1.apply_to_vector(Vec3::X)?.normalized()?;
                    let y_w = w1.apply_to_vector(Vec3::Y)?.normalized()?;
                    let z_w = w1.apply_to_vector(Vec3::Z)?.normalized()?;

                    let mut tw = path_twists.get(&parent_id).cloned().unwrap_or_default();
                    match mate.kind {
                        MateKind::Rigid => {}
                        MateKind::Revolute => tw.push((origin_w, z_w, true)),
                        MateKind::Slider => tw.push((origin_w, z_w, false)),
                        MateKind::Cylindrical => {
                            tw.push((origin_w, z_w, false));
                            tw.push((origin_w, z_w, true));
                        }
                        MateKind::Planar => {
                            tw.push((origin_w, x_w, false));
                            tw.push((origin_w, y_w, false));
                            tw.push((origin_w, z_w, true));
                        }
                    }
                    let axis = match mate.kind {
                        MateKind::Rigid => None,
                        _ => Some((origin_w, z_w)),
                    };
                    (world, axis, tw)
                } else {
                    (inst.placement, None, Vec::new())
                }
            }
            (Some(_), None) => unreachable!("tree child always has a parent mate"),
        };

        let target_origin = world.apply_to_point(Point3::ORIGIN)?;
        let remaining_dof = if node.grounded_tree {
            spatial_dof_rank(target_origin, &twists)
        } else {
            6
        };
        path_twists.insert(inst.id, twists);
        out.instances.insert(
            inst.id,
            EvaluatedInstance {
                id: inst.id,
                component: inst.component,
                name: inst.name.clone(),
                grounded: inst.grounded,
                visible: inst.visible,
                parent: node.parent,
                parent_mate: node.parent_mate,
                world,
                grounded_tree: node.grounded_tree,
                remaining_dof,
                mate_axis,
            },
        );
    }

    out.instance_order = assembly.instances.iter().map(|i| i.id).collect();
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_step_component<K: GeometryKernel + ?Sized>(
    document: &Document,
    comp: &AssemblyComponent,
    import: ObjectId,
    definition_key: &str,
    retained: &BTreeMap<u32, (ContentHash, u32)>,
    key: Option<ContentHash>,
    objects: &BTreeMap<ObjectId, ObjectRecord>,
    kernel: &mut K,
    context: &OperationContext,
    state: &mut RebuildResult,
    step_parts_cache: &mut BTreeMap<ObjectId, BTreeMap<String, ShapeHandle>>,
    step_temp_shapes: &mut Vec<ShapeHandle>,
) -> EvaluatedComponent {
    type StepComponentEval = (ShapeHandle, ModelNaming, Option<Material>, Option<[f64; 3]>);
    let run = (|| -> Result<StepComponentEval> {
        let Some(ObjectPayload::ImportedStep(step)) = objects.get(&import).map(|o| &o.payload)
        else {
            return Err(CadError::input(format!("missing STEP import {import}")));
        };
        let def = step
            .scene
            .definitions
            .iter()
            .find(|d| d.key == definition_key)
            .ok_or_else(|| {
                CadError::input(format!(
                    "STEP import {import} has no definition {definition_key:?}"
                ))
            })?;
        let material = def.material.clone();
        let colour = step.definition_colour(definition_key);

        let parts = match step_parts_cache.entry(import) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                let stored = document
                    .step_import(import)?
                    .ok_or_else(|| CadError::input("missing STEP source"))?;
                let loaded = stored.imported.scene.read_parts(kernel, &stored.source)?;
                step_temp_shapes.extend(loaded.values().copied());
                e.insert(loaded)
            }
        };
        let local = *parts
            .get(definition_key)
            .ok_or_else(|| CadError::input(format!("missing STEP shape {definition_key:?}")))?;
        let labels = kernel.step_faces(local)?;
        let placed = kernel
            .transform(local, &Transform::IDENTITY, context)?
            .shape;
        state.own_shape(placed);
        let mut naming = ModelNaming::new();
        naming.name_step_definition(
            comp.id,
            step.source_hash,
            retained,
            local,
            placed,
            &labels,
            kernel,
        )?;
        Ok((placed, naming, material, colour))
    })();

    match run {
        Ok((shape, naming, material, colour)) => EvaluatedComponent {
            id: comp.id,
            name: comp.name.clone(),
            shape: Some(shape),
            shown_feature: Some(comp.id),
            key,
            material,
            colour,
            external_naming: Some(naming),
            error: None,
        },
        Err(err) => EvaluatedComponent {
            id: comp.id,
            name: comp.name.clone(),
            shape: None,
            shown_feature: None,
            key,
            material: None,
            colour: None,
            external_naming: None,
            error: Some(format!("Component '{}': {err}", comp.name)),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_external_component<K: GeometryKernel + ?Sized>(
    document: &Document,
    comp: &AssemblyComponent,
    source: ferritecad_types::ImportedSourceId,
    source_hash: ContentHash,
    source_byte_len: u64,
    body: ObjectId,
    key: Option<ContentHash>,
    kernel: &mut K,
    context: &OperationContext,
    state: &mut RebuildResult,
) -> EvaluatedComponent {
    let run = (|| -> Result<(ShapeHandle, ObjectId, ModelNaming, Option<Material>)> {
        let embedded = document.open_assembly_source(source, source_hash, source_byte_len)?;
        let ext_objects = embedded.objects()?;
        let body_rec = ext_objects.iter().find(|o| o.id == body).ok_or_else(|| {
            CadError::input(format!("external part does not contain Body {body}"))
        })?;
        let ObjectPayload::Body(body_payload) = &body_rec.payload else {
            return Err(CadError::input(format!(
                "external object {body} is not a Body"
            )));
        };
        let shown = body_payload.shown_feature().ok_or_else(|| {
            CadError::input(format!(
                "external Body '{}' has no shown feature",
                body_rec.name.as_deref().unwrap_or("Body")
            ))
        })?;
        let material = body_payload.material.clone();
        let ext_built = rebuild_cold(&embedded, kernel, context)?;
        let report = ext_built.report();
        if report.degraded_bodies.iter().any(|b| b.id == body) || ext_built.shape(body).is_none() {
            let detail = report
                .failed
                .first()
                .map(|f| f.message.clone())
                .unwrap_or_else(|| "external Body did not build".to_owned());
            ext_built.release_all(kernel);
            return Err(CadError::topology(detail));
        }
        let shape = ext_built.shape(body).expect("checked above");
        let naming = ext_built.take_body_shape(shape, kernel);
        state.own_shape(shape);
        Ok((shape, shown, naming, material))
    })();

    match run {
        Ok((shape, shown, naming, material)) => EvaluatedComponent {
            id: comp.id,
            name: comp.name.clone(),
            shape: Some(shape),
            shown_feature: Some(shown),
            key,
            material,
            colour: None,
            external_naming: Some(naming),
            error: None,
        },
        Err(err) => EvaluatedComponent {
            id: comp.id,
            name: comp.name.clone(),
            shape: None,
            shown_feature: None,
            key,
            material: None,
            colour: None,
            external_naming: None,
            error: Some(format!("Component '{}': {err}", comp.name)),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferritecad_document::{
        AssemblyMate, EntityReference, MateAnchor, MateEnd, MateKind, ReferenceMeaning, Selection,
    };

    fn face_end(inst: OccurrenceId) -> MateEnd {
        MateEnd {
            instance: inst,
            anchor: MateAnchor::Face {
                entity: EntityReference::new(ReferenceMeaning {
                    producer: ObjectId::new(),
                    kind: EntityKind::Face,
                    digest: ContentHash::of_bytes(b"f"),
                    selection: Selection::One,
                }),
            },
        }
    }

    #[test]
    fn face_to_face_mate_seats_lid_upright_on_box_and_flips_when_requested() {
        let box_id = OccurrenceId::new();
        let lid_id = OccurrenceId::new();
        let box_top = AnchorFrame {
            origin: Point3::new(0.0, 0.0, 40.0).expect("p"),
            x: Vec3::X,
            y: Vec3::Y,
            z: Vec3::Z,
        };
        let lid_bottom = AnchorFrame::from_origin_and_z(
            Point3::ORIGIN,
            Vec3::new(0.0, 0.0, -1.0).expect("v"),
            Tolerance::default(),
        )
        .expect("frame");

        let mut mate = AssemblyMate {
            id: ObjectId::new(),
            name: "Seat lid".into(),
            kind: MateKind::Rigid,
            first: face_end(box_id),
            second: face_end(lid_id),
            offset_mm: 2.0,
            slide_x_mm: 0.0,
            slide_y_mm: 0.0,
            angle_rad: 0.0,
            flipped: false,
            linear_limits: None,
            angular_limits: None,
        };

        let placed = solve_child_placement(&Transform::IDENTITY, box_top, lid_bottom, &mate, true)
            .expect("solve");
        let p = placed
            .apply_to_point(Point3::new(10.0, 20.0, 5.0).expect("p"))
            .expect("apply");
        assert!((p.x - 10.0).abs() < 1e-12);
        assert!((p.y - 20.0).abs() < 1e-12);
        assert!(
            (p.z - 47.0).abs() < 1e-12,
            "lid must stay upright at z=42+5"
        );

        // Reversed traversal (lid grounded, box solved) must satisfy exact symmetry.
        let box_if_lid_at_placed =
            solve_child_placement(&placed, box_top, lid_bottom, &mate, false).expect("reverse");
        let q = box_if_lid_at_placed
            .apply_to_point(Point3::new(10.0, 20.0, 40.0).expect("p"))
            .expect("apply");
        assert!((q.x - 10.0).abs() < 1e-12);
        assert!((q.y - 20.0).abs() < 1e-12);
        assert!((q.z - 40.0).abs() < 1e-12);

        // Flipped turns the lid upside down (z -> -z).
        mate.flipped = true;
        let flipped = solve_child_placement(&Transform::IDENTITY, box_top, lid_bottom, &mate, true)
            .expect("flip");
        let z_dir = flipped.apply_to_vector(Vec3::Z).expect("v");
        assert!((z_dir.z + 1.0).abs() < 1e-12);
    }

    #[test]
    fn spatial_dof_rank_computes_exact_world_freedom() {
        let o = Point3::ORIGIN;
        assert_eq!(spatial_dof_rank(o, &[]), 0);
        assert_eq!(spatial_dof_rank(o, &[(o, Vec3::Z, true)]), 1);
        assert_eq!(spatial_dof_rank(o, &[(o, Vec3::X, false)]), 1);
        // Two collinear sliders still have 1 world DOF.
        assert_eq!(
            spatial_dof_rank(o, &[(o, Vec3::X, false), (o, Vec3::X, false)]),
            1
        );
        // Slider along X + revolute about Z = 2 DOF.
        assert_eq!(
            spatial_dof_rank(o, &[(o, Vec3::X, false), (o, Vec3::Z, true)]),
            2
        );
        // Planar (X, Y trans + Z rot) = 3 DOF.
        assert_eq!(
            spatial_dof_rank(
                o,
                &[(o, Vec3::X, false), (o, Vec3::Y, false), (o, Vec3::Z, true)]
            ),
            3
        );
    }
}
