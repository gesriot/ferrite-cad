// SPDX-License-Identifier: MIT
use std::collections::{BTreeMap, BTreeSet};

use crate::{SubShapeHandle, SubShapeKind};
use ferritecad_types::StableEntityId;

/// Complete elementary topology. Handles and incidence are session-local.
#[derive(Debug, Clone, Default)]
pub struct ShapeTopology {
    pub adjacent_faces: BTreeMap<SubShapeHandle, BTreeSet<SubShapeHandle>>,
}

impl ShapeTopology {
    pub fn entities(&self, kind: SubShapeKind) -> impl Iterator<Item = SubShapeHandle> + '_ {
        self.adjacent_faces
            .keys()
            .copied()
            .filter(move |s| s.kind() == kind)
    }
}

/// A face of the revolved meridian. Values are part of the naming archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum HoleSection {
    /// Closing disk at the sketch plane.
    Entry = 0,
    /// Cylindrical bore.
    Wall = 1,
    /// Drill point.
    Tip = 2,
    /// Flat end.
    Bottom = 3,
    /// Outer cylindrical wall.
    Counterbore = 4,
    /// Counterbore shoulder.
    Floor = 5,
    /// Conical entrance.
    Countersink = 6,
}

impl HoleSection {
    /// Read a section tag without depending on tool traversal order.
    pub fn from_tag(tag: u8) -> Option<Self> {
        use HoleSection::*;
        [Entry, Wall, Tip, Bottom, Counterbore, Floor, Countersink]
            .into_iter()
            .find(|v| *v as u8 == tag)
    }
}

/// Meridian swept once and placed at each centre for a single Cut.
#[derive(Debug, Clone)]
pub struct HoleRequest {
    /// Apply only the non-seed placements of a prior drill.
    pub pattern: Option<(ferritecad_types::ObjectId, crate::PatternLayout)>,
    /// Preceding solid set.
    pub target: crate::ShapeHandle,
    /// Evaluated sketch plane.
    pub plane: crate::SketchPlane,
    /// Drill along the normal if true.
    pub reversed: bool,
    /// Point identities and solved coordinates in sketch space.
    pub centres: Vec<(StableEntityId, crate::PlanarPoint)>,
    /// Successive endpoints (role, radius, depth) in mm from (0,0) back to the axis.
    pub profile: Vec<(HoleSection, f64, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NamingInput {
    Thread(crate::ThreadSection),
    /// Profile face at a stable location inside a print feature.
    Detail(u64),
    /// A meridian section at one sketch point.
    Boss {
        point: StableEntityId,
        section: crate::BossSection,
    },
    /// A meridian section at one sketch point.
    Hole {
        point: StableEntityId,
        section: HoleSection,
    },
    HoleInstance {
        source: ferritecad_types::ObjectId,
        point: StableEntityId,
        section: HoleSection,
        index: u16,
    },
    /// An original tool subshape used in one transformed copy.
    Instance {
        source: SubShapeHandle,
        index: u16,
    },
    /// A Loft curve or stored endpoint, qualified by its own sketch plane.
    Section {
        plane: ferritecad_types::ObjectId,
        curve: StableEntityId,
        end: Option<bool>,
    },
    SubShape(SubShapeHandle),
    Curve(StableEntityId),
    CurveEnd {
        curve: StableEntityId,
        end: bool,
    },
    Cap {
        end: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NamingRelation {
    Kept,
    Modified,
    Generated,
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamingOperation {
    Extrude,
    Revolve,
    Cut,
    Fillet,
    Chamfer,
    Fuse,
    Common,
    KeepSolids,
    /// A solid hollowed through one or more faces.
    Shell,
    /// One multi-tool operation of a pattern.
    Pattern,
    /// All points in one Cut.
    Hole,
    /// Removal of named faces by extending their neighbours.
    DeleteFaces,
    /// An offset along the material normal of each selected face.
    MoveFaces,
    Thread,
    Lip,
    Hook,
    Fingers,
    Groove,
    Catch,
    Sockets,
    Grid,
    Rib,
    Boss,
    /// Tapered faces about a neutral plane.
    Draft,
    /// A solid through ordered sketch sections.
    Loft,
    /// A constant-pitch sweep about a directed axis.
    Helix,
    /// Transport along a planar path.
    Sweep,
    /// A rigid, one-to-one mapping of the preceding result.
    Move,
    /// Separate solids at an oriented plane.
    Split,
}

impl NamingOperation {
    pub fn tag(self) -> u8 {
        match self {
            Self::Extrude => 0,
            Self::Revolve => 1,
            Self::Cut => 2,
            Self::Fillet => 3,
            Self::Chamfer => 4,
            Self::Fuse => 5,
            Self::Common => 6,
            Self::KeepSolids => 7,
            Self::Shell => 8,
            Self::Pattern => 9,
            Self::Hole => 10,
            Self::Draft => 11,
            Self::Loft => 12,
            Self::Helix => 13,
            Self::Sweep => 14,
            Self::Move => 15,
            Self::Split => 16,
            Self::DeleteFaces => 17,
            Self::MoveFaces => 18,
            Self::Rib => 19,
            Self::Boss => 20,
            Self::Thread => 21,
            Self::Lip => 22,
            Self::Hook => 24,
            Self::Fingers => 27,
            Self::Groove => 23,
            Self::Catch => 25,
            Self::Sockets => 28,
            Self::Grid => 26,
        }
    }

    /// The operation [`Self::tag`] encodes as `tag`.
    pub fn from_tag(tag: u8) -> Option<Self> {
        [
            Self::Extrude,
            Self::Revolve,
            Self::Cut,
            Self::Fillet,
            Self::Chamfer,
            Self::Fuse,
            Self::Common,
            Self::KeepSolids,
            Self::Shell,
            Self::Pattern,
            Self::Hole,
            Self::Draft,
            Self::Loft,
            Self::Sweep,
            Self::Helix,
            Self::Move,
            Self::Split,
            Self::DeleteFaces,
            Self::MoveFaces,
            Self::Rib,
            Self::Boss,
            Self::Thread,
            Self::Lip,
            Self::Hook,
            Self::Fingers,
            Self::Groove,
            Self::Catch,
            Self::Sockets,
            Self::Grid,
        ]
        .into_iter()
        .find(|operation| operation.tag() == tag)
    }
}

/// Every face, edge and vertex of every input has an account. Deleted refers
/// to survival of the input; generated descendants may still exist.
#[derive(Debug, Clone, Default)]
pub struct NamingHistory {
    pub operation: Option<NamingOperation>,
    /// Incident outer-curve witnesses when regions or surface seams produce several caps.
    pub cap_boundaries: BTreeMap<SubShapeHandle, BTreeSet<StableEntityId>>,
    pub relations: BTreeSet<(NamingInput, NamingRelation, Option<SubShapeHandle>)>,
}

/// One face reference after exact or complete-family resolution.
#[derive(Debug)]
pub struct SolidWitness {
    pub reference: StableEntityId,
    pub faces: Vec<SubShapeHandle>,
}
