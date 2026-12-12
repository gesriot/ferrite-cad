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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NamingInput {
    /// An original tool subshape used in one transformed copy.
    Instance {
        source: SubShapeHandle,
        index: u16,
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
