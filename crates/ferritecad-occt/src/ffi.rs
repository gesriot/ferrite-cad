// SPDX-License-Identifier: MIT
//! The only unsafe code in FerriteCAD.
//!
//! Everything below is a thin, checked wrapper over the flat C ABI in
//! `crates/ferritecad-occt-bridge`. Callers of this module see ordinary Rust
//! functions returning [`Result`]; the pointers, opaque result handles and
//! fixed buffers stop here.
//!
//! The workspace denies `unsafe_code`, so the exception is declared once, in
//! writing, and is greppable.
#![allow(
    unsafe_code,
    reason = "the FFI boundary to Open CASCADE; confined to this module by design"
)]

use std::ffi::{CStr, c_char, c_void};

use ferritecad_kernel::{CancelToken, FaceSurface, TessellationRefusal};
use ferritecad_types::{CadError, Result};

#[repr(C)]
struct Element {
    shape: u64,
    index: u64,
    world: [[f64; 4]; 3],
    kind: i32,
}

#[derive(Default)]
#[repr(C)]
struct RawBetween {
    distance: f64,
    points: [[f64; 3]; 2],
    value: f64,
    rays: [[f64; 3]; 2],
    relation: i32,
}

pub(crate) enum EndLimit<'a> {
    Face(&'a [u64], f64),
    Next,
}

/// Optional endpoint data borrowed by the bridge during a fillet build.
#[repr(C)]
pub(crate) struct VariableFillet {
    pub start: u64,
    pub end_radius: f64,
    pub linear_tolerance: f64,
}

pub(crate) struct ProfilePartition<'a> {
    pub loops: &'a [usize],
    pub regions: &'a [usize],
}

/// Must match `FC_OCCT_ERROR_CAPACITY` in `ferritecad_occt.h`.
const ERROR_CAPACITY: usize = 512;

const STATUS_OK: i32 = 0;
const STATUS_INVALID_INPUT: i32 = 1;
const STATUS_KERNEL: i32 = 2;
const STATUS_CANCELLED: i32 = 3;
const STATUS_UNSUPPORTED: i32 = 4;
const STATUS_UNKNOWN_HANDLE: i32 = 5;
const STATUS_INTERNAL: i32 = 6;
const STATUS_INCOMPLETE_FACE_TESSELLATION: i32 = 7;
const STATUS_TOPOLOGY: i32 = 8;

pub(crate) const SEGMENT_LINE: i32 = 0;
pub(crate) const SEGMENT_ARC: i32 = 1;
/// A whole circle: a closed curve, and so a whole profile on its own.
pub(crate) const SEGMENT_CIRCLE: i32 = 2;
pub(crate) const SEGMENT_SPLINE: i32 = 3;
pub(crate) const CLOSED_SPLINE: i32 = 4;
pub(crate) const SPLINE_POLE: i32 = 5;
pub(crate) const SPLINE_LAST: i32 = 6;
pub(crate) const ELLIPSE: i32 = 7;
pub(crate) const ELLIPTICAL_ARC: i32 = 8;

/// Must match the `FC_OCCT_SURFACE_*` constants in `ferritecad_occt.h`.
const SURFACE_PLANE: i32 = 1;
const SURFACE_CYLINDER: i32 = 2;
const SURFACE_CONE: i32 = 3;

/// Must match the `FC_OCCT_SUB_SHAPE_*` constants in `ferritecad_occt.h`.
const SUB_SHAPE_FACE: i32 = 0;
const SUB_SHAPE_EDGE: i32 = 1;
const SUB_SHAPE_VERTEX: i32 = 2;

/// What the bridge said a restored sub-shape is.
///
/// Carried across the boundary as itself rather than collapsed into a flag.
/// The bridge reads the kind off the restored shape; a wrapper that reduced
/// three answers to two would decide the third one here, silently and wrongly,
/// which is the whole failure the bridge reporting it exists to prevent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RawSubShapeKind {
    Face,
    Edge,
    Vertex,
}

impl RawSubShapeKind {
    /// Refuses an integer this build has no name for.
    ///
    /// Not a default. A kind added to the bridge and not to this list would
    /// otherwise arrive as a face, and the caller would file a name against
    /// geometry of a sort it never asked for.
    fn from_raw(raw: i32, what: &str) -> Result<Self> {
        match raw {
            SUB_SHAPE_FACE => Ok(Self::Face),
            SUB_SHAPE_EDGE => Ok(Self::Edge),
            SUB_SHAPE_VERTEX => Ok(Self::Vertex),
            unknown => Err(CadError::kernel(format!(
                "{what}: the bridge reported sub-shape kind {unknown}, which this build does not \
                 know; a kind it cannot name is not one it may guess"
            ))),
        }
    }
}

#[repr(C)]
struct RawSession {
    _opaque: [u8; 0],
}

#[repr(C)]
struct StepProduct {
    material: *const c_char,
    density_kg_m3: f64,
    shape: u64,
    name: *const c_char,
    instance: *const c_char,
    parent: usize,
    placement: [f64; 12],
    colour: [f64; 3],
}

#[repr(C)]
struct StepSource {
    bytes: *const u8,
    length: usize,
}

#[repr(C)]
struct RawBytes {
    _opaque: [u8; 0],
}

#[repr(C)]
struct RawMeshHandle {
    _opaque: [u8; 0],
}

#[repr(C)]
struct RawError {
    message: [c_char; ERROR_CAPACITY],
}

impl RawError {
    fn empty() -> Self {
        Self {
            message: [0; ERROR_CAPACITY],
        }
    }

    /// Reads the message the bridge wrote, which is always NUL-terminated
    /// after a failure and all zeroes otherwise.
    fn text(&self) -> String {
        // SAFETY: the bridge writes a NUL within the buffer or leaves it
        // zeroed, so a terminator is present either way.
        let bytes = unsafe { CStr::from_ptr(self.message.as_ptr()) };
        bytes.to_string_lossy().into_owned()
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Plane {
    pub origin: [f64; 3],
    pub x_axis: [f64; 3],
    pub normal: [f64; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Segment {
    pub kind: i32,
    pub start_x: f64,
    pub start_y: f64,
    pub end_x: f64,
    pub end_y: f64,
    pub center_x: f64,
    pub center_y: f64,
    pub radius: f64,
    pub start_angle: f64,
    pub end_angle: f64,
}

impl Segment {
    pub(crate) fn zeroed() -> Self {
        Self {
            kind: SEGMENT_LINE,
            start_x: 0.0,
            start_y: 0.0,
            end_x: 0.0,
            end_y: 0.0,
            center_x: 0.0,
            center_y: 0.0,
            radius: 0.0,
            start_angle: 0.0,
            end_angle: 0.0,
        }
    }
}

#[repr(C)]
struct RawPattern {
    kind: u32,
    count: u32,
    origin: [f64; 3],
    direction: [f64; 3],
    step: f64,
    translations: *const [f64; 3],
    missing: *mut usize,
    entry_face: u64,
    columns: u32,
    row_step: [f64; 3],
    centres: u32,
}

impl From<ferritecad_kernel::PatternLayout> for RawPattern {
    fn from(layout: ferritecad_kernel::PatternLayout) -> Self {
        use ferritecad_kernel::PatternLayout::*;
        use ferritecad_types::Point3;
        let mut width = 0;
        let mut offset = [0.; 3];
        let (kind, count, o, d, step) = match layout {
            Grid {
                direction,
                pitch,
                columns,
                count,
                row_step,
            } => {
                width = columns.into();
                offset = [row_step.x, row_step.y, row_step.z];
                (0, count, Point3::ORIGIN, direction, pitch)
            }
            Linear {
                count,
                direction,
                pitch,
            } => (0, count, Point3::ORIGIN, direction, pitch),
            Circular {
                origin,
                direction,
                count,
                span,
            } => {
                let intervals = if span.abs() == std::f64::consts::TAU {
                    count
                } else {
                    count.saturating_sub(1)
                };
                (1, count, origin, direction, span / f64::from(intervals))
            }
            Mirror(plane) => (2, 2, plane.origin(), plane.normal(), 0.),
        };
        Self {
            kind,
            count: count.into(),
            origin: [o.x, o.y, o.z],
            direction: [d.x, d.y, d.z],
            step,
            translations: std::ptr::null(),
            missing: std::ptr::null_mut(),
            entry_face: 0,
            columns: width,
            row_step: offset,
            centres: 0,
        }
    }
}

/// Matches FcOcctProperties in ferritecad_occt.h.
#[derive(Default)]
#[repr(C)]
pub(crate) struct Properties {
    pub dimensions: [f64; 3],
    pub centre: [f64; 3],
    pub moments: [f64; 3],
    pub volume: f64,
    pub area: f64,
    pub cavity_volume: f64,
    pub length: f64,
    pub radius: f64,
    pub solids: u64,
    pub cavities: u64,
    surface: [u8; 32],
}

impl Properties {
    pub(crate) fn surface(&self) -> Result<String> {
        CStr::from_bytes_until_nul(&self.surface)
            .ok()
            .and_then(|text| text.to_str().ok())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| CadError::kernel("invalid surface type from the bridge"))
    }
}

#[repr(C)]
pub(crate) struct DrawingPart {
    pub shape: u64,
    pub rows: [[f64; 4]; 3],
}

type CancelFn = extern "C" fn(*mut c_void) -> i32;

unsafe extern "C" {
    fn fc_occt_support_plane(
        session: *mut RawSession,
        shape: u64,
        faces: *const u64,
        count: usize,
        linear: f64,
        angular: f64,
        out_plane: *mut f64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_section(
        session: *mut RawSession,
        part: *const DrawingPart,
        axis: usize,
        offset: f64,
        area: *mut f64,
        emit: extern "C" fn(*mut c_void, usize, i32, f64, f64, f64, f64),
        output: *mut c_void,
        cancel: Option<CancelFn>,
        token: *mut c_void,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_drawing(
        session: *mut RawSession,
        parts: *const DrawingPart,
        count: usize,
        omitted: *mut u8,
        walls: *const u64,
        wall_count: usize,
        views: *const i32,
        view_count: usize,
        scale: f64,
        sheet: u8,
        progress: extern "C" fn(*mut c_void, f64),
        emit: extern "C" fn(*mut c_void, usize, i32, f64, f64, f64, f64),
        output: *mut c_void,
        cancel: Option<CancelFn>,
        token: *mut c_void,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_body_bounds(
        session: *mut RawSession,
        part: *const DrawingPart,
        quick: u8,
        bounds: *mut f64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_projected_bounds(
        session: *mut RawSession,
        shape: u64,
        direction: *const f64,
        out_bounds: *mut f64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_naming_data(
        session: *mut RawSession,
        shape: u64,
        history: i32,
        out: *mut u64,
        capacity: usize,
        count: *mut usize,
        error: *mut RawError,
    ) -> i32;

    fn fc_occt_version() -> *const c_char;
    fn fc_occt_session_create(out_session: *mut *mut RawSession, out_error: *mut RawError) -> i32;
    fn fc_occt_session_destroy(session: *mut RawSession);
    fn fc_occt_bytes_data(bytes: *const RawBytes) -> *const u8;
    fn fc_occt_bytes_len(bytes: *const RawBytes) -> usize;
    fn fc_occt_bytes_free(bytes: *mut RawBytes);
    fn fc_occt_mesh_view(mesh: *const RawMeshHandle, out_view: *mut RawMeshView);
    fn fc_occt_mesh_free(mesh: *mut RawMeshHandle);
    fn fc_occt_check_solid_properties(
        count: usize,
        minimum_volume: f64,
        valid: i32,
        free_shapes: i32,
        null_shape: i32,
        operation: *const c_char,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_validate_solid_structure(
        session: *mut RawSession,
        shape: u64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_solid_properties(
        session: *mut RawSession,
        shape: u64,
        count: *mut usize,
        minimum_volume: *mut f64,
        valid: *mut i32,
        free_shapes: *mut i32,
        null_shape: *mut i32,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_rib(
        session: *mut RawSession,
        target: u64,
        plane: *const Plane,
        lines: *const Segment,
        count: usize,
        negative: f64,
        positive: f64,
        draft: f64,
        cancel: Option<CancelFn>,
        context: *mut c_void,
        shape: *mut u64,
        tool: *mut u64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_boss(
        session: *mut RawSession,
        target: u64,
        plane: *const Plane,
        points: *const [f64; 2],
        count: usize,
        reversed: i32,
        diameter: f64,
        bore: f64,
        fillet: f64,
        draft: f64,
        limit: *const f64,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out: *mut u64,
        tool: *mut u64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_split(
        session: *mut RawSession,
        target: u64,
        origin: *const f64,
        normal: *const f64,
        side: i32,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out: *mut u64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_scale(
        session: *mut RawSession,
        target: u64,
        rows: *const f64,
        out: *mut u64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_transform(
        session: *mut RawSession,
        target: u64,
        rows: *const f64,
        out: *mut u64,
        error: *mut RawError,
    ) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn fc_occt_keep_solids(
        session: *mut RawSession,
        target: u64,
        faces: *const u64,
        offsets: *const usize,
        family_count: usize,
        owner_counts: *mut usize,
        out_shape: *mut u64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_solid_count(
        session: *mut RawSession,
        shape: u64,
        count: *mut usize,
        error: *mut RawError,
    ) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn fc_occt_extrude(
        session: *mut RawSession,
        plane: *const Plane,
        segments: *const Segment,
        segment_count: usize,
        loop_segment_counts: *const usize,
        loop_count: usize,
        region_loop_counts: *const usize,
        region_count: usize,
        base_offset: f64,
        top_offset: f64,
        boolean_tool: i32,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        out_error: *mut RawError,
    ) -> i32;
    fn fc_occt_analytic_edge_v2(
        session: *mut RawSession,
        shape: u64,
        edge: u64,
        vertices: *mut u64,
        data: *mut f64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_edge_polyline(
        session: *mut RawSession,
        shape: u64,
        edge: u64,
        deflection: f64,
        points: *mut f64,
        capacity: usize,
        count: *mut usize,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_vertex_point(
        session: *mut RawSession,
        shape: u64,
        vertex: u64,
        point: *mut f64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_extrude_to_face(
        session: *mut RawSession,
        plane: *const Plane,
        segments: *const Segment,
        segment_count: usize,
        loops: *const usize,
        loop_count: usize,
        regions: *const usize,
        region_count: usize,
        shape: u64,
        ids: *const u64,
        count: usize,
        offset: f64,
        sign: f64,
        linear: f64,
        angular: f64,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_extrude_to_next(
        session: *mut RawSession,
        plane: *const Plane,
        segments: *const Segment,
        segment_count: usize,
        loops: *const usize,
        loop_count: usize,
        regions: *const usize,
        region_count: usize,
        target: u64,
        sign: f64,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_helix(
        session: *mut RawSession,
        plane: *const Plane,
        segments: *const Segment,
        segment_count: usize,
        origin: *const f64,
        direction: *const f64,
        start: *const f64,
        pitch: f64,
        turns: f64,
        left_handed: i32,
        reversed: i32,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        out_error: *mut RawError,
    ) -> i32;

    fn fc_occt_pipe(
        session: *mut RawSession,
        plane: *const Plane,
        section: *const Segment,
        count: usize,
        width: usize,
        runs: *const f64,
        length: usize,
        closed: i32,
        cancel: Option<CancelFn>,
        context: *mut c_void,
        out_shape: *mut u64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_sweep_path(
        session: *mut RawSession,
        planes: *const Plane,
        section: *const Segment,
        section_count: usize,
        path: *const Segment,
        path_count: usize,
        section_lengths: *const usize,
        closed: i32,
        mitres: *const f64,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        out_error: *mut RawError,
    ) -> i32;

    fn fc_occt_join_walls(
        session: *mut RawSession,
        parts: *const u64,
        count: usize,
        closed: i32,
        crossing: i32,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        out_error: *mut RawError,
    ) -> i32;

    fn fc_occt_loft(
        session: *mut RawSession,
        planes: *const Plane,
        segments: *const Segment,
        segment_count: usize,
        section_lengths: *const usize,
        section_count: usize,
        ruled: i32,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        out_error: *mut RawError,
    ) -> i32;

    fn fc_occt_revolve(
        session: *mut RawSession,
        plane: *const Plane,
        segments: *const Segment,
        segment_count: usize,
        loop_segment_counts: *const usize,
        loop_count: usize,
        region_loop_counts: *const usize,
        region_count: usize,
        axis_origin: *const f64,
        axis_direction: *const f64,
        angle: f64,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        out_error: *mut RawError,
    ) -> i32;

    fn fc_occt_face_plane(
        session: *mut RawSession,
        shape: u64,
        face: u64,
        out_origin: *mut f64,
        out_normal: *mut f64,
        out_area: *mut f64,
        out_error: *mut RawError,
    ) -> i32;
    fn fc_occt_turn_section(
        session: *mut RawSession,
        shape: u64,
        face: u64,
        out: *mut f64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_outer_faces(
        session: *mut RawSession,
        shape: u64,
        faces: *const u64,
        count: usize,
        cancel: Option<CancelFn>,
        context: *mut c_void,
        out: *mut i32,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_surface_axis(
        session: *mut RawSession,
        shape: u64,
        face: u64,
        out_origin: *mut f64,
        out_direction: *mut f64,
        out_error: *mut RawError,
    ) -> i32;
    fn fc_occt_pattern_axis(
        session: *mut RawSession,
        shape: u64,
        edge: u64,
        rotation: i32,
        axis: *mut f64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_boolean(
        session: *mut RawSession,
        kind: i32,
        target: u64,
        tools: *const u64,
        tool_count: usize,
        simplify: i32,
        pattern: *const RawPattern,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        out_removed_volume: *mut f64,
        out_error: *mut RawError,
    ) -> i32;

    fn fc_occt_sub_shape_count(
        session: *mut RawSession,
        shape: u64,
        out_count: *mut usize,
        out_error: *mut RawError,
    ) -> i32;

    fn fc_occt_between(
        session: *mut RawSession,
        elements: *const Element,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out: *mut RawBetween,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_measure(
        session: *mut RawSession,
        shape: u64,
        kind: i32,
        index: u64,
        out: *mut Properties,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_shape_stats(
        session: *mut RawSession,
        shape: u64,
        out_face_count: *mut u64,
        out_volume: *mut f64,
        out_error: *mut RawError,
    ) -> i32;
    fn fc_occt_face_surface(
        session: *mut RawSession,
        shape: u64,
        face: u64,
        out_kind: *mut i32,
        out_radius: *mut f64,
        out_error: *mut RawError,
    ) -> i32;
    fn fc_occt_cylinder_axis(
        session: *mut RawSession,
        shape: u64,
        face: u64,
        out_origin: *mut f64,
        out_direction: *mut f64,
        out_error: *mut RawError,
    ) -> i32;
    fn fc_occt_encode_shape(
        session: *mut RawSession,
        shape: u64,
        out_bytes: *mut *mut RawBytes,
        out_error: *mut RawError,
    ) -> i32;
    fn fc_occt_decode_shape(
        session: *mut RawSession,
        bytes: *const u8,
        length: usize,
        out_shape: *mut u64,
        out_error: *mut RawError,
    ) -> i32;
    fn fc_occt_write_step(
        session: *mut RawSession,
        products: *const StepProduct,
        count: usize,
        sources: *const StepSource,
        imports: usize,
        unit: *const c_char,
        timestamp: *const c_char,
        system: *const c_char,
        out_buffer: *mut *mut RawBytes,
        out_error: *mut RawError,
    ) -> i32;

    fn fc_occt_import_parts(
        session: *mut RawSession,
        bytes: *const u8,
        length: usize,
        out_buffer: *mut *mut RawBytes,
        out_error: *mut RawError,
    ) -> i32;
    fn fc_occt_part_faces(
        session: *mut RawSession,
        shape: u64,
        out: *mut u32,
        count: usize,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_import_step(
        session: *mut RawSession,
        bytes: *const u8,
        length: usize,
        out_buffer: *mut *mut RawBytes,
        out_error: *mut RawError,
    ) -> i32;

    #[allow(clippy::too_many_arguments)]
    fn fc_occt_fillet_edges(
        session: *mut RawSession,
        target: u64,
        edges: *const u64,
        edge_count: usize,
        radius: f64,
        variable: *const VariableFillet,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        out_removed_volume: *mut f64,
        out_error: *mut RawError,
    ) -> i32;

    #[allow(clippy::too_many_arguments)]
    fn fc_occt_chamfer_edges(
        session: *mut RawSession,
        target: u64,
        edges: *const u64,
        edge_count: usize,
        distance: f64,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        out_removed_volume: *mut f64,
        out_error: *mut RawError,
    ) -> i32;

    fn fc_occt_fillet_all(
        session: *mut RawSession,
        shape: u64,
        radius: f64,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        out_error: *mut RawError,
    ) -> i32;

    #[cfg(test)]
    fn fc_occt_check_shell_member(
        solid_count: usize,
        opening_kept: i32,
        require_loss: i32,
        volume_before: f64,
        removed_volume: f64,
        error: *mut RawError,
    ) -> i32;

    fn fc_occt_delete_faces(
        session: *mut RawSession,
        shape: u64,
        faces: *const u64,
        count: usize,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        out_removed_volume: *mut f64,
        out_error: *mut RawError,
    ) -> i32;
    fn fc_occt_thread_cylinder(
        session: *mut RawSession,
        shape: u64,
        face: u64,
        geometry: *mut f64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_snap(
        session: *mut RawSession,
        base: u64,
        base_face: u64,
        target: u64,
        target_face: u64,
        ledge: i32,
        dimensions: *const f64,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        removed: *mut f64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_grid(
        session: *mut RawSession,
        stock: u64,
        face: u64,
        sides: u32,
        size: f64,
        wall: f64,
        margin: f64,
        depth: f64,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        removed: *mut f64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_joint(
        session: *mut RawSession,
        base: u64,
        base_face: u64,
        target: u64,
        target_face: u64,
        dimensions: *const f64,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        removed: *mut f64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_lip(
        session: *mut RawSession,
        rim: u64,
        rim_face: u64,
        target: u64,
        target_face: u64,
        height: f64,
        thickness: f64,
        clearance: f64,
        draft: f64,
        fillet: f64,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        removed: *mut f64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_thread(
        session: *mut RawSession,
        shape: u64,
        face: u64,
        size: f64,
        pitch: f64,
        length: f64,
        gap: f64,
        left: i32,
        reverse: i32,
        chamfer: i32,
        cosmetic: i32,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        removed: *mut f64,
        error: *mut RawError,
    ) -> i32;
    fn fc_occt_move_faces(
        session: *mut RawSession,
        shape: u64,
        faces: *const u64,
        count: usize,
        distance: f64,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        out_removed_volume: *mut f64,
        out_problem_face: *mut u64,
        out_error: *mut RawError,
    ) -> i32;

    fn fc_occt_draft(
        session: *mut RawSession,
        shape: u64,
        faces: *const u64,
        count: usize,
        plane: *const Plane,
        reversed: i32,
        angle: f64,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        out_removed_volume: *mut f64,
        out_problem_face: *mut u64,
        out_error: *mut RawError,
    ) -> i32;

    #[allow(clippy::too_many_arguments)]
    fn fc_occt_shell(
        session: *mut RawSession,
        shape: u64,
        thickness: f64,
        outward: i32,
        open_faces: *const u64,
        open_face_count: usize,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_shape: *mut u64,
        out_removed_volume: *mut f64,
        out_error: *mut RawError,
    ) -> i32;

    fn fc_occt_shape_is_valid(
        session: *mut RawSession,
        shape: u64,
        out_valid: *mut u8,
        out_error: *mut RawError,
    ) -> i32;

    #[allow(clippy::too_many_arguments)]
    fn fc_occt_tessellate(
        session: *mut RawSession,
        shape: u64,
        linear_deflection: f64,
        angular_deflection: f64,
        relative: u8,
        viewport: u8,
        cancel: Option<CancelFn>,
        cancel_context: *mut c_void,
        out_mesh: *mut *mut RawMeshHandle,
        out_error: *mut RawError,
    ) -> i32;

    fn fc_occt_encode_shape_named(
        session: *mut RawSession,
        shape: u64,
        sub_shapes: *const u64,
        sub_shape_count: usize,
        out_slots: *mut u32,
        out_bytes: *mut *mut RawBytes,
        out_error: *mut RawError,
    ) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn fc_occt_decode_shape_named(
        session: *mut RawSession,
        bytes: *const u8,
        length: usize,
        slots: *const u32,
        slot_count: usize,
        out_shape: *mut u64,
        out_sub_shapes: *mut u64,
        out_sub_kinds: *mut i32,
        out_error: *mut RawError,
    ) -> i32;
    fn fc_occt_release_shape(session: *mut RawSession, shape: u64);
    #[cfg(fcad_memory_stress)]
    fn fc_occt_process_shape_count() -> usize;
    fn fc_occt_live_shape_count(session: *const RawSession) -> usize;
}

/// Asks the token whether the caller wants to stop.
///
/// Called by C++, so it must not unwind: an atomic load cannot panic, and
/// nothing else happens here.
extern "C" fn cancel_trampoline(context: *mut c_void) -> i32 {
    if context.is_null() {
        return 0;
    }
    // SAFETY: `context` is the `&CancelToken` handed to the call below, which
    // outlives it — the bridge only invokes this during that call.
    let token = unsafe { &*(context as *const CancelToken) };
    i32::from(token.is_cancelled())
}

fn interpret(status: i32, error: &RawError, what: &str) -> Result<()> {
    match status {
        STATUS_OK => Ok(()),
        STATUS_CANCELLED => Err(CadError::Cancelled),
        STATUS_TOPOLOGY => Err(CadError::topology(format!("{what}: {}", error.text()))),
        STATUS_INVALID_INPUT => Err(CadError::input(format!("{what}: {}", error.text()))),
        STATUS_UNSUPPORTED => Err(CadError::unsupported(format!("{what}: {}", error.text()))),
        STATUS_KERNEL | STATUS_UNKNOWN_HANDLE => {
            Err(CadError::kernel(format!("{what}: {}", error.text())))
        }
        STATUS_INCOMPLETE_FACE_TESSELLATION => Err(CadError::kernel_because(
            format!("{what}: {}", error.text()),
            TessellationRefusal::IncompleteFace,
        )),
        STATUS_INTERNAL => Err(CadError::kernel(format!(
            "{what}: the bridge caught an exception it could not identify: {}",
            error.text()
        ))),
        other => Err(CadError::kernel(format!(
            "{what}: the bridge returned an unknown status {other}"
        ))),
    }
}

/// The Open CASCADE version the bridge was compiled against.
pub(crate) fn version() -> String {
    // SAFETY: the bridge returns a pointer to static storage.
    let raw = unsafe { fc_occt_version() };
    if raw.is_null() {
        return "unknown".to_owned();
    }
    // SAFETY: static, NUL-terminated, never freed.
    unsafe { CStr::from_ptr(raw) }
        .to_string_lossy()
        .into_owned()
}

/// An owned Open CASCADE session.
#[derive(Debug)]
pub(crate) struct Session {
    raw: *mut RawSession,
}

/// A mesh exactly as the bridge produced it, before any naming is attached.
pub(crate) struct RawMesh {
    pub(crate) positions: Vec<f32>,
    pub(crate) normals: Vec<f32>,
    pub(crate) indices: Vec<u32>,
    pub(crate) face_shapes: Vec<u64>,
    pub(crate) face_first: Vec<u32>,
    pub(crate) face_index_count: Vec<u32>,
    /// Two vertex indices per segment, into the same vertices as `indices`.
    pub(crate) edge_segments: Vec<u32>,
    pub(crate) edge_shapes: Vec<u64>,
    pub(crate) edge_first_segment: Vec<u32>,
    pub(crate) edge_segment_count: Vec<u32>,
    /// Packed position indices, referenced by the vertex runs below.
    pub(crate) vertex_occurrences: Vec<u32>,
    pub(crate) vertex_shapes: Vec<u64>,
    pub(crate) vertex_first: Vec<u32>,
    pub(crate) vertex_occurrence_count: Vec<u32>,
}

/// Mirrors `FcOcctMeshView`; the field order is the ABI and must not be
/// rearranged.
#[repr(C)]
struct RawMeshView {
    positions: *const f32,
    normals: *const f32,
    vertex_count: usize,
    indices: *const u32,
    index_count: usize,
    face_shapes: *const u64,
    face_first: *const u32,
    face_index_count: *const u32,
    face_count: usize,
    edge_segments: *const u32,
    edge_segment_count: usize,
    edge_shapes: *const u64,
    edge_first_segment: *const u32,
    edge_segment_counts: *const u32,
    edge_count: usize,
    vertex_occurrences: *const u32,
    vertex_occurrence_count: usize,
    vertex_shapes: *const u64,
    vertex_first: *const u32,
    vertex_occurrence_counts: *const u32,
    topological_vertex_count: usize,
}

impl RawMeshView {
    fn zeroed() -> Self {
        Self {
            positions: std::ptr::null(),
            normals: std::ptr::null(),
            vertex_count: 0,
            indices: std::ptr::null(),
            index_count: 0,
            face_shapes: std::ptr::null(),
            face_first: std::ptr::null(),
            face_index_count: std::ptr::null(),
            face_count: 0,
            edge_segments: std::ptr::null(),
            edge_segment_count: 0,
            edge_shapes: std::ptr::null(),
            edge_first_segment: std::ptr::null(),
            edge_segment_counts: std::ptr::null(),
            edge_count: 0,
            vertex_occurrences: std::ptr::null(),
            vertex_occurrence_count: 0,
            vertex_shapes: std::ptr::null(),
            vertex_first: std::ptr::null(),
            vertex_occurrence_counts: std::ptr::null(),
            topological_vertex_count: 0,
        }
    }
}

/// Copies `len` elements from a C++ vector view into a Rust `Vec`.
///
/// An empty C++ vector may yield a null `data()` pointer, which must not be
/// passed to `std::slice::from_raw_parts`.
unsafe fn copy_raw_slice<T: Copy>(ptr: *const T, len: usize, what: &str) -> Result<Vec<T>> {
    if len == 0 {
        return Ok(Vec::new());
    }
    if ptr.is_null() {
        return Err(CadError::kernel(format!(
            "{what}: the bridge reported {len} elements with a null pointer"
        )));
    }
    // SAFETY: `ptr` is non-null and the caller guarantees it points to `len`
    // initialized elements valid for the duration of this copy.
    Ok(unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec())
}

struct OwnedBytes(*mut RawBytes);

impl OwnedBytes {
    fn to_vec(&self, what: &str) -> Result<Vec<u8>> {
        if self.0.is_null() {
            return Err(CadError::kernel(format!(
                "{what}: the bridge reported success with no byte handle"
            )));
        }
        // SAFETY: `self.0` is a live handle owned by `self`.
        let len = unsafe { fc_occt_bytes_len(self.0) };
        let ptr = unsafe { fc_occt_bytes_data(self.0) };
        // SAFETY: `ptr` and `len` come from the same live `FcOcctBytes` handle.
        unsafe { copy_raw_slice(ptr, len, what) }
    }
}

impl Drop for OwnedBytes {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was returned by the bridge and has not been freed.
            unsafe { fc_occt_bytes_free(self.0) };
        }
    }
}

struct OwnedMesh(*mut RawMeshHandle);

impl OwnedMesh {
    fn to_raw_mesh(&self) -> Result<RawMesh> {
        const WHAT: &str = "reading a tessellation";
        if self.0.is_null() {
            return Err(CadError::kernel(format!(
                "{WHAT}: the bridge reported success with no mesh handle"
            )));
        }
        let mut view = RawMeshView::zeroed();
        // SAFETY: `self.0` is a live handle and `view` is writable.
        unsafe { fc_occt_mesh_view(self.0, &mut view) };

        let coordinates = view
            .vertex_count
            .checked_mul(3)
            .ok_or_else(|| CadError::kernel("the tessellation vertex count overflows usize"))?;
        let segment_indices = view
            .edge_segment_count
            .checked_mul(2)
            .ok_or_else(|| CadError::kernel("the tessellation segment count overflows usize"))?;

        // SAFETY: every pointer and length in `view` borrows from `self.0`,
        // which stays alive until after this function returns and `self` drops.
        unsafe {
            Ok(RawMesh {
                positions: copy_raw_slice(view.positions, coordinates, WHAT)?,
                normals: copy_raw_slice(view.normals, coordinates, WHAT)?,
                indices: copy_raw_slice(view.indices, view.index_count, WHAT)?,
                face_shapes: copy_raw_slice(view.face_shapes, view.face_count, WHAT)?,
                face_first: copy_raw_slice(view.face_first, view.face_count, WHAT)?,
                face_index_count: copy_raw_slice(view.face_index_count, view.face_count, WHAT)?,
                edge_segments: copy_raw_slice(view.edge_segments, segment_indices, WHAT)?,
                edge_shapes: copy_raw_slice(view.edge_shapes, view.edge_count, WHAT)?,
                edge_first_segment: copy_raw_slice(view.edge_first_segment, view.edge_count, WHAT)?,
                edge_segment_count: copy_raw_slice(
                    view.edge_segment_counts,
                    view.edge_count,
                    WHAT,
                )?,
                vertex_occurrences: copy_raw_slice(
                    view.vertex_occurrences,
                    view.vertex_occurrence_count,
                    WHAT,
                )?,
                vertex_shapes: copy_raw_slice(
                    view.vertex_shapes,
                    view.topological_vertex_count,
                    WHAT,
                )?,
                vertex_first: copy_raw_slice(
                    view.vertex_first,
                    view.topological_vertex_count,
                    WHAT,
                )?,
                vertex_occurrence_count: copy_raw_slice(
                    view.vertex_occurrence_counts,
                    view.topological_vertex_count,
                    WHAT,
                )?,
            })
        }
    }
}

impl Drop for OwnedMesh {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was returned by the bridge and has not been freed.
            unsafe { fc_occt_mesh_free(self.0) };
        }
    }
}

impl Session {
    pub(crate) fn write_step(
        &mut self,
        products: &[Option<u64>],
        model: &ferritecad_kernel::StepModel<'_>,
    ) -> Result<Vec<u8>> {
        use std::ffi::CString;
        let text = |s: &str| {
            CString::new(s).map_err(|_| CadError::input("STEP text contains a null character"))
        };
        let unit = text(model.unit.symbol())?;
        let timestamp = text(model.modified_at)?;
        let system = text(concat!("FerriteCAD ", env!("CARGO_PKG_VERSION")))?;
        let names = model
            .products
            .iter()
            .map(|p| {
                Ok((
                    text(&p.name)?,
                    text(&p.instance)?,
                    text(p.material.as_ref().map_or("", |m| m.name()))?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        let entries: Vec<_> = products
            .iter()
            .zip(&names)
            .zip(&model.products)
            .map(
                |((shape, (name, instance, material)), product)| StepProduct {
                    material: material.as_ptr(),
                    density_kg_m3: product.material.as_ref().map_or(0., |m| m.density_kg_m3()),
                    shape: shape.unwrap_or(0),
                    name: name.as_ptr(),
                    instance: instance.as_ptr(),
                    parent: product.parent.unwrap_or(usize::MAX),
                    placement: product.placement,
                    colour: product.colour.unwrap_or([-1.; 3]),
                },
            )
            .collect();
        let sources: Vec<_> = model
            .sources
            .iter()
            .map(|s| StepSource {
                bytes: s.as_ptr(),
                length: s.len(),
            })
            .collect();
        let mut handle = std::ptr::null_mut();
        let mut error = RawError::empty();
        // SAFETY: The arrays, source buffers and terminated strings outlive
        // the call. OwnedBytes takes the sole reference to the result.
        let status = unsafe {
            fc_occt_write_step(
                self.raw,
                entries.as_ptr(),
                entries.len(),
                sources.as_ptr(),
                sources.len(),
                unit.as_ptr(),
                timestamp.as_ptr(),
                system.as_ptr(),
                &mut handle,
                &mut error,
            )
        };
        let owned = OwnedBytes(handle);
        const WHAT: &str = "writing a STEP file";
        interpret(status, &error, WHAT)?;
        owned.to_vec(WHAT)
    }
}

impl Session {
    pub(crate) fn new() -> Result<Self> {
        let mut raw: *mut RawSession = std::ptr::null_mut();
        let mut error = RawError::empty();
        // SAFETY: both out-parameters are valid for the call.
        let status = unsafe { fc_occt_session_create(&mut raw, &mut error) };
        interpret(status, &error, "creating an Open CASCADE session")?;

        if raw.is_null() {
            return Err(CadError::kernel(
                "the bridge reported success but produced no session",
            ));
        }
        Ok(Self { raw })
    }

    pub(crate) fn validate_solid_structure(&mut self, shape: u64) -> Result<()> {
        let mut error = RawError::empty();
        // SAFETY: the session is live and the error output is writable.
        let status = unsafe { fc_occt_validate_solid_structure(self.raw, shape, &mut error) };
        interpret(status, &error, "checking cached result structure")
    }

    pub(crate) fn solid_properties(
        &mut self,
        shape: u64,
    ) -> Result<(usize, f64, bool, bool, bool)> {
        let mut null = 0;
        let (mut count, mut volume, mut valid, mut free) = (0, 0., 0, 0);
        let mut error = RawError::empty();
        // SAFETY: each output is writable for its declared type; the session is live.
        let status = unsafe {
            fc_occt_solid_properties(
                self.raw,
                shape,
                &mut count,
                &mut volume,
                &mut valid,
                &mut free,
                &mut null,
                &mut error,
            )
        };
        interpret(status, &error, "checking every solid in a result")?;
        Ok((count, volume, valid != 0, free != 0, null != 0))
    }

    pub(crate) fn rib(
        &mut self,
        target: u64,
        plane: &Plane,
        lines: &[Segment],
        request: &ferritecad_kernel::RibRequest,
        keep_tool: bool,
        cancel: &CancelToken,
    ) -> Result<(u64, Option<u64>)> {
        let mut tool = 0;
        let mut shape = 0;
        let mut error = RawError::empty();
        // SAFETY: all arrays and the cancellation token outlive the synchronous call.
        let status = unsafe {
            fc_occt_rib(
                self.raw,
                target,
                plane,
                lines.as_ptr(),
                lines.len(),
                request.offsets[0],
                request.offsets[1],
                request.draft,
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut shape,
                if keep_tool {
                    &mut tool
                } else {
                    std::ptr::null_mut()
                },
                &mut error,
            )
        };
        interpret(status, &error, "building a rib")?;
        Ok((shape, keep_tool.then_some(tool)))
    }
    pub(crate) fn boss(
        &mut self,
        target: u64,
        plane: &Plane,
        request: &ferritecad_kernel::BossRequest,
        keep_tool: bool,
        cancel: &CancelToken,
    ) -> Result<(u64, Option<u64>)> {
        let mut tool = 0;
        let points = request
            .centres
            .iter()
            .map(|(_, p)| [p.x, p.y])
            .collect::<Vec<_>>();
        let p = request.limit.point();
        let n = request.limit.normal();
        let limit = [p.x, p.y, p.z, n.x, n.y, n.z];
        let mut shape = 0;
        let mut error = RawError::empty();
        // SAFETY: the points, limit, plane, cancellation token and output storage
        // all outlive this synchronous call.
        let status = unsafe {
            fc_occt_boss(
                self.raw,
                target,
                plane,
                points.as_ptr(),
                points.len(),
                i32::from(request.reversed),
                request.diameter,
                request.bore,
                request.fillet,
                request.draft,
                limit.as_ptr(),
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut shape,
                if keep_tool {
                    &mut tool
                } else {
                    std::ptr::null_mut()
                },
                &mut error,
            )
        };
        interpret(status, &error, "building bosses")?;
        Ok((shape, keep_tool.then_some(tool)))
    }

    pub(crate) fn split(
        &mut self,
        target: u64,
        origin: [f64; 3],
        normal: [f64; 3],
        side: i32,
        cancel: &CancelToken,
    ) -> Result<u64> {
        let mut shape = 0;
        let mut error = RawError::empty();
        // SAFETY: both triplets, the token and the output storage outlive this synchronous call.
        let status = unsafe {
            fc_occt_split(
                self.raw,
                target,
                origin.as_ptr(),
                normal.as_ptr(),
                side,
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut shape,
                &mut error,
            )
        };
        interpret(status, &error, "splitting a body")?;
        Ok(shape)
    }

    pub(crate) fn scale(&mut self, target: u64, rows: &[[f64; 4]; 3]) -> Result<u64> {
        let mut shape = 0;
        let mut error = RawError::empty();
        // SAFETY: the matrix is contiguous and all pointers outlive the call.
        let status = unsafe {
            fc_occt_scale(
                self.raw,
                target,
                rows.as_flattened().as_ptr(),
                &mut shape,
                &mut error,
            )
        };
        interpret(status, &error, "scaling a body")?;
        Ok(shape)
    }

    pub(crate) fn transform(&mut self, target: u64, rows: &[[f64; 4]; 3]) -> Result<u64> {
        let mut shape = 0;
        let mut error = RawError::empty();
        // SAFETY: the matrix is contiguous and all pointers outlive the call.
        let status = unsafe {
            fc_occt_transform(
                self.raw,
                target,
                rows.as_flattened().as_ptr(),
                &mut shape,
                &mut error,
            )
        };
        interpret(status, &error, "moving a body")?;
        Ok(shape)
    }

    pub(crate) fn keep_solids(
        &mut self,
        target: u64,
        families: &[Vec<u64>],
    ) -> Result<(u64, Vec<usize>)> {
        let faces: Vec<_> = families.iter().flatten().copied().collect();
        let mut offsets = vec![0];
        for family in families {
            offsets.push(offsets.last().copied().unwrap_or(0) + family.len());
        }
        let mut counts = vec![0; families.len()];
        let mut shape = 0;
        let mut error = RawError::empty();
        // SAFETY: offsets partitions faces; all input/output arrays live across this call.
        let status = unsafe {
            fc_occt_keep_solids(
                self.raw,
                target,
                faces.as_ptr(),
                offsets.as_ptr(),
                families.len(),
                counts.as_mut_ptr(),
                &mut shape,
                &mut error,
            )
        };
        interpret(status, &error, "selecting solids by face membership")?;
        Ok((shape, counts))
    }

    pub(crate) fn solid_count(&mut self, shape: u64) -> Result<usize> {
        let mut count = 0;
        let mut error = RawError::empty();
        // SAFETY: the session and output pointers live across this noexcept call.
        let status = unsafe { fc_occt_solid_count(self.raw, shape, &mut count, &mut error) };
        interpret(status, &error, "counting solids")?;
        Ok(count)
    }

    pub(crate) fn analytic_edge(&mut self, shape: u64, edge: u64) -> Result<([u64; 2], [f64; 12])> {
        let mut ends = [0; 2];
        let mut data = [0.; 12];
        let mut error = RawError::empty();
        // SAFETY: both arrays have the exact output lengths of the noexcept bridge.
        let status = unsafe {
            fc_occt_analytic_edge_v2(
                self.raw,
                shape,
                edge,
                ends.as_mut_ptr(),
                data.as_mut_ptr(),
                &mut error,
            )
        };
        interpret(status, &error, "reading an analytic edge")?;
        Ok((ends, data))
    }

    pub(crate) fn edge_polyline(
        &mut self,
        shape: u64,
        edge: u64,
        deflection: f64,
    ) -> Result<Vec<[f64; 3]>> {
        let read = |points: &mut [[f64; 3]]| -> Result<usize> {
            let mut count = 0;
            let mut error = RawError::empty();
            let data = if points.is_empty() {
                std::ptr::null_mut()
            } else {
                points.as_mut_ptr().cast()
            };
            // SAFETY: null counts only. The bridge checks capacity in triples
            // before each write and never retains these stack or slice pointers.
            let status = unsafe {
                fc_occt_edge_polyline(
                    self.raw,
                    shape,
                    edge,
                    deflection,
                    data,
                    points.len(),
                    &mut count,
                    &mut error,
                )
            };
            interpret(status, &error, "sampling a contour edge")?;
            Ok(count)
        };
        let count = read(&mut [])?;
        let mut points = vec![[0.; 3]; count];
        if read(&mut points)? != count {
            return Err(CadError::kernel("contour edge changed while reading it"));
        }
        Ok(points)
    }

    pub(crate) fn vertex_point(&mut self, shape: u64, vertex: u64) -> Result<[f64; 3]> {
        let mut point = [0.; 3];
        let mut error = RawError::empty();
        // SAFETY: outputs are writable for three doubles and one error; the bridge is noexcept.
        let status = unsafe {
            fc_occt_vertex_point(self.raw, shape, vertex, point.as_mut_ptr(), &mut error)
        };
        interpret(status, &error, "reading a vertex point")?;
        Ok(point)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn extrude_limited(
        &mut self,
        plane: &Plane,
        segments: &[Segment],
        partition: ProfilePartition<'_>,
        shape: u64,
        end: EndLimit,
        sign: f64,
        context: &ferritecad_kernel::OperationContext,
    ) -> Result<u64> {
        let mut output = 0;
        let mut error = RawError::empty();
        let tolerance = context.tolerance();
        // SAFETY: input slices and the cancellation token live throughout the call;
        // output pointers are writable and the bridge catches every exception.
        let status = unsafe {
            match end {
                EndLimit::Face(faces, offset) => fc_occt_extrude_to_face(
                    self.raw,
                    plane,
                    segments.as_ptr(),
                    segments.len(),
                    partition.loops.as_ptr(),
                    partition.loops.len(),
                    partition.regions.as_ptr(),
                    partition.regions.len(),
                    shape,
                    faces.as_ptr(),
                    faces.len(),
                    offset,
                    sign,
                    tolerance.linear(),
                    tolerance.angular(),
                    Some(cancel_trampoline),
                    context.cancel() as *const CancelToken as *mut c_void,
                    &mut output,
                    &mut error,
                ),
                EndLimit::Next => fc_occt_extrude_to_next(
                    self.raw,
                    plane,
                    segments.as_ptr(),
                    segments.len(),
                    partition.loops.as_ptr(),
                    partition.loops.len(),
                    partition.regions.as_ptr(),
                    partition.regions.len(),
                    shape,
                    sign,
                    Some(cancel_trampoline),
                    context.cancel() as *const CancelToken as *mut c_void,
                    &mut output,
                    &mut error,
                ),
            }
        };
        interpret(
            status,
            &error,
            match end {
                EndLimit::Next => "extruding up to next",
                EndLimit::Face(..) => "extruding to a face",
            },
        )?;
        Ok(output)
    }

    /// Region counts partition loops; loop counts partition segments.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn extrude(
        &mut self,
        plane: &Plane,
        segments: &[Segment],
        partition: ProfilePartition<'_>,
        base_offset: f64,
        top_offset: f64,
        boolean_tool: bool,
        cancel: &CancelToken,
    ) -> Result<u64> {
        let ProfilePartition {
            loops: loop_segment_counts,
            regions,
        } = partition;
        if loop_segment_counts.is_empty() {
            return Err(CadError::input("a region is bounded by at least one loop"));
        }
        let partitioned: Option<usize> = loop_segment_counts
            .iter()
            .try_fold(0usize, |total, length| total.checked_add(*length));
        if partitioned
            != Some(
                segments
                    .iter()
                    .take_while(|s| !matches!(s.kind, SPLINE_POLE | SPLINE_LAST))
                    .count(),
            )
        {
            return Err(CadError::input(format!(
                "the loop lengths {loop_segment_counts:?} do not partition {} profile segments",
                segments.len()
            )));
        }

        let mut shape = 0u64;
        let mut error = RawError::empty();

        // The token is borrowed for exactly the duration of the call, which is
        // the only time the bridge may invoke the trampoline.
        let context = cancel as *const CancelToken as *mut c_void;

        // SAFETY: both slices are non-empty and live across the call, and the
        // lengths were just checked to partition the segments exactly; the
        // out-parameters are valid; the bridge is noexcept.
        let status = unsafe {
            fc_occt_extrude(
                self.raw,
                plane,
                segments.as_ptr(),
                segments.len(),
                loop_segment_counts.as_ptr(),
                loop_segment_counts.len(),
                regions.as_ptr(),
                regions.len(),
                base_offset,
                top_offset,
                i32::from(boolean_tool),
                Some(cancel_trampoline),
                context,
                &mut shape,
                &mut error,
            )
        };
        interpret(status, &error, "extruding a profile")?;
        Ok(shape)
    }

    pub(crate) fn helix(
        &mut self,
        plane: &Plane,
        segments: &[Segment],
        axis: ([f64; 3], [f64; 3]),
        request: &ferritecad_kernel::HelixRequest,
        cancel: &CancelToken,
    ) -> Result<u64> {
        let mut shape = 0;
        let mut error = RawError::empty();
        let p = request.profile.plane().to_model(request.spine_start)?;
        let start = [p.x, p.y, p.z];
        // SAFETY: three coordinates per vector. The slice, vectors and
        // cancellation token remain live until the synchronous call returns.
        let status = unsafe {
            fc_occt_helix(
                self.raw,
                plane,
                segments.as_ptr(),
                segments.len(),
                axis.0.as_ptr(),
                axis.1.as_ptr(),
                start.as_ptr(),
                request.pitch,
                request.turns,
                i32::from(request.left_handed),
                i32::from(request.reversed),
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut shape,
                &mut error,
            )
        };
        interpret(status, &error, "building a helix")?;
        Ok(shape)
    }

    pub(crate) fn pipe(
        &mut self,
        plane: Plane,
        section: &[Segment],
        width: usize,
        runs: &[[f64; 10]],
        closed: bool,
        cancel: &CancelToken,
    ) -> Result<u64> {
        let mut shape = 0;
        let mut error = RawError::empty();
        // SAFETY: lengths count live section records and ten-double run records.
        // The token and both outputs live through the synchronous call.
        let status = unsafe {
            fc_occt_pipe(
                self.raw,
                &plane,
                section.as_ptr(),
                section.len(),
                width,
                runs.as_flattened().as_ptr(),
                runs.len(),
                i32::from(closed),
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut shape,
                &mut error,
            )
        };
        interpret(status, &error, "building a Pipe")?;
        Ok(shape)
    }

    pub(crate) fn sweep_path(
        &mut self,
        planes: &[Plane; 2],
        wires: [&[Segment]; 2],
        lengths: [usize; 2],
        closed: bool,
        mitres: &[[f64; 2]],
        cancel: &CancelToken,
    ) -> Result<u64> {
        let mut shape = 0;
        let mut error = RawError::empty();
        let cuts = if mitres.is_empty() {
            std::ptr::null()
        } else {
            if mitres.len() != lengths[1] {
                return Err(CadError::input("Sweep needs two cuts per path edge"));
            }
            mitres.as_flattened().as_ptr()
        };
        // SAFETY: one length per plane and either no cuts or one pair per
        // path edge. The arrays and token live for the call.
        let status = unsafe {
            fc_occt_sweep_path(
                self.raw,
                planes.as_ptr(),
                wires[0].as_ptr(),
                wires[0].len(),
                wires[1].as_ptr(),
                wires[1].len(),
                lengths.as_ptr(),
                i32::from(closed),
                cuts,
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut shape,
                &mut error,
            )
        };
        interpret(status, &error, "building a Sweep")?;
        Ok(shape)
    }

    pub(crate) fn join_walls(
        &mut self,
        parts: &[[u64; 2]],
        closed: bool,
        crossing: bool,
        cancel: &CancelToken,
    ) -> Result<u64> {
        let mut shape = 0;
        let mut error = RawError::empty();
        // SAFETY: one handle and one history offset per part. All parts,
        // the slice and the token remain live until the call returns.
        let status = unsafe {
            fc_occt_join_walls(
                self.raw,
                parts.as_flattened().as_ptr(),
                parts.len(),
                i32::from(closed),
                i32::from(crossing),
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut shape,
                &mut error,
            )
        };
        interpret(status, &error, "joining the section walls")?;
        Ok(shape)
    }

    pub(crate) fn loft(
        &mut self,
        planes: &[Plane],
        segments: &[Segment],
        lengths: &[usize],
        ruled: bool,
        cancel: &CancelToken,
    ) -> Result<u64> {
        if planes.len() != lengths.len() {
            return Err(CadError::input("each Loft section needs its own plane"));
        }
        let mut shape = 0;
        let mut error = RawError::empty();
        // SAFETY: one length per plane, arrays and token live for the call.
        let status = unsafe {
            fc_occt_loft(
                self.raw,
                planes.as_ptr(),
                segments.as_ptr(),
                segments.len(),
                lengths.as_ptr(),
                planes.len(),
                i32::from(ruled),
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut shape,
                &mut error,
            )
        };
        interpret(status, &error, "building a loft")?;
        Ok(shape)
    }

    /// Sweep a profile about an axis through a partial angle or a full turn.
    pub(crate) fn revolve(
        &mut self,
        plane: &Plane,
        segments: &[Segment],
        partition: ProfilePartition<'_>,
        axis: ([f64; 3], [f64; 3]),
        angle: f64,
        cancel: &CancelToken,
    ) -> Result<u64> {
        let ProfilePartition { loops, regions } = partition;
        let mut shape = 0;
        let mut error = RawError::empty();
        // SAFETY: arrays and cancellation token remain live for this noexcept call.
        let status = unsafe {
            fc_occt_revolve(
                self.raw,
                plane,
                segments.as_ptr(),
                segments.len(),
                loops.as_ptr(),
                loops.len(),
                regions.as_ptr(),
                regions.len(),
                axis.0.as_ptr(),
                axis.1.as_ptr(),
                angle,
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut shape,
                &mut error,
            )
        };
        interpret(status, &error, "revolving a profile")?;
        Ok(shape)
    }

    /// The analytic plane of one named planar face (§29A): a point on it, its
    /// outward unit normal and its area.
    pub(crate) fn face_plane(
        &mut self,
        shape: u64,
        face: u64,
    ) -> Result<([f64; 3], [f64; 3], f64)> {
        let mut origin = [0.; 3];
        let mut normal = [0.; 3];
        let mut area = 0.0f64;
        let mut error = RawError::empty();
        // SAFETY: both output arrays hold exactly three doubles for this call.
        let status = unsafe {
            fc_occt_face_plane(
                self.raw,
                shape,
                face,
                origin.as_mut_ptr(),
                normal.as_mut_ptr(),
                &mut area,
                &mut error,
            )
        };
        interpret(status, &error, "reading a named face's analytic plane")?;
        Ok((origin, normal, area))
    }

    pub(crate) fn turn_section(&mut self, shape: u64, face: u64) -> Result<[f64; 8]> {
        let mut section = [0.; 8];
        let mut error = RawError::empty();
        // SAFETY: the output holds eight doubles for this synchronous call.
        let status = unsafe {
            fc_occt_turn_section(self.raw, shape, face, section.as_mut_ptr(), &mut error)
        };
        interpret(status, &error, "reading the section of a turned face")?;
        Ok(section)
    }

    pub(crate) fn outer_faces(
        &mut self,
        shape: u64,
        faces: &[u64],
        cancel: &CancelToken,
    ) -> Result<bool> {
        let mut outer = 0;
        let mut error = RawError::empty();
        // SAFETY: the face buffer and token remain live until the call returns.
        let status = unsafe {
            fc_occt_outer_faces(
                self.raw,
                shape,
                faces.as_ptr(),
                faces.len(),
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut outer,
                &mut error,
            )
        };
        interpret(status, &error, "checking exterior cut faces")?;
        Ok(outer != 0)
    }

    /// The analytic axis of one named cylindrical or conical face.
    pub(crate) fn surface_axis(&mut self, shape: u64, face: u64) -> Result<([f64; 3], [f64; 3])> {
        let mut origin = [0.; 3];
        let mut direction = [0.; 3];
        let mut error = RawError::empty();
        // SAFETY: both output arrays hold exactly three doubles for this call.
        let status = unsafe {
            fc_occt_surface_axis(
                self.raw,
                shape,
                face,
                origin.as_mut_ptr(),
                direction.as_mut_ptr(),
                &mut error,
            )
        };
        interpret(status, &error, "reading a named surface's analytic axis")?;
        Ok((origin, direction))
    }

    pub(crate) fn pattern_axis(
        &mut self,
        shape: u64,
        edge: u64,
        rotation: bool,
    ) -> Result<[f64; 6]> {
        let mut axis = [0.; 6];
        let mut error = RawError::empty();
        // SAFETY: the bridge writes six doubles into the live output array.
        let status = unsafe {
            fc_occt_pattern_axis(
                self.raw,
                shape,
                edge,
                rotation.into(),
                axis.as_mut_ptr(),
                &mut error,
            )
        };
        interpret(status, &error, "reading a pattern edge")?;
        Ok(axis)
    }

    /// Apply a tool or all its pattern copies to the target in one boolean.
    ///
    /// Returns the new shape and how much material went, so the caller can say
    /// what happened without measuring the result a second time.
    pub(crate) fn boolean(
        &mut self,
        kind: ferritecad_kernel::BooleanKind,
        target: u64,
        tool: u64,
        layout: Option<ferritecad_kernel::PatternLayout>,
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        self.combine(
            kind,
            target,
            &[tool],
            false,
            layout.map(RawPattern::from),
            cancel,
        )
    }

    pub(crate) fn cut_holes(
        &mut self,
        target: u64,
        tool: u64,
        request: &ferritecad_kernel::HoleRequest,
        entry_face: u64,
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        let origin = request.plane.origin();
        let translations = request
            .centres
            .iter()
            .map(|(_, p)| {
                let q = request.plane.to_model(*p)?;
                Ok([q.x - origin.x, q.y - origin.y, q.z - origin.z])
            })
            .collect::<Result<Vec<_>>>()?;
        let mut missing = 0;
        // Both buffers live until the synchronous boolean has returned.
        let mut layout = request
            .pattern
            .map(|(_, p)| RawPattern::from(p))
            .unwrap_or(RawPattern {
                kind: 3,
                count: 2,
                origin: [0.; 3],
                direction: [0., 0., 1.],
                step: 1.,
                translations: std::ptr::null(),
                missing: std::ptr::null_mut(),
                entry_face: 0,
                columns: 0,
                row_step: [0.; 3],
                centres: 0,
            });
        layout.translations = translations.as_ptr();
        layout.missing = &mut missing;
        layout.entry_face = entry_face;
        layout.centres = translations.len() as u32;
        let result = self.combine(
            ferritecad_kernel::BooleanKind::Cut,
            target,
            &[tool],
            false,
            Some(layout),
            cancel,
        );
        if missing != 0 {
            let id = request.centres[(missing - 1) % request.centres.len()].0;
            if request.pattern.is_some() {
                let copy = (missing - 1) / request.centres.len() + 1;
                return Err(CadError::kernel(format!(
                    "instance {copy} of hole at point {id} leaves no face in the result"
                )));
            }
            return Err(CadError::kernel(format!(
                "hole at point {id} leaves no face in the result"
            )));
        }
        result
    }

    pub(crate) fn combine_bodies(
        &mut self,
        kind: ferritecad_kernel::BooleanKind,
        target: u64,
        tools: &[u64],
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        self.combine(kind, target, tools, true, None, cancel)
    }
    fn combine(
        &mut self,
        kind: ferritecad_kernel::BooleanKind,
        target: u64,
        tools: &[u64],
        simplify: bool,
        pattern: Option<RawPattern>,
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        let mut shape = 0u64;
        let mut removed = 0.0f64;
        let mut error = RawError::empty();
        let context = cancel as *const CancelToken as *mut c_void;

        // SAFETY: the out-parameters are valid for the call, the token is
        // borrowed for exactly its duration, and the bridge is noexcept.
        let status = unsafe {
            fc_occt_boolean(
                self.raw,
                match kind {
                    ferritecad_kernel::BooleanKind::Cut => 0,
                    ferritecad_kernel::BooleanKind::Fuse => 1,
                    ferritecad_kernel::BooleanKind::Common => 2,
                },
                target,
                tools.as_ptr(),
                tools.len(),
                i32::from(simplify),
                pattern
                    .as_ref()
                    .map_or(std::ptr::null(), std::ptr::from_ref),
                Some(cancel_trampoline),
                context,
                &mut shape,
                &mut removed,
                &mut error,
            )
        };
        let operation = if pattern.as_ref().is_some_and(|p| p.kind == 3) {
            "cutting holes"
        } else if pattern.is_some() {
            "applying pattern tools"
        } else {
            "cutting one shape out of another"
        };
        interpret(status, &error, operation)?;
        Ok((shape, removed))
    }

    pub(crate) fn support_plane(
        &mut self,
        shape: u64,
        faces: &[u64],
        tolerance: ferritecad_types::Tolerance,
    ) -> Result<[f64; 6]> {
        let mut plane = [0.; 6];
        let mut error = RawError::empty();
        // SAFETY: the face slice and six output doubles remain live throughout the call.
        let status = unsafe {
            fc_occt_support_plane(
                self.raw,
                shape,
                faces.as_ptr(),
                faces.len(),
                tolerance.linear(),
                tolerance.angular(),
                plane.as_mut_ptr(),
                &mut error,
            )
        };
        interpret(
            status,
            &error,
            "reading the outward plane of the selected faces",
        )?;
        Ok(plane)
    }

    pub(crate) fn section(
        &mut self,
        part: &DrawingPart,
        axis: usize,
        offset: f64,
        cancel: &CancelToken,
    ) -> Result<ferritecad_kernel::DrawingSection> {
        type Output = Option<Vec<[[f64; 2]; 2]>>;
        extern "C" fn emit(out: *mut c_void, _: usize, _: i32, x: f64, y: f64, u: f64, v: f64) {
            // SAFETY: the bridge calls this synchronously on this thread.
            let output = unsafe { &mut *out.cast::<Output>() };
            if let Some(lines) = output {
                if [x, y, u, v].into_iter().all(f64::is_finite) && lines.try_reserve(1).is_ok() {
                    lines.push([[x, y], [u, v]]);
                } else {
                    *output = None;
                }
            }
        }
        let mut output: Output = Some(vec![]);
        let mut area = 0.;
        let mut error = RawError::empty();
        // SAFETY: the part, result storage and cancellation token outlive the call.
        let status = unsafe {
            fc_occt_section(
                self.raw,
                part,
                axis,
                offset,
                &mut area,
                emit,
                (&raw mut output).cast(),
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut error,
            )
        };
        interpret(status, &error, "cutting a drawing section")?;
        Ok(ferritecad_kernel::DrawingSection {
            segments: output.ok_or_else(|| CadError::kernel("Invalid section contour."))?,
            area,
        })
    }

    pub(crate) fn drawing(
        &mut self,
        parts: &[DrawingPart],
        views: &[ferritecad_kernel::DrawingView],
        scale: f64,
        sheet: bool,
        walls: &[[u64; 2]],
        context: &ferritecad_kernel::OperationContext,
    ) -> Result<ferritecad_kernel::DrawingLines> {
        use ferritecad_kernel::{DrawingLine, DrawingView, LineKind};
        #[derive(Default)]
        struct Output {
            progress: ferritecad_kernel::ProgressSink,
            last_fraction: f64,
            lines: Vec<Vec<DrawingLine>>,
            failed: bool,
        }
        extern "C" fn progress(output: *mut c_void, fraction: f64) {
            // SAFETY: OCCT serializes mesh reports. All workers finish
            // before this output is accessed by the line emitter or caller.
            let output = unsafe { &mut *output.cast::<Output>() };
            // A fallback triangulation may revisit earlier mesh stages.
            if fraction <= output.last_fraction || output.failed {
                return;
            }
            output.last_fraction = fraction;
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                output.progress.report(fraction);
            }))
            .is_err()
            {
                output.failed = true;
            }
        }
        extern "C" fn emit(
            output: *mut c_void,
            index: usize,
            style: i32,
            x: f64,
            y: f64,
            u: f64,
            v: f64,
        ) {
            // SAFETY: the bridge calls this synchronously, on this thread only.
            let output = unsafe { &mut *output.cast::<Output>() };
            if output.failed {
                return;
            }
            let kind = match style {
                0 => LineKind::Visible,
                1 => LineKind::Hidden,
                2 => LineKind::Smooth,
                3 => LineKind::SmoothHidden,
                4 => LineKind::Center,
                _ => {
                    output.failed = true;
                    return;
                }
            };
            let Some(lines) = output.lines.get_mut(index) else {
                output.failed = true;
                return;
            };
            if ![x, y, u, v].into_iter().all(f64::is_finite) || lines.try_reserve(1).is_err() {
                output.failed = true;
                return;
            }
            lines.push(DrawingLine {
                kind,
                start: [x, y],
                end: [u, v],
            });
        }
        let codes: Vec<_> = views
            .iter()
            .map(|view| match view {
                DrawingView::Front => 0,
                DrawingView::Top => 1,
                DrawingView::Right => 2,
                DrawingView::Isometric => 3,
            })
            .collect();
        let mut output = Output {
            lines: vec![Vec::new(); views.len()],
            failed: false,
            progress: context.progress().clone(),
            last_fraction: 0.,
        };
        let mut error = RawError::empty();
        let mut omitted = vec![0u8; parts.len()];
        // SAFETY: the input handles, callback data and token outlive the call.
        let status = unsafe {
            fc_occt_drawing(
                self.raw,
                parts.as_ptr(),
                parts.len(),
                omitted.as_mut_ptr(),
                walls.as_ptr().cast(),
                walls.len(),
                codes.as_ptr(),
                codes.len(),
                scale,
                u8::from(sheet),
                progress,
                emit,
                (&raw mut output).cast(),
                Some(cancel_trampoline),
                context.cancel() as *const CancelToken as *mut c_void,
                &mut error,
            )
        };
        interpret(status, &error, "drawing a projection")?;
        if output.failed {
            return Err(CadError::kernel("invalid or oversized drawing"));
        }
        Ok(ferritecad_kernel::DrawingLines {
            views: output.lines,
            omitted: omitted
                .iter()
                .enumerate()
                .filter_map(|(i, &n)| (n != 0).then_some(i))
                .collect(),
        })
    }

    pub(crate) fn body_bounds(&mut self, part: &DrawingPart, quick: bool) -> Result<[[f64; 3]; 2]> {
        let mut bounds = [[0.; 3]; 2];
        let mut error = RawError::empty();
        // SAFETY: the placement and six contiguous output doubles outlive the call.
        let status = unsafe {
            fc_occt_body_bounds(
                self.raw,
                part,
                u8::from(quick),
                bounds.as_mut_ptr().cast(),
                &mut error,
            )
        };
        interpret(status, &error, "measuring body bounds")?;
        Ok(bounds)
    }

    pub(crate) fn projected_bounds(&mut self, shape: u64, direction: [f64; 3]) -> Result<[f64; 2]> {
        let mut bounds = [0.; 2];
        let mut error = RawError::empty();
        // SAFETY: the input and output arrays have the sizes required by the bridge.
        let status = unsafe {
            fc_occt_projected_bounds(
                self.raw,
                shape,
                direction.as_ptr(),
                bounds.as_mut_ptr(),
                &mut error,
            )
        };
        interpret(status, &error, "projecting shape bounds")?;
        Ok(bounds)
    }

    pub(crate) fn naming_data(&mut self, shape: u64, history: bool) -> Result<Vec<u64>> {
        let mut count = 0;
        let mut error = RawError::empty();
        // SAFETY: zero capacity measures the required length; out-parameters are live.
        let status = unsafe {
            fc_occt_naming_data(
                self.raw,
                shape,
                i32::from(history),
                std::ptr::null_mut(),
                0,
                &mut count,
                &mut error,
            )
        };
        interpret(status, &error, "measuring complete naming data")?;
        let mut words = vec![0; count];
        let mut written = 0;
        // SAFETY: the vector holds the measured number of words.
        let status = unsafe {
            fc_occt_naming_data(
                self.raw,
                shape,
                i32::from(history),
                words.as_mut_ptr(),
                words.len(),
                &mut written,
                &mut error,
            )
        };
        interpret(status, &error, "reading complete naming data")?;
        if written != count {
            return Err(CadError::kernel("naming data changed between reads"));
        }
        Ok(words)
    }

    /// How many sub-shapes of a shape this session has handed out.
    pub(crate) fn sub_shape_count(&mut self, shape: u64) -> Result<usize> {
        let mut count = 0usize;
        let mut error = RawError::empty();
        // SAFETY: the out-parameter is valid for the call.
        let status = unsafe { fc_occt_sub_shape_count(self.raw, shape, &mut count, &mut error) };
        interpret(status, &error, "counting the sub-shapes a shape has named")?;
        Ok(count)
    }

    pub(crate) fn shape_stats(&mut self, shape: u64) -> Result<(u64, f64)> {
        let mut faces = 0u64;
        let mut volume = 0.0f64;
        let mut error = RawError::empty();
        // SAFETY: all out-parameters are valid for the call.
        let status =
            unsafe { fc_occt_shape_stats(self.raw, shape, &mut faces, &mut volume, &mut error) };
        interpret(status, &error, "measuring a shape")?;
        Ok((faces, volume))
    }

    pub(crate) fn between(
        &mut self,
        pair: [(u64, ferritecad_kernel::LocatedElement); 2],
        cancel: &CancelToken,
    ) -> Result<ferritecad_kernel::Between> {
        use ferritecad_kernel::{Between, Relation, SubShapeKind};
        let element = |(shape, e): (u64, ferritecad_kernel::LocatedElement)| {
            let kind = match e.part.map(|p| p.kind()) {
                None => 0,
                Some(SubShapeKind::Face) => 1,
                Some(SubShapeKind::Edge) => 2,
                Some(SubShapeKind::Vertex) => 3,
                _ => return Err(CadError::input("unsupported measurement element")),
            };
            Ok(Element {
                shape,
                index: e.part.map_or(0, |p| p.index()),
                world: *e.world.rows(),
                kind,
            })
        };
        let elements = [element(pair[0])?, element(pair[1])?];
        let mut out = RawBetween::default();
        let mut error = RawError::empty();
        // SAFETY: the pair, both outputs and the cancellation token live through this synchronous call.
        let status = unsafe {
            fc_occt_between(
                self.raw,
                elements.as_ptr(),
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut out,
                &mut error,
            )
        };
        cancel.check()?;
        interpret(status, &error, "measuring between elements")?;
        if !out.distance.is_finite()
            || out.distance < 0.
            || !out.value.is_finite()
            || out.value < 0.
            || out
                .points
                .iter()
                .chain(&out.rays)
                .flatten()
                .any(|x| !x.is_finite())
        {
            return Err(CadError::kernel("invalid distance or support geometry"));
        }
        let relation = match out.relation {
            0 => None,
            1 => Some(Relation::ParallelPlanes(out.value)),
            2 => Some(Relation::ParallelLines(out.value)),
            3 => Some(Relation::Axes(out.value)),
            4 => Some(Relation::Angle {
                radians: out.value,
                rays: out.rays,
            }),
            5 => Some(Relation::AxisPlane(out.value)),
            6 => Some(Relation::AxisLine(out.value)),
            _ => return Err(CadError::kernel("unknown support relation")),
        };
        Ok(Between {
            distance: out.distance,
            points: out.points,
            relation,
        })
    }

    pub(crate) fn properties(
        &mut self,
        shape: u64,
        entity: Option<ferritecad_kernel::SubShapeHandle>,
    ) -> Result<Properties> {
        use ferritecad_kernel::SubShapeKind;
        // FC_OCCT_MEASURE_* in the C header.
        let (kind, index) = match entity {
            None => (0, 0),
            Some(part) if part.kind() == SubShapeKind::Face => (1, part.index()),
            Some(part) if part.kind() == SubShapeKind::Edge => (2, part.index()),
            Some(_) => return Err(CadError::input("expected a face or an edge")),
        };
        let mut out = Properties::default();
        let mut error = RawError::empty();
        // SAFETY: both outputs are live for the call. The bridge checks the index and kind.
        let status = unsafe { fc_occt_measure(self.raw, shape, kind, index, &mut out, &mut error) };
        interpret(status, &error, "measuring geometry")?;
        if out
            .dimensions
            .into_iter()
            .chain(out.moments)
            .chain([
                out.volume,
                out.area,
                out.cavity_volume,
                out.length,
                out.radius,
            ])
            .any(|n| !n.is_finite() || n < 0.)
            || out.centre.iter().any(|n| !n.is_finite())
        {
            return Err(CadError::kernel("invalid geometric measurement"));
        }
        Ok(out)
    }

    /// The analytic surface one face of a shape lies on.
    pub(crate) fn face_surface(&mut self, shape: u64, face: u64) -> Result<FaceSurface> {
        let mut kind = 0i32;
        let mut radius = 0.0f64;
        let mut error = RawError::empty();
        // SAFETY: all out-parameters are valid for the call.
        let status = unsafe {
            fc_occt_face_surface(self.raw, shape, face, &mut kind, &mut radius, &mut error)
        };
        interpret(status, &error, "reading the surface a face lies on")?;
        Ok(match kind {
            SURFACE_PLANE => FaceSurface::Plane,
            SURFACE_CYLINDER => FaceSurface::Cylinder { radius },
            SURFACE_CONE => FaceSurface::Cone,
            _ => FaceSurface::Other,
        })
    }

    pub(crate) fn cylinder_axis(&mut self, shape: u64, face: u64) -> Result<([f64; 3], [f64; 3])> {
        let mut origin = [0.; 3];
        let mut direction = [0.; 3];
        let mut error = RawError::empty();
        // SAFETY: both output arrays hold exactly three doubles for this call.
        let status = unsafe {
            fc_occt_cylinder_axis(
                self.raw,
                shape,
                face,
                origin.as_mut_ptr(),
                direction.as_mut_ptr(),
                &mut error,
            )
        };
        interpret(status, &error, "reading a named cylinder's analytic axis")?;
        Ok((origin, direction))
    }

    /// Serialises a shape in a single pass.
    pub(crate) fn encode_shape(&mut self, shape: u64) -> Result<Vec<u8>> {
        const WHAT: &str = "encoding a shape for the cache";

        let mut handle: *mut RawBytes = std::ptr::null_mut();
        let mut error = RawError::empty();
        // SAFETY: the out-parameters are valid for the call; `OwnedBytes`
        // releases `handle` on every exit path.
        let status = unsafe { fc_occt_encode_shape(self.raw, shape, &mut handle, &mut error) };
        let owned = OwnedBytes(handle);
        interpret(status, &error, WHAT)?;

        let bytes = owned.to_vec(WHAT)?;
        if bytes.is_empty() {
            return Err(CadError::kernel(format!(
                "{WHAT}: the bridge reported an empty encoding"
            )));
        }
        Ok(bytes)
    }

    /// Restores a shape from bytes the bridge wrote.
    pub(crate) fn decode_shape(&mut self, bytes: &[u8]) -> Result<u64> {
        let mut shape = 0u64;
        let mut error = RawError::empty();
        // SAFETY: the slice lives across the call and its length is passed
        // alongside it; the out-parameters are valid.
        let status = unsafe {
            fc_occt_decode_shape(
                self.raw,
                bytes.as_ptr(),
                bytes.len(),
                &mut shape,
                &mut error,
            )
        };
        interpret(status, &error, "decoding a cached shape")?;
        Ok(shape)
    }

    /// Reads a STEP file that is already in memory, in a single pass.
    pub(crate) fn import_step(&mut self, step: &[u8]) -> Result<Vec<u8>> {
        self.read_step(step, false)
    }

    pub(crate) fn part_faces(&mut self, raw: u64, count: usize) -> Result<Vec<u32>> {
        let mut faces = vec![0; count];
        let mut error = RawError::empty();
        // SAFETY: the session is live and the vector owns count writable slots.
        let status =
            unsafe { fc_occt_part_faces(self.raw, raw, faces.as_mut_ptr(), count, &mut error) };
        interpret(status, &error, "reading STEP faces")?;
        Ok(faces)
    }

    pub(crate) fn read_step(&mut self, step: &[u8], parts: bool) -> Result<Vec<u8>> {
        const WHAT: &str = "reading a STEP file";
        let read = if parts {
            fc_occt_import_parts
        } else {
            fc_occt_import_step
        };

        let mut handle: *mut RawBytes = std::ptr::null_mut();
        let mut error = RawError::empty();
        // SAFETY: the input slice lives across the call with its length; the
        // out-parameters are valid; `OwnedBytes` frees `handle` on exit.
        let status = unsafe { read(self.raw, step.as_ptr(), step.len(), &mut handle, &mut error) };
        let owned = OwnedBytes(handle);
        interpret(status, &error, WHAT)?;
        owned.to_vec(WHAT)
    }

    /// Rounds the selected edges of `target`: the new shape and the
    /// volume removed, measured by the bridge as a difference.
    pub(crate) fn fillet_edges(
        &mut self,
        target: u64,
        edges: &[u64],
        radius: f64,
        variable: Option<VariableFillet>,
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        let mut shape = 0u64;
        let mut removed = 0.0f64;
        let mut error = RawError::empty();
        let context = cancel as *const CancelToken as *mut c_void;
        // SAFETY: the out-parameters are valid for the call, the token is
        // borrowed for exactly its duration, and the bridge is noexcept.
        let status = unsafe {
            fc_occt_fillet_edges(
                self.raw,
                target,
                edges.as_ptr(),
                edges.len(),
                radius,
                variable
                    .as_ref()
                    .map_or(std::ptr::null(), std::ptr::from_ref),
                Some(cancel_trampoline),
                context,
                &mut shape,
                &mut removed,
                &mut error,
            )
        };
        interpret(status, &error, "rounding the selected edges")?;
        Ok((shape, removed))
    }

    /// Cuts the selected edges of `target` away at one equal distance:
    /// the new shape and the volume removed, measured by the bridge as a
    /// difference.
    pub(crate) fn chamfer_edges(
        &mut self,
        target: u64,
        edges: &[u64],
        distance: f64,
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        let mut shape = 0u64;
        let mut removed = 0.0f64;
        let mut error = RawError::empty();
        let context = cancel as *const CancelToken as *mut c_void;
        // SAFETY: the out-parameters are valid for the call, the token is
        // borrowed for exactly its duration, and the bridge is noexcept.
        let status = unsafe {
            fc_occt_chamfer_edges(
                self.raw,
                target,
                edges.as_ptr(),
                edges.len(),
                distance,
                Some(cancel_trampoline),
                context,
                &mut shape,
                &mut removed,
                &mut error,
            )
        };
        interpret(status, &error, "chamfering the selected edges")?;
        Ok((shape, removed))
    }

    /// Rounds every edge of a shape to one radius.
    pub(crate) fn fillet_all(
        &mut self,
        shape: u64,
        radius: f64,
        cancel: &CancelToken,
    ) -> Result<u64> {
        let context = cancel as *const CancelToken as *mut c_void;
        let mut out = 0u64;
        let mut error = RawError::empty();
        // SAFETY: the out-parameters are valid for the call and the token
        // outlives it; the bridge is noexcept.
        let status = unsafe {
            fc_occt_fillet_all(
                self.raw,
                shape,
                radius,
                Some(cancel_trampoline),
                context,
                &mut out,
                &mut error,
            )
        };
        interpret(status, &error, "rounding every edge")?;
        Ok(out)
    }

    pub(crate) fn delete_faces(
        &mut self,
        shape: u64,
        faces: &[u64],
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        let mut out = 0;
        let mut removed = 0.;
        let mut error = RawError::empty();
        // SAFETY: the face indices, cancellation token and outputs live through the call.
        let status = unsafe {
            fc_occt_delete_faces(
                self.raw,
                shape,
                faces.as_ptr(),
                faces.len(),
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut out,
                &mut removed,
                &mut error,
            )
        };
        interpret(status, &error, "deleting faces")?;
        Ok((out, removed))
    }

    pub(crate) fn thread_cylinder(
        &mut self,
        shape: u64,
        face: u64,
    ) -> Result<ferritecad_kernel::ThreadCylinder> {
        let mut error = RawError::empty();
        let mut data = [0.; 10];
        // SAFETY: the live session owns the shape. The bridge fills ten doubles synchronously.
        let status = unsafe {
            fc_occt_thread_cylinder(self.raw, shape, face, data.as_mut_ptr(), &mut error)
        };
        interpret(status, &error, "Select a complete cylindrical wall.")?;
        let [x, y, z, a, b, c, diameter, length, inside, through] = data;
        Ok(ferritecad_kernel::ThreadCylinder {
            origin: [x, y, z],
            axis: [a, b, c],
            diameter,
            length,
            internal: inside != 0.,
            through: through != 0.,
        })
    }
    pub(crate) fn lip(
        &mut self,
        rim: u64,
        target: u64,
        r: &ferritecad_kernel::LipRequest,
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        let mut error = RawError::empty();
        let (mut out, mut removed) = (0, 0.);
        // SAFETY: the token and all output slots outlive the synchronous builder.
        let status = unsafe {
            fc_occt_lip(
                self.raw,
                rim,
                r.rim.index(),
                target,
                r.lid.unwrap_or(r.rim).index(),
                r.height,
                r.thickness,
                r.clearance,
                r.draft,
                r.fillet,
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut out,
                &mut removed,
                &mut error,
            )
        };
        interpret(status, &error, "Could not build the lip and groove")?;
        Ok((out, removed))
    }

    pub(crate) fn snap(
        &mut self,
        base: u64,
        target: u64,
        r: &ferritecad_kernel::SnapRequest,
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        let mut error = RawError::empty();
        let (mut out, mut removed) = (0, 0.);
        // SAFETY: the token and all output slots outlive the synchronous builder.
        let status = unsafe {
            fc_occt_snap(
                self.raw,
                base,
                r.base.index(),
                target,
                r.wall.unwrap_or(r.base).index(),
                i32::from(r.ledge),
                r.dimensions.as_ptr(),
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut out,
                &mut removed,
                &mut error,
            )
        };
        interpret(status, &error, "Could not build the snap fit")?;
        Ok((out, removed))
    }

    pub(crate) fn joint(
        &mut self,
        base: u64,
        target: u64,
        r: &ferritecad_kernel::JointRequest,
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        let mut error = RawError::empty();
        let (mut out, mut removed) = (0, 0.);
        // SAFETY: the token and all output slots outlive the synchronous builder.
        let status = unsafe {
            fc_occt_joint(
                self.raw,
                base,
                r.base.index(),
                target,
                r.wall.unwrap_or(r.base).index(),
                r.dimensions.as_ptr(),
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut out,
                &mut removed,
                &mut error,
            )
        };
        interpret(status, &error, "Could not build the finger joint")?;
        Ok((out, removed))
    }

    pub(crate) fn grid(
        &mut self,
        stock: u64,
        r: &ferritecad_kernel::GridRequest,
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        let mut error = RawError::empty();
        let (mut out, mut removed) = (0, 0.);
        // SAFETY: the token and all output slots outlive the synchronous builder.
        let status = unsafe {
            fc_occt_grid(
                self.raw,
                stock,
                r.face.index(),
                r.sides,
                r.size,
                r.wall,
                r.margin,
                r.depth.unwrap_or(0.),
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut out,
                &mut removed,
                &mut error,
            )
        };
        interpret(status, &error, "Could not build the grid")?;
        Ok((out, removed))
    }

    pub(crate) fn thread(
        &mut self,
        shape: u64,
        r: &ferritecad_kernel::ThreadRequest,
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        let mut error = RawError::empty();
        let (mut out, mut removed) = (0, 0.);
        // SAFETY: the token and all output slots outlive the synchronous builder.
        let status = unsafe {
            fc_occt_thread(
                self.raw,
                shape,
                r.face.index(),
                r.size,
                r.pitch,
                r.length,
                r.gap,
                r.left.into(),
                r.reverse.into(),
                r.chamfer.into(),
                r.cosmetic.into(),
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut out,
                &mut removed,
                &mut error,
            )
        };
        interpret(status, &error, "Could not build the thread.")?;
        Ok((out, removed))
    }

    pub(crate) fn move_faces(
        &mut self,
        shape: u64,
        request: &ferritecad_kernel::MoveFacesRequest<'_>,
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        use ferritecad_kernel::{SubShapeHandle, SubShapeKind};
        let mut faces = Vec::with_capacity(request.faces.len());
        for face in request.faces {
            if face.shape() != request.target || face.kind() != SubShapeKind::Face {
                return Err(CadError::input("select faces of the same result"));
            }
            faces.push(face.index());
        }
        let mut out = 0;
        let mut removed = 0.;
        let mut problem = u64::MAX;
        let mut error = RawError::empty();
        // SAFETY: the face slice, cancellation token and outputs
        // live for the whole synchronous call.
        let status = unsafe {
            fc_occt_move_faces(
                self.raw,
                shape,
                faces.as_ptr(),
                faces.len(),
                request.distance_mm,
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut out,
                &mut removed,
                &mut problem,
                &mut error,
            )
        };
        let action = if status == STATUS_OK || problem == u64::MAX {
            None
        } else {
            let face = SubShapeHandle::new(request.target, SubShapeKind::Face, problem);
            (request.face_name)(face).map(|name| format!("cannot move past {name}"))
        };
        interpret(
            status,
            &error,
            action
                .as_deref()
                .unwrap_or("cannot move the selected faces"),
        )?;
        Ok((out, removed))
    }

    pub(crate) fn draft(
        &mut self,
        shape: u64,
        request: &ferritecad_kernel::DraftRequest<'_>,
        plane: &Plane,
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        use ferritecad_kernel::{SubShapeHandle, SubShapeKind};
        let mut faces = Vec::with_capacity(request.faces.len());
        for face in request.faces {
            if face.shape() != request.target || face.kind() != SubShapeKind::Face {
                return Err(CadError::input("a draft requires faces of its target"));
            }
            faces.push(face.index());
        }
        let mut out = 0;
        let mut removed = 0.;
        let mut problem = u64::MAX;
        let mut error = RawError::empty();
        // SAFETY: the face slice, neutral frame, cancellation token and outputs
        // live for the whole synchronous call.
        let status = unsafe {
            fc_occt_draft(
                self.raw,
                shape,
                faces.as_ptr(),
                faces.len(),
                plane,
                i32::from(request.reversed),
                request.angle,
                Some(cancel_trampoline),
                cancel as *const CancelToken as *mut c_void,
                &mut out,
                &mut removed,
                &mut problem,
                &mut error,
            )
        };
        let action = if status == STATUS_OK || problem == u64::MAX {
            None
        } else {
            let face = SubShapeHandle::new(request.target, SubShapeKind::Face, problem);
            (request.face_name)(face).map(|name| format!("drafting face {name}"))
        };
        interpret(
            status,
            &error,
            action.as_deref().unwrap_or("drafting faces"),
        )?;
        Ok((out, removed))
    }

    /// Hollows a solid, leaving the named faces open.
    pub(crate) fn shell(
        &mut self,
        shape: u64,
        thickness: f64,
        outward: bool,
        open_faces: &[u64],
        cancel: &CancelToken,
    ) -> Result<(u64, f64)> {
        let context = cancel as *const CancelToken as *mut c_void;
        let mut out = 0u64;
        let mut removed = 0.0;
        let mut error = RawError::empty();
        // SAFETY: the slice lives across the call and its length is passed
        // with it; the out-parameters are valid.
        let status = unsafe {
            fc_occt_shell(
                self.raw,
                shape,
                thickness,
                i32::from(outward),
                open_faces.as_ptr(),
                open_faces.len(),
                Some(cancel_trampoline),
                context,
                &mut out,
                &mut removed,
                &mut error,
            )
        };
        interpret(status, &error, "hollowing a solid")?;
        Ok((out, removed))
    }

    /// Whether Open CASCADE considers this shape well formed.
    pub(crate) fn is_valid(&mut self, shape: u64) -> Result<bool> {
        let mut valid = 0u8;
        let mut error = RawError::empty();
        // SAFETY: the out-parameter is valid for the call.
        let status = unsafe { fc_occt_shape_is_valid(self.raw, shape, &mut valid, &mut error) };
        interpret(status, &error, "checking a shape")?;
        Ok(valid != 0)
    }

    /// Triangles, their normals, and which face, edge and vertex each element
    /// belongs to, produced in a single meshing and packing pass.
    #[cfg(test)]
    pub(crate) fn tessellate(
        &mut self,
        shape: u64,
        linear_deflection: f64,
        angular_deflection: f64,
        relative: bool,
        cancel: &CancelToken,
    ) -> Result<RawMesh> {
        self.mesh(
            shape,
            ferritecad_kernel::TessellationParams::new(
                linear_deflection,
                angular_deflection,
                relative,
            )?,
            false,
            cancel,
        )
    }

    pub(crate) fn mesh(
        &mut self,
        shape: u64,
        params: ferritecad_kernel::TessellationParams,
        viewport: bool,
        cancel: &CancelToken,
    ) -> Result<RawMesh> {
        let context = cancel as *const CancelToken as *mut c_void;
        let mut handle: *mut RawMeshHandle = std::ptr::null_mut();
        let mut error = RawError::empty();

        // SAFETY: every out-parameter is valid, `cancel` outlives the call,
        // and `OwnedMesh` frees `handle` on every exit path.
        let status = unsafe {
            fc_occt_tessellate(
                self.raw,
                shape,
                params.linear_deflection(),
                params.angular_deflection(),
                u8::from(params.relative()),
                u8::from(viewport),
                Some(cancel_trampoline),
                context,
                &mut handle,
                &mut error,
            )
        };
        let owned = OwnedMesh(handle);
        interpret(status, &error, "tessellating a shape")?;
        owned.to_raw_mesh()
    }

    pub(crate) fn encode_shape_named(
        &mut self,
        shape: u64,
        sub_shapes: &[u64],
    ) -> Result<(Vec<u8>, Vec<u32>)> {
        const WHAT: &str = "archiving a shape with its named sub-shapes";

        let mut slots = vec![0u32; sub_shapes.len()];
        let mut handle: *mut RawBytes = std::ptr::null_mut();
        let mut error = RawError::empty();

        // SAFETY: the slices live across the call with their lengths;
        // `OwnedBytes` releases `handle` on every exit path.
        let status = unsafe {
            fc_occt_encode_shape_named(
                self.raw,
                shape,
                sub_shapes.as_ptr(),
                sub_shapes.len(),
                slots.as_mut_ptr(),
                &mut handle,
                &mut error,
            )
        };
        let owned = OwnedBytes(handle);
        interpret(status, &error, WHAT)?;

        let bytes = owned.to_vec(WHAT)?;
        if bytes.is_empty() {
            return Err(CadError::kernel(format!(
                "{WHAT}: the bridge reported an empty archive"
            )));
        }
        Ok((bytes, slots))
    }

    /// Restores a shape and the sub-shapes named by their slots.
    ///
    /// The answers keep the order of `slots`, and each carries the kind the
    /// bridge read off the restored shape. A failure returns before any
    /// identifier is handed out, and the bridge registers no shape on a path
    /// that fails, so there is nothing live for the caller to release.
    pub(crate) fn decode_shape_named(
        &mut self,
        bytes: &[u8],
        slots: &[u32],
    ) -> Result<(u64, Vec<(u64, RawSubShapeKind)>)> {
        let mut shape = 0u64;
        let mut resolved = vec![0u64; slots.len()];
        let mut kinds = vec![0i32; slots.len()];
        let mut error = RawError::empty();

        // SAFETY: both slices live across the call with their lengths; the
        // out-parameters are valid and sized by `slots.len()`.
        let status = unsafe {
            fc_occt_decode_shape_named(
                self.raw,
                bytes.as_ptr(),
                bytes.len(),
                slots.as_ptr(),
                slots.len(),
                &mut shape,
                resolved.as_mut_ptr(),
                kinds.as_mut_ptr(),
                &mut error,
            )
        };
        const WHAT: &str = "restoring an archived shape";
        interpret(status, &error, WHAT)?;

        // Each restored sub-shape is named what it is rather than what the
        // archive's other entries happened to be, in the order asked for. An
        // unknown integer fails the whole call: the shape the bridge just
        // registered is released, because a decode that does not return a
        // shape must not leave one behind.
        let mut named = Vec::with_capacity(resolved.len());
        for (id, kind) in resolved.into_iter().zip(kinds) {
            match RawSubShapeKind::from_raw(kind, WHAT) {
                Ok(kind) => named.push((id, kind)),
                Err(refusal) => {
                    self.release(shape);
                    return Err(refusal);
                }
            }
        }
        Ok((shape, named))
    }

    pub(crate) fn release(&mut self, shape: u64) {
        // SAFETY: releasing an unknown identifier is defined to be harmless.
        unsafe { fc_occt_release_shape(self.raw, shape) }
    }

    pub(crate) fn live_shape_count(&self) -> usize {
        // SAFETY: the session pointer is valid for this object's lifetime.
        unsafe { fc_occt_live_shape_count(self.raw) }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the pointer came from `fc_occt_session_create` and is
        // destroyed exactly once, here.
        unsafe { fc_occt_session_destroy(self.raw) }
    }
}

// A session owns C++ state that no other thread touches, so it may be moved to
// a worker. It is deliberately not `Sync`: Open CASCADE is not thread-safe, and
// the contract already says a session is used from one thread at a time.
// SAFETY: the raw pointer is uniquely owned by this value.
unsafe impl Send for Session {}

pub(crate) fn checked_solids(
    operation: &str,
    count: usize,
    volume: f64,
    valid: bool,
    free: bool,
    null: bool,
) -> Result<()> {
    let operation = std::ffi::CString::new(operation)
        .map_err(|e| CadError::kernel_because("invalid operation label", e))?;
    let mut error = RawError::empty();
    // SAFETY: the label is NUL-terminated and live; the error output is writable.
    let status = unsafe {
        fc_occt_check_solid_properties(
            count,
            volume,
            i32::from(valid),
            i32::from(free),
            i32::from(null),
            operation.as_ptr(),
            &mut error,
        )
    };
    interpret(status, &error, "checking a solid result")
}

/// Number of live bridge shape records across all native sessions.
#[cfg(fcad_memory_stress)]
pub fn process_shape_count() -> usize {
    // SAFETY: the function only reads the bridge's process-wide atomic count.
    unsafe { fc_occt_process_shape_count() }
}

#[cfg(test)]
#[test]
fn step_import_releases_the_transient_document_even_on_refusal() {
    unsafe extern "C" {
        fn fc_test_open_documents_after_step(
            session: *mut RawSession,
            bytes: *const u8,
            length: usize,
            written: *mut usize,
        ) -> i32;
    }
    let session = Session::new().expect("native kernel");
    let valid = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/step/canonical/01-single-part.step"),
    )
    .expect("canonical STEP fixture");
    let rejected = b"not a STEP file";
    for bytes in [valid.as_slice(), rejected.as_slice()] {
        let mut written = 0;
        // SAFETY: the input slice, session and output counter live through the call.
        let remaining = unsafe {
            fc_test_open_documents_after_step(
                session.raw,
                bytes.as_ptr(),
                bytes.len(),
                &mut written,
            )
        };
        assert_eq!(
            remaining, 0,
            "the STEP reader left a document in its application"
        );
        assert!(written > 0);
    }
}

#[cfg(test)]
mod tests {
    mod parallel_results;
    mod shape_results;
    mod single_pass;

    use std::sync::atomic::{AtomicUsize, Ordering};

    use ferritecad_types::ErrorKind;

    use super::*;

    #[test]
    fn shell_member_refuses_a_kept_opening_even_when_the_solid_loses_volume() {
        for (kept, expected) in [(0, STATUS_OK), (1, STATUS_KERNEL)] {
            let mut error = RawError::empty();
            // SAFETY: this validation takes scalar facts and one writable error record.
            let status = unsafe { fc_occt_check_shell_member(1, kept, 1, 1000., 128., &mut error) };
            assert_eq!(status, expected);
            if kept == 1 {
                assert_eq!(
                    error.text(),
                    "an opening face remains in the hollowed solid"
                );
            }
        }
    }

    #[test]
    fn shell_member_rejects_split_results_and_a_volume_loss_that_is_not_real() {
        for (solids, loss, text) in [
            (0, 1., "hollowing a solid must produce exactly one solid"),
            (2, 1., "hollowing a solid must produce exactly one solid"),
            (
                1,
                0.,
                "hollowing did not reduce the volume of the selected solid",
            ),
            (
                1,
                -1.,
                "hollowing did not reduce the volume of the selected solid",
            ),
            (
                1,
                5e-13,
                "hollowing did not reduce the volume of the selected solid",
            ),
            (
                1,
                f64::NAN,
                "hollowing did not reduce the volume of the selected solid",
            ),
        ] {
            let mut error = RawError::empty();
            // SAFETY: all inputs are scalars and the error record is writable.
            let status =
                unsafe { fc_occt_check_shell_member(solids, 0, 1, 1000., loss, &mut error) };
            assert_eq!(status, STATUS_KERNEL);
            assert_eq!(error.text(), text);
        }
    }

    fn links(
        session: &mut Session,
        shape: u64,
        source: u64,
        input: u64,
        input_kind: u64,
        relation: u64,
        kind: u64,
    ) -> Vec<u64> {
        session
            .naming_data(shape, true)
            .expect("complete provenance")
            .as_chunks::<6>()
            .0
            .iter()
            .filter(|r| {
                r[0] == source
                    && r[1] == input
                    && r[2] == input_kind
                    && r[3] == relation
                    && r[5] == kind
            })
            .map(|r| r[4])
            .collect()
    }
    fn sweep_face(session: &mut Session, shape: u64, curve: usize) -> Vec<u64> {
        links(session, shape, 0, curve as u64, 3, 2, 0)
    }
    fn cap(session: &mut Session, shape: u64, end: bool) -> Vec<u64> {
        links(session, shape, 0, u64::from(end), 6, 2, 0)
    }
    fn between(session: &mut Session, shape: u64, faces: &[u64], kind: u64) -> Vec<u64> {
        let mut incidence =
            std::collections::BTreeMap::<u64, std::collections::BTreeSet<u64>>::new();
        for r in session
            .naming_data(shape, false)
            .expect("complete inventory")
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|r| r[1] == kind && r[2] != u64::MAX)
        {
            incidence.entry(r[0]).or_default().insert(r[2]);
        }
        incidence
            .iter()
            .filter(|(_, set)| faces.iter().all(|f| set.contains(f)))
            .map(|(e, _)| *e)
            .collect()
    }
    fn corner(session: &mut Session, shape: u64, index: usize) -> Vec<u64> {
        let one = sweep_face(session, shape, index)[0];
        let other = sweep_face(session, shape, (index + 3) % 4)[0];
        between(session, shape, &[one, other], 1)
    }

    #[test]
    fn incomplete_face_status_is_typed_and_an_ordinary_kernel_status_is_not() {
        let detail = RawError::empty();
        let refusal = interpret(
            STATUS_INCOMPLETE_FACE_TESSELLATION,
            &detail,
            "tessellating a shape",
        )
        .expect_err("an incomplete face has no successful mesh");
        assert_eq!(
            TessellationRefusal::of(&refusal),
            Some(&TessellationRefusal::IncompleteFace)
        );

        let ordinary = interpret(STATUS_KERNEL, &detail, "tessellating a shape")
            .expect_err("the ordinary kernel status is still a failure");
        assert_eq!(TessellationRefusal::of(&ordinary), None);
    }

    #[test]
    fn both_incomplete_face_bridge_branches_use_the_dedicated_status() {
        let bridge = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../ferritecad-occt-bridge/src/bridge.cpp"
        ));
        assert_eq!(
            bridge
                .matches("return FC_OCCT_INCOMPLETE_FACE_TESSELLATION;")
                .count(),
            2,
            "the dedicated status must be returned only by both recognised incomplete-face paths"
        );
        for message in [
            "Open CASCADE could not tessellate every face; status ",
            "Open CASCADE produced no triangles for one of the shape's faces",
        ] {
            let after = bridge
                .split_once(message)
                .expect("the recognised branch keeps its diagnostic")
                .1;
            let return_statement = after
                .split_once("return ")
                .expect("the recognised branch returns a status")
                .1
                .split_once(';')
                .expect("the status return ends")
                .0;
            assert_eq!(
                return_statement, "FC_OCCT_INCOMPLETE_FACE_TESSELLATION",
                "the recognised branch returned a generic status"
            );
        }
    }

    #[test]
    fn a_restored_sub_shape_keeps_the_kind_the_bridge_reported() {
        for (raw, expected) in [
            (SUB_SHAPE_FACE, RawSubShapeKind::Face),
            (SUB_SHAPE_EDGE, RawSubShapeKind::Edge),
            (SUB_SHAPE_VERTEX, RawSubShapeKind::Vertex),
        ] {
            assert_eq!(
                RawSubShapeKind::from_raw(raw, "a test").expect("a kind this build knows"),
                expected
            );
        }
    }

    #[test]
    fn a_sub_shape_kind_this_build_does_not_know_is_refused_rather_than_defaulted() {
        // The failure this guards is quiet: a bridge that grew a fourth kind
        // and a wrapper that mapped everything unrecognised onto `Face` would
        // hand a name geometry of a sort nobody asked for, and nothing further
        // down could tell.
        for unknown in [-1, 3, 4, i32::MAX, i32::MIN] {
            let refusal = RawSubShapeKind::from_raw(unknown, "restoring an archived shape")
                .expect_err("an unnamed kind is not a face");
            assert_eq!(refusal.kind(), ErrorKind::Kernel);
            assert!(refusal.to_string().contains("does not know"), "{refusal}");
        }
    }

    fn rectangle_segments() -> [Segment; 4] {
        let line = |start_x, start_y, end_x, end_y| Segment {
            kind: SEGMENT_LINE,
            start_x,
            start_y,
            end_x,
            end_y,
            center_x: 0.0,
            center_y: 0.0,
            radius: 0.0,
            start_angle: 0.0,
            end_angle: 0.0,
        };
        [
            line(0.0, 0.0, 10.0, 0.0),
            line(10.0, 0.0, 10.0, 5.0),
            line(10.0, 5.0, 0.0, 5.0),
            line(0.0, 5.0, 0.0, 0.0),
        ]
    }

    #[test]
    fn sweeps_refuse_invalid_angles_and_only_partial_turns_have_caps() {
        let mut session = Session::new().expect("opens a real OCCT session");
        let plane = Plane {
            origin: [0.0, 0.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let line = |start_x, start_y, end_x, end_y| Segment {
            start_x,
            start_y,
            end_x,
            end_y,
            ..Segment::zeroed()
        };
        let ring = [
            line(4.0, 0.0, 10.0, 0.0),
            line(10.0, 0.0, 10.0, 15.0),
            line(10.0, 15.0, 4.0, 15.0),
            line(4.0, 15.0, 4.0, 0.0),
        ];
        let token = CancelToken::new();
        let (origin, y) = ([0.0; 3], [0.0, 1.0, 0.0]);
        for angle in [
            0.0,
            -0.0,
            -90.0,
            360.001,
            720.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            let error = session
                .revolve(
                    &plane,
                    &ring,
                    ProfilePartition {
                        loops: &[ring.len()],
                        regions: &[1],
                    },
                    (origin, y),
                    f64::to_radians(angle),
                    &token,
                )
                .expect_err("not a sector");
            assert_eq!(error.kind(), ErrorKind::Input, "{angle}");
            assert!(error.to_string().contains("(0, 2pi]"), "{error}");
        }
        let sector = session
            .revolve(
                &plane,
                &ring,
                ProfilePartition {
                    loops: &[ring.len()],
                    regions: &[1],
                },
                (origin, y),
                std::f64::consts::FRAC_PI_2,
                &token,
            )
            .expect("a sector");
        let start = cap(&mut session, sector, false);
        let end = cap(&mut session, sector, true);
        assert_eq!((start.len(), end.len()), (1, 1));
        assert_ne!(start, end);
        let (faces, volume) = session.shape_stats(sector).expect("stats");
        assert_eq!(faces, 6);
        let quarter = std::f64::consts::PI * (100.0 - 16.0) * 15.0 / 4.0;
        assert!((volume - quarter).abs() < 1e-9 * quarter, "{volume}");
        for index in 0..ring.len() {
            let face = sweep_face(&mut session, sector, index);
            assert_eq!(face.len(), 1);
            assert!(face[0] != start[0] && face[0] != end[0]);
        }
        for face in [start[0], end[0]] {
            assert_eq!(
                session.face_surface(sector, face).expect("surface"),
                FaceSurface::Plane
            );
        }
        let full = session
            .revolve(
                &plane,
                &ring,
                ProfilePartition {
                    loops: &[ring.len()],
                    regions: &[1],
                },
                (origin, y),
                std::f64::consts::TAU,
                &token,
            )
            .expect("a full turn");
        for end in [false, true] {
            assert!(
                cap(&mut session, full, end).is_empty(),
                "a full turn has no cap ancestry"
            );
        }
        session.release(sector);
        session.release(full);
    }

    /// One whole circle as the bridge receives it.
    ///
    /// Named apart from the local `circle` bindings in the single-circle tests
    /// beside this, which are values rather than a constructor.
    fn whole_circle(center_x: f64, center_y: f64, radius: f64) -> Segment {
        let mut segment = Segment::zeroed();
        segment.kind = SEGMENT_CIRCLE;
        segment.center_x = center_x;
        segment.center_y = center_y;
        segment.radius = radius;
        segment
    }

    extern "C" fn cancel_on_third_poll(context: *mut c_void) -> i32 {
        // SAFETY: the test passes a live `AtomicUsize` for the duration of the
        // synchronous bridge call.
        let polls = unsafe { &*(context as *const AtomicUsize) };
        i32::from(polls.fetch_add(1, Ordering::SeqCst) + 1 >= 3)
    }

    /// The numbers this crate sends across the boundary are the header's.
    ///
    /// A silent disagreement here is the worst kind: the struct layout would
    /// still match, the call would still succeed, and the bridge would build
    /// the wrong curve or describe the wrong surface.
    #[test]
    fn the_segment_and_surface_numbers_match_the_c_header() {
        let header = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../ferritecad-occt-bridge/include/ferritecad_occt.h"
        ));
        for (name, value) in [
            ("FC_OCCT_SEGMENT_LINE", SEGMENT_LINE),
            ("FC_OCCT_SEGMENT_ARC", SEGMENT_ARC),
            ("FC_OCCT_SEGMENT_CIRCLE", SEGMENT_CIRCLE),
            ("FC_OCCT_SURFACE_PLANE", SURFACE_PLANE),
            ("FC_OCCT_SURFACE_CYLINDER", SURFACE_CYLINDER),
            ("FC_OCCT_SURFACE_CONE", SURFACE_CONE),
        ] {
            let found = header.split_once(&format!("{name} = "));
            assert!(found.is_some(), "{name} is declared in the header");
            let declared = found
                .expect("checked just above")
                .1
                .trim_start()
                .chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>();
            assert_eq!(declared, value.to_string(), "{name}");
        }
        // The loop boundaries are a pair of arguments, not a field, so their
        // agreement cannot be static_asserted. Read out of the header's own
        // declaration instead: the extern above and the header must name the
        // same two parameters in the same place, or the bridge would read the
        // lengths out of `base_offset`.
        let declared = header
            .split_once("FcOcctStatus fc_occt_extrude(FcOcctSession *session")
            .expect("the header declares fc_occt_extrude")
            .1
            .split_once(';')
            .expect("the declaration ends")
            .0;
        let order: Vec<&str> = [
            "const FcOcctPlane *plane",
            "const FcOcctSegment *segments",
            "size_t segment_count",
            "const size_t *loop_segment_counts",
            "size_t loop_count",
            "const size_t *region_loop_counts",
            "size_t region_count",
            "double base_offset",
            "double top_offset",
            "FcOcctCancelFn cancel",
            "void *cancel_context",
            "uint64_t *out_shape",
            "FcOcctError *out_error",
        ]
        .into_iter()
        .collect();
        let mut at = 0;
        for parameter in order {
            let found = declared[at..].find(parameter);
            assert!(
                found.is_some(),
                "fc_occt_extrude declares {parameter} after position {at}"
            );
            at += found.expect("checked just above") + parameter.len();
        }
        // The same for the revolution's own entry point: a new signature, and
        // the full-turn flag in its own place rather than in an angle slot.
        let declared = header
            .split_once("FcOcctStatus fc_occt_revolve(FcOcctSession *session")
            .expect("the header declares fc_occt_revolve")
            .1
            .split_once(';')
            .expect("the declaration ends")
            .0;
        let mut at = 0;
        for parameter in [
            "const FcOcctPlane *plane",
            "const FcOcctSegment *segments",
            "size_t segment_count",
            "const size_t *loop_segment_counts",
            "size_t loop_count",
            "const size_t *region_loop_counts",
            "size_t region_count",
            "const double *axis_origin",
            "const double *axis_direction",
            "double angle_radians",
            "FcOcctCancelFn cancel",
            "void *cancel_context",
            "uint64_t *out_shape",
            "FcOcctError *out_error",
        ] {
            let found = declared[at..].find(parameter);
            assert!(
                found.is_some(),
                "fc_occt_revolve declares {parameter} after position {at}"
            );
            at += found.expect("checked just above") + parameter.len();
        }
        // These values are also static_asserted against the actual C++ type
        // in bridge.cpp. Neither compiler can silently move a field even if
        // the struct still has the same size and every field name is present.
        assert_eq!(std::mem::align_of::<Segment>(), 8);
        assert_eq!(std::mem::size_of::<Segment>(), 80);
        assert_eq!(std::mem::offset_of!(Segment, kind), 0);
        assert_eq!(std::mem::offset_of!(Segment, start_x), 8);
        assert_eq!(std::mem::offset_of!(Segment, start_y), 16);
        assert_eq!(std::mem::offset_of!(Segment, end_x), 24);
        assert_eq!(std::mem::offset_of!(Segment, end_y), 32);
        assert_eq!(std::mem::offset_of!(Segment, center_x), 40);
        assert_eq!(std::mem::offset_of!(Segment, center_y), 48);
        assert_eq!(std::mem::offset_of!(Segment, radius), 56);
        assert_eq!(std::mem::offset_of!(Segment, start_angle), 64);
        assert_eq!(std::mem::offset_of!(Segment, end_angle), 72);
    }

    /// One whole circle, through the real bridge, with no corners at all.
    #[test]
    fn a_circular_profile_builds_an_analytic_cylinder_and_names_no_corner() {
        let mut session = Session::new().expect("opens a real OCCT session");
        let plane = Plane {
            origin: [0.0, 0.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let mut circle = Segment::zeroed();
        circle.kind = SEGMENT_CIRCLE;
        circle.center_x = 12.0;
        circle.center_y = -7.0;
        circle.radius = 10.0;
        let shape = session
            .extrude(
                &plane,
                &[circle],
                ProfilePartition {
                    loops: &[1],
                    regions: &[1],
                },
                0.0,
                15.0,
                false,
                &CancelToken::new(),
            )
            .expect("one closed curve is a whole profile");

        let (faces, volume) = session.shape_stats(shape).expect("stats");
        assert_eq!(faces, 3);
        let exact = std::f64::consts::PI * 100.0 * 15.0;
        assert!(
            (volume - exact).abs() < 1e-6 * exact,
            "{volume} is not {exact}"
        );

        let side = sweep_face(&mut session, shape, 0);
        assert_eq!(side.len(), 1);
        assert_eq!(
            session.face_surface(shape, side[0]).expect("surface"),
            FaceSurface::Cylinder { radius: 10.0 }
        );
        let (origin, axis) = session
            .cylinder_axis(shape, side[0])
            .expect("analytic cylinder axis");
        assert_eq!(origin, [12., -7., 0.]);
        assert_eq!([axis[0].abs(), axis[1].abs(), axis[2].abs()], [0., 0., 1.]);
        assert!(session.cylinder_axis(shape, u64::MAX).is_err());
        for which in [0, 1] {
            let cap = cap(&mut session, shape, which == 1);
            assert_eq!(cap.len(), 1);
            assert!(session.cylinder_axis(shape, cap[0]).is_err());
            assert_eq!(
                session.face_surface(shape, cap[0]).expect("surface"),
                FaceSurface::Plane
            );
            // A cap still meets the swept face along an edge.
            assert_eq!(between(&mut session, shape, &[side[0], cap[0]], 1).len(), 1);
        }

        // There is no corner, so there is no corner to ask about.
        assert!(links(&mut session, shape, 0, 0, 4, 2, 1).is_empty());
        assert!(links(&mut session, shape, 0, 0, 4, 2, 2).is_empty());
        // And a second segment asked for beyond the profile is still refused.
        assert!(sweep_face(&mut session, shape, 1).is_empty());

        session.release(shape);
        assert!(session.cylinder_axis(shape, side[0]).is_err());
        assert_eq!(session.live_shape_count(), 0);
    }

    /// One circular hole in one circular boundary, through the real bridge.
    ///
    /// Two closed curves, no corners anywhere, and the two cylindrical faces
    /// told apart by which loop raised them rather than by where they landed
    /// among the faces. The volume is the analytic annulus rather than the full
    /// cylinder, which is the one measurement a lost inner wire cannot pass.
    #[test]
    fn an_annular_profile_builds_two_analytic_cylinders_and_names_no_corner() {
        let mut session = Session::new().expect("opens a real OCCT session");
        let plane = Plane {
            origin: [0.0, 0.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let shape = session
            .extrude(
                &plane,
                &[
                    whole_circle(12.0, -7.0, 10.0),
                    whole_circle(12.0, -7.0, 4.0),
                ],
                ProfilePartition {
                    loops: &[1, 1],
                    regions: &[2],
                },
                0.0,
                15.0,
                false,
                &CancelToken::new(),
            )
            .expect("a circle inside a circle bounds a region with a hole");

        let (faces, volume) = session.shape_stats(shape).expect("stats");
        assert_eq!(faces, 4, "two cylindrical walls and two planar caps");
        let exact = std::f64::consts::PI * (100.0 - 16.0) * 15.0;
        assert!(
            (volume - exact).abs() < 1e-9 * exact,
            "{volume} is not the annulus {exact}; a full cylinder would be {}",
            std::f64::consts::PI * 100.0 * 15.0
        );
        assert!(session.is_valid(shape).expect("checked"));

        // Each wall belongs to the loop that drew it, in the order the loops
        // were given. Swapping these two answers is the failure a solid with
        // the right volume and the wrong identities would have.
        for (index, radius) in [(0, 10.0), (1, 4.0)] {
            let side = sweep_face(&mut session, shape, index);
            assert_eq!(side.len(), 1, "loop {index} raised one wall");
            assert_eq!(
                session.face_surface(shape, side[0]).expect("surface"),
                FaceSurface::Cylinder { radius },
                "loop {index}"
            );
        }
        for which in [0, 1] {
            let cap = cap(&mut session, shape, which == 1);
            assert_eq!(cap.len(), 1);
            assert_eq!(
                session.face_surface(shape, cap[0]).expect("surface"),
                FaceSurface::Plane
            );
            // Both walls still meet both caps along an edge each.
            for segment in [0, 1] {
                let side = sweep_face(&mut session, shape, segment)[0];
                assert_eq!(between(&mut session, shape, &[side, cap[0]], 1).len(), 1);
            }
        }

        // Neither loop has a corner, so neither has one to ask about, and
        // nothing beyond the two loops exists to ask about either.
        assert!(links(&mut session, shape, 0, 0, 4, 2, 1).is_empty());
        assert!(links(&mut session, shape, 0, 0, 4, 2, 2).is_empty());
        assert!(sweep_face(&mut session, shape, 2).is_empty());

        // The mesh of that solid is a mesh of four faces, not of three.
        let mesh = session
            .tessellate(shape, 0.05, 0.1, false, &CancelToken::new())
            .expect("the annulus tessellates");
        assert_eq!(mesh.face_shapes.len(), 4);
        assert!(mesh.indices.len() >= 3 * 4);

        // And the names survive the archive the warm cache stores.
        let named: Vec<u64> = (0..2)
            .map(|i| sweep_face(&mut session, shape, i)[0])
            .collect();
        let (bytes, slots) = session
            .encode_shape_named(shape, &named)
            .expect("archives the walls");
        let (restored, back) = session
            .decode_shape_named(&bytes, &slots)
            .expect("restores them");
        assert_eq!(back.len(), 2);
        for ((id, kind), radius) in back.iter().zip([10.0, 4.0]) {
            assert_eq!(*kind, RawSubShapeKind::Face);
            assert_eq!(
                session.face_surface(restored, *id).expect("surface"),
                FaceSurface::Cylinder { radius }
            );
        }
        let (faces, restored_volume) = session.shape_stats(restored).expect("stats");
        assert_eq!(faces, 4);
        ferritecad_fixtures::archive::assert_magnitude(volume, restored_volume, true);

        session.release(restored);
        session.release(shape);
        assert_eq!(session.live_shape_count(), 0);
    }

    /// A hole has to be a hole, and the bridge says so rather than guessing.
    ///
    /// Nesting the wrong way round, coinciding with the boundary and lying
    /// beside it are three different drawings and one refusal: none of them
    /// bounds a region with a cavity, and each would otherwise produce a solid
    /// whose cavity is wherever Open CASCADE chose to put it.
    #[test]
    fn the_bridge_refuses_a_hole_that_is_not_strictly_inside_the_boundary() {
        let mut session = Session::new().expect("opens a real OCCT session");
        let plane = Plane {
            origin: [0.0, 0.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        for (what, loops) in [
            (
                "inverted",
                [whole_circle(0.0, 0.0, 4.0), whole_circle(0.0, 0.0, 10.0)],
            ),
            (
                "coincident",
                [whole_circle(0.0, 0.0, 5.0), whole_circle(0.0, 0.0, 5.0)],
            ),
            (
                "disjoint",
                [whole_circle(0.0, 0.0, 2.0), whole_circle(9.0, 0.0, 2.0)],
            ),
        ] {
            let error = session
                .extrude(
                    &plane,
                    &loops,
                    ProfilePartition {
                        loops: &[1, 1],
                        regions: &[2],
                    },
                    0.0,
                    3.0,
                    false,
                    &CancelToken::new(),
                )
                .expect_err(what);
            assert_eq!(error.kind(), ErrorKind::Input, "{what}: {error}");
            assert!(
                error.to_string().contains("strictly inside"),
                "{what}: {error}"
            );
        }
        // Properly nested but off centre is geometry this bridge builds. The
        // narrower concentric class is a policy the evaluator applies, and
        // this records that the refusal above is about nesting, not centres.
        let eccentric = session
            .extrude(
                &plane,
                &[whole_circle(0.0, 0.0, 10.0), whole_circle(3.0, 0.0, 4.0)],
                ProfilePartition {
                    loops: &[1, 1],
                    regions: &[2],
                },
                0.0,
                2.0,
                false,
                &CancelToken::new(),
            )
            .expect("an off-centre hole is still a hole");
        session.release(eccentric);
        assert_eq!(session.live_shape_count(), 0);
    }

    /// The loop lengths have to partition the segments, and both sides say so.
    ///
    /// Checked in this crate before the pointers cross, and again in the bridge
    /// with the same rule. Neither check stands alone: the first keeps a
    /// miscounted call away from native code, and the second means the ABI is
    /// safe for any caller rather than for this one.
    #[test]
    fn loop_lengths_must_partition_the_profile_segments() {
        let mut session = Session::new().expect("opens a real OCCT session");
        let plane = Plane {
            origin: [0.0, 0.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let two = [whole_circle(0.0, 0.0, 10.0), whole_circle(0.0, 0.0, 4.0)];
        for counts in [
            Vec::new(),
            vec![1],
            vec![1, 1, 1],
            vec![3],
            vec![0, 2],
            // A length whose running total would wrap is refused, not wrapped.
            vec![usize::MAX, 1],
            vec![usize::MAX, usize::MAX],
        ] {
            let error = session
                .extrude(
                    &plane,
                    &two,
                    ProfilePartition {
                        loops: &counts,
                        regions: &[counts.len()],
                    },
                    0.0,
                    2.0,
                    false,
                    &CancelToken::new(),
                )
                .expect_err(&format!("{counts:?}"));
            assert_eq!(error.kind(), ErrorKind::Input, "{counts:?}: {error}");
            // Exercise the C ABI independently of the Rust preflight. Every
            // pointer addresses a live allocation; only the partition is bad.
            let mut shape = 0;
            let mut raw_error = RawError::empty();
            // SAFETY: session, plane, slices and output pointers are valid for
            // the call, with their real allocation lengths. No callback.
            let status = unsafe {
                fc_occt_extrude(
                    session.raw,
                    &plane,
                    two.as_ptr(),
                    two.len(),
                    counts.as_ptr(),
                    counts.len(),
                    [counts.len()].as_ptr(),
                    1,
                    0.0,
                    2.0,
                    0,
                    None,
                    std::ptr::null_mut(),
                    &mut shape,
                    &mut raw_error,
                )
            };
            assert_eq!(
                interpret(status, &raw_error, "raw partition")
                    .expect_err("invalid C partition")
                    .kind(),
                ErrorKind::Input
            );
            assert_eq!(shape, 0);
            assert_eq!(session.live_shape_count(), 0);
        }
        // Two circles in one loop reach the bridge, which refuses them as a
        // chain of closed curves rather than building one of them.
        let error = session
            .extrude(
                &plane,
                &two,
                ProfilePartition {
                    loops: &[2],
                    regions: &[1],
                },
                0.0,
                2.0,
                false,
                &CancelToken::new(),
            )
            .expect_err("a chain of two circles is not a loop");
        assert!(error.to_string().contains("whole loop"), "{error}");
        // And the one-loop spelling is exactly what it always was.
        let plate = session
            .extrude(
                &plane,
                &rectangle_segments(),
                ProfilePartition {
                    loops: &[4],
                    regions: &[1],
                },
                0.0,
                2.0,
                false,
                &CancelToken::new(),
            )
            .expect("one loop of four lines");
        session.release(plate);
        assert_eq!(session.live_shape_count(), 0);
    }

    /// A closed curve is a whole profile, and only that.
    #[test]
    fn the_bridge_refuses_a_circle_mixed_into_a_chain() {
        let mut session = Session::new().expect("opens a real OCCT session");
        let plane = Plane {
            origin: [0.0, 0.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let mut circle = Segment::zeroed();
        circle.kind = SEGMENT_CIRCLE;
        circle.radius = 5.0;
        let mut mixed = rectangle_segments().to_vec();
        mixed.push(circle);
        assert!(
            session
                .extrude(
                    &plane,
                    &mixed,
                    ProfilePartition {
                        loops: &[mixed.len()],
                        regions: &[1]
                    },
                    0.0,
                    2.0,
                    false,
                    &CancelToken::new()
                )
                .is_err()
        );
        // And a circle with no radius is refused rather than built.
        let mut degenerate = Segment::zeroed();
        degenerate.kind = SEGMENT_CIRCLE;
        for radius in [0.0, -1.0, f64::NAN] {
            degenerate.radius = radius;
            assert!(
                session
                    .extrude(
                        &plane,
                        &[degenerate],
                        ProfilePartition {
                            loops: &[1],
                            regions: &[1]
                        },
                        0.0,
                        2.0,
                        false,
                        &CancelToken::new()
                    )
                    .is_err()
            );
        }
        assert_eq!(session.live_shape_count(), 0);
    }

    #[test]
    fn the_mesher_polls_cancellation_inside_the_operation() {
        let mut session = Session::new().expect("opens a real OCCT session");
        let plane = Plane {
            origin: [0.0, 0.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let shape = session
            .extrude(
                &plane,
                &rectangle_segments(),
                ProfilePartition {
                    loops: &[4],
                    regions: &[1],
                },
                0.0,
                2.0,
                false,
                &CancelToken::new(),
            )
            .expect("builds a prism");
        let polls = AtomicUsize::new(0);
        let mut handle: *mut RawMeshHandle = std::ptr::null_mut();
        let mut error = RawError::empty();

        // The bridge checks once before and once after OCCT. Cancelling only
        // on the third callback means this cannot pass unless the progress
        // indicator itself was polled during `Perform`.
        // SAFETY: every pointer is valid for this synchronous call.
        let status = unsafe {
            fc_occt_tessellate(
                session.raw,
                shape,
                0.01,
                0.5,
                0,
                0,
                Some(cancel_on_third_poll),
                &polls as *const AtomicUsize as *mut c_void,
                &mut handle,
                &mut error,
            )
        };
        assert_eq!(status, STATUS_CANCELLED);
        assert!(
            handle.is_null(),
            "a cancelled tessellation allocated a handle"
        );
        assert!(polls.load(Ordering::SeqCst) >= 3);

        session.release(shape);
        assert_eq!(session.live_shape_count(), 0);
    }

    #[test]
    fn the_bridge_rejects_trailing_bytes_and_history_queries_on_a_decoded_shape() {
        let mut session = Session::new().expect("opens a real OCCT session");
        let plane = Plane {
            origin: [0.0, 0.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let original = session
            .extrude(
                &plane,
                &rectangle_segments(),
                ProfilePartition {
                    loops: &[4],
                    regions: &[1],
                },
                0.0,
                2.0,
                false,
                &CancelToken::new(),
            )
            .expect("builds a prism");
        let bytes = session.encode_shape(original).expect("encodes");

        let mut with_trailing_byte = bytes.clone();
        with_trailing_byte.push(0);
        let err = session
            .decode_shape(&with_trailing_byte)
            .expect_err("the C ABI must consume the whole input");
        assert_eq!(err.kind(), ErrorKind::Input);
        assert_eq!(session.live_shape_count(), 1);

        let decoded = session.decode_shape(&bytes).expect("decodes");
        assert_eq!(
            session
                .naming_data(decoded, true)
                .expect_err("restored geometry has no provenance")
                .kind(),
            ErrorKind::Unsupported
        );
        assert!(
            !session
                .naming_data(decoded, false)
                .expect("restored topology")
                .is_empty()
        );

        session.release(original);
        session.release(decoded);
        assert_eq!(session.live_shape_count(), 0);
    }

    #[test]
    fn a_failed_or_rejected_step_import_keeps_no_shapes() {
        let mut session = Session::new().expect("opens a real OCCT session");
        let step: &[u8] = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/step/canonical/01-single-part.step"
        ));

        let mut error = RawError::empty();
        // SAFETY: passing a null output handle tests argument rejection before
        // any definition can be registered.
        let status = unsafe {
            fc_occt_import_step(
                session.raw,
                step.as_ptr(),
                step.len(),
                std::ptr::null_mut(),
                &mut error,
            )
        };
        assert_eq!(status, STATUS_INVALID_INPUT);
        assert_eq!(
            session.live_shape_count(),
            0,
            "a refused call registered definitions"
        );

        // A rejected file (missing identity or malformed payload) must also
        // leave zero shapes in the session.
        let report = session
            .import_step(b"not a STEP file")
            .expect("returns rejected report");
        assert!(!report.is_empty());
        assert_eq!(
            session.live_shape_count(),
            0,
            "a rejected STEP import leaked definitions"
        );
    }

    /// §28A: the selected-edge fillet's entry points, read out of the header
    /// in the order the extern above passes them.
    #[test]
    fn the_fillet_edge_arguments_match_the_c_header() {
        let header = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../ferritecad-occt-bridge/include/ferritecad_occt.h"
        ));
        for (entry, parameters) in [
            (
                "FcOcctStatus fc_occt_fillet_edges(",
                &[
                    "FcOcctSession *session",
                    "uint64_t target",
                    "const uint64_t *edges",
                    "size_t edge_count",
                    "double radius",
                    "const FcOcctVariableFillet *variable",
                    "FcOcctCancelFn cancel",
                    "void *cancel_context",
                    "uint64_t *out_shape",
                    "double *out_removed_volume",
                    "FcOcctError *out_error",
                ][..],
            ),
            (
                "FcOcctStatus fc_occt_chamfer_edges(",
                &[
                    "FcOcctSession *session",
                    "uint64_t target",
                    "const uint64_t *edges",
                    "size_t edge_count",
                    "double distance",
                    "FcOcctCancelFn cancel",
                    "void *cancel_context",
                    "uint64_t *out_shape",
                    "double *out_removed_volume",
                    "FcOcctError *out_error",
                ][..],
            ),
        ] {
            let declared = header
                .split_once(entry)
                .expect("the header declares both fillet entry points")
                .1
                .split_once(';')
                .expect("the declaration ends")
                .0;
            let mut at = 0;
            for parameter in parameters {
                let found = declared[at..].find(parameter);
                assert!(
                    found.is_some(),
                    "{entry} declares {parameter} after position {at}"
                );
                at += found.expect("checked just above") + parameter.len();
            }
            assert_eq!(
                declared[at..].trim(),
                ") FC_OCCT_NOEXCEPT",
                "{entry} declares nothing after its error"
            );
        }
    }

    fn line(start: [f64; 2], end: [f64; 2]) -> Segment {
        let mut segment = Segment::zeroed();
        segment.kind = SEGMENT_LINE;
        segment.start_x = start[0];
        segment.start_y = start[1];
        segment.end_x = end[0];
        segment.end_y = end[1];
        segment
    }

    /// §28A: one vertical edge of a translated plate, through the real bridge,
    /// with every argument the entry point checks refused on its own.
    #[test]
    fn one_edge_fillet_rounds_exactly_that_edge_and_refuses_bad_arguments() {
        let mut session = Session::new().expect("opens a real OCCT session");
        let plane = Plane {
            origin: [0.0, 0.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
        };
        let (x0, y0, w, d, h) = (-4.5, 3.25, 37.5, 12.25, 6.75);
        let c = [[x0, y0], [x0 + w, y0], [x0 + w, y0 + d], [x0, y0 + d]];
        let segments: Vec<Segment> = (0..4).map(|i| line(c[i], c[(i + 1) % 4])).collect();
        let shape = session
            .extrude(
                &plane,
                &segments,
                ProfilePartition {
                    loops: &[4],
                    regions: &[1],
                },
                0.0,
                h,
                false,
                &CancelToken::new(),
            )
            .expect("a plate");
        let side = sweep_face(&mut session, shape, 0)[0];
        let never = CancelToken::new();

        // Nothing but a fresh fillet result answers for its fillet faces.
        assert!(links(&mut session, shape, shape, 0, 1, 2, 0).is_empty());
        // An edge the target does not have, a face where an edge belongs, a
        // target the session does not hold, and a cancelled run.
        let edge = corner(&mut session, shape, 0)[0];
        assert!(
            session
                .fillet_edges(shape, &[u64::MAX], 2.5, None, &never)
                .is_err()
        );
        assert!(
            session
                .fillet_edges(shape, &[side], 2.5, None, &never)
                .is_err()
        );
        assert!(
            session
                .fillet_edges(u64::MAX, &[edge], 2.5, None, &never)
                .is_err()
        );
        let cancelled = CancelToken::new();
        cancelled.cancel();
        assert!(
            session
                .fillet_edges(shape, &[edge], 2.5, None, &cancelled)
                .is_err()
        );
        // A radius the kernel cannot build is refused, never clamped.
        assert!(
            session
                .fillet_edges(shape, &[edge], d, None, &never)
                .is_err()
        );
        assert_eq!(session.live_shape_count(), 1, "a refusal kept nothing");

        let r = 2.375;
        let mut centres = Vec::new();
        for joint in 0..4 {
            let edge = corner(&mut session, shape, joint)[0];
            let (rounded, removed) = session
                .fillet_edges(shape, &[edge], r, None, &never)
                .expect("a real fillet");
            let expected = (1.0 - std::f64::consts::PI / 4.0) * r * r * h;
            assert!(
                (removed - expected).abs() < 1e-9 * w * d * h,
                "{removed} is not {expected}"
            );
            let (faces, volume) = session.shape_stats(rounded).expect("stats");
            assert_eq!(faces, 7);
            assert!((volume - (w * d * h - expected)).abs() < 1e-9 * w * d * h);
            let generated = links(&mut session, rounded, shape, edge, 1, 2, 0);
            assert_eq!(generated.len(), 1, "exactly one face replaced the edge");
            assert_eq!(
                session
                    .face_surface(rounded, generated[0])
                    .expect("surface"),
                FaceSurface::Cylinder { radius: r }
            );
            let (origin, axis) = session
                .cylinder_axis(rounded, generated[0])
                .expect("analytic axis");
            assert!(axis[0].abs() < 1e-12 && axis[1].abs() < 1e-12);
            assert!((axis[2].abs() - 1.0).abs() < 1e-12);
            centres.push([origin[0], origin[1]]);
            // The rounded edge is reported gone, not kept or moved.
            assert!(
                session
                    .naming_data(rounded, true)
                    .expect("history")
                    .as_chunks::<6>()
                    .0
                    .iter()
                    .any(|r| r[0] == shape && r[1] == edge && r[2] == 1 && r[3] == 3)
            );
            session.release(rounded);
        }
        // Four joints, four different corners, each centre r inward of its own.
        let inward = |corner: [f64; 2]| {
            [
                corner[0] + if corner[0] == x0 { r } else { -r },
                corner[1] + if corner[1] == y0 { r } else { -r },
            ]
        };
        for corner in c {
            let [ex, ey] = inward(corner);
            assert_eq!(
                centres
                    .iter()
                    .filter(|[x, y]| (x - ex).abs() < 1e-9 && (y - ey).abs() < 1e-9)
                    .count(),
                1,
                "corner {corner:?} was rounded exactly once: {centres:?}"
            );
        }
        session.release(shape);
        assert_eq!(session.live_shape_count(), 0);
    }
}
