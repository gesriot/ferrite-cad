// SPDX-License-Identifier: MIT
use std::collections::BTreeMap;

use ferritecad_exchange::Import;
use ferritecad_kernel::{
    ArchiveSlot, BooleanRequest, BrepBlob, ChamferRequest, ExtrudeExtent, ExtrudeRequest,
    FaceSurface, FilletRequest, GeometryKernel, KernelIdentity, Mesh, MeshEdgeRange, MeshEdges,
    MeshFaceRange, MeshVertexRange, MeshVertices, OperationContext, OperationResult, ProfileLoop,
    RevolveAxis, RevolveRequest, RevolveTurn, SegmentGeometry, SessionId, ShapeHandle,
    ShellRequest, SketchPlane, SubShapeHandle, SubShapeKind, TessellationParams,
};
use ferritecad_types::{CadError, ContentHash, Result, Transform};

use crate::ffi;

/// Marks FerriteCAD's own framing around Open CASCADE's bytes.
const BLOB_MAGIC: &[u8; 4] = b"FCBR";

/// Marks an archive: a shape together with sub-shapes to be found again.
///
/// A separate magic rather than a flag inside the header. An archive read as a
/// plain blob would hand back the compound instead of the solid, and a plain
/// blob read as an archive would find no sub-shapes; both are wrong quietly,
/// so the two are made unreadable as each other.
const NAMED_BLOB_MAGIC: &[u8; 4] = b"FCBN";

/// Byte offsets in FerriteCAD's framing.
const BLOB_VERSION_END: usize = BLOB_MAGIC.len() + 4;
const BLOB_LENGTH_END: usize = BLOB_VERSION_END + 8;
const BLOB_HASH_END: usize = BLOB_LENGTH_END + 32;
const BLOB_HEADER_LEN: usize = BLOB_HASH_END;

/// Version of what FerriteCAD stores around the kernel's bytes.
///
/// Separate from [`KernelIdentity`] on purpose. The identity changes when Open
/// CASCADE or the bridge changes; this changes when FerriteCAD changes the
/// framing, and one moving must not be mistaken for the other.
const BLOB_FORMAT_VERSION: u32 = 2;

/// Open CASCADE behind the FerriteCAD geometry contract.
///
/// This slice implements extrusion, face-associated tessellation, B-Rep
/// encoding and release. Transform still returns [`CadError::Unsupported`]
/// until its own slice; refusing is the honest answer while the alternative
/// would be a plausible wrong one.
///
/// # A decoded shape is geometry only
///
/// Open CASCADE's B-Rep format stores a shape, not the history of the
/// operations that produced it. A shape restored by [`Self::decode_shape`]
/// therefore has no side faces and no caps, and asking for them fails rather
/// than returning an empty list — a naming layer would read empty as "this
/// feature produced nothing". Warm-cache rebuilds need the mapping stored
/// beside the geometry and restored with it.
#[derive(Debug)]
pub struct OcctKernel {
    identity: KernelIdentity,
    session: ffi::Session,
    session_id: SessionId,
    bosses: BTreeMap<ShapeHandle, Vec<ferritecad_types::StableEntityId>>,
    holes: BTreeMap<ShapeHandle, HoleTool>,
    section_planes: BTreeMap<ShapeHandle, Vec<ferritecad_types::ObjectId>>,
    naming_curves: BTreeMap<ShapeHandle, Vec<ferritecad_kernel::ProfileSegment>>,
    naming_operations: BTreeMap<ShapeHandle, ferritecad_kernel::NamingOperation>,
}

// A contour uses the same native builder and witnesses as a solid
// section. Its indices are local until the walls share their caps.
struct Wall {
    raw: u64,
    curves: Vec<ferritecad_kernel::ProfileSegment>,
    planes: Vec<ferritecad_types::ObjectId>,
}

impl OcctKernel {
    fn project_drawing(
        &mut self,
        shapes: &[ferritecad_kernel::DrawingPart],
        views: &[ferritecad_kernel::DrawingView],
        scale: f64,
        sheet: bool,
        walls: &[SubShapeHandle],
        context: &OperationContext,
    ) -> Result<ferritecad_kernel::DrawingLines> {
        context.check_cancelled()?;
        let parts = shapes
            .iter()
            .map(|s| {
                Ok(crate::ffi::DrawingPart {
                    shape: self.raw(s.shape)?,
                    rows: *s.placement.rows(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let walls = walls
            .iter()
            .map(|w| Ok([self.raw(w.shape())?, w.index()]))
            .collect::<Result<Vec<_>>>()?;
        self.session
            .drawing(&parts, views, scale, sheet, &walls, context)
    }

    fn reinforcement_result(
        &mut self,
        raw: u64,
        tool: Option<u64>,
        operation: ferritecad_kernel::NamingOperation,
        context: &OperationContext,
    ) -> Result<ferritecad_kernel::ReinforcementResult> {
        context.progress().report(1.);
        if let Err(error) = context.check_cancelled() {
            self.session.release(raw);
            if let Some(tool) = tool {
                self.session.release(tool);
            }
            return Err(error);
        }
        let shape = ShapeHandle::new(self.session_id, raw);
        let tool = tool.map(|id| ShapeHandle::new(self.session_id, id));
        for handle in std::iter::once(shape).chain(tool) {
            self.naming_operations.insert(handle, operation);
        }
        Ok(ferritecad_kernel::ReinforcementResult { shape, tool })
    }

    fn walls(
        &mut self,
        count: usize,
        closed: bool,
        operation: ferritecad_kernel::NamingOperation,
        context: &OperationContext,
        mut build: impl FnMut(&mut ffi::Session, usize) -> Result<Wall>,
    ) -> Result<OperationResult> {
        context.progress().report(0.);
        let mut parts = Vec::new();
        let mut curves = Vec::new();
        let mut planes = Vec::new();
        let built = (|| {
            for i in 0..count {
                context.check_cancelled()?;
                let wall = build(&mut self.session, i)?;
                parts.push([wall.raw, curves.len() as u64]);
                curves.extend(wall.curves);
                planes.extend(wall.planes);
            }
            if parts.len() == 1 {
                Ok(parts[0][0])
            } else {
                let crossing = operation == ferritecad_kernel::NamingOperation::Loft;
                self.session
                    .join_walls(&parts, closed, crossing, context.cancel())
            }
        })();
        if count > 1 {
            for [part, _] in parts {
                self.session.release(part);
            }
        }
        let shape = ShapeHandle::new(self.session_id, built?);
        context.progress().report(1.);
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        self.naming_operations.insert(shape, operation);
        self.naming_curves.insert(shape, curves);
        if !planes.is_empty() {
            self.section_planes.insert(shape, planes);
        }
        Ok(OperationResult {
            shape,
            removed_volume: 0.,
        })
    }

    fn combine(
        &mut self,
        request: &BooleanRequest,
        layout: Option<ferritecad_kernel::PatternLayout>,
        body_tools: Option<&[ShapeHandle]>,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let target = self.raw(request.target())?;
        let tool = self.raw(request.tool())?;

        context.progress().report(0.0);
        let (raw, removed_volume) = if let Some(handles) = body_tools {
            let tools = handles
                .iter()
                .map(|&s| self.raw(s))
                .collect::<Result<Vec<_>>>()?;
            self.session
                .combine_bodies(request.kind(), target, &tools, context.cancel())?
        } else {
            self.session
                .boolean(request.kind(), target, tool, layout, context.cancel())?
        };
        context.progress().report(1.0);

        let shape = ShapeHandle::new(self.session_id, raw);
        self.naming_operations.insert(
            shape,
            if layout.is_some() {
                ferritecad_kernel::NamingOperation::Pattern
            } else {
                request.kind().naming_operation()
            },
        );
        let assembled = (|| -> Result<OperationResult> {
            context.check_cancelled()?;
            Ok(OperationResult {
                shape,
                removed_volume,
            })
        })();

        match assembled {
            Ok(result) => Ok(result),
            Err(error) => {
                self.release(shape);
                Err(error)
            }
        }
    }

    /// Opens a session against the Open CASCADE this binary was built with.
    pub fn new() -> Result<Self> {
        let version = ffi::version();
        Ok(Self {
            // The version is read from the library rather than assumed. It is
            // part of every cache key, and a build against a different OCCT
            // must not be able to reuse this one's results.
            // The build field carries a digest of the bridge sources and the
            // target triple, not the crate version. A crate version moves on
            // releases; the C++ that computes the geometry moves on edits, and
            // it is the latter that must invalidate a cached result.
            identity: KernelIdentity::new("occt", version, env!("FERRITECAD_BRIDGE_BUILD"))?,
            session: ffi::Session::new()?,
            session_id: SessionId::new(),
            bosses: BTreeMap::new(),
            holes: BTreeMap::new(),
            section_planes: BTreeMap::new(),
            naming_curves: BTreeMap::new(),
            naming_operations: BTreeMap::new(),
        })
    }

    /// How many shapes this session is still holding.
    ///
    /// The same affordance the mock offers, for the same reason: handles are
    /// opaque, so whether a caller released what it made cannot be answered
    /// from outside without asking the session.
    pub fn live_shape_count(&self) -> usize {
        self.session.live_shape_count()
    }

    #[cfg(test)]
    pub(crate) fn native_session(&mut self) -> (&mut ffi::Session, SessionId) {
        (&mut self.session, self.session_id)
    }

    /// Reads a STEP file that is already in memory.
    ///
    /// Bytes rather than a path: this adapter opens nothing, and where the
    /// data came from is the caller's business.
    ///
    /// Every shape in the returned scene belongs to this session and must be
    /// released like any other. Nothing about the result says the file was
    /// sound — see [`ferritecad_exchange::Import`] for why there is no flag
    /// that would.
    pub fn import_step(&mut self, step: &[u8]) -> Result<Import> {
        let encoded = self.session.import_step(step)?;
        ferritecad_exchange::decode(&encoded, self.session_id)
    }

    /// Require the selected edge to belong to this live target.
    fn check_edge_operation_names(
        &mut self,
        request_target: ShapeHandle,
        target: u64,
        edge: SubShapeHandle,
        what: &str,
        verb: &str,
    ) -> Result<()> {
        if edge.shape() != request_target {
            return Err(CadError::input(format!(
                "{edge} is not a sub-shape of the shape this {what} {verb}"
            )));
        }
        if edge.index() >= self.session.sub_shape_count(target)? as u64 {
            return Err(CadError::input(format!(
                "{edge} was never handed out by this session"
            )));
        }
        Ok(())
    }

    /// Rounds every edge of a shape to one radius.
    ///
    /// # Not part of the kernel contract, on purpose
    ///
    /// The corpus uses this whole-shape probe to measure fillet limits.
    /// Named edge edits go through `GeometryKernel::fillet_edges`.
    ///
    /// The returned shape carries no names. A fillet replaces the faces it
    /// touches, and nothing that named the original names this.
    pub fn fillet_all(
        &mut self,
        shape: ShapeHandle,
        radius: f64,
        context: &OperationContext,
    ) -> Result<ShapeHandle> {
        context.check_cancelled()?;
        let raw = self.raw(shape)?;
        let built = self.session.fillet_all(raw, radius, context.cancel())?;
        Ok(ShapeHandle::new(self.session_id, built))
    }

    /// Whether Open CASCADE considers this shape well formed.
    ///
    /// Every shape this adapter returns already passed the check; this is for
    /// asserting about inputs, so a corpus can say an operation was given
    /// something sound before blaming it for what came out.
    pub fn is_valid(&mut self, shape: ShapeHandle) -> Result<bool> {
        let raw = self.raw(shape)?;
        self.session.is_valid(raw)
    }

    /// Face count and volume, in millimetres cubed.
    ///
    /// A diagnostic independent of tessellation, used to assert that a built
    /// or restored solid is the one that was requested.
    pub fn shape_stats(&mut self, shape: ShapeHandle) -> Result<(u64, f64)> {
        self.session.shape_stats(self.raw(shape)?)
    }

    /// The analytic surface one named face lies on.
    ///
    /// The one way to tell a solid whose side really is a cylinder from one
    /// whose side is a fan of planes that a mesh would draw the same way.
    pub fn face_surface(&mut self, face: SubShapeHandle) -> Result<FaceSurface> {
        if face.kind() != SubShapeKind::Face {
            return Err(CadError::input("only a face lies on a surface"));
        }
        let raw = self.raw(face.shape())?;
        self.session.face_surface(raw, face.index())
    }

    /// Analytic cylinder axis (origin in mm, unit direction) of this exact face.
    /// A measurement of an already resolved handle, never an identity search.
    pub fn cylinder_axis(&mut self, face: SubShapeHandle) -> Result<([f64; 3], [f64; 3])> {
        if face.kind() != SubShapeKind::Face {
            return Err(CadError::input("only a cylindrical face has this axis"));
        }
        let raw = self.raw(face.shape())?;
        self.session.cylinder_axis(raw, face.index())
    }

    /// Analytic axis (origin in mm, unit direction) of one named cylindrical
    /// or conical face. A measurement of an already resolved handle, never an
    /// identity search.
    pub fn surface_axis(&mut self, face: SubShapeHandle) -> Result<([f64; 3], [f64; 3])> {
        if face.kind() != SubShapeKind::Face {
            return Err(CadError::input("only a face of revolution has an axis"));
        }
        let raw = self.raw(face.shape())?;
        self.session.surface_axis(raw, face.index())
    }

    /// Analytic plane of one named planar face (§29A): a point on it (mm), its
    /// outward unit normal as the solid has the face, and its area (mm²). A
    /// measurement of an already resolved handle, never an identity search.
    pub fn face_plane(&mut self, face: SubShapeHandle) -> Result<([f64; 3], [f64; 3], f64)> {
        if face.kind() != SubShapeKind::Face {
            return Err(CadError::input("only a planar face has a plane"));
        }
        let raw = self.raw(face.shape())?;
        self.session.face_plane(raw, face.index())
    }

    /// Wraps a kernel payload in FerriteCAD's framing.
    fn frame(&self, magic: &[u8; 4], payload: Vec<u8>) -> Result<BrepBlob> {
        let payload_length = u64::try_from(payload.len())
            .map_err(|_| CadError::kernel("the encoded B-Rep is too large to frame"))?;
        let payload_hash = ContentHash::of_bytes(&payload);

        let mut bytes = Vec::with_capacity(BLOB_HEADER_LEN + payload.len());
        bytes.extend_from_slice(magic);
        bytes.extend_from_slice(&BLOB_FORMAT_VERSION.to_le_bytes());
        bytes.extend_from_slice(&payload_length.to_le_bytes());
        bytes.extend_from_slice(payload_hash.as_bytes());
        bytes.extend_from_slice(&payload);

        Ok(BrepBlob::new(self.identity.clone(), bytes))
    }

    /// Checks the framing and returns the kernel payload inside it.
    ///
    /// Identity first, then the magic, then the format version, then the
    /// declared length, then the checksum. Each answers a different way for a
    /// cache entry to be wrong, and every one of them ends in discarding the
    /// entry rather than decoding it.
    fn unframe<'b>(&self, magic: &[u8; 4], blob: &'b BrepBlob) -> Result<&'b [u8]> {
        blob.require_kernel(&self.identity)?;

        let bytes = blob.bytes();
        if bytes.len() < BLOB_HEADER_LEN || &bytes[..magic.len()] != magic {
            return Err(CadError::kernel(
                "this cached shape is not in the expected FerriteCAD blob format; discard the cache",
            ));
        }

        let version = u32::from_le_bytes(
            bytes[magic.len()..BLOB_VERSION_END]
                .try_into()
                .map_err(|_| CadError::kernel("this cached shape has a truncated header"))?,
        );
        if version != BLOB_FORMAT_VERSION {
            return Err(CadError::unsupported(format!(
                "this cached shape is in blob format v{version}, and this build writes \
                 v{BLOB_FORMAT_VERSION}; discard the cache rather than decoding it"
            )));
        }

        let declared_length = u64::from_le_bytes(
            bytes[BLOB_VERSION_END..BLOB_LENGTH_END]
                .try_into()
                .map_err(|_| CadError::kernel("this cached shape has a truncated length"))?,
        );
        let declared_length = usize::try_from(declared_length).map_err(|_| {
            CadError::kernel("this cached shape declares a payload too large for this platform")
        })?;

        let payload = &bytes[BLOB_HEADER_LEN..];
        if payload.len() != declared_length {
            return Err(CadError::kernel(format!(
                "this cached shape declares {declared_length} payload bytes but contains {}; \
                 discard the damaged cache",
                payload.len()
            )));
        }
        if payload.is_empty() {
            return Err(CadError::kernel(
                "this cached shape has an empty B-Rep payload; discard the damaged cache",
            ));
        }

        let expected_hash = ContentHash::from_slice(&bytes[BLOB_LENGTH_END..BLOB_HASH_END])
            .map_err(|_| CadError::kernel("this cached shape has a malformed payload checksum"))?;
        if ContentHash::of_bytes(payload) != expected_hash {
            return Err(CadError::kernel(
                "this cached shape's payload checksum does not match; discard the damaged cache",
            ));
        }

        Ok(payload)
    }

    /// Checks a handle belongs here and unwraps the bridge's identifier.
    fn raw(&self, shape: ShapeHandle) -> Result<u64> {
        if shape.session() != self.session_id {
            return Err(CadError::kernel(format!(
                "{shape} belongs to another kernel session; handles do not survive a rebuild"
            )));
        }
        Ok(shape.index())
    }

    fn face(&self, shape: ShapeHandle, id: u64) -> SubShapeHandle {
        SubShapeHandle::new(shape, SubShapeKind::Face, id)
    }
}

impl OcctKernel {
    fn limited_sweep(
        &mut self,
        profile: &ferritecad_kernel::Profile,
        reversed: bool,
        raw: u64,
        end: ffi::EndLimit<'_>,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        let segments = sweep_segments(profile);
        let loops: Vec<_> = profile.loops().map(|l| l.segments().len()).collect();
        let regions: Vec<_> = profile
            .regions()
            .iter()
            .map(|r| 1 + r.inner.len())
            .collect();
        let raw = self.session.extrude_limited(
            &plane_of(profile.plane()),
            &segments,
            ffi::ProfilePartition {
                loops: &loops,
                regions: &regions,
            },
            raw,
            end,
            if reversed { -1. } else { 1. },
            context,
        )?;
        let shape = ShapeHandle::new(self.session_id, raw);
        self.naming_operations
            .insert(shape, ferritecad_kernel::NamingOperation::Extrude);
        self.naming_curves
            .insert(shape, profile.segments().cloned().collect());
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        Ok(OperationResult {
            shape,
            removed_volume: 0.,
        })
    }
}

/// Keep section identity across the transform even after releasing the temporary solid.
#[derive(Debug)]
struct HoleTool {
    source: Option<ferritecad_types::ObjectId>,
    entry_face: u64,
    points: Vec<ferritecad_types::StableEntityId>,
    sections: BTreeMap<u64, std::collections::BTreeSet<ferritecad_kernel::HoleSection>>,
}

impl HoleTool {
    fn read(
        session: &mut ffi::Session,
        tool: u64,
        request: &ferritecad_kernel::HoleRequest,
    ) -> Result<Self> {
        let mut faces = BTreeMap::new();
        for row in session.naming_data(tool, true)?.as_chunks::<6>().0 {
            if row[2] == 3 && row[3] != 3 && row[5] == 0 {
                let &(role, ..) = request
                    .profile
                    .get(row[1] as usize)
                    .ok_or_else(|| CadError::kernel("unknown meridian edge"))?;
                if faces
                    .insert(row[4], role)
                    .is_some_and(|other| other != role)
                {
                    return Err(CadError::kernel("ambiguous tool face history"));
                }
            }
        }
        // Edges and vertices inherit the sections of all incident faces.
        let mut result = Self {
            source: request.pattern.map(|(source, _)| source),
            entry_face: faces
                .iter()
                .find_map(|(&face, &role)| {
                    (role == ferritecad_kernel::HoleSection::Entry).then_some(face)
                })
                .ok_or_else(|| CadError::kernel("missing tool entry face"))?,
            points: request.centres.iter().map(|p| p.0).collect(),
            sections: BTreeMap::new(),
        };
        for row in session.naming_data(tool, false)?.as_chunks::<3>().0 {
            // Each edge and vertex has an inventory marker before its incidence rows.
            if row[1] != 0 && row[2] == u64::MAX {
                continue;
            }
            let face = if row[1] == 0 { row[0] } else { row[2] };
            let role = faces
                .get(&face)
                .ok_or_else(|| CadError::kernel("missing tool face history"))?;
            result.sections.entry(row[0]).or_default().insert(*role);
        }
        Ok(result)
    }
}

fn packed_mesh(shape: ShapeHandle, mesh: ffi::RawMesh, context: &OperationContext) -> Result<Mesh> {
    let faces = mesh
        .face_shapes
        .iter()
        .zip(mesh.face_first.iter().zip(mesh.face_index_count.iter()))
        .map(|(id, (first, count))| MeshFaceRange {
            face: SubShapeHandle::new(shape, SubShapeKind::Face, *id),
            first_index: *first,
            index_count: *count,
        })
        .collect();

    // Read from the same meshing pass the triangles came from, so the
    // segments index the vertices that are actually here. Which segment
    // belongs to which edge is Open CASCADE's own answer, taken from the
    // polyline it records for each edge of each face; nothing here joins
    // vertices by where they happen to be.
    let ranges = mesh
        .edge_shapes
        .iter()
        .zip(
            mesh.edge_first_segment
                .iter()
                .zip(mesh.edge_segment_count.iter()),
        )
        .map(|(id, (first, count))| MeshEdgeRange {
            edge: SubShapeHandle::new(shape, SubShapeKind::Edge, *id),
            first_segment: *first,
            segment_count: *count,
        })
        .collect();

    // Which packed positions are which corner, on the same terms: Open
    // CASCADE's own answer, read from each edge's polyline and each edge's
    // topological ends. One corner shared by three faces is one identifier
    // owning three occurrences, not three corners.
    let corners = mesh
        .vertex_shapes
        .iter()
        .zip(
            mesh.vertex_first
                .iter()
                .zip(mesh.vertex_occurrence_count.iter()),
        )
        .map(|(id, (first, count))| MeshVertexRange {
            vertex: SubShapeHandle::new(shape, SubShapeKind::Vertex, *id),
            first_occurrence: *first,
            occurrence_count: *count,
        })
        .collect();

    let mesh = Mesh {
        topological_vertices: Some(MeshVertices {
            occurrences: mesh.vertex_occurrences,
            ranges: corners,
        }),
        positions: mesh.positions,
        normals: mesh.normals,
        indices: mesh.indices,
        faces,
        edges: Some(MeshEdges {
            segments: mesh.edge_segments,
            ranges,
        }),
    };

    // Checked here rather than trusted: a mesh that fails this renders as
    // garbage or takes a driver down, and the cause would be a long way
    // from the symptom.
    mesh.validate()?;
    context.check_cancelled()?;
    Ok(mesh)
}

impl GeometryKernel for OcctKernel {
    fn identity(&self) -> &KernelIdentity {
        &self.identity
    }

    fn tangent_plane(
        &mut self,
        face: SubShapeHandle,
        reference: ferritecad_types::Vec3,
        angle: f64,
        context: &OperationContext,
    ) -> Result<ferritecad_kernel::SketchPlane> {
        use ferritecad_types::{Point3, Transform, Vec3};
        context.check_cancelled()?;
        let raw = self.raw(face.shape())?;
        let [x, y, z, a, b, c, r, slope] = self.session.turn_section(raw, face.index())?;
        let axis = Vec3::new(a, b, c)?.normalized()?;
        let cross = axis.cross(reference)?;
        if cross.length() <= context.tolerance().angular() {
            return Err(CadError::input(
                "the base normal is parallel to the shaft axis – choose a different plane",
            ));
        }
        let radial = Transform::from_rotation(axis, angle)?
            .apply_to_vector(cross.cross(axis)?.normalized()?)?;
        let origin = Point3::new(x + r * radial.x, y + r * radial.y, z + r * radial.z)?;
        let (s, k) = slope.sin_cos();
        let normal = Vec3::new(
            k * radial.x - s * a,
            k * radial.y - s * b,
            k * radial.z - s * c,
        )?;
        ferritecad_kernel::SketchPlane::new(origin, axis.cross(radial)?, normal)
    }

    fn on_exterior(
        &mut self,
        faces: &[SubShapeHandle],
        context: &OperationContext,
    ) -> Result<Option<bool>> {
        let Some(first) = faces.first() else {
            return Ok(None);
        };
        if faces
            .iter()
            .any(|f| f.kind() != SubShapeKind::Face || f.shape() != first.shape())
        {
            return Err(CadError::input("cut faces must belong to one result"));
        }
        let raw = self.raw(first.shape())?;
        let ids = faces.iter().map(|f| f.index()).collect::<Vec<_>>();
        self.session
            .outer_faces(raw, &ids, context.cancel())
            .map(Some)
    }

    fn support_plane(
        &mut self,
        faces: &[SubShapeHandle],
        context: &OperationContext,
    ) -> Result<ferritecad_kernel::FacePlane> {
        context.check_cancelled()?;
        let first = faces
            .first()
            .ok_or_else(|| CadError::input("face selection is empty"))?;
        let shape = first.shape();
        if faces
            .iter()
            .any(|f| f.shape() != shape || f.kind() != SubShapeKind::Face)
        {
            return Err(CadError::input("face selection must belong to one result"));
        }
        let raw = self.raw(shape)?;
        let ids: Vec<_> = faces.iter().map(|f| f.index()).collect();
        let p = self.session.support_plane(raw, &ids, context.tolerance())?;
        ferritecad_kernel::FacePlane::new(
            ferritecad_types::Point3::new(p[0], p[1], p[2])
                .map_err(|e| CadError::kernel_because("face plane point is not finite", e))?,
            ferritecad_types::Vec3::new(p[3], p[4], p[5])
                .map_err(|e| CadError::kernel_because("face plane normal is not finite", e))?,
        )
    }

    fn transfer_step(&mut self, bytes: &[u8]) -> Result<(Vec<u8>, ferritecad_kernel::SessionId)> {
        Ok((self.session.read_step(bytes, true)?, self.session_id))
    }

    fn step_faces(&mut self, shape: ShapeHandle) -> Result<Vec<u32>> {
        let (count, volume, valid, free, null) = self.session.solid_properties(self.raw(shape)?)?;
        if null || count == 0 || free {
            return Err(CadError::input(
                "the part must consist entirely of closed solids",
            ));
        }
        if !valid || !volume.is_finite() || volume <= 0. {
            return Err(CadError::input(
                "the part has an invalid or non-positive solid",
            ));
        }
        let count = self
            .shape_topology(shape)?
            .adjacent_faces
            .keys()
            .filter(|e| e.kind() == SubShapeKind::Face)
            .count();
        let ids = self.session.part_faces(self.raw(shape)?, count)?;
        if ids.contains(&0) || ids.iter().collect::<std::collections::BTreeSet<_>>().len() != count
        {
            return Err(CadError::input(
                "the faces have no unique STEP entity numbers",
            ));
        }
        Ok(ids)
    }

    fn shape_topology(&mut self, shape: ShapeHandle) -> Result<ferritecad_kernel::ShapeTopology> {
        let raw = self.raw(shape)?;
        let words = self.session.naming_data(raw, false)?;
        if !words.len().is_multiple_of(3) {
            return Err(CadError::kernel("invalid topology record length"));
        }
        let mut topology = ferritecad_kernel::ShapeTopology::default();
        for row in words.as_chunks::<3>().0 {
            let entity = SubShapeHandle::new(shape, naming_kind(row[1])?, row[0]);
            let faces = topology.adjacent_faces.entry(entity).or_default();
            if row[2] != u64::MAX {
                faces.insert(self.face(shape, row[2]));
            }
        }
        Ok(topology)
    }

    fn hole(
        &mut self,
        request: &ferritecad_kernel::HoleRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let target = self.raw(request.target)?;
        if !(1..=1000).contains(&request.centres.len()) || request.profile.len() < 3 {
            return Err(CadError::input("invalid hole tool or point count"));
        }
        let plane = &request.plane;
        let mut meridian = plane_of(plane);
        let sign = if request.reversed { 1. } else { -1. };
        let y = plane.y_axis();
        let axis = meridian.normal.map(|v| sign * v);
        meridian.normal = [y.x, y.y, y.z].map(|v| -sign * v);
        let mut segments = Vec::new();
        let (mut start_x, mut start_y) = (0., 0.);
        for (end_x, end_y) in request
            .profile
            .iter()
            .map(|&(_, r, d)| (r, d))
            .chain([(0., 0.)])
        {
            segments.push(ffi::Segment {
                start_x,
                start_y,
                end_x,
                end_y,
                ..ffi::Segment::zeroed()
            });
            (start_x, start_y) = (end_x, end_y);
        }
        context.progress().report(0.);
        let tool = self.session.revolve(
            &meridian,
            &segments,
            ffi::ProfilePartition {
                loops: &[segments.len()],
                regions: &[1],
            },
            (meridian.origin, axis),
            std::f64::consts::TAU,
            context.cancel(),
        )?;
        let cut = HoleTool::read(&mut self.session, tool, request).and_then(|history| {
            let result = self.session.cut_holes(
                target,
                tool,
                request,
                history.entry_face,
                context.cancel(),
            )?;
            Ok((history, result))
        });
        self.session.release(tool);
        let (history, (raw, removed_volume)) = cut?;
        context.progress().report(1.);
        if let Err(error) = context.check_cancelled() {
            self.session.release(raw);
            return Err(error);
        }
        let shape = ShapeHandle::new(self.session_id, raw);
        self.holes.insert(shape, history);
        self.naming_operations.insert(
            shape,
            if request.pattern.is_some() {
                ferritecad_kernel::NamingOperation::Pattern
            } else {
                ferritecad_kernel::NamingOperation::Hole
            },
        );
        Ok(OperationResult {
            shape,
            removed_volume,
        })
    }

    fn naming_history(&mut self, shape: ShapeHandle) -> Result<ferritecad_kernel::NamingHistory> {
        use ferritecad_kernel::{NamingHistory, NamingInput, NamingRelation};
        let raw = self.raw(shape)?;
        let words = self.session.naming_data(raw, true)?;
        if !words.len().is_multiple_of(6) {
            return Err(CadError::kernel("invalid history record length"));
        }
        let operation =
            self.naming_operations.get(&shape).copied().ok_or_else(|| {
                CadError::unsupported("the shape has no live operation provenance")
            })?;
        let mut history = NamingHistory {
            operation: Some(operation),
            ..NamingHistory::default()
        };
        for row in words.as_chunks::<6>().0 {
            if row[2] == 7 {
                if row[0] != 0 || row[3] != 2 || row[5] != 0 {
                    return Err(CadError::kernel("invalid cap boundary history"));
                }
                let face = self.face(shape, row[4]);
                let witnesses = history.cap_boundaries.entry(face).or_default();
                if row[1] != u64::MAX {
                    let curve = self
                        .naming_curves
                        .get(&shape)
                        .and_then(|curves| usize::try_from(row[1]).ok().and_then(|i| curves.get(i)))
                        .ok_or_else(|| CadError::kernel("unknown cap boundary curve"))?;
                    witnesses.insert(curve.label);
                }
                continue;
            }
            if row[2] >> 8 != 0
                && let Some(tool) = self.holes.get(&shape)
            {
                if row[3] != 3 {
                    let slot = (row[2] >> 8) as usize - 1;
                    let point = *tool
                        .points
                        .get(slot % tool.points.len())
                        .ok_or_else(|| CadError::kernel("unknown hole point"))?;
                    let sections = tool
                        .sections
                        .get(&row[1])
                        .ok_or_else(|| CadError::kernel("missing hole section"))?;
                    let output = SubShapeHandle::new(shape, naming_kind(row[5])?, row[4]);
                    for &section in sections {
                        history.relations.insert((
                            match tool.source {
                                Some(source) => NamingInput::HoleInstance {
                                    source,
                                    point,
                                    section,
                                    index: (slot / tool.points.len() + 1) as u16,
                                },
                                None => NamingInput::Hole { point, section },
                            },
                            NamingRelation::Generated,
                            Some(output),
                        ));
                    }
                }
                continue;
            }
            let input = match row[2] {
                14 if row[0] == 0 => NamingInput::Detail(row[1]),
                13 if row[0] == 0 && row[1] < 6 => NamingInput::Thread(
                    ferritecad_kernel::ThreadSection::from_tag(row[1] as u8)
                        .ok_or_else(|| CadError::kernel("unknown thread section"))?,
                ),
                tag @ 8..=12 if row[0] == 0 => {
                    let point = self
                        .bosses
                        .get(&shape)
                        .and_then(|points| usize::try_from(row[1]).ok().and_then(|i| points.get(i)))
                        .ok_or_else(|| CadError::kernel("unknown boss point"))?;
                    let section = ferritecad_kernel::BossSection::from_tag((tag - 8) as u8)
                        .ok_or_else(|| CadError::kernel("unknown boss section"))?;
                    NamingInput::Boss {
                        point: *point,
                        section,
                    }
                }
                packed if (1..=999).contains(&(packed >> 8)) => NamingInput::Instance {
                    source: SubShapeHandle::new(
                        ShapeHandle::new(self.session_id, row[0]),
                        naming_kind(packed & 255)?,
                        row[1],
                    ),
                    index: (packed >> 8) as u16,
                },
                0..=2 => NamingInput::SubShape(SubShapeHandle::new(
                    ShapeHandle::new(self.session_id, row[0]),
                    naming_kind(row[2])?,
                    row[1],
                )),
                3..=5 => {
                    let curve = self
                        .naming_curves
                        .get(&shape)
                        .and_then(|curves| usize::try_from(row[1]).ok().and_then(|i| curves.get(i)))
                        .ok_or_else(|| {
                            CadError::kernel("history names an unknown profile curve")
                        })?;
                    if let Some(planes) = self.section_planes.get(&shape) {
                        NamingInput::Section {
                            plane: planes[row[1] as usize],
                            curve: curve.label,
                            end: (row[2] != 3).then(|| curve.stored_end(row[2] == 5)),
                        }
                    } else if row[2] == 3 {
                        NamingInput::Curve(curve.label)
                    } else {
                        NamingInput::CurveEnd {
                            curve: curve.label,
                            end: curve.stored_end(row[2] == 5),
                        }
                    }
                }
                6 => NamingInput::Cap {
                    end: match row[1] {
                        0 => false,
                        1 => true,
                        _ => return Err(CadError::kernel("unknown operation cap")),
                    },
                },
                _ => return Err(CadError::kernel("unknown naming input kind")),
            };
            let relation = match row[3] {
                0 => NamingRelation::Kept,
                1 => NamingRelation::Modified,
                2 => NamingRelation::Generated,
                3 => NamingRelation::Deleted,
                _ => return Err(CadError::kernel("unknown naming relation")),
            };
            let output = if relation == NamingRelation::Deleted {
                None
            } else {
                Some(SubShapeHandle::new(shape, naming_kind(row[5])?, row[4]))
            };
            history.relations.insert((input, relation, output));
        }
        Ok(history)
    }

    fn pipe(
        &mut self,
        request: &ferritecad_kernel::PipeRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        use ferritecad_kernel::{PlanarPoint, ProfileSegment, SegmentGeometry};
        context.check_cancelled()?;
        let profile = &request.profile;
        if profile.regions().len() != 1 || request.runs.is_empty() {
            return Err(CadError::input(
                "Pipe needs one section and a nonempty path",
            ));
        }
        let mut runs = Vec::new();
        let mut path = Vec::new();
        for r in &request.runs {
            let a = r.start;
            let b = r.end;
            let mut data = [b.x - a.x, b.y - a.y, b.z - a.z, 0., 0., 0., 0., 0., 0., 0.];
            if let Some(turn) = r.bend {
                let c = turn.center;
                let n = turn.axis;
                data[3..].copy_from_slice(&[c.x, c.y, c.z, n.x, n.y, n.z, turn.angle]);
            }
            runs.push(data);
            // Only the directed label and end order enter the naming table.
            let span = SegmentGeometry::line(
                PlanarPoint::new(0., 0.)?,
                PlanarPoint::new(r.length(), 0.)?,
            )?;
            path.push(ProfileSegment::new(r.label, span));
        }
        let result = self.walls(
            1 + profile.inner().len(),
            request.closed,
            ferritecad_kernel::NamingOperation::Sweep,
            context,
            |session, i| {
                let section = contour(profile, i).segments();
                let raw = session.pipe(
                    plane_of(profile.plane()),
                    &wire_segments(&section.iter().collect::<Vec<_>>()),
                    section.len(),
                    &runs,
                    request.closed,
                    context.cancel(),
                )?;
                Ok(Wall {
                    raw,
                    curves: section.iter().chain(&path).cloned().collect(),
                    planes: request
                        .planes
                        .into_iter()
                        .zip([section.len(), path.len()])
                        .flat_map(|(plane, n)| std::iter::repeat_n(plane, n))
                        .collect(),
                })
            },
        )?;
        if let Some(expected) = request.expected_volume {
            let check = self.shape_stats(result.shape).and_then(|(_, volume)| {
                if !volume.is_finite() || (volume - expected).abs() > 1.0e-6 * expected {
                    return Err(CadError::kernel(format!(
                        "Pipe volume {volume} differs from area times centreline length {expected}"
                    )));
                }
                Ok(())
            });
            if let Err(e) = check {
                self.release(result.shape);
                return Err(e);
            }
        }
        Ok(result)
    }

    fn sweep_path(
        &mut self,
        request: &ferritecad_kernel::SweepPathRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let profile = &request.profile;
        if profile.regions().len() != 1 || request.path.is_empty() {
            return Err(CadError::input("Sweep needs 1 region and 1 nonempty path"));
        }
        let planes = [plane_of(profile.plane()), plane_of(&request.path_plane)];
        let path = wire_segments(&request.path.iter().collect::<Vec<_>>());
        self.walls(
            1 + profile.inner().len(),
            request.closed,
            ferritecad_kernel::NamingOperation::Sweep,
            context,
            |session, i| {
                let section = contour(profile, i).segments();
                let lengths = [section.len(), request.path.len()];
                let raw = session.sweep_path(
                    &planes,
                    [&wire_segments(&section.iter().collect::<Vec<_>>()), &path],
                    lengths,
                    request.closed,
                    &request.mitres,
                    context.cancel(),
                )?;
                Ok(Wall {
                    raw,
                    curves: section.iter().chain(&request.path).cloned().collect(),
                    planes: request
                        .planes
                        .into_iter()
                        .zip(lengths)
                        .flat_map(|(plane, n)| std::iter::repeat_n(plane, n))
                        .collect(),
                })
            },
        )
    }

    fn helix(
        &mut self,
        request: &ferritecad_kernel::HelixRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let profile = &request.profile;
        if profile.regions().len() != 1 {
            return Err(CadError::input("a Helix needs one region"));
        }
        if profile
            .segments()
            .any(|s| matches!(s.geometry, SegmentGeometry::Spline(_)))
        {
            return Err(CadError::unsupported("Helix cannot sweep a spline profile"));
        }
        let plane = profile.plane();
        let axis = model_axis(plane, request.axis)?;
        self.walls(
            1 + profile.inner().len(),
            false,
            ferritecad_kernel::NamingOperation::Helix,
            context,
            |session, i| {
                let curves = contour(profile, i).segments();
                let segments: Vec<_> = curves.iter().map(|s| segment_of(&s.geometry)).collect();
                let raw =
                    session.helix(&plane_of(plane), &segments, axis, request, context.cancel())?;
                Ok(Wall {
                    raw,
                    curves: curves.to_vec(),
                    planes: vec![],
                })
            },
        )
    }

    fn loft(
        &mut self,
        request: &ferritecad_kernel::LoftRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let Some((_, first)) = request.profiles.first() else {
            return Err(CadError::input("Loft needs sections"));
        };
        let mut planes = Vec::new();
        for (_, profile) in &request.profiles {
            if profile.regions().len() != 1 || profile.inner().len() != first.inner().len() {
                return Err(CadError::input(
                    "Loft sections need one region each and equal hole counts",
                ));
            }
            planes.push(plane_of(profile.plane()));
            if profile
                .segments()
                .any(|s| matches!(s.geometry, SegmentGeometry::Spline(_)))
            {
                return Err(CadError::unsupported("Loft cannot use a spline section"));
            }
        }
        self.walls(
            1 + first.inner().len(),
            false,
            ferritecad_kernel::NamingOperation::Loft,
            context,
            |session, i| {
                let mut lengths = Vec::new();
                let mut curves = Vec::new();
                let mut roots = Vec::new();
                for (plane, profile) in &request.profiles {
                    let segments = contour(profile, i).segments();
                    lengths.push(segments.len());
                    curves.extend_from_slice(segments);
                    roots.extend(std::iter::repeat_n(*plane, segments.len()));
                }
                let segments: Vec<_> = curves.iter().map(|s| segment_of(&s.geometry)).collect();
                let raw = session.loft(
                    &planes,
                    &segments,
                    &lengths,
                    request.ruled,
                    context.cancel(),
                )?;
                Ok(Wall {
                    raw,
                    curves,
                    planes: roots,
                })
            },
        )
    }

    fn revolve(
        &mut self,
        request: &RevolveRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let profile = request.profile();
        let plane = profile.plane();
        let (axis_origin, axis_direction) = model_axis(plane, request.axis())?;
        // The angle is the request's: exactly one full turn, or a sector
        // through its own radians on the bridge's own entry point.
        let partial = match request.turn() {
            RevolveTurn::Full => None,
            RevolveTurn::Partial(turn) => Some(turn.radians()),
            other => {
                return Err(CadError::unsupported(format!(
                    "revolution angle {other:?} is not implemented"
                )));
            }
        };
        let segments = sweep_segments(profile);
        let loops: Vec<_> = profile.loops().map(|l| l.segments().len()).collect();
        context.progress().report(0.0);
        let raw = self.session.revolve(
            &plane_of(plane),
            &segments,
            ffi::ProfilePartition {
                loops: &loops,
                regions: &profile
                    .regions()
                    .iter()
                    .map(|r| 1 + r.inner.len())
                    .collect::<Vec<_>>(),
            },
            (axis_origin, axis_direction),
            partial.unwrap_or(std::f64::consts::TAU),
            context.cancel(),
        )?;
        context.progress().report(1.0);
        let shape = ShapeHandle::new(self.session_id, raw);
        self.naming_operations
            .insert(shape, ferritecad_kernel::NamingOperation::Revolve);
        self.naming_curves
            .insert(shape, profile.segments().cloned().collect());
        let assembled = (|| -> Result<OperationResult> {
            context.check_cancelled()?;
            Ok(OperationResult {
                shape,
                removed_volume: 0.0,
            })
        })();
        if assembled.is_err() {
            self.release(shape);
        }
        assembled
    }

    fn extrude(
        &mut self,
        request: &ExtrudeRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;

        let profile = request.profile();
        let plane = plane_of(profile.plane());

        // Every loop, boundary first, in one list with the lengths that
        // partition it. The order is the contract: `segment_index` and
        // `joint_index` below, and in the bridge, both count through the loops
        // in exactly this order, and `Profile::segments` yields them the same
        // way. A profile with no holes produces one length and the single list
        // it always produced.
        let loops: Vec<&ProfileLoop> = profile.loops().collect();
        let loop_segment_counts: Vec<usize> =
            loops.iter().map(|entry| entry.segments().len()).collect();
        let segments = sweep_segments(profile);

        let (base_offset, top_offset) = match request.extent() {
            ExtrudeExtent::Blind { distance } => {
                if request.reversed() {
                    (0.0, -distance)
                } else {
                    (0.0, distance)
                }
            }
            ExtrudeExtent::Symmetric { half_distance } => (-half_distance, half_distance),
            other => {
                return Err(CadError::unsupported(format!(
                    "extrusion extent {other:?} is not implemented"
                )));
            }
        };

        // Open CASCADE reports no intermediate progress for a prism — see the
        // note on fc_occt_extrude — so the honest report is "started" and
        // "finished" rather than an invented curve between them.
        context.progress().report(0.0);
        let raw = self.session.extrude(
            &plane,
            &segments,
            ffi::ProfilePartition {
                loops: &loop_segment_counts,
                regions: &profile
                    .regions()
                    .iter()
                    .map(|r| 1 + r.inner.len())
                    .collect::<Vec<_>>(),
            },
            base_offset,
            top_offset,
            request.is_boolean_tool(),
            context.cancel(),
        )?;
        context.progress().report(1.0);

        let shape = ShapeHandle::new(self.session_id, raw);
        self.naming_operations
            .insert(shape, ferritecad_kernel::NamingOperation::Extrude);
        self.naming_curves
            .insert(shape, profile.segments().cloned().collect());
        let assembled = (|| -> Result<OperationResult> {
            context.check_cancelled()?;
            Ok(OperationResult {
                shape,
                removed_volume: 0.0,
            })
        })();

        if assembled.is_err() {
            self.release(shape);
        }
        assembled
    }

    fn write_step(&mut self, model: &ferritecad_kernel::StepModel<'_>) -> Result<Vec<u8>> {
        let products = model
            .products
            .iter()
            .map(|p| p.shape.map(|s| self.raw(s)).transpose())
            .collect::<Result<Vec<_>>>()?;
        self.session.write_step(&products, model)
    }

    fn measure_between(
        &mut self,
        elements: [ferritecad_kernel::LocatedElement; 2],
        context: &OperationContext,
    ) -> Result<ferritecad_kernel::Between> {
        context.check_cancelled()?;
        for e in elements {
            if e.part.is_some_and(|part| part.shape() != e.shape) {
                return Err(CadError::input(
                    "the measured part belongs to a different shape",
                ));
            }
        }
        let pair = [
            (self.raw(elements[0].shape)?, elements[0]),
            (self.raw(elements[1].shape)?, elements[1]),
        ];
        self.session.between(pair, context.cancel())
    }

    fn measure(
        &mut self,
        shape: ShapeHandle,
        entity: Option<SubShapeHandle>,
    ) -> Result<ferritecad_kernel::Measurement> {
        use ferritecad_kernel::Measurement;
        let raw = self.raw(shape)?;
        if let Some(part) = entity {
            if part.shape() != shape {
                return Err(CadError::input(
                    "the measured entity belongs to a different shape",
                ));
            }
            if part.kind() == SubShapeKind::Vertex {
                let p = self.vertex_point(part)?;
                return Ok(Measurement::Vertex {
                    point: [p.x, p.y, p.z],
                });
            }
        }
        let props = self.session.properties(raw, entity)?;
        let radius = (props.radius > 0.).then_some(props.radius);
        Ok(match entity {
            None if props.solids == 0 => return Err(CadError::input("the body contains no solid")),
            None => Measurement::Body {
                dimensions: props.dimensions,
                volume: props.volume,
                area: props.area,
                solids: props.solids,
                cavities: props.cavities,
                centre: props.centre,
                moments: props.moments,
                cavity_volume: props.cavity_volume,
            },
            Some(part) if part.kind() == SubShapeKind::Face => Measurement::Face {
                surface: props.surface()?,
                area: props.area,
                radius,
            },
            Some(_) => Measurement::Edge {
                length: props.length,
                radius,
            },
        })
    }

    fn edge_polyline(
        &mut self,
        edge: SubShapeHandle,
        deflection_mm: f64,
    ) -> Result<Vec<ferritecad_types::Point3>> {
        if edge.kind() != SubShapeKind::Edge {
            return Err(CadError::input("select a contour edge"));
        }
        let shape = self.raw(edge.shape())?;
        self.session
            .edge_polyline(shape, edge.index(), deflection_mm)?
            .into_iter()
            .map(|[x, y, z]| ferritecad_types::Point3::new(x, y, z))
            .collect()
    }

    fn analytic_edge(&mut self, edge: SubShapeHandle) -> Result<ferritecad_kernel::AnalyticEdge> {
        if edge.kind() != SubShapeKind::Edge {
            return Err(CadError::input("select an edge to project"));
        }
        let raw = self.raw(edge.shape())?;
        let (ends, [x, y, z, i, j, k, radius, sweep, minor, u, v, w]) =
            self.session.analytic_edge(raw, edge.index())?;
        let circle = if radius == 0. || minor > 0. {
            None
        } else {
            Some(ferritecad_kernel::CircularSpan {
                center: ferritecad_types::Point3::new(x, y, z)?,
                normal: ferritecad_types::Vec3::new(i, j, k)?,
                radius,
                sweep,
            })
        };
        Ok(ferritecad_kernel::AnalyticEdge {
            ends: ends.map(|v| SubShapeHandle::new(edge.shape(), SubShapeKind::Vertex, v)),
            circle,
            ellipse: if minor > 0. {
                Some(ferritecad_kernel::EllipticalSpan {
                    center: ferritecad_types::Point3::new(x, y, z)?,
                    normal: ferritecad_types::Vec3::new(i, j, k)?,
                    major_axis: ferritecad_types::Vec3::new(u, v, w)?,
                    major: radius,
                    minor,
                    sweep,
                })
            } else {
                None
            },
        })
    }

    fn vertex_point(&mut self, vertex: SubShapeHandle) -> Result<ferritecad_types::Point3> {
        if vertex.kind() != SubShapeKind::Vertex {
            return Err(CadError::input("a vertex point requires a vertex"));
        }
        let raw = self.raw(vertex.shape())?;
        let p = self.session.vertex_point(raw, vertex.index())?;
        ferritecad_types::Point3::new(p[0], p[1], p[2])
            .map_err(|error| CadError::kernel_because("vertex point is not finite", error))
    }

    fn extrude_to_face(
        &mut self,
        profile: &ferritecad_kernel::Profile,
        reversed: bool,
        faces: &[SubShapeHandle],
        offset_mm: f64,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let first = faces
            .first()
            .ok_or_else(|| CadError::input("face selection is empty"))?;
        let shape = first.shape();
        if !offset_mm.is_finite()
            || faces
                .iter()
                .any(|f| f.shape() != shape || f.kind() != SubShapeKind::Face)
        {
            return Err(CadError::input(
                "end faces must belong to one result with a finite offset",
            ));
        }
        let raw = self.raw(shape)?;
        let ids: Vec<_> = faces.iter().map(|f| f.index()).collect();
        self.limited_sweep(
            profile,
            reversed,
            raw,
            ffi::EndLimit::Face(&ids, offset_mm),
            context,
        )
    }

    fn extrude_to_next(
        &mut self,
        profile: &ferritecad_kernel::Profile,
        reversed: bool,
        target: ShapeHandle,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        self.limited_sweep(
            profile,
            reversed,
            self.raw(target)?,
            ffi::EndLimit::Next,
            context,
        )
    }

    fn solid_count(&mut self, shape: ShapeHandle) -> Result<usize> {
        self.session.solid_count(self.raw(shape)?)
    }

    fn validate_solid_structure(&mut self, shape: ShapeHandle) -> Result<()> {
        self.session.validate_solid_structure(self.raw(shape)?)
    }

    fn validate_solids(&mut self, shape: ShapeHandle) -> Result<()> {
        let raw = self.raw(shape)?;
        let (count, volume, valid, free, null) = self.session.solid_properties(raw)?;
        use ferritecad_kernel::NamingOperation;
        let operation = match self.naming_operations.get(&shape) {
            Some(NamingOperation::Extrude) => "extrusion",
            Some(NamingOperation::Revolve) => "revolution",
            Some(NamingOperation::Cut) => "cut",
            Some(NamingOperation::Fillet) => "fillet",
            Some(NamingOperation::Chamfer) => "chamfer",
            Some(NamingOperation::Fuse) => "add",
            Some(NamingOperation::Common) => "intersect",
            Some(NamingOperation::Split) => "split",
            Some(NamingOperation::Move) => "move",
            Some(NamingOperation::KeepSolids) => "KeepSolids",
            Some(NamingOperation::Rib) => "Rib",
            Some(NamingOperation::Boss) => "Boss",
            Some(NamingOperation::Hole) => "hole",
            Some(NamingOperation::Pattern) => "pattern",
            Some(NamingOperation::Shell) => "Shell",
            Some(NamingOperation::Loft) => "Loft",
            Some(NamingOperation::Sweep) => "Sweep",
            Some(NamingOperation::Helix) => "Helix",
            Some(NamingOperation::DeleteFaces) => "Delete faces",
            Some(NamingOperation::Lip) => "Lip",
            Some(NamingOperation::Hook) => "Hook",
            Some(NamingOperation::Fingers) => "Fingers",
            Some(NamingOperation::Groove) => "Groove",
            Some(NamingOperation::Catch) => "Catch",
            Some(NamingOperation::Sockets) => "Sockets",
            Some(NamingOperation::Grid) => "Grid",
            Some(NamingOperation::Thread) => "Thread",
            Some(NamingOperation::MoveFaces) => "Move faces",
            Some(NamingOperation::Draft) => "Draft",
            None => "restored operation",
        };
        checked_solids(operation, count, volume, valid, free, null)
    }

    fn keep_solids(
        &mut self,
        target: ShapeHandle,
        witnesses: &[ferritecad_kernel::SolidWitness],
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let raw = self.raw(target)?;
        let families = witnesses
            .iter()
            .map(|w| {
                w.faces
                    .iter()
                    .map(|face| {
                        if face.shape() != target || face.kind() != SubShapeKind::Face {
                            return Err(CadError::input(
                                "solid witness must name a face of its predecessor",
                            ));
                        }
                        Ok(face.index())
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .collect::<Result<Vec<_>>>()?;
        let (raw, counts) = self.session.keep_solids(raw, &families)?;
        check_witness_owners(witnesses, &counts)?;
        let shape = ShapeHandle::new(self.session_id, raw);
        self.naming_operations
            .insert(shape, ferritecad_kernel::NamingOperation::KeepSolids);
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        Ok(OperationResult {
            shape,
            removed_volume: 0.,
        })
    }

    fn drawing_section(
        &mut self,
        part: &ferritecad_kernel::DrawingPart,
        axis: usize,
        offset: f64,
        context: &OperationContext,
    ) -> Result<ferritecad_kernel::DrawingSection> {
        context.check_cancelled()?;
        let source = crate::ffi::DrawingPart {
            shape: self.raw(part.shape)?,
            rows: *part.placement.rows(),
        };
        self.session
            .section(&source, axis, offset, context.cancel())
    }

    fn drawing(
        &mut self,
        shapes: &[ferritecad_kernel::DrawingPart],
        views: &[ferritecad_kernel::DrawingView],
        scale: f64,
        context: &OperationContext,
    ) -> Result<ferritecad_kernel::DrawingLines> {
        self.project_drawing(shapes, views, scale, false, &[], context)
    }

    fn drawing_with_grids(
        &mut self,
        shapes: &[ferritecad_kernel::DrawingPart],
        views: &[ferritecad_kernel::DrawingView],
        scale: f64,
        sheet: bool,
        walls: &[SubShapeHandle],
        context: &OperationContext,
    ) -> Result<ferritecad_kernel::DrawingLines> {
        self.project_drawing(shapes, views, scale, sheet, walls, context)
    }

    fn sheet_drawing(
        &mut self,
        shapes: &[ferritecad_kernel::DrawingPart],
        views: &[ferritecad_kernel::DrawingView],
        scale: f64,
        context: &OperationContext,
    ) -> Result<ferritecad_kernel::DrawingLines> {
        self.project_drawing(shapes, views, scale, true, &[], context)
    }

    fn measurement_bounds(
        &mut self,
        part: ferritecad_kernel::DrawingPart,
    ) -> Result<[[f64; 3]; 2]> {
        self.session.body_bounds(
            &ffi::DrawingPart {
                shape: self.raw(part.shape)?,
                rows: *part.placement.rows(),
            },
            false,
        )
    }

    fn view_diagonal(&mut self, shape: ShapeHandle) -> Option<f64> {
        let [low, high] = self
            .session
            .body_bounds(
                &ffi::DrawingPart {
                    shape: self.raw(shape).ok()?,
                    rows: *Transform::IDENTITY.rows(),
                },
                true,
            )
            .ok()?;
        Some(
            (0..3)
                .map(|i| (high[i] - low[i]).powi(2))
                .sum::<f64>()
                .sqrt(),
        )
    }

    fn projected_bounds(
        &mut self,
        shape: ShapeHandle,
        direction: ferritecad_types::Vec3,
    ) -> Result<[f64; 2]> {
        self.session
            .projected_bounds(self.raw(shape)?, [direction.x, direction.y, direction.z])
    }

    fn pattern_axis(
        &mut self,
        edge: SubShapeHandle,
        rotation: bool,
    ) -> Result<(ferritecad_types::Point3, ferritecad_types::Vec3)> {
        if edge.kind() != SubShapeKind::Edge {
            return Err(CadError::input("a pattern reference must name an edge"));
        }
        let [x, y, z, a, b, c] =
            self.session
                .pattern_axis(self.raw(edge.shape())?, edge.index(), rotation)?;
        Ok((
            ferritecad_types::Point3::new(x, y, z)?,
            ferritecad_types::Vec3::new(a, b, c)?,
        ))
    }
    fn boolean(
        &mut self,
        request: &BooleanRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        self.combine(request, None, None, context)
    }
    fn combine_bodies(
        &mut self,
        kind: ferritecad_kernel::BooleanKind,
        target: ShapeHandle,
        tools: &[ShapeHandle],
        context: &OperationContext,
    ) -> Result<OperationResult> {
        let first = *tools
            .first()
            .ok_or_else(|| CadError::input("Combine requires a tool"))?;
        self.combine(
            &BooleanRequest::new(kind, target, first)?,
            None,
            Some(tools),
            context,
        )
    }
    fn pattern(
        &mut self,
        request: &BooleanRequest,
        layout: ferritecad_kernel::PatternLayout,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        self.combine(request, Some(layout), None, context)
    }

    fn delete_faces(
        &mut self,
        target: ShapeHandle,
        faces: &[SubShapeHandle],
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        if faces.is_empty()
            || faces
                .iter()
                .any(|f| f.kind() != SubShapeKind::Face || f.shape() != target)
        {
            return Err(CadError::input("select faces of the same result"));
        }
        let target = self.raw(target)?;
        let ids: Vec<_> = faces.iter().map(|f| f.index()).collect();
        context.progress().report(0.0);
        let (raw, removed_volume) = self.session.delete_faces(target, &ids, context.cancel())?;
        let shape = ShapeHandle::new(self.session_id, raw);
        context.progress().report(1.0);
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        self.naming_operations
            .insert(shape, ferritecad_kernel::NamingOperation::DeleteFaces);
        Ok(OperationResult {
            shape,
            removed_volume,
        })
    }

    fn lip(
        &mut self,
        request: &ferritecad_kernel::LipRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        use ferritecad_kernel::NamingOperation;
        context.check_cancelled()?;
        if request.rim.kind() != SubShapeKind::Face
            || request
                .lid
                .is_some_and(|f| f.kind() != SubShapeKind::Face || f.shape() == request.rim.shape())
        {
            return Err(CadError::input("Choose rim faces on two different solids."));
        }
        let rim = self.raw(request.rim.shape())?;
        let target = self.raw(request.lid.unwrap_or(request.rim).shape())?;
        context.progress().report(0.);
        let (raw, removed_volume) = self.session.lip(rim, target, request, context.cancel())?;
        let shape = ShapeHandle::new(self.session_id, raw);
        context.progress().report(1.);
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        self.naming_operations.insert(
            shape,
            if request.lid.is_some() {
                NamingOperation::Groove
            } else {
                NamingOperation::Lip
            },
        );
        Ok(OperationResult {
            shape,
            removed_volume,
        })
    }

    fn snap(
        &mut self,
        request: &ferritecad_kernel::SnapRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        use ferritecad_kernel::NamingOperation;
        context.check_cancelled()?;
        if request.base.kind() != SubShapeKind::Face
            || request.wall.is_some_and(|f| {
                f.kind() != SubShapeKind::Face || f.shape() == request.base.shape()
            })
        {
            return Err(CadError::input(
                "Choose mounting faces on two different solids.",
            ));
        }
        let base = self.raw(request.base.shape())?;
        let target = self.raw(request.wall.unwrap_or(request.base).shape())?;
        context.progress().report(0.);
        let (raw, removed_volume) = self.session.snap(base, target, request, context.cancel())?;
        let shape = ShapeHandle::new(self.session_id, raw);
        context.progress().report(1.);
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        self.naming_operations.insert(
            shape,
            if request.wall.is_some() {
                NamingOperation::Catch
            } else {
                NamingOperation::Hook
            },
        );
        Ok(OperationResult {
            shape,
            removed_volume,
        })
    }

    fn joint(
        &mut self,
        request: &ferritecad_kernel::JointRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        use ferritecad_kernel::NamingOperation;
        context.check_cancelled()?;
        if request.base.kind() != SubShapeKind::Face
            || request.wall.is_some_and(|f| {
                f.kind() != SubShapeKind::Face || f.shape() == request.base.shape()
            })
        {
            return Err(CadError::input("Choose end faces on two different plates."));
        }
        let base = self.raw(request.base.shape())?;
        let target = self.raw(request.wall.unwrap_or(request.base).shape())?;
        context.progress().report(0.);
        let (raw, removed_volume) = self
            .session
            .joint(base, target, request, context.cancel())?;
        let shape = ShapeHandle::new(self.session_id, raw);
        context.progress().report(1.);
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        self.naming_operations.insert(
            shape,
            if request.wall.is_some() {
                NamingOperation::Sockets
            } else {
                NamingOperation::Fingers
            },
        );
        Ok(OperationResult {
            shape,
            removed_volume,
        })
    }

    fn grid(
        &mut self,
        request: &ferritecad_kernel::GridRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        use ferritecad_kernel::NamingOperation;
        context.check_cancelled()?;
        if request.face.kind() != SubShapeKind::Face || request.depth.is_some_and(|d| d <= 0.) {
            return Err(CadError::input("Choose a face and a positive grid depth."));
        }
        let stock = self.raw(request.face.shape())?;
        context.progress().report(0.);
        let (raw, removed_volume) = self.session.grid(stock, request, context.cancel())?;
        let shape = ShapeHandle::new(self.session_id, raw);
        context.progress().report(1.);
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        self.naming_operations.insert(shape, NamingOperation::Grid);
        Ok(OperationResult {
            shape,
            removed_volume,
        })
    }

    fn thread_cylinder(
        &mut self,
        face: SubShapeHandle,
    ) -> Result<ferritecad_kernel::ThreadCylinder> {
        if face.kind() != SubShapeKind::Face {
            return Err(CadError::input("Select a cylindrical face."));
        }
        self.session
            .thread_cylinder(self.raw(face.shape())?, face.index())
    }
    fn thread(
        &mut self,
        request: &ferritecad_kernel::ThreadRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let target = self.raw(request.face.shape())?;
        context.progress().report(0.);
        let (raw, removed_volume) = self.session.thread(target, request, context.cancel())?;
        let shape = ShapeHandle::new(self.session_id, raw);
        context.progress().report(1.);
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        self.naming_operations
            .insert(shape, ferritecad_kernel::NamingOperation::Thread);
        Ok(OperationResult {
            shape,
            removed_volume,
        })
    }

    fn move_faces(
        &mut self,
        request: &ferritecad_kernel::MoveFacesRequest<'_>,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let target = self.raw(request.target)?;
        context.progress().report(0.0);
        let (raw, removed_volume) = self.session.move_faces(target, request, context.cancel())?;
        let shape = ShapeHandle::new(self.session_id, raw);
        context.progress().report(1.0);
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        self.naming_operations
            .insert(shape, ferritecad_kernel::NamingOperation::MoveFaces);
        Ok(OperationResult {
            shape,
            removed_volume,
        })
    }

    fn draft_faces(
        &mut self,
        request: &ferritecad_kernel::DraftRequest<'_>,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let target = self.raw(request.target)?;
        context.progress().report(0.0);
        let (raw, removed_volume) =
            self.session
                .draft(target, request, &plane_of(&request.plane), context.cancel())?;
        let shape = ShapeHandle::new(self.session_id, raw);
        context.progress().report(1.0);
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        self.naming_operations
            .insert(shape, ferritecad_kernel::NamingOperation::Draft);
        Ok(OperationResult {
            shape,
            removed_volume,
        })
    }

    fn shell_faces(
        &mut self,
        request: &ShellRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let target = self.raw(request.target())?;
        let faces: Vec<_> = request.faces().iter().map(|face| face.index()).collect();
        context.progress().report(0.0);
        let (raw, removed_volume) = self.session.shell(
            target,
            request.thickness_mm(),
            request.outward(),
            &faces,
            context.cancel(),
        )?;
        let shape = ShapeHandle::new(self.session_id, raw);
        context.progress().report(1.0);
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        self.naming_operations
            .insert(shape, ferritecad_kernel::NamingOperation::Shell);
        Ok(OperationResult {
            shape,
            removed_volume,
        })
    }

    fn fillet_edges(
        &mut self,
        request: &FilletRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let target = self.raw(request.target())?;
        for edge in request.edges() {
            self.check_edge_operation_names(request.target(), target, *edge, "fillet", "rounds")?;
        }
        let edges: Vec<_> = request.edges().iter().map(|edge| edge.index()).collect();

        context.progress().report(0.0);
        let variable = request
            .variable()
            .map(|(start, end_radius)| ffi::VariableFillet {
                start: start.index(),
                end_radius,
                linear_tolerance: context.tolerance().linear(),
            });
        let (raw, removed_volume) = self.session.fillet_edges(
            target,
            &edges,
            request.radius_mm(),
            variable,
            context.cancel(),
        )?;
        context.progress().report(1.0);

        let shape = ShapeHandle::new(self.session_id, raw);
        self.naming_operations
            .insert(shape, ferritecad_kernel::NamingOperation::Fillet);
        let assembled = (|| -> Result<OperationResult> {
            context.check_cancelled()?;
            Ok(OperationResult {
                shape,
                removed_volume,
            })
        })();

        match assembled {
            Ok(result) => Ok(result),
            Err(error) => {
                self.release(shape);
                Err(error)
            }
        }
    }

    fn chamfer_edges(
        &mut self,
        request: &ChamferRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let target = self.raw(request.target())?;
        for edge in request.edges() {
            self.check_edge_operation_names(request.target(), target, *edge, "chamfer", "cuts")?;
        }
        let edges: Vec<_> = request.edges().iter().map(|edge| edge.index()).collect();

        context.progress().report(0.0);
        let (raw, removed_volume) =
            self.session
                .chamfer_edges(target, &edges, request.distance_mm(), context.cancel())?;
        context.progress().report(1.0);

        let shape = ShapeHandle::new(self.session_id, raw);
        self.naming_operations
            .insert(shape, ferritecad_kernel::NamingOperation::Chamfer);
        let assembled = (|| -> Result<OperationResult> {
            context.check_cancelled()?;
            Ok(OperationResult {
                shape,
                removed_volume,
            })
        })();

        match assembled {
            Ok(result) => Ok(result),
            Err(error) => {
                self.release(shape);
                Err(error)
            }
        }
    }

    fn rib(
        &mut self,
        request: &ferritecad_kernel::RibRequest,
        keep_tool: bool,
        context: &OperationContext,
    ) -> Result<ferritecad_kernel::ReinforcementResult> {
        context.check_cancelled()?;
        let target = self.raw(request.target)?;
        let plane = plane_of(&request.plane);
        let segments = request
            .lines
            .iter()
            .map(|s| segment_of(&s.geometry))
            .collect::<Vec<_>>();
        let (raw, tool) = self.session.rib(
            target,
            &plane,
            &segments,
            request,
            keep_tool,
            context.cancel(),
        )?;
        let result =
            self.reinforcement_result(raw, tool, ferritecad_kernel::NamingOperation::Rib, context)?;
        for handle in std::iter::once(result.shape).chain(result.tool) {
            self.naming_curves.insert(handle, request.lines.clone());
        }
        Ok(result)
    }

    fn boss(
        &mut self,
        request: &ferritecad_kernel::BossRequest,
        keep_tool: bool,
        context: &OperationContext,
    ) -> Result<ferritecad_kernel::ReinforcementResult> {
        context.check_cancelled()?;
        let target = self.raw(request.target)?;
        let plane = plane_of(&request.plane);
        let (raw, tool) =
            self.session
                .boss(target, &plane, request, keep_tool, context.cancel())?;
        let result = self.reinforcement_result(
            raw,
            tool,
            ferritecad_kernel::NamingOperation::Boss,
            context,
        )?;
        for handle in std::iter::once(result.shape).chain(result.tool) {
            self.bosses
                .insert(handle, request.centres.iter().map(|p| p.0).collect());
        }
        Ok(result)
    }

    fn split(
        &mut self,
        target: ShapeHandle,
        plane: &SketchPlane,
        side: ferritecad_kernel::SplitSide,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        use ferritecad_kernel::SplitSide;
        context.check_cancelled()?;
        let raw = self.raw(target)?;
        let p = plane.origin();
        let n = plane.normal();
        let side = match side {
            SplitSide::Both => 0,
            SplitSide::Positive => 1,
            SplitSide::Negative => -1,
        };
        let raw = self.session.split(
            raw,
            [p.x, p.y, p.z],
            [n.x, n.y, n.z],
            side,
            context.cancel(),
        )?;
        let shape = ShapeHandle::new(self.session_id, raw);
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        self.naming_operations
            .insert(shape, ferritecad_kernel::NamingOperation::Split);
        context.progress().report(1.);
        Ok(OperationResult {
            shape,
            removed_volume: 0.,
        })
    }

    fn scale(
        &mut self,
        shape: ShapeHandle,
        transform: &Transform,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let target = self.raw(shape)?;
        let raw = self.session.scale(target, transform.rows())?;
        let shape = ShapeHandle::new(self.session_id, raw);
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        self.naming_operations
            .insert(shape, ferritecad_kernel::NamingOperation::Move);
        context.progress().report(1.);
        Ok(OperationResult {
            shape,
            removed_volume: 0.,
        })
    }

    fn transform(
        &mut self,
        shape: ShapeHandle,
        transform: &Transform,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let target = self.raw(shape)?;
        // SetValues orthogonalises its input. Refuse scale, reflection or shear
        // instead of silently returning a different transformation.
        use ferritecad_types::Vec3;
        let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(|v| transform.apply_to_vector(v));
        let (x, y, z) = (x?, y?, z?);
        if [
            x.dot(x) - 1.,
            y.dot(y) - 1.,
            z.dot(z) - 1.,
            x.dot(y),
            x.dot(z),
            y.dot(z),
            x.cross(y)?.dot(z) - 1.,
        ]
        .into_iter()
        .any(|v| !v.is_finite() || v.abs() > 1e-12)
        {
            return Err(CadError::input(
                "Body motion needs a rigid, right-handed frame",
            ));
        }
        let raw = self.session.transform(target, transform.rows())?;
        let shape = ShapeHandle::new(self.session_id, raw);
        if let Err(error) = context.check_cancelled() {
            self.release(shape);
            return Err(error);
        }
        self.naming_operations
            .insert(shape, ferritecad_kernel::NamingOperation::Move);
        context.progress().report(1.);
        Ok(OperationResult {
            shape,
            removed_volume: 0.,
        })
    }

    fn tessellate(
        &mut self,
        shape: ShapeHandle,
        params: &TessellationParams,
        context: &OperationContext,
    ) -> Result<Mesh> {
        context.check_cancelled()?;
        let raw = self.raw(shape)?;

        let mesh = self.session.mesh(raw, *params, false, context.cancel())?;
        packed_mesh(shape, mesh, context)
    }

    fn tessellate_for_view(
        &mut self,
        shape: ShapeHandle,
        params: &TessellationParams,
        context: &OperationContext,
    ) -> Result<Mesh> {
        context.check_cancelled()?;
        let raw = self.raw(shape)?;

        let mesh = self.session.mesh(raw, *params, true, context.cancel())?;
        packed_mesh(shape, mesh, context)
    }

    fn encode_shape_with(
        &mut self,
        shape: ShapeHandle,
        sub_shapes: &[SubShapeHandle],
    ) -> Result<(BrepBlob, Vec<ArchiveSlot>)> {
        let raw = self.raw(shape)?;

        let mut ids = Vec::with_capacity(sub_shapes.len());
        for sub in sub_shapes {
            if sub.shape() != shape {
                return Err(CadError::kernel(format!(
                    "{sub} does not belong to the shape being archived"
                )));
            }
            // Every kind the contract has a word for. `SubShapeKind` is
            // non-exhaustive, so a kind added later is refused here rather
            // than sent to a bridge whose archive has no way to report it
            // back.
            if !matches!(
                sub.kind(),
                SubShapeKind::Face | SubShapeKind::Edge | SubShapeKind::Vertex
            ) {
                return Err(CadError::kernel(format!(
                    "{sub} is a {}, and this slice archives faces, edges and vertices",
                    sub.kind()
                )));
            }
            ids.push(sub.index());
        }

        let (payload, slots) = self.session.encode_shape_named(raw, &ids)?;
        Ok((
            self.frame(NAMED_BLOB_MAGIC, payload)?,
            slots.into_iter().map(ArchiveSlot::new).collect(),
        ))
    }

    fn decode_shape_with(
        &mut self,
        blob: &BrepBlob,
        slots: &[ArchiveSlot],
    ) -> Result<(ShapeHandle, Vec<SubShapeHandle>)> {
        let payload = self.unframe(NAMED_BLOB_MAGIC, blob)?;

        let raw_slots: Vec<u32> = slots.iter().map(|s| s.index()).collect();
        let (raw_shape, raw_subs) = self.session.decode_shape_named(payload, &raw_slots)?;

        let shape = ShapeHandle::new(self.session_id, raw_shape);
        // The kind each sub-shape actually came back as, read off the restored
        // shape by the bridge and carried here unchanged. Not inferred from
        // the slot's position, and not from what the entries beside it were:
        // an archive mixes faces, edges and vertices, and either inference
        // would hand a name geometry of the wrong sort.
        Ok((
            shape,
            raw_subs
                .into_iter()
                .map(|(id, kind)| {
                    let kind = match kind {
                        ffi::RawSubShapeKind::Face => SubShapeKind::Face,
                        ffi::RawSubShapeKind::Edge => SubShapeKind::Edge,
                        ffi::RawSubShapeKind::Vertex => SubShapeKind::Vertex,
                    };
                    SubShapeHandle::new(shape, kind, id)
                })
                .collect(),
        ))
    }

    fn encode_shape(&mut self, shape: ShapeHandle) -> Result<BrepBlob> {
        let raw = self.raw(shape)?;
        let payload = self.session.encode_shape(raw)?;
        self.frame(BLOB_MAGIC, payload)
    }

    fn decode_shape(&mut self, blob: &BrepBlob) -> Result<ShapeHandle> {
        let payload = self.unframe(BLOB_MAGIC, blob)?;
        let raw = self.session.decode_shape(payload)?;
        Ok(ShapeHandle::new(self.session_id, raw))
    }

    fn release(&mut self, shape: ShapeHandle) {
        self.bosses.remove(&shape);
        self.holes.remove(&shape);
        self.section_planes.remove(&shape);
        self.naming_curves.remove(&shape);
        self.naming_operations.remove(&shape);
        // A handle from another session names nothing here, and releasing what
        // one does not hold is defined to be harmless.
        if shape.session() == self.session_id {
            self.session.release(shape.index());
        }
    }
}

fn model_axis(plane: &SketchPlane, axis: RevolveAxis) -> Result<([f64; 3], [f64; 3])> {
    // The axis is the request's, stated in the plane's own terms and
    // placed in model space here, where the plane is.
    Ok(match axis {
        RevolveAxis::PlaneX => {
            let o = plane.origin();
            let d = plane.x_axis();
            ([o.x, o.y, o.z], [d.x, d.y, d.z])
        }
        RevolveAxis::Line { start, end } => {
            let o = plane.origin();
            let x = plane.x_axis();
            let y = plane.y_axis();
            let dx = end.x - start.x;
            let dy = end.y - start.y;
            if dx.hypot(dy) == 0. {
                return Err(CadError::input("revolution axis Line has no length"));
            }
            (
                [
                    o.x + x.x * start.x + y.x * start.y,
                    o.y + x.y * start.x + y.y * start.y,
                    o.z + x.z * start.x + y.z * start.y,
                ],
                [
                    x.x * dx + y.x * dy,
                    x.y * dx + y.y * dy,
                    x.z * dx + y.z * dy,
                ],
            )
        }
        RevolveAxis::PlaneY => {
            let origin = plane.origin();
            let y = plane.y_axis();
            ([origin.x, origin.y, origin.z], [y.x, y.y, y.z])
        }
        other => {
            return Err(CadError::unsupported(format!(
                "revolution axis {other:?} is not implemented"
            )));
        }
    })
}

fn plane_of(plane: &SketchPlane) -> ffi::Plane {
    let origin = plane.origin();
    let x_axis = plane.x_axis();
    let normal = plane.normal();
    ffi::Plane {
        origin: [origin.x, origin.y, origin.z],
        x_axis: [x_axis.x, x_axis.y, x_axis.z],
        normal: [normal.x, normal.y, normal.z],
    }
}

fn contour(profile: &ferritecad_kernel::Profile, index: usize) -> &ProfileLoop {
    if index == 0 {
        profile.outer()
    } else {
        &profile.inner()[index - 1]
    }
}

// The leading records keep their logical indices for naming. Each
// spline adds a run of poles after the last logical edge.
fn sweep_segments(profile: &ferritecad_kernel::Profile) -> Vec<ffi::Segment> {
    let curves: Vec<_> = profile.segments().collect();
    wire_segments(&curves)
}

fn wire_segments(curves: &[&ferritecad_kernel::ProfileSegment]) -> Vec<ffi::Segment> {
    let mut segments: Vec<_> = curves
        .iter()
        .map(|s| {
            let mut raw = segment_of(&s.geometry);
            if raw.kind == ffi::ELLIPSE && s.stored_end(false) {
                raw.end_angle = raw.start_angle - std::f64::consts::TAU;
            }
            raw
        })
        .collect();
    for s in curves {
        if let SegmentGeometry::Spline(curve) = &s.geometry {
            for (i, p) in curve.poles.iter().enumerate() {
                segments.push(ffi::Segment {
                    kind: if i + 1 == curve.poles.len() {
                        ffi::SPLINE_LAST
                    } else {
                        ffi::SPLINE_POLE
                    },
                    start_x: p.x,
                    start_y: p.y,
                    end_x: curve.knots.get(i).copied().unwrap_or_default(),
                    ..ffi::Segment::zeroed()
                });
            }
        }
    }
    segments
}

fn segment_of(geometry: &SegmentGeometry) -> ffi::Segment {
    let mut segment = ffi::Segment::zeroed();
    match geometry {
        SegmentGeometry::Line { start, end } => {
            segment.kind = ffi::SEGMENT_LINE;
            segment.start_x = start.x;
            segment.start_y = start.y;
            segment.end_x = end.x;
            segment.end_y = end.y;
        }
        SegmentGeometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            segment.kind = ffi::SEGMENT_ARC;
            segment.center_x = center.x;
            segment.center_y = center.y;
            segment.radius = *radius;
            segment.start_angle = *start_angle;
            segment.end_angle = *end_angle;
        }
        SegmentGeometry::Ellipse(e) => {
            segment.kind = if e.trim.is_none() {
                ffi::ELLIPSE
            } else {
                ffi::ELLIPTICAL_ARC
            };
            segment.center_x = e.center.x;
            segment.center_y = e.center.y;
            let turn = if e.a < e.b {
                std::f64::consts::FRAC_PI_2
            } else {
                0.
            };
            segment.radius = e.a.max(e.b);
            segment.start_x = e.a.min(e.b);
            segment.start_y = e.angle + turn;
            let [a, b] = e.span();
            segment.start_angle = a - turn;
            segment.end_angle = b - turn;
        }
        SegmentGeometry::Circle { center, radius } => {
            segment.kind = ffi::SEGMENT_CIRCLE;
            segment.center_x = center.x;
            segment.center_y = center.y;
            segment.radius = *radius;
        }
        SegmentGeometry::Spline(s) => {
            segment.kind = if s.closed {
                ffi::CLOSED_SPLINE
            } else {
                ffi::SEGMENT_SPLINE
            };
            if let Some(first) = s.poles.first() {
                segment.start_x = first.x;
                segment.start_y = first.y;
            }
        }
        // `SegmentGeometry` is non-exhaustive. An unknown variant reaching the
        // bridge as a zeroed line would be a silently wrong profile, so it is
        // sent as an unknown kind, which the bridge refuses.
        _ => segment.kind = -1,
    }
    segment
}

fn naming_kind(raw: u64) -> Result<SubShapeKind> {
    match raw {
        0 => Ok(SubShapeKind::Face),
        1 => Ok(SubShapeKind::Edge),
        2 => Ok(SubShapeKind::Vertex),
        _ => Err(CadError::kernel("unknown elementary shape kind")),
    }
}

fn check_witness_owners(
    witnesses: &[ferritecad_kernel::SolidWitness],
    counts: &[usize],
) -> Result<()> {
    if counts.len() != witnesses.len() {
        return Err(CadError::kernel("incomplete solid membership answer"));
    }
    let failures: Vec<_> = witnesses
        .iter()
        .zip(counts)
        .filter(|(_, count)| **count != 1)
        .map(|(w, count)| {
            format!(
                "reference {} resolves to faces in {count} solids; one containing solid \
                 is required. Replace this reference or choose All.",
                w.reference
            )
        })
        .collect();
    if failures.is_empty() {
        Ok(())
    } else {
        Err(CadError::topology(failures.join("; ")))
    }
}

fn checked_solids(
    operation: &str,
    count: usize,
    volume: f64,
    valid: bool,
    free: bool,
    null: bool,
) -> Result<()> {
    ffi::checked_solids(operation, count, volume, valid, free, null)
}

#[cfg(test)]
mod solid_tests {
    use super::checked_solids;

    #[test]
    fn each_face_witness_requires_one_owner() {
        let witness = ferritecad_kernel::SolidWitness {
            reference: ferritecad_types::StableEntityId::new(),
            faces: vec![],
        };
        for count in [0, 2] {
            let error = super::check_witness_owners(std::slice::from_ref(&witness), &[count])
                .expect_err("no arbitrary owner");
            assert_eq!(error.kind(), ferritecad_types::ErrorKind::Topology);
            assert!(
                error
                    .to_string()
                    .contains(&format!("faces in {count} solids"))
            );
            assert!(error.to_string().contains(&witness.reference.to_string()));
        }
        super::check_witness_owners(&[witness], &[1]).expect("one owner");
    }

    #[test]
    fn classify_every_result_validation_branch() {
        use ferritecad_types::ErrorKind::{Kernel, Unsupported};
        for count in [1, 2] {
            checked_solids("cut", count, 1., true, false, false).expect("valid set");
        }
        for (count, volume, valid, free, null, kind, reason) in [
            (
                0,
                0.,
                true,
                false,
                false,
                Unsupported,
                "cut result is empty",
            ),
            (0, 0., true, false, true, Kernel, "null shape"),
            (
                2,
                f64::NAN,
                true,
                false,
                false,
                Kernel,
                "finite and positive",
            ),
            (
                2,
                f64::INFINITY,
                true,
                false,
                false,
                Kernel,
                "finite and positive",
            ),
            (2, 0., true, false, false, Kernel, "finite and positive"),
            (2, -1., true, false, false, Kernel, "finite and positive"),
            (2, 1., false, false, false, Kernel, "invalid solid"),
            (2, 1., true, true, false, Kernel, "free shapes"),
            (0, 0., true, true, false, Kernel, "free shapes"),
        ] {
            let error = checked_solids("cut", count, volume, valid, free, null)
                .expect_err("refuse kernel answer");
            assert_eq!(error.kind(), kind);
            assert!(error.to_string().contains(reason), "{error}");
        }
    }
}
