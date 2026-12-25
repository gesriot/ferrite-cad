// SPDX-License-Identifier: MIT
//! A kernel made of arithmetic, for testing everything above the kernel.
//!
//! It exists so the evaluator, the topology layer and their tests can be
//! written and run before any adapter does, and afterwards without Open
//! CASCADE installed. It is a test double, not a fallback: it approximates
//! every curve by its chord and knows nothing about booleans, fillets or
//! tolerance. Nothing that ships to a user may compute geometry with it.
//!
//! What it *is* faithful about is the contract — validation, cancellation,
//! history, handle scoping, blob identity and determinism — because those are
//! what the layers above depend on.

use std::collections::{BTreeMap, BTreeSet};

use ferritecad_types::{CadError, Point3, Result, StableEntityId, Transform};

use crate::context::OperationContext;
use crate::handle::{SessionId, ShapeHandle, SubShapeHandle, SubShapeKind};
use crate::identity::KernelIdentity;
use crate::kernel::GeometryKernel;
use crate::request::{BooleanRequest, ExtrudeExtent, ExtrudeRequest, TessellationParams};
use crate::result::{ArchiveSlot, BrepBlob, Mesh, MeshFaceRange, OperationResult};

/// Marks the mock's own blob format, so a stray blob is refused early.
const BLOB_MAGIC: &[u8; 4] = b"FCMK";

/// Marks an archive that also carries named sub-shapes.
///
/// A different marker from a plain blob on purpose: decoding an archive as a
/// bare shape, or the reverse, would misread one for the other.
const NAMED_MAGIC: &[u8; 4] = b"FCMN";

/// A prism: a polygon swept between two parallel caps.
#[derive(Debug, Clone, PartialEq)]
struct Prism {
    /// Polygon vertices of the start cap, in model space.
    base: Vec<Point3>,
    /// The same vertices on the end cap.
    top: Vec<Point3>,
    /// The profile segment each side face was raised from, parallel to `base`.
    labels: Vec<StableEntityId>,
}

impl Prism {
    fn side_face_count(&self) -> usize {
        self.base.len()
    }

    /// Face slots: one per side, then the start cap, then the end cap.
    fn start_cap_index(&self) -> u64 {
        self.side_face_count() as u64
    }

    fn end_cap_index(&self) -> u64 {
        self.side_face_count() as u64 + 1
    }
}

/// A geometry kernel that computes prisms and nothing else.
#[derive(Debug)]
pub struct MockKernel {
    histories: BTreeMap<ShapeHandle, crate::NamingHistory>,
    identity: KernelIdentity,
    session: SessionId,
    shapes: BTreeMap<u64, Prism>,
    next_index: u64,
    extrusions: u64,
    refuse_named_encoding: bool,
    fail_extrude_at: Option<u64>,
}

impl MockKernel {
    pub fn new() -> Self {
        Self::with_identity("1.0.0", "")
    }

    /// A mock claiming a particular version, for testing cache invalidation.
    pub fn with_version(version: &str) -> Self {
        Self::with_identity(version, "")
    }

    /// A mock with the usual version but another build fingerprint.
    ///
    /// Unlike a version change, this does not make `CacheStore::open` discard
    /// the sidecar. It exists to prove the full identity in each operation key
    /// keeps entries from two builds apart inside the same file.
    pub fn with_build(build: &str) -> Self {
        Self::with_identity("1.0.0", build)
    }

    fn with_identity(version: &str, build: &str) -> Self {
        Self {
            histories: BTreeMap::new(),
            identity: KernelIdentity::new("mock", version, build)
                .expect("the mock's own identity is well formed"),
            session: SessionId::new(),
            shapes: BTreeMap::new(),
            next_index: 0,
            extrusions: 0,
            refuse_named_encoding: false,
            fail_extrude_at: None,
        }
    }

    /// How many shapes this session is still holding.
    ///
    /// A test affordance, and the only way to check that a caller released
    /// what it created: handles are opaque, so "did anything leak" cannot be
    /// answered from outside without asking the session. A real adapter is
    /// free to offer the same, and it is worth having for the same reason.
    pub fn live_shape_count(&self) -> usize {
        self.shapes.len()
    }

    /// Refuse one numbered extrusion request, for failure and cleanup tests.
    pub fn fail_extrude_at(&mut self, request: u64) {
        self.fail_extrude_at = Some(request);
    }

    /// How many extrusions this session has been asked to compute.
    ///
    /// The only way to prove a cache was actually used. A warm rebuild that
    /// silently recomputed everything would produce identical geometry and
    /// identical names, so nothing about its result distinguishes it from a
    /// cold one — the difference is a call that did not happen.
    pub fn extrude_count(&self) -> u64 {
        self.extrusions
    }

    /// Makes named archive encoding fail while leaving geometry operations
    /// alone, so callers can prove cache writes are genuinely best-effort.
    pub fn refuse_named_encoding(&mut self) {
        self.refuse_named_encoding = true;
    }

    fn store(&mut self, prism: Prism) -> ShapeHandle {
        let index = self.next_index;
        self.next_index += 1;
        self.shapes.insert(index, prism);
        ShapeHandle::new(self.session, index)
    }

    /// Resolves a handle, refusing one this session did not issue.
    fn lookup(&self, shape: ShapeHandle) -> Result<&Prism> {
        if shape.session() != self.session {
            return Err(CadError::kernel(format!(
                "{shape} belongs to another kernel session; handles do not survive a rebuild"
            )));
        }
        self.shapes
            .get(&shape.index())
            .ok_or_else(|| CadError::kernel(format!("{shape} has been released or never existed")))
    }

    fn face(&self, shape: ShapeHandle, index: u64) -> SubShapeHandle {
        SubShapeHandle::new(shape, SubShapeKind::Face, index)
    }

    /// Writes a prism under `magic`, shared by the plain and named formats.
    fn encode_prism(&self, magic: &[u8; 4], shape: ShapeHandle) -> Result<Vec<u8>> {
        let prism = self.lookup(shape)?;

        let mut bytes = Vec::new();
        bytes.extend_from_slice(magic);
        bytes.extend_from_slice(&(prism.base.len() as u32).to_le_bytes());
        for point in prism.base.iter().chain(prism.top.iter()) {
            for value in [point.x, point.y, point.z] {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        for label in &prism.labels {
            bytes.extend_from_slice(&label.to_bytes());
        }
        Ok(bytes)
    }

    /// Reads a prism written under `magic`, returning it and whatever follows.
    ///
    /// The magic is checked rather than skipped: a plain blob read as an
    /// archive, or the reverse, would misread one format for the other.
    fn decode_prism<'b>(&self, magic: &[u8; 4], bytes: &'b [u8]) -> Result<(Prism, &'b [u8])> {
        let header = 4 + 4;
        if bytes.len() < header || &bytes[..4] != magic {
            return Err(CadError::kernel(
                "cached shape is not in the mock kernel's blob format",
            ));
        }

        let count = u32::from_le_bytes(
            bytes[4..8]
                .try_into()
                .map_err(|_| CadError::kernel("cached shape has a truncated header"))?,
        ) as usize;

        let body = header + count * 6 * 8 + count * 16;
        if bytes.len() < body {
            return Err(CadError::kernel(format!(
                "cached shape claims {count} corners, which needs {body} bytes, but has {}",
                bytes.len()
            )));
        }

        let mut cursor = header;
        let read_point = |cursor: &mut usize| -> Result<Point3> {
            let mut coords = [0.0f64; 3];
            for coord in &mut coords {
                let slice = bytes
                    .get(*cursor..*cursor + 8)
                    .ok_or_else(|| CadError::kernel("cached shape ends mid-coordinate"))?;
                *coord = f64::from_le_bytes(
                    slice
                        .try_into()
                        .map_err(|_| CadError::kernel("cached shape ends mid-coordinate"))?,
                );
                *cursor += 8;
            }
            Point3::new(coords[0], coords[1], coords[2])
        };

        let mut base = Vec::with_capacity(count);
        for _ in 0..count {
            base.push(read_point(&mut cursor)?);
        }
        let mut top = Vec::with_capacity(count);
        for _ in 0..count {
            top.push(read_point(&mut cursor)?);
        }

        let mut labels = Vec::with_capacity(count);
        for _ in 0..count {
            let slice = bytes
                .get(cursor..cursor + 16)
                .ok_or_else(|| CadError::kernel("cached shape ends mid-label"))?;
            labels.push(StableEntityId::from_slice(slice)?);
            cursor += 16;
        }

        Ok((Prism { base, top, labels }, &bytes[cursor..]))
    }
}

impl Default for MockKernel {
    fn default() -> Self {
        Self::new()
    }
}

impl GeometryKernel for MockKernel {
    fn identity(&self) -> &KernelIdentity {
        &self.identity
    }

    fn solid_count(&mut self, shape: ShapeHandle) -> Result<usize> {
        self.lookup(shape)?;
        Ok(1)
    }

    fn validate_solids(&mut self, shape: ShapeHandle) -> Result<()> {
        self.lookup(shape)?;
        Ok(())
    }

    fn validate_solid_structure(&mut self, shape: ShapeHandle) -> Result<()> {
        self.lookup(shape)?;
        Ok(())
    }

    fn projected_bounds(
        &mut self,
        shape: ShapeHandle,
        direction: ferritecad_types::Vec3,
    ) -> Result<[f64; 2]> {
        let prism = self.lookup(shape)?;
        let mut bounds = [f64::INFINITY, f64::NEG_INFINITY];
        for p in prism.base.iter().chain(&prism.top) {
            let d = p.x * direction.x + p.y * direction.y + p.z * direction.z;
            bounds[0] = bounds[0].min(d);
            bounds[1] = bounds[1].max(d);
        }
        Ok(bounds)
    }

    fn shape_topology(&mut self, shape: ShapeHandle) -> Result<crate::ShapeTopology> {
        let n = self.lookup(shape)?.base.len() as u64;
        let mut topology = crate::ShapeTopology::default();
        for i in 0..n + 2 {
            let face = self.face(shape, i);
            topology.adjacent_faces.insert(face, BTreeSet::new());
        }
        for i in 0..n {
            let previous = self.face(shape, (i + n - 1) % n);
            let side = self.face(shape, i);
            let start = self.face(shape, n);
            let end = self.face(shape, n + 1);
            for (index, faces) in [
                (n + 2 + 3 * i, BTreeSet::from([side, start])),
                (n + 3 + 3 * i, BTreeSet::from([side, end])),
                (n + 4 + 3 * i, BTreeSet::from([previous, side])),
            ] {
                topology
                    .adjacent_faces
                    .insert(SubShapeHandle::new(shape, SubShapeKind::Edge, index), faces);
            }
            for (index, cap) in [(4 * n + 2 + 2 * i, start), (4 * n + 3 + 2 * i, end)] {
                topology.adjacent_faces.insert(
                    SubShapeHandle::new(shape, SubShapeKind::Vertex, index),
                    BTreeSet::from([previous, side, cap]),
                );
            }
        }
        Ok(topology)
    }

    fn naming_history(&mut self, shape: ShapeHandle) -> Result<crate::NamingHistory> {
        self.lookup(shape)?;
        self.histories.get(&shape).cloned().ok_or_else(|| {
            CadError::unsupported("the restored prism has no live operation provenance")
        })
    }

    /// The mock draws every curve as its chord, and a revolution is curved
    /// everywhere. Refused explicitly rather than approximated by a prism,
    /// which would be a solid of the wrong shape under the right name.
    fn revolve(
        &mut self,
        _request: &crate::request::RevolveRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        Err(CadError::unsupported(
            "the mock kernel represents every solid as a straight prism and cannot turn a \
             profile about an axis; refusing rather than returning a prism under a Revolve's name",
        ))
    }

    fn extrude(
        &mut self,
        request: &ExtrudeRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        self.extrusions += 1;
        if self.fail_extrude_at == Some(self.extrusions) {
            return Err(CadError::kernel("requested mock extrusion failure"));
        }

        let profile = request.profile();
        if profile.regions().len() != 1 || !profile.inner().is_empty() {
            return Err(CadError::unsupported(
                "the mock kernel does not implement profile holes; refusing to return a solid without them",
            ));
        }
        let plane = profile.plane();
        let normal = plane.normal();

        // Every curve becomes its chord. Enough to exercise the contract, and
        // deliberately not enough to be mistaken for a real kernel.
        if profile.outer().is_closed_curve() {
            return Err(CadError::unsupported(
                "the mock kernel draws every curve as its chord, and a closed curve has no chord; \
                 refusing rather than inventing corners for it",
            ));
        }
        let mut planar = Vec::new();
        let mut labels = Vec::new();
        for segment in profile.outer().segments() {
            planar.push(segment.geometry.start()?);
            labels.push(segment.label);
        }

        if planar.len() < 3 {
            return Err(CadError::kernel(format!(
                "the mock kernel needs at least three profile corners, got {}",
                planar.len()
            )));
        }

        let (base_offset, top_offset) = match request.extent() {
            ExtrudeExtent::Blind { distance } => {
                if request.reversed() {
                    (0.0, -distance)
                } else {
                    (0.0, distance)
                }
            }
            ExtrudeExtent::Symmetric { half_distance } => (-half_distance, half_distance),
        };

        let mut base = Vec::with_capacity(planar.len());
        let mut top = Vec::with_capacity(planar.len());
        for point in &planar {
            let on_plane = plane.to_model(*point)?;
            base.push(Point3::new(
                on_plane.x + normal.x * base_offset,
                on_plane.y + normal.y * base_offset,
                on_plane.z + normal.z * base_offset,
            )?);
            top.push(Point3::new(
                on_plane.x + normal.x * top_offset,
                on_plane.y + normal.y * top_offset,
                on_plane.z + normal.z * top_offset,
            )?);
        }
        context.progress().report(0.5);
        context.check_cancelled()?;

        let prism = Prism { base, top, labels };
        let labels = prism.labels.clone();
        let n = labels.len() as u64;
        let shape = self.store(prism);
        let mut history = crate::NamingHistory {
            operation: Some(crate::NamingOperation::Extrude),
            ..Default::default()
        };
        let sub = |kind, index| SubShapeHandle::new(shape, kind, index);
        for (i, curve) in labels.into_iter().enumerate() {
            let i = i as u64;
            let input = crate::NamingInput::Curve(curve);
            for output in [
                self.face(shape, i),
                sub(SubShapeKind::Edge, n + 2 + 3 * i),
                sub(SubShapeKind::Edge, n + 3 + 3 * i),
            ] {
                history
                    .relations
                    .insert((input, crate::NamingRelation::Generated, Some(output)));
            }
            for end in [false, true] {
                let j = (i + u64::from(end)) % n;
                let input = crate::NamingInput::CurveEnd {
                    curve,
                    end: profile.outer().segments()[i as usize].stored_end(end),
                };
                for output in [
                    sub(SubShapeKind::Edge, n + 4 + 3 * j),
                    sub(SubShapeKind::Vertex, 4 * n + 2 + 2 * j),
                    sub(SubShapeKind::Vertex, 4 * n + 3 + 2 * j),
                ] {
                    history.relations.insert((
                        input,
                        crate::NamingRelation::Generated,
                        Some(output),
                    ));
                }
            }
        }
        for end in [false, true] {
            history.relations.insert((
                crate::NamingInput::Cap { end },
                crate::NamingRelation::Generated,
                Some(self.face(shape, n + u64::from(end))),
            ));
        }
        self.histories.insert(shape, history);
        context.progress().report(1.0);
        Ok(OperationResult {
            shape,
            removed_volume: 0.0,
        })
    }

    /// Refused, honestly.
    ///
    /// This kernel is polygon arithmetic: it has no surface intersection, so
    /// there is no boolean it could compute. Returning the target unchanged, or
    /// a bounding box with a notch in it, would let every layer above be tested
    /// against a cut that never happened — which is exactly the kind of green
    /// test this double exists to avoid.
    fn boolean(
        &mut self,
        _request: &BooleanRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        Err(CadError::unsupported(
            "the mock kernel computes prisms and implements no boolean; a cut needs a real kernel",
        ))
    }

    fn transform(
        &mut self,
        shape: ShapeHandle,
        transform: &Transform,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let source = self.lookup(shape)?.clone();

        let mut moved = Prism {
            base: Vec::with_capacity(source.base.len()),
            top: Vec::with_capacity(source.top.len()),
            labels: source.labels.clone(),
        };
        for point in &source.base {
            moved.base.push(transform.apply_to_point(*point)?);
        }
        for point in &source.top {
            moved.top.push(transform.apply_to_point(*point)?);
        }
        context.check_cancelled()?;

        let result = self.store(moved);
        let mut history = crate::NamingHistory {
            operation: Some(crate::NamingOperation::Move),
            ..Default::default()
        };
        for sub in self.shape_topology(shape)?.adjacent_faces.into_keys() {
            let new = crate::SubShapeHandle::new(result, sub.kind(), sub.index());
            history.relations.insert((
                crate::NamingInput::SubShape(sub),
                crate::NamingRelation::Kept,
                Some(new),
            ));
        }
        self.histories.insert(result, history);
        context.progress().report(1.0);
        Ok(OperationResult {
            shape: result,
            removed_volume: 0.0,
        })
    }

    fn tessellate(
        &mut self,
        shape: ShapeHandle,
        params: &TessellationParams,
        context: &OperationContext,
    ) -> Result<Mesh> {
        context.check_cancelled()?;
        let prism = self.lookup(shape)?.clone();

        // The mock's geometry is flat, so deflection changes nothing about the
        // result. Reading it keeps the parameter honest in the signature and
        // makes the unused-argument question explicit rather than accidental.
        let _ = params;

        let corners = prism.base.len();
        let mut mesh = Mesh::default();
        let push_vertex = |mesh: &mut Mesh, point: Point3, normal: [f64; 3]| -> u32 {
            let index = (mesh.positions.len() / 3) as u32;
            mesh.positions
                .extend_from_slice(&[point.x as f32, point.y as f32, point.z as f32]);
            mesh.normals
                .extend_from_slice(&[normal[0] as f32, normal[1] as f32, normal[2] as f32]);
            index
        };

        // Side faces, one quad each, in segment order.
        for index in 0..corners {
            let next = (index + 1) % corners;
            let a = prism.base[index];
            let b = prism.base[next];
            let up = [
                prism.top[index].x - a.x,
                prism.top[index].y - a.y,
                prism.top[index].z - a.z,
            ];
            let along = [b.x - a.x, b.y - a.y, b.z - a.z];
            let normal = normalize(cross(along, up));

            let first_index = mesh.indices.len() as u32;
            let v0 = push_vertex(&mut mesh, a, normal);
            let v1 = push_vertex(&mut mesh, b, normal);
            let v2 = push_vertex(&mut mesh, prism.top[next], normal);
            let v3 = push_vertex(&mut mesh, prism.top[index], normal);
            mesh.indices.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);

            mesh.faces.push(MeshFaceRange {
                face: self.face(shape, index as u64),
                first_index,
                index_count: 6,
            });
        }
        context.check_cancelled()?;

        // Caps as triangle fans, the start one wound the other way so both
        // face outwards.
        for (cap, points, outward) in [
            (prism.start_cap_index(), &prism.base, false),
            (prism.end_cap_index(), &prism.top, true),
        ] {
            let normal = normalize(cross(
                [
                    points[1].x - points[0].x,
                    points[1].y - points[0].y,
                    points[1].z - points[0].z,
                ],
                [
                    points[2].x - points[1].x,
                    points[2].y - points[1].y,
                    points[2].z - points[1].z,
                ],
            ));
            let normal = if outward {
                normal
            } else {
                [-normal[0], -normal[1], -normal[2]]
            };

            let first_index = mesh.indices.len() as u32;
            let base_vertex = mesh.positions.len() / 3;
            for point in points.iter() {
                push_vertex(&mut mesh, *point, normal);
            }
            for corner in 1..corners - 1 {
                let a = base_vertex as u32;
                let b = (base_vertex + corner) as u32;
                let c = (base_vertex + corner + 1) as u32;
                if outward {
                    mesh.indices.extend_from_slice(&[a, b, c]);
                } else {
                    mesh.indices.extend_from_slice(&[a, c, b]);
                }
            }

            mesh.faces.push(MeshFaceRange {
                face: self.face(shape, cap),
                first_index,
                index_count: mesh.indices.len() as u32 - first_index,
            });
        }

        context.progress().report(1.0);
        mesh.validate()?;
        Ok(mesh)
    }

    fn encode_shape_with(
        &mut self,
        shape: ShapeHandle,
        sub_shapes: &[SubShapeHandle],
    ) -> Result<(BrepBlob, Vec<ArchiveSlot>)> {
        if self.refuse_named_encoding {
            return Err(CadError::kernel(
                "the mock was asked to refuse named archive encoding",
            ));
        }
        let prism = self.lookup(shape)?;
        let face_count = prism.side_face_count() as u64 + 2;
        let n = prism.side_face_count() as u64;

        let mut named = Vec::with_capacity(sub_shapes.len());
        let mut slots = Vec::with_capacity(sub_shapes.len());
        for (position, sub) in sub_shapes.iter().enumerate() {
            if sub.shape() != shape {
                return Err(CadError::kernel(format!(
                    "{sub} does not belong to the shape being archived"
                )));
            }
            let expected = if sub.index() < face_count {
                SubShapeKind::Face
            } else if sub.index() < 4 * n + 2 {
                SubShapeKind::Edge
            } else {
                SubShapeKind::Vertex
            };
            if sub.kind() != expected || sub.index() >= 6 * n + 2 {
                return Err(CadError::kernel(format!(
                    "{sub} is not a sub-shape of the shape being archived"
                )));
            }
            named.push(sub.index());
            // Slot zero is the shape itself, so the k-th sub-shape is k + 1.
            slots.push(ArchiveSlot::new(position as u32 + 1));
        }

        let mut bytes = self.encode_prism(NAMED_MAGIC, shape)?;
        bytes.extend_from_slice(&(named.len() as u32).to_le_bytes());
        for index in named {
            bytes.extend_from_slice(&index.to_le_bytes());
        }

        Ok((BrepBlob::new(self.identity.clone(), bytes), slots))
    }

    fn decode_shape_with(
        &mut self,
        blob: &BrepBlob,
        slots: &[ArchiveSlot],
    ) -> Result<(ShapeHandle, Vec<SubShapeHandle>)> {
        blob.require_kernel(&self.identity)?;

        let (prism, rest) = self.decode_prism(NAMED_MAGIC, blob.bytes())?;

        if rest.len() < 4 {
            return Err(CadError::kernel("the archive has no sub-shape table"));
        }
        let count = u32::from_le_bytes(
            rest[..4]
                .try_into()
                .map_err(|_| CadError::kernel("the archive has a truncated table"))?,
        ) as usize;
        if rest.len() != 4 + count * 8 {
            return Err(CadError::kernel(format!(
                "the archive claims {count} sub-shapes, which needs {} bytes, but has {}",
                4 + count * 8,
                rest.len()
            )));
        }

        let mut named = Vec::with_capacity(count);
        for entry in 0..count {
            let at = 4 + entry * 8;
            named.push(u64::from_le_bytes(
                rest[at..at + 8]
                    .try_into()
                    .map_err(|_| CadError::kernel("the archive ends mid-entry"))?,
            ));
        }

        let face_count = prism.side_face_count() as u64 + 2;
        let n = prism.side_face_count() as u64;
        if let Some(invalid) = named.iter().find(|index| **index >= 6 * n + 2) {
            return Err(CadError::kernel(format!(
                "the archive names sub-shape {invalid}, but the restored shape has {} sub-shapes",
                6 * n + 2
            )));
        }

        // Validate every request before storing the decoded prism. A failed
        // decode must not leave a live shape the caller never received.
        let mut requested = Vec::with_capacity(slots.len());
        for slot in slots {
            if slot.is_root() {
                return Err(CadError::kernel(
                    "slot 0 is the archived shape itself, not a sub-shape",
                ));
            }
            let position = slot.index() as usize - 1;
            let face = named.get(position).ok_or_else(|| {
                CadError::kernel(format!(
                    "slot {} is outside an archive of {count} sub-shapes",
                    slot.index()
                ))
            })?;
            requested.push(*face);
        }

        let shape = self.store(prism);
        let resolved = requested
            .into_iter()
            .map(|index| {
                SubShapeHandle::new(
                    shape,
                    if index < face_count {
                        SubShapeKind::Face
                    } else if index < 4 * n + 2 {
                        SubShapeKind::Edge
                    } else {
                        SubShapeKind::Vertex
                    },
                    index,
                )
            })
            .collect();
        Ok((shape, resolved))
    }

    fn encode_shape(&mut self, shape: ShapeHandle) -> Result<BrepBlob> {
        let bytes = self.encode_prism(BLOB_MAGIC, shape)?;
        Ok(BrepBlob::new(self.identity.clone(), bytes))
    }

    fn decode_shape(&mut self, blob: &BrepBlob) -> Result<ShapeHandle> {
        blob.require_kernel(&self.identity)?;

        let (prism, rest) = self.decode_prism(BLOB_MAGIC, blob.bytes())?;
        if !rest.is_empty() {
            return Err(CadError::kernel(format!(
                "cached shape has {} bytes after the prism; it may be an archive",
                rest.len()
            )));
        }
        Ok(self.store(prism))
    }

    fn release(&mut self, shape: ShapeHandle) {
        if shape.session() == self.session {
            self.shapes.remove(&shape.index());
            self.histories.remove(&shape);
        }
    }
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if length < f64::EPSILON {
        // A degenerate polygon has no meaningful normal. Zero is wrong in a way
        // that shows up as a black face rather than as a crash, which is the
        // right failure mode for a test double.
        return [0.0, 0.0, 0.0];
    }
    [v[0] / length, v[1] / length, v[2] / length]
}
