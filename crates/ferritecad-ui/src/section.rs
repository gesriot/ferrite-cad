// SPDX-License-Identifier: MIT
//! Transient camera state. Only the window knows how to resolve a reference.
use ferritecad_types::{ContentHash, ObjectId};
use ferritecad_viewport::SectionPlane;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionSource {
    XY,
    XZ,
    YZ,
    Datum(ObjectId),
    FixedFace,
    Face {
        body: ObjectId,
        producer: ObjectId,
        digest: ContentHash,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionView {
    pub source: SectionSource,
    pub base: SectionPlane,
    pub offset_mm: f64,
    pub flipped: bool,
    pub missing: bool,
}

impl SectionView {
    pub fn plane(self) -> SectionPlane {
        let plane = SectionPlane {
            offset: self.base.offset + self.offset_mm,
            ..self.base
        };
        if self.flipped { plane.flipped() } else { plane }
    }
}
