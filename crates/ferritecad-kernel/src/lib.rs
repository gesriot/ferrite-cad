// SPDX-License-Identifier: MIT
//! What FerriteCAD asks a geometry kernel to do, expressed without naming one.
//!
//! This crate is a contract and nothing else. It computes no geometry, links no
//! library and has no build script. Its job is to state precisely enough what a
//! kernel must provide that an adapter can be written against it, an evaluator
//! can be written against it, and neither has to know which kernel is present.
//!
//! # What may not appear here
//!
//! No Open CASCADE type, handle or header. No raw pointer. No face index, edge
//! index or traversal position in any persisted form. Those are the things that
//! make a parametric model quietly point at different geometry after an
//! upstream edit, and keeping them out of this file is what makes swapping a
//! kernel a matter of replacing an adapter rather than rewriting a document.
//!
//! # Handles are session-local and never persisted
//!
//! [`ShapeHandle`] and [`SubShapeHandle`] are tokens a kernel session hands out
//! and only that session understands. They implement no serialisation, they
//! carry the identity of the session that issued them, and a session rejects a
//! handle it did not issue. The durable half of naming — names derived from
//! feature inputs — lives in `ferritecad-topology`; this crate deliberately
//! cannot express it.
//!
//! # These are not the document's types
//!
//! `ferritecad-document` has its own sketch, point and entity-kind types.
//! Nothing here reuses them, and that is on purpose: a persisted feature
//! payload and a kernel request answer to different pressures, and a shared
//! type would drag one set of constraints into the other. The evaluator
//! converts between them explicitly, where the conversion can be read and
//! tested.

/// One instance of a shape. Repeated occurrences can share a triangulation.
#[derive(Clone, Copy, Debug)]
pub struct DrawingPart {
    pub shape: ShapeHandle,
    pub placement: ferritecad_types::Transform,
}

#[derive(Debug)]
pub struct DrawingLines {
    pub views: Vec<Vec<DrawingLine>>,
    /// Input indices with incomplete face tessellation. The caller decides
    /// whether a partial drawing may be published.
    pub omitted: Vec<usize>,
}

/// Intersection of the material with one coordinate plane, in model mm.
#[derive(Debug, Default)]
pub struct DrawingSection {
    pub segments: Vec<[[f64; 2]; 2]>,
    pub area: f64,
}

/// Orthographic view in model coordinates, with the vertical axis pointing up.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum DrawingView {
    Front,
    Top,
    Right,
    Isometric,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum LineKind {
    Visible,
    Hidden,
    Smooth,
    SmoothHidden,
    Center,
    Thread,
}

/// A segment on the projection plane, before sheet placement. Coordinates in mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawingLine {
    pub kind: LineKind,
    pub start: [f64; 2],
    pub end: [f64; 2],
}

mod context;
mod handle;
mod identity;
mod kernel;
mod measurement;
pub use measurement::{
    AnalyticEdge, Between, CircularSpan, EllipticalSpan, LocatedElement, Measurement, Relation,
};
mod ellipse;
mod naming;
pub use ellipse::Ellipse;
mod profile;
mod refusal;
mod request;
mod result;

pub mod mock;

pub use context::{CancelToken, OperationContext, ProgressSink};
pub use handle::{FaceSurface, SessionId, ShapeHandle, SubShapeHandle, SubShapeKind};
pub use identity::KernelIdentity;
pub use kernel::{
    ARCHIVE_RELATIVE_TOLERANCE, GeometryKernel, SplitSide, StepModel, StepProduct,
    archive_error_fraction, boolean_cache_key, extrude_cache_key, revolve_cache_key,
    tessellation_cache_key,
};
pub use profile::{
    FacePlane, PlanarPoint, Profile, ProfileLoop, ProfileRegion, ProfileSegment, SegmentGeometry,
    SketchPlane, SplineGeometry,
};
pub use refusal::TessellationRefusal;
pub use request::{
    BooleanKind, BooleanRequest, ChamferRequest, DraftRequest, ExtrudeExtent, ExtrudeRequest,
    FilletRequest, HelixRequest, LoftRequest, MoveFacesRequest, PartialTurn, PathBend, PathRun,
    PatternLayout, PipeRequest, RevolveAxis, RevolveRequest, RevolveTurn, ShellRequest,
    SweepPathRequest, TessellationParams,
};
pub use result::{
    ArchiveSlot, BrepBlob, Mesh, MeshEdgeRange, MeshEdges, MeshFaceRange, MeshVertexRange,
    MeshVertices, OperationResult,
};

pub use naming::{
    HoleRequest, HoleSection, NamingHistory, NamingInput, NamingOperation, NamingRelation,
    ShapeTopology, SolidWitness,
};

/// A connected open chain in sketch coordinates. Offsets are measured
/// from the sketch towards the negative and positive normals.
#[derive(Debug, Clone)]
pub struct RibRequest {
    pub target: ShapeHandle,
    pub plane: SketchPlane,
    pub lines: Vec<ProfileSegment>,
    pub offsets: [f64; 2],
    pub draft: f64,
}

/// Meridian faces at one persistent sketch point. Tags are part of the name archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum BossSection {
    Foot = 0,
    Outer = 1,
    Root = 2,
    Rim = 3,
    Bore = 4,
}
impl BossSection {
    pub fn from_tag(tag: u8) -> Option<Self> {
        use BossSection::*;
        [Foot, Outer, Root, Rim, Bore]
            .get(usize::from(tag))
            .copied()
    }
}

/// The joined body and, when requested for patterning, its separate additive tool.
/// Both handles belong to the caller.
#[derive(Debug)]
pub struct ReinforcementResult {
    pub shape: ShapeHandle,
    pub tool: Option<ShapeHandle>,
}

/// One set of solid or hollow posts. Axes start in the solved sketch plane.
#[derive(Debug, Clone)]
pub struct BossRequest {
    pub target: ShapeHandle,
    pub plane: SketchPlane,
    pub centres: Vec<(ferritecad_types::StableEntityId, PlanarPoint)>,
    pub reversed: bool,
    pub diameter: f64,
    pub bore: f64,
    pub fillet: f64,
    pub draft: f64,
    pub limit: FacePlane,
}

/// A row of hooks or their receivers on a second, perpendicular face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapRequest {
    pub base: SubShapeHandle,
    pub wall: Option<SubShapeHandle>,
    pub ledge: bool,
    /// Mount coordinates, direction, arm length, thickness, width, reach,
    /// entry and release angles, clearance, count and pitch. Millimetres and radians.
    pub dimensions: [f64; 12],
}

/// A planar array of equal openings in one cut.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridRequest {
    pub face: SubShapeHandle,
    /// Zero for a circle or the number of polygon sides.
    pub sides: u32,
    pub size: f64,
    pub wall: f64,
    pub margin: f64,
    pub depth: Option<f64>,
}

/// A row of fingerss or their receivers on the opposite plate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JointRequest {
    pub base: SubShapeHandle,
    pub wall: Option<SubShapeHandle>,
    /// Count, width, clearance and cutter radius.
    pub dimensions: [f64; 4],
}

/// Build a lip from a rim or cut its mate into an opposing face.
#[derive(Debug, Clone, Copy)]
pub struct LipRequest {
    pub rim: SubShapeHandle,
    pub lid: Option<SubShapeHandle>,
    pub height: f64,
    pub thickness: f64,
    pub clearance: f64,
    pub draft: f64,
    pub fillet: f64,
}

/// Geometry of an unbroken cylindrical wall. Axis points from the entry rim into the part.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThreadCylinder {
    pub origin: [f64; 3],
    pub axis: [f64; 3],
    pub diameter: f64,
    pub length: f64,
    pub internal: bool,
    /// Both rims open into faces surrounding the bore.
    pub through: bool,
}
#[derive(Debug, Clone, Copy)]
pub struct ThreadRequest {
    pub face: SubShapeHandle,
    pub size: f64,
    pub pitch: f64,
    pub length: f64,
    pub gap: f64,
    pub left: bool,
    pub reverse: bool,
    pub chamfer: bool,
    pub cosmetic: bool,
}

/// Roles along the meridian, independent of how many turns survive trimming.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum ThreadSection {
    Major = 0,
    Falling = 1,
    Minor = 2,
    Rising = 3,
    Chamfer = 4,
    Runout = 5,
}
impl ThreadSection {
    pub fn from_tag(tag: u8) -> Option<Self> {
        use ThreadSection::*;
        [Major, Falling, Minor, Rising, Chamfer, Runout]
            .get(usize::from(tag))
            .copied()
    }
}
