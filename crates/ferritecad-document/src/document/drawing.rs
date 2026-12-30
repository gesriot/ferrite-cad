// SPDX-License-Identifier: MIT
//! A sheet is an optional document extension. No feature consumes its names.
use super::{Document, DocumentWriter};
use crate::{EntityKind, ReferenceMeaning, Selection};
use ferritecad_kernel::DrawingView;
use ferritecad_types::{CadError, ContentHash, ObjectId, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawingSheet {
    pub id: ObjectId,
    pub title: String,
    pub size: [f64; 2],
    pub bodies: BTreeSet<ObjectId>,
    pub hidden: bool,
    pub smooth: bool,
    pub views: Vec<SheetView>,
    pub dimensions: Vec<SheetDimension>,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "DrawingView", rename_all = "snake_case")]
enum View {
    Front,
    Top,
    Right,
    Isometric,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheetView {
    #[serde(with = "View")]
    pub view: DrawingView,
    /// Centre of projected geometry, in mm from the top left of the sheet.
    pub center: [f64; 2],
    pub scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawingTarget {
    pub body: ObjectId,
    pub name: ReferenceMeaning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DimensionKind {
    Length,
    Distance,
    Diameter,
    Radius,
    Angle,
    Hole,
    /// Extremes of the named supports along a view axis.
    Width,
    Height,
}

impl DimensionKind {
    pub fn paired(self) -> bool {
        matches!(
            self,
            Self::Distance | Self::Angle | Self::Width | Self::Height
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheetDimension {
    #[serde(with = "View")]
    pub view: DrawingView,
    pub kind: DimensionKind,
    pub targets: Vec<DrawingTarget>,
    /// Text anchor in paper millimetres. Automatic anchors may reflow.
    pub at: [f64; 2],
    pub automatic: bool,
}

impl DrawingSheet {
    pub fn validate(&self) -> Result<()> {
        let on_paper = |p: [f64; 2]| (0..2).all(|i| (0. ..=self.size[i]).contains(&p[i]));
        let mut views = BTreeSet::new();
        if self.size.iter().any(|v| !(100. ..=2000.).contains(v))
            || self.title.chars().any(char::is_control)
            || self.title.chars().count() > 120
            || self.views.is_empty()
            || self.views.iter().any(|v| {
                !views.insert(v.view)
                    || !v.scale.is_finite()
                    || v.scale <= 0.
                    || !on_paper(v.center)
            })
            || self.dimensions.len() > 10000
        {
            return Err(CadError::input(
                "Invalid drawing sheet, title or view placement.",
            ));
        }
        for d in &self.dimensions {
            if !views.contains(&d.view)
                || !on_paper(d.at)
                || (if d.kind == DimensionKind::Hole {
                    !(1..=1000).contains(&d.targets.len())
                } else {
                    d.targets.len() != 1 + usize::from(d.kind.paired())
                })
                || d.targets.iter().any(|t| {
                    t.name.kind == EntityKind::Vertex || t.name.selection != Selection::One
                })
                || d.targets.iter().collect::<BTreeSet<_>>().len() != d.targets.len()
            {
                return Err(CadError::input(
                    "Check the dimension's view, position and named supports.",
                ));
            }
        }
        Ok(())
    }
}

impl Document {
    pub fn drawing_sheet(&self) -> Result<Option<DrawingSheet>> {
        let error = |e| CadError::io("reading the drawing sheet", e);
        let exists: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='drawing_sheet')",
                [],
                |r| r.get(0),
            )
            .map_err(error)?;
        if !exists {
            return Ok(None);
        }
        let (bytes, hash):(Vec<u8>,Vec<u8>)=self.conn.query_row(
            "SELECT payload, payload_hash FROM drawing_sheet WHERE id=1 AND length(payload)<=16777216", [], |r|Ok((r.get(0)?,r.get(1)?))).map_err(error)?;
        if hash != ContentHash::of_bytes(&bytes).as_bytes() {
            return Err(CadError::input("Drawing sheet checksum mismatch."));
        }
        let mut reader = bytes.as_slice();
        let sheet: DrawingSheet = ciborium::from_reader(&mut reader)
            .map_err(|e| CadError::input_because("decoding drawing sheet", e))?;
        if !reader.is_empty() {
            return Err(CadError::input("Trailing bytes after drawing sheet."));
        }
        sheet.validate()?;
        Ok(Some(sheet))
    }
}

impl DocumentWriter<'_> {
    pub(crate) fn set_drawing(&mut self, sheet: &DrawingSheet) -> Result<()> {
        sheet.validate()?;
        let mut bytes = Vec::new();
        ciborium::into_writer(sheet, &mut bytes)
            .map_err(|e| CadError::input_because("encoding drawing sheet", e))?;
        if bytes.len() > 16 * 1024 * 1024 {
            return Err(CadError::input("Drawing exceeds 16 MiB."));
        }
        self.tx
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS drawing_sheet (
            id INTEGER PRIMARY KEY CHECK(id=1), payload BLOB NOT NULL,
            payload_hash BLOB NOT NULL CHECK(length(payload_hash)=32)) STRICT;",
            )
            .map_err(|e| CadError::io("creating drawing sheet", e))?;
        self.tx
            .execute(
                "INSERT INTO drawing_sheet VALUES (1,?1,?2)
            ON CONFLICT(id) DO UPDATE SET payload=?1, payload_hash=?2",
                rusqlite::params![bytes, ContentHash::of_bytes(&bytes).as_bytes().as_slice()],
            )
            .map_err(|e| CadError::io("saving drawing sheet", e))?;
        Ok(())
    }
}
