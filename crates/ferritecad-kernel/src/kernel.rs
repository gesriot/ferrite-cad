// SPDX-License-Identifier: MIT
use ferritecad_types::{CanonicalHasher, ContentHash, Result, Transform};

use crate::context::OperationContext;
use crate::handle::{ShapeHandle, SubShapeHandle};
use crate::identity::KernelIdentity;
use crate::request::{
    BooleanRequest, ChamferRequest, ExtrudeRequest, FilletRequest, RevolveRequest, ShellRequest,
    TessellationParams,
};
use crate::result::{ArchiveSlot, BrepBlob, Mesh, OperationResult};

/// Which material to retain relative to a directed cutting plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitSide {
    /// Keep both results, each with its own cut faces.
    Both,
    /// Retain material in the direction of the normal.
    Positive,
    /// Retain material opposite the normal.
    Negative,
}

/// Relative precision of measurements after a shape archive round trip. OCCT calls
/// `gp_Trsf::SetValues` when reading locations and can change signed zero in plane axes.
/// In a 220-degree revolve the restored volume differed by one `f64` step.
pub const ARCHIVE_RELATIVE_TOLERANCE: f64 = 1e-12;

/// Returns the fraction of the archive tolerance consumed by a restored measurement.
/// A value up to one is within tolerance. Use the absolute fresh value for areas and
/// volumes, the fresh bounding-box diagonal for coordinates, and one for unit vectors.
pub fn archive_error_fraction(fresh: f64, restored: f64, scale: f64) -> f64 {
    if !fresh.is_finite() || !restored.is_finite() || !scale.is_finite() || scale < 0.0 {
        return f64::INFINITY;
    }
    if fresh == restored {
        return 0.0;
    }
    if scale == 0.0 {
        return f64::INFINITY;
    }
    (restored - fresh).abs() / scale / ARCHIVE_RELATIVE_TOLERANCE
}

/// A STEP export node. Assemblies have no shape of their own.
#[derive(Debug)]
pub struct StepProduct {
    pub material: Option<ferritecad_types::Material>,
    /// Native output or a local definition of the remaining assembly.
    pub shape: Option<ShapeHandle>,
    /// Definition name.
    pub name: String,
    /// Occurrence name, which can differ from the definition.
    pub instance: String,
    /// Parent in the output list, preceding this node.
    pub parent: Option<usize>,
    /// Placement in the parent frame, in millimetres.
    pub placement: [f64; 12],
    /// Optional linear RGB surface colour.
    pub colour: Option<[f64; 3]>,
}

/// A cold rebuild's visible native products and verified STEP sources.
/// Handles live until the writer returns. Coordinates in the session are mm.
#[derive(Debug)]
pub struct StepModel<'a> {
    /// Native products and any retained assembly branches.
    pub products: Vec<StepProduct>,
    /// Each import keeps its own definitions, occurrences and colours.
    pub sources: Vec<Vec<u8>>,
    /// The length unit to declare in the file.
    pub unit: ferritecad_types::Unit,
    /// Saved UTC modification time of the exported version.
    pub modified_at: &'a str,
}

/// The operations FerriteCAD needs from a geometry kernel.
///
/// A trait rather than a concrete type for one reason: the OCCT adapter cannot
/// be written or tested until OCCT is present, and everything above it can.
/// `mock::MockKernel` implements this contract with arithmetic, so the
/// evaluator, the topology layer and their tests exist independently of whether
/// a kernel is installed.
///
/// # A session is not shared
///
/// Every method takes `&mut self`, because a kernel session owns mutable state
/// — a table of live shapes — and the kernel this contract was designed for is
/// not thread-safe. Concurrency belongs above: give each worker its own
/// session, or serialise access to one. Nothing here may be called from two
/// threads at once, and the signature says so rather than leaving it to a
/// comment nobody reads.
///
/// # Errors
///
/// Every failure is a [`ferritecad_types::CadError`]. Cancellation is
/// `CadError::Cancelled` and nothing else, so a caller can tell a user's change
/// of mind from geometry that cannot be built. An adapter must never let a C++
/// exception cross into Rust: unwinding across that boundary is undefined
/// behaviour, not a rough edge.
pub trait GeometryKernel {
    /// Which kernel this is, for cache keys and error messages.
    fn identity(&self) -> &KernelIdentity;

    /// Transfer a STEP scene with file labels retained. Decode in the issuing session.
    fn transfer_step(&mut self, bytes: &[u8]) -> Result<(Vec<u8>, crate::SessionId)> {
        Err(ferritecad_types::CadError::unsupported(format!(
            "this kernel cannot transfer a STEP part ({} bytes)",
            bytes.len()
        )))
    }

    /// Require a sound solid set and identify each face by its file number.
    fn step_faces(&mut self, shape: ShapeHandle) -> Result<Vec<u32>> {
        Err(ferritecad_types::CadError::unsupported(format!(
            "no STEP faces for {shape}"
        )))
    }

    /// Enumerates every elementary result entity and its incident faces.
    fn shape_topology(&mut self, shape: ShapeHandle) -> Result<crate::ShapeTopology> {
        let _ = shape;
        Err(ferritecad_types::CadError::unsupported(
            "this kernel does not report full topology",
        ))
    }

    fn solid_count(&mut self, shape: ShapeHandle) -> Result<usize> {
        Err(ferritecad_types::CadError::unsupported(format!(
            "this kernel does not count solids in {shape}"
        )))
    }

    /// Checks only that cached geometry contains solids and no free lower dimensions.
    /// Geometric validity and member volume were established when the record was made.
    fn validate_solid_structure(&mut self, shape: ShapeHandle) -> Result<()> {
        Err(ferritecad_types::CadError::unsupported(format!(
            "this kernel does not validate the solid structure of {shape}"
        )))
    }

    /// Checks every member is valid with finite positive volume, and rejects an empty
    /// set or free lower-dimensional remnants outside its solids.
    fn validate_solids(&mut self, shape: ShapeHandle) -> Result<()> {
        Err(ferritecad_types::CadError::unsupported(format!(
            "this kernel does not validate the solids of {shape}"
        )))
    }

    /// Split by an infinite plane. A touch alone leaves no cut to name.
    fn split(
        &mut self,
        target: ShapeHandle,
        plane: &crate::SketchPlane,
        side: SplitSide,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        let _ = (target, plane, side);
        Err(ferritecad_types::CadError::unsupported(
            "this kernel cannot split a body",
        ))
    }

    /// Keep the union selected by face families. Empty witnesses means All.
    /// Each family must belong to exactly one solid. Only Kept/Deleted history
    /// is permitted; solid ordinals never leave this call.
    fn keep_solids(
        &mut self,
        target: ShapeHandle,
        witnesses: &[crate::SolidWitness],
        context: &OperationContext,
    ) -> Result<OperationResult> {
        context.check_cancelled()?;
        Err(ferritecad_types::CadError::unsupported(format!(
            "this kernel cannot select solids in {target} using {} references",
            witnesses.len()
        )))
    }

    fn rib(
        &mut self,
        request: &crate::RibRequest,
        keep_tool: bool,
        context: &OperationContext,
    ) -> Result<crate::ReinforcementResult> {
        let _ = (request, keep_tool, context);
        Err(ferritecad_types::CadError::unsupported(
            "this kernel does not build ribs",
        ))
    }

    fn boss(
        &mut self,
        request: &crate::BossRequest,
        keep_tool: bool,
        context: &OperationContext,
    ) -> Result<crate::ReinforcementResult> {
        let _ = (request, keep_tool, context);
        Err(ferritecad_types::CadError::unsupported(
            "this kernel does not build bosses",
        ))
    }

    /// Intersect one placed part with x, y or z = offset.
    fn drawing_section(
        &mut self,
        _part: &crate::DrawingPart,
        _axis: usize,
        _offset: f64,
        context: &OperationContext,
    ) -> Result<crate::DrawingSection> {
        context.check_cancelled()?;
        Err(ferritecad_types::CadError::unsupported(
            "This kernel cannot cut sections.",
        ))
    }

    /// Project all selected bodies together so they can occlude one another.
    fn drawing(
        &mut self,
        _shapes: &[crate::DrawingPart],
        _views: &[crate::DrawingView],
        _scale: f64,
        context: &OperationContext,
    ) -> Result<crate::DrawingLines> {
        context.check_cancelled()?;
        Err(ferritecad_types::CadError::unsupported(
            "this kernel cannot project drawing views",
        ))
    }

    /// Document sheets have a paper tolerance independent of the quick SVG export.
    fn sheet_drawing(
        &mut self,
        shapes: &[crate::DrawingPart],
        views: &[crate::DrawingView],
        scale: f64,
        context: &OperationContext,
    ) -> Result<crate::DrawingLines> {
        self.drawing(shapes, views, scale, context)
    }

    /// Suppress hidden strokes and centre marks only for named grid walls.
    fn drawing_with_grids(
        &mut self,
        shapes: &[crate::DrawingPart],
        views: &[crate::DrawingView],
        scale: f64,
        sheet: bool,
        _walls: &[crate::SubShapeHandle],
        context: &OperationContext,
    ) -> Result<crate::DrawingLines> {
        if sheet {
            self.sheet_drawing(shapes, views, scale, context)
        } else {
            self.drawing(shapes, views, scale, context)
        }
    }

    /// Exact model-space extrema for the placed solid, independent of its mesh.
    fn measurement_bounds(&mut self, _part: crate::DrawingPart) -> Result<[[f64; 3]; 2]> {
        Err(ferritecad_types::CadError::unsupported(
            "body bounds are unavailable",
        ))
    }

    /// A fast lower bound on this body's diagonal for display only.
    fn view_diagonal(&mut self, _shape: ShapeHandle) -> Option<f64> {
        None
    }

    /// Tight bounds of the shape projected on a model-space unit direction.
    fn projected_bounds(
        &mut self,
        shape: ShapeHandle,
        direction: ferritecad_types::Vec3,
    ) -> Result<[f64; 2]> {
        let _ = (shape, direction);
        Err(ferritecad_types::CadError::unsupported(
            "this kernel does not report bounds",
        ))
    }

    /// Tangent at the requested azimuth from a reference plane normal.
    fn tangent_plane(
        &mut self,
        face: SubShapeHandle,
        reference: ferritecad_types::Vec3,
        angle: f64,
        context: &OperationContext,
    ) -> Result<crate::SketchPlane> {
        let _ = (face, reference, angle, context);
        Err(ferritecad_types::CadError::unsupported(
            "this kernel has no tangent planes",
        ))
    }

    /// Whether any of these faces is on an outer shell, when known.
    fn on_exterior(
        &mut self,
        faces: &[SubShapeHandle],
        context: &OperationContext,
    ) -> Result<Option<bool>> {
        let _ = (faces, context);
        Ok(None)
    }

    /// Returns a point and outward normal common to all supplied planar faces.
    /// Refuses non-planar faces, different planes or opposing outward normals.
    fn support_plane(
        &mut self,
        faces: &[SubShapeHandle],
        context: &OperationContext,
    ) -> Result<crate::FacePlane> {
        let _ = (faces, context);
        Err(ferritecad_types::CadError::unsupported(
            "this kernel does not report oriented face planes",
        ))
    }

    /// Reads complete operation provenance for every elementary input.
    /// An archive without provenance must refuse rather than report no history.
    fn naming_history(&mut self, shape: ShapeHandle) -> Result<crate::NamingHistory> {
        let _ = shape;
        Err(ferritecad_types::CadError::unsupported(
            "this kernel does not report full history",
        ))
    }

    /// Sweeps a planar profile into a solid.
    fn extrude(
        &mut self,
        request: &ExtrudeRequest,
        context: &OperationContext,
    ) -> Result<OperationResult>;

    /// Encode a complete STEP exchange file without touching the filesystem.
    fn write_step(&mut self, model: &StepModel<'_>) -> Result<Vec<u8>> {
        let _ = model;
        Err(ferritecad_types::CadError::unsupported(
            "STEP writing is unavailable",
        ))
    }

    /// Read properties from the shape geometry, in millimetres and their powers.
    /// With no entity the target is the whole solid or compound.
    fn measure(
        &mut self,
        shape: ShapeHandle,
        entity: Option<SubShapeHandle>,
    ) -> Result<crate::Measurement> {
        let _ = (shape, entity);
        Err(ferritecad_types::CadError::unsupported(
            "this kernel does not report geometric measurements",
        ))
    }

    /// Shortest distance in millimetres on the placed, bounded geometry.
    fn measure_between(
        &mut self,
        _elements: [crate::LocatedElement; 2],
        _context: &OperationContext,
    ) -> Result<crate::Between> {
        Err(ferritecad_types::CadError::unsupported(
            "this kernel cannot measure between elements",
        ))
    }

    /// Sample the trimmed edge in model coordinates, including its vertices.
    fn edge_polyline(
        &mut self,
        _edge: SubShapeHandle,
        _deflection_mm: f64,
    ) -> Result<Vec<ferritecad_types::Point3>> {
        Err(ferritecad_types::CadError::unsupported(
            "this kernel cannot sample contour edges",
        ))
    }

    /// Analytic edge geometry and the vertices at increasing curve parameters.
    fn analytic_edge(&mut self, _edge: SubShapeHandle) -> Result<crate::AnalyticEdge> {
        Err(ferritecad_types::CadError::unsupported(
            "this kernel does not read analytic edges",
        ))
    }

    /// Returns the model-space point of the exact named vertex.
    fn vertex_point(&mut self, vertex: SubShapeHandle) -> Result<ferritecad_types::Point3> {
        let _ = vertex;
        Err(ferritecad_types::CadError::unsupported(
            "this kernel does not report vertex points",
        ))
    }

    /// Sweeps to the first forward intersection with the untrimmed end surface.
    fn extrude_to_face(
        &mut self,
        profile: &crate::Profile,
        reversed: bool,
        faces: &[SubShapeHandle],
        offset_mm: f64,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        let _ = (profile, reversed, faces, offset_mm, context);
        Err(ferritecad_types::CadError::unsupported(
            "this kernel does not extrude to a face",
        ))
    }

    /// Limit a sweep to the first forward boundary of its complete predecessor.
    fn extrude_to_next(
        &mut self,
        _profile: &crate::Profile,
        _reversed: bool,
        _target: ShapeHandle,
        _context: &OperationContext,
    ) -> Result<OperationResult> {
        Err(ferritecad_types::CadError::unsupported(
            "this kernel does not extrude up to next",
        ))
    }

    /// Turns a planar profile about an axis in its plane into a solid.
    ///
    /// The result names, through its history, the one face each profile
    /// segment raised. A kernel that cannot build revolutions refuses with
    /// [`ferritecad_types::CadError::Unsupported`]; that is the default, so a
    /// test double never answers with an invented solid. A kernel that can
    /// must override it.
    fn revolve(
        &mut self,
        request: &RevolveRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        let _ = (request, context);
        Err(ferritecad_types::CadError::unsupported(format!(
            "the {} kernel does not build revolutions",
            self.identity().id()
        )))
    }

    /// Use the line of an edge or, for a rotation, the axis of its circle.
    fn pattern_axis(
        &mut self,
        edge: SubShapeHandle,
        rotation: bool,
    ) -> Result<(ferritecad_types::Point3, ferritecad_types::Vec3)> {
        let _ = (edge, rotation);
        Err(ferritecad_types::CadError::unsupported(
            "the kernel cannot read pattern axes",
        ))
    }

    /// Cut a common revolved tool at the points of a sketch.
    fn hole(
        &mut self,
        request: &crate::HoleRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        let _ = (request, context);
        Err(ferritecad_types::CadError::unsupported(
            "the kernel cannot build holes",
        ))
    }

    /// Apply all transformed copies in a single boolean against the target.
    fn pattern(
        &mut self,
        request: &BooleanRequest,
        layout: crate::PatternLayout,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        let _ = (request, layout, context);
        Err(ferritecad_types::CadError::unsupported(
            "the kernel cannot build patterns",
        ))
    }

    /// Combines target and tool with Fuse, Cut or Common.
    ///
    /// Return the complete nonempty set of valid solids with finite positive member
    /// volumes and complete elementary provenance for both inputs. Refuse free
    /// lower-dimensional remnants and Cut without removed material. Never select
    /// a result member on the caller's behalf.
    fn boolean(
        &mut self,
        request: &BooleanRequest,
        context: &OperationContext,
    ) -> Result<OperationResult>;

    /// Combine the complete target with the union of the tool sets.
    /// Preserve input provenance for every member in one history.
    fn combine_bodies(
        &mut self,
        kind: crate::BooleanKind,
        target: ShapeHandle,
        tools: &[ShapeHandle],
        context: &OperationContext,
    ) -> Result<OperationResult> {
        if let [tool] = tools {
            return self.boolean(&BooleanRequest::new(kind, target, *tool)?, context);
        }
        Err(ferritecad_types::CadError::unsupported(
            "this kernel does not combine multiple tools",
        ))
    }

    /// Rounds the requested edges, retaining the complete valid result set.
    /// Full edge, vertex and neighbouring-face provenance is in `naming_history`.
    /// Kernels without this operation return `Unsupported`.
    fn fillet_edges(
        &mut self,
        request: &FilletRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        let _ = (request, context);
        Err(ferritecad_types::CadError::unsupported(format!(
            "the {} kernel does not round edges",
            self.identity().id()
        )))
    }

    /// Chamfers the requested edges, retaining the complete valid result set.
    /// The distance is equal along both adjacent faces. Full provenance is in
    /// `naming_history`; kernels without this operation return `Unsupported`.
    fn chamfer_edges(
        &mut self,
        request: &ChamferRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        let _ = (request, context);
        Err(ferritecad_types::CadError::unsupported(format!(
            "the {} kernel does not chamfer edges",
            self.identity().id()
        )))
    }

    /// Translate and revolve a section along a tangent chain.
    fn pipe(
        &mut self,
        _request: &crate::PipeRequest,
        _context: &OperationContext,
    ) -> Result<OperationResult> {
        Err(ferritecad_types::CadError::unsupported(
            "This kernel cannot build a Pipe",
        ))
    }

    /// Sweep a section along a planar path.
    fn sweep_path(
        &mut self,
        request: &crate::SweepPathRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        let _ = (request, context);
        Err(ferritecad_types::CadError::unsupported(format!(
            "the {} kernel does not build a Sweep",
            self.identity().id()
        )))
    }

    /// Sweep a section around and along a directed axis.
    fn helix(
        &mut self,
        request: &crate::HelixRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        let _ = (request, context);
        Err(ferritecad_types::CadError::unsupported(format!(
            "the {} kernel does not build a Helix",
            self.identity().id()
        )))
    }

    /// Build a solid through the ordered section wires.
    fn loft(
        &mut self,
        request: &crate::LoftRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        let _ = (request, context);
        Err(ferritecad_types::CadError::unsupported(format!(
            "the {} kernel does not build a Loft",
            self.identity().id()
        )))
    }

    /// Extend the surrounding faces to close every selected opening.
    fn delete_faces(
        &mut self,
        target: ShapeHandle,
        faces: &[crate::SubShapeHandle],
        context: &OperationContext,
    ) -> Result<OperationResult> {
        let _ = (target, faces, context);
        Err(ferritecad_types::CadError::unsupported(format!(
            "the {} kernel does not delete faces",
            self.identity().id()
        )))
    }

    fn lip(
        &mut self,
        _request: &crate::LipRequest,
        _context: &OperationContext,
    ) -> Result<OperationResult> {
        Err(ferritecad_types::CadError::unsupported(
            "The kernel cannot build a lip and groove.",
        ))
    }

    fn snap(
        &mut self,
        _request: &crate::SnapRequest,
        _context: &OperationContext,
    ) -> Result<OperationResult> {
        Err(ferritecad_types::CadError::unsupported(
            "The kernel cannot build a snap fit.",
        ))
    }

    fn joint(
        &mut self,
        _request: &crate::JointRequest,
        _context: &OperationContext,
    ) -> Result<OperationResult> {
        Err(ferritecad_types::CadError::unsupported(
            "The kernel cannot build a finger joint.",
        ))
    }

    fn grid(
        &mut self,
        _request: &crate::GridRequest,
        _context: &OperationContext,
    ) -> Result<OperationResult> {
        Err(ferritecad_types::CadError::unsupported(
            "The kernel cannot build a grid.",
        ))
    }

    fn thread_cylinder(&mut self, _face: crate::SubShapeHandle) -> Result<crate::ThreadCylinder> {
        Err(ferritecad_types::CadError::unsupported(
            "The kernel cannot read a cylindrical wall.",
        ))
    }
    fn thread(
        &mut self,
        _request: &crate::ThreadRequest,
        _context: &OperationContext,
    ) -> Result<OperationResult> {
        Err(ferritecad_types::CadError::unsupported(
            "The kernel cannot build a thread.",
        ))
    }

    /// Change the signed position of planes or cylindrical walls.
    fn move_faces(
        &mut self,
        request: &crate::MoveFacesRequest<'_>,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        let _ = (request, context);
        Err(ferritecad_types::CadError::unsupported(format!(
            "the {} kernel does not move faces",
            self.identity().id()
        )))
    }

    /// Taper selected faces while preserving their neutral section.
    fn draft_faces(
        &mut self,
        request: &crate::DraftRequest<'_>,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        let _ = (request, context);
        Err(ferritecad_types::CadError::unsupported(format!(
            "the {} kernel does not draft faces",
            self.identity().id()
        )))
    }

    /// Hollows the selected members and retains the other members of the result set.
    fn shell_faces(
        &mut self,
        _request: &ShellRequest,
        _context: &OperationContext,
    ) -> Result<OperationResult> {
        Err(ferritecad_types::CadError::unsupported(format!(
            "the {} kernel does not hollow solids",
            self.identity().id()
        )))
    }

    /// Scales a solid about a fixed centre with positive, axis-aligned factors.
    fn scale(
        &mut self,
        _shape: ShapeHandle,
        _transform: &Transform,
        _context: &OperationContext,
    ) -> Result<OperationResult> {
        Err(ferritecad_types::CadError::unsupported(format!(
            "the {} kernel does not scale bodies",
            self.identity().id()
        )))
    }

    /// Places a shape somewhere else.
    fn transform(
        &mut self,
        shape: ShapeHandle,
        transform: &Transform,
        context: &OperationContext,
    ) -> Result<OperationResult>;

    /// Approximates a shape with triangles.
    fn tessellate(
        &mut self,
        shape: ShapeHandle,
        params: &TessellationParams,
        context: &OperationContext,
    ) -> Result<Mesh>;

    /// Display meshes may choose other diagonals within the same boundaries.
    /// File writers always use the ordinary tessellation.
    fn tessellate_for_view(
        &mut self,
        shape: ShapeHandle,
        params: &TessellationParams,
        context: &OperationContext,
    ) -> Result<Mesh> {
        self.tessellate(shape, params, context)
    }

    /// Serialises a shape together with sub-shapes to be found again.
    ///
    /// Returns one [`ArchiveSlot`] per requested sub-shape, in the order given.
    /// A slot is a position inside the returned blob and means nothing without
    /// it; the caller keeps the correspondence between its own names and these
    /// slots, and the kernel never learns what those names are.
    ///
    /// This is what makes a cached shape usable by a layer that names faces.
    /// [`Self::decode_shape`] alone cannot be: a B-Rep stores a shape, not the
    /// operation that made it.
    fn encode_shape_with(
        &mut self,
        shape: ShapeHandle,
        sub_shapes: &[SubShapeHandle],
    ) -> Result<(BrepBlob, Vec<ArchiveSlot>)>;

    /// Restores a shape and the sub-shapes named by their slots.
    ///
    /// Implementations must refuse a slot outside the archive, and
    /// [`ArchiveSlot::ROOT`], which is the shape and not a sub-shape. The
    /// restored shape still carries no history; what comes back is the
    /// sub-shapes that were archived, not how they were made. Every returned
    /// sub-shape must report its actual kind and belong to the returned shape.
    /// A failed decode must leave no live shape behind.
    fn decode_shape_with(
        &mut self,
        blob: &BrepBlob,
        slots: &[ArchiveSlot],
    ) -> Result<(ShapeHandle, Vec<SubShapeHandle>)>;

    /// Serialises a shape into an opaque cache blob.
    fn encode_shape(&mut self, shape: ShapeHandle) -> Result<BrepBlob>;

    /// Restores a shape from a blob this same kernel build wrote. Geometric measurements
    /// agree with the original within [`ARCHIVE_RELATIVE_TOLERANCE`].
    ///
    /// Implementations must reject a blob carrying a different
    /// [`KernelIdentity`]. A blob is cache: refusing it costs a rebuild, while
    /// decoding it under the wrong kernel costs correctness.
    fn decode_shape(&mut self, blob: &BrepBlob) -> Result<ShapeHandle>;

    /// Drops a shape the caller no longer needs.
    ///
    /// Releasing an unknown or already-released handle is not an error: a
    /// caller unwinding from a failure should be able to release everything it
    /// might hold without first working out what it actually holds.
    fn release(&mut self, shape: ShapeHandle);
}

/// The cache key for an extrusion under a given kernel and tolerance.
///
/// A free function rather than a trait method: it is the same computation for
/// every kernel, and an implementation that could vary it would be able to
/// collide two different results onto one key.
pub fn extrude_cache_key(
    kernel: &KernelIdentity,
    request: &ExtrudeRequest,
    context: &OperationContext,
) -> ContentHash {
    let mut hasher = CanonicalHasher::new("kernel.extrude");
    hasher.algorithm_version(ALGORITHM_VERSION);
    kernel.feed(&mut hasher);
    context.tolerance().feed(&mut hasher);
    request.feed(&mut hasher);
    hasher.finish()
}

/// The cache key for a revolution under a given kernel and tolerance.
///
/// Its own domain, so no revolution can ever share a key with an extrusion of
/// the same profile.
pub fn revolve_cache_key(
    kernel: &KernelIdentity,
    request: &RevolveRequest,
    context: &OperationContext,
) -> ContentHash {
    let mut hasher = CanonicalHasher::new("kernel.revolve");
    hasher.algorithm_version(ALGORITHM_VERSION);
    kernel.feed(&mut hasher);
    context.tolerance().feed(&mut hasher);
    request.feed(&mut hasher);
    hasher.finish()
}

/// The cache key for a tessellation of an already-keyed shape.
///
/// Takes the shape's own key rather than its handle: a handle is
/// session-local and would key the same solid differently on every run. The
/// operation tolerance is included as well because the adapter receives it and
/// may use it while preparing geometry for meshing.
pub fn tessellation_cache_key(
    kernel: &KernelIdentity,
    shape_key: &ContentHash,
    params: &TessellationParams,
    context: &OperationContext,
) -> ContentHash {
    let mut hasher = CanonicalHasher::new("kernel.tessellation");
    hasher.algorithm_version(ALGORITHM_VERSION);
    kernel.feed(&mut hasher);
    context.tolerance().feed(&mut hasher);
    hasher.field("shape").hash(shape_key);
    params.feed(&mut hasher);
    hasher.finish()
}

/// The cache key for a cut of two already-keyed shapes.
///
/// Takes the two inputs' own keys rather than their handles, for the reason
/// [`tessellation_cache_key`] does: a handle is session-local and would key the
/// same boolean differently on every run. Both inputs are fed, in their roles,
/// so cutting A with B and B with A are different keys — they are different
/// solids.
pub fn boolean_cache_key(
    kernel: &KernelIdentity,
    kind: crate::BooleanKind,
    target_key: &ContentHash,
    tool_key: &ContentHash,
    context: &OperationContext,
) -> ContentHash {
    let mut hasher = CanonicalHasher::new("kernel.boolean");
    hasher.algorithm_version(ALGORITHM_VERSION);
    kernel.feed(&mut hasher);
    context.tolerance().feed(&mut hasher);
    hasher
        .field("operation")
        .bytes(&[kind.naming_operation().tag()]);
    hasher.field("target").hash(target_key);
    hasher.field("tool").hash(tool_key);
    hasher.finish()
}

/// Bumped whenever the meaning of a cached result changes.
const ALGORITHM_VERSION: u32 = 1;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockKernel;
    use crate::profile::{
        PlanarPoint, Profile, ProfileLoop, ProfileSegment, SegmentGeometry, SketchPlane,
    };
    use crate::request::ExtrudeExtent;
    use ferritecad_types::{StableEntityId, Tolerance};

    fn request() -> ExtrudeRequest {
        let corners = [
            PlanarPoint::new(0.0, 0.0),
            PlanarPoint::new(10.0, 0.0),
            PlanarPoint::new(10.0, 10.0),
            PlanarPoint::new(0.0, 10.0),
        ]
        .map(|p| p.expect("finite"));

        let mut segments = Vec::new();
        for (index, start) in corners.iter().enumerate() {
            segments.push(ProfileSegment::new(
                StableEntityId::new(),
                SegmentGeometry::line(*start, corners[(index + 1) % corners.len()])
                    .expect("distinct"),
            ));
        }

        let profile = Profile::new(
            SketchPlane::world_xy(),
            ProfileLoop::new(segments).expect("closes"),
            Vec::new(),
        )
        .expect("valid");

        ExtrudeRequest::new(profile, ExtrudeExtent::blind(8.0).expect("positive"), false)
    }

    fn revolution(request: &ExtrudeRequest) -> crate::RevolveRequest {
        crate::RevolveRequest::new(
            request.profile().clone(),
            crate::RevolveAxis::PlaneY,
            crate::RevolveTurn::Full,
        )
    }

    #[test]
    fn a_revolution_keys_apart_from_an_extrusion_and_by_its_profile() {
        let kernel = KernelIdentity::new("occt", "8.0.1", "").expect("valid");
        let context = OperationContext::default();
        let extrusion = request();
        let revolve = revolution(&extrusion);
        let key = revolve_cache_key(&kernel, &revolve, &context);
        assert_eq!(key, revolve_cache_key(&kernel, &revolve, &context));
        assert_ne!(key, extrude_cache_key(&kernel, &extrusion, &context));
        let other = KernelIdentity::new("occt", "8.0.0", "").expect("valid");
        assert_ne!(key, revolve_cache_key(&other, &revolve, &context));
        let coarse = OperationContext::new(Tolerance::new(1e-3, 1e-6).expect("positive"));
        assert_ne!(key, revolve_cache_key(&kernel, &revolve, &coarse));
        // Another profile, even one differing only in a segment's label, is
        // another key: labels are what the result's names are filed under.
        let relabelled = revolution(&request());
        assert_ne!(key, revolve_cache_key(&kernel, &relabelled, &context));
    }

    /// §27D: a sector keys apart from the full turn of the same profile and
    /// by the bits of its angle; the full turn keeps its key, and a kernel
    /// accepts only a finite angle strictly between 0° and 360°.
    #[test]
    fn a_partial_turn_keys_by_its_angle_and_leaves_the_full_turn_key() {
        let kernel = KernelIdentity::new("occt", "8.0.1", "").expect("valid");
        let context = OperationContext::default();
        let full = revolution(&request());
        let sector = |degrees: f64| {
            crate::RevolveRequest::new(
                full.profile().clone(),
                crate::RevolveAxis::PlaneY,
                crate::RevolveTurn::Partial(
                    crate::PartialTurn::new(f64::to_radians(degrees)).expect("a sector"),
                ),
            )
        };
        let full_key = revolve_cache_key(&kernel, &full, &context);
        let quarter = revolve_cache_key(&kernel, &sector(90.0), &context);
        assert_ne!(full_key, quarter);
        assert_eq!(quarter, revolve_cache_key(&kernel, &sector(90.0), &context));
        assert_ne!(
            quarter,
            revolve_cache_key(&kernel, &sector(90.000_000_000_001), &context)
        );
        assert_eq!(full_key, revolve_cache_key(&kernel, &full, &context));
        for bad in [0.0, -0.0, -1.0, 360.0, 400.0, f64::NAN, f64::INFINITY] {
            assert!(
                crate::PartialTurn::new(f64::to_radians(bad)).is_err(),
                "{bad}"
            );
        }
        assert_eq!(
            crate::PartialTurn::new(359.999_f64.to_radians())
                .expect("inside")
                .radians(),
            359.999_f64.to_radians()
        );
    }

    #[test]
    fn revolve_axes_and_directions_have_distinct_keys() {
        let kernel = KernelIdentity::new("occt", "8.0.1", "").expect("identity");
        let context = OperationContext::default();
        let base = revolution(&request());
        let keys = [
            crate::RevolveAxis::PlaneX,
            crate::RevolveAxis::PlaneY,
            crate::RevolveAxis::Line {
                start: crate::PlanarPoint::new(3., 0.).expect("point"),
                end: crate::PlanarPoint::new(3., 10.).expect("point"),
            },
            crate::RevolveAxis::Line {
                start: crate::PlanarPoint::new(3., 10.).expect("point"),
                end: crate::PlanarPoint::new(3., 0.).expect("point"),
            },
        ]
        .map(|axis| {
            revolve_cache_key(
                &kernel,
                &crate::RevolveRequest::new(base.profile().clone(), axis, base.turn()),
                &context,
            )
        });
        assert_eq!(
            keys.into_iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            4
        );
    }

    #[test]
    fn the_mock_refuses_a_revolution_instead_of_inventing_one() {
        let mut kernel = MockKernel::new();
        let error = kernel
            .revolve(&revolution(&request()), &OperationContext::default())
            .expect_err("the mock has no curved geometry");
        assert_eq!(error.kind(), ferritecad_types::ErrorKind::Unsupported);
        assert_eq!(kernel.live_shape_count(), 0);
    }

    #[test]
    fn the_kernel_identity_changes_the_extrude_key() {
        let request = request();
        let context = OperationContext::default();

        let one = KernelIdentity::new("occt", "8.0.0", "").expect("valid");
        let other = KernelIdentity::new("occt", "8.0.1", "").expect("valid");

        assert_ne!(
            extrude_cache_key(&one, &request, &context),
            extrude_cache_key(&other, &request, &context)
        );
    }

    #[test]
    fn the_tolerance_changes_the_extrude_key() {
        let request = request();
        let kernel = KernelIdentity::new("occt", "8.0.1", "").expect("valid");

        let fine = OperationContext::new(Tolerance::default());
        let coarse = OperationContext::new(Tolerance::new(1e-3, 1e-6).expect("positive"));

        assert_ne!(
            extrude_cache_key(&kernel, &request, &fine),
            extrude_cache_key(&kernel, &request, &coarse)
        );
    }

    #[test]
    fn the_same_request_keys_the_same_way() {
        let request = request();
        let kernel = KernelIdentity::new("occt", "8.0.1", "").expect("valid");
        let context = OperationContext::default();

        assert_eq!(
            extrude_cache_key(&kernel, &request, &context),
            extrude_cache_key(&kernel, &request, &context)
        );
    }

    #[test]
    fn cancellation_does_not_change_the_key() {
        // A cancelled attempt and a completed one describe the same result;
        // only one of them produced it.
        let request = request();
        let kernel = KernelIdentity::new("occt", "8.0.1", "").expect("valid");
        let token = crate::context::CancelToken::new();
        let context = OperationContext::default().with_cancel(token.clone());
        let before = extrude_cache_key(&kernel, &request, &context);

        token.cancel();
        assert_eq!(extrude_cache_key(&kernel, &request, &context), before);
    }

    #[test]
    fn tessellation_parameters_change_the_mesh_key() {
        let kernel = KernelIdentity::new("occt", "8.0.1", "").expect("valid");
        let shape_key = ContentHash::of_bytes(b"a solid");

        let fine = TessellationParams::default();
        let coarse = TessellationParams::new(0.5, 0.5, false).expect("positive");

        assert_ne!(
            tessellation_cache_key(&kernel, &shape_key, &fine, &OperationContext::default()),
            tessellation_cache_key(&kernel, &shape_key, &coarse, &OperationContext::default())
        );
    }

    #[test]
    fn the_tolerance_changes_the_mesh_key() {
        let kernel = KernelIdentity::new("occt", "8.0.1", "").expect("valid");
        let shape_key = ContentHash::of_bytes(b"a solid");
        let params = TessellationParams::default();
        let fine = OperationContext::new(Tolerance::default());
        let coarse = OperationContext::new(Tolerance::new(1e-3, 1e-6).expect("positive"));

        assert_ne!(
            tessellation_cache_key(&kernel, &shape_key, &params, &fine),
            tessellation_cache_key(&kernel, &shape_key, &params, &coarse)
        );
    }

    #[test]
    fn a_different_shape_changes_the_mesh_key() {
        let kernel = KernelIdentity::new("occt", "8.0.1", "").expect("valid");
        let params = TessellationParams::default();

        assert_ne!(
            tessellation_cache_key(
                &kernel,
                &ContentHash::of_bytes(b"one"),
                &params,
                &OperationContext::default()
            ),
            tessellation_cache_key(
                &kernel,
                &ContentHash::of_bytes(b"other"),
                &params,
                &OperationContext::default()
            )
        );
    }

    #[test]
    fn the_contract_is_usable_without_naming_an_implementation() {
        // The point of the trait: this function knows no kernel type, and the
        // evaluator will be written the same way.
        fn build(kernel: &mut dyn GeometryKernel, request: &ExtrudeRequest) -> Result<usize> {
            let context = OperationContext::default();
            let result = kernel.extrude(request, &context)?;
            let mesh = kernel.tessellate(result.shape, &TessellationParams::default(), &context)?;
            mesh.validate()?;
            kernel.release(result.shape);
            Ok(mesh.triangle_count())
        }

        let mut kernel = MockKernel::new();
        assert!(build(&mut kernel, &request()).expect("the mock builds") > 0);
    }
}

#[cfg(test)]
mod archive_tests {
    use super::archive_error_fraction;

    #[test]
    fn archive_precision_accepts_the_revolve_round_trip_and_rejects_a_geometry_change() {
        let fresh = 2691.9767487373606;
        assert!(archive_error_fraction(fresh, 2691.97674873736, fresh) <= 1.0);
        assert!(archive_error_fraction(fresh, fresh * (1.0 + 1e-9), fresh) > 1.0);
        assert!(archive_error_fraction(0.0, 1e-12, 10.0) <= 1.0);
        assert_eq!(archive_error_fraction(-0.0, 0.0, 0.0), 0.0);
        assert!(archive_error_fraction(0.0, 1e-12, -0.0) > 1.0);
        assert!(archive_error_fraction(f64::INFINITY, f64::INFINITY, 1.0) > 1.0);
    }
}
