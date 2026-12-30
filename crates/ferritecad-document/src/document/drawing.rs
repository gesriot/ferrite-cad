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
    /// Absent on legacy sheets, whose centres and scales are authoritative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<SheetLayout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<SectionView>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub conditions: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<DrawingNote>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectionAngle {
    First,
    Third,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheetLayout {
    pub projection: ProjectionAngle,
    pub auto_scale: bool,
    pub auto_paper: bool,
    pub positioned: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SectionView {
    #[serde(with = "View")]
    pub source: DrawingView,
    pub vertical: bool,
    /// Model coordinate along the horizontal (vertical cut) or vertical axis.
    pub offset: f64,
    pub center: [f64; 2],
}

impl SectionView {
    pub fn axis(self) -> Option<usize> {
        let axes = match self.source {
            DrawingView::Front => [0, 2],
            DrawingView::Top => [0, 1],
            DrawingView::Right => [1, 2],
            DrawingView::Isometric => return None,
        };
        Some(axes[usize::from(!self.vertical)])
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawingNote {
    pub text: String,
    pub at: [f64; 2],
    pub tip: [f64; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Tolerance {
    Symmetric(f64),
    Limits { upper: f64, lower: f64 },
    Fit(String),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DimensionStyle {
    pub tolerance: Option<Tolerance>,
    pub text: String,
}

impl DimensionStyle {
    fn is_empty(&self) -> bool {
        self.text.is_empty() && self.tolerance.is_none()
    }
    pub fn validate(&self) -> Result<()> {
        let valid = match &self.tolerance {
            None => true,
            Some(Tolerance::Symmetric(v)) => v.is_finite() && *v > 0.,
            Some(Tolerance::Limits { upper, lower }) => {
                upper.is_finite() && lower.is_finite() && upper > lower
            }
            Some(Tolerance::Fit(f)) => {
                let letters = f.chars().take_while(char::is_ascii_alphabetic).count();
                (1..=2).contains(&letters)
                    && f[letters..].len() <= 2
                    && f[letters..].parse::<u8>().is_ok_and(|grade| grade <= 18)
            }
        };
        if !valid || !printable(&self.text, 64) {
            return Err(CadError::input(
                "Check the tolerance, fit and dimension text.",
            ));
        }
        Ok(())
    }
}

fn printable(text: &str, limit: usize) -> bool {
    text.chars().count() <= limit && !text.chars().any(char::is_control)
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
    /// Coordinate between two named lines or centres in the same view.
    OffsetX,
    OffsetY,
}

impl DimensionKind {
    pub fn paired(self) -> bool {
        matches!(
            self,
            Self::Distance
                | Self::Angle
                | Self::Width
                | Self::Height
                | Self::OffsetX
                | Self::OffsetY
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
    #[serde(default, skip_serializing_if = "DimensionStyle::is_empty")]
    pub style: DimensionStyle,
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
            || !printable(&self.conditions, 80)
            || self.notes.len() > 1000
            || self.notes.iter().any(|n| {
                !on_paper(n.at)
                    || !on_paper(n.tip)
                    || !printable(&n.text, 120)
                    || n.text.trim().is_empty()
            })
            || self.section.is_some_and(|s| {
                !views.contains(&s.source)
                    || s.axis().is_none()
                    || !on_paper(s.center)
                    || !s.offset.is_finite()
            })
        {
            return Err(CadError::input(
                "Invalid drawing sheet, title or view placement.",
            ));
        }
        for d in &self.dimensions {
            d.style.validate()?;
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

impl Tolerance {
    /// Deviations use display units. An empty field removes the tolerance.
    pub fn parse(input: &str) -> Result<Option<Self>> {
        let text = input.trim();
        if text.is_empty() {
            return Ok(None);
        }
        let value = |s: &str| {
            s.trim()
                .replace(',', ".")
                .replace('−', "-")
                .parse::<f64>()
                .map_err(|_| CadError::input("Use ±0.1, +0.2/-0.1 or H7."))
        };
        let tolerance = if let Some((hi, lo)) = text.split_once('/') {
            Self::Limits {
                upper: value(hi)?,
                lower: value(lo)?,
            }
        } else if text.starts_with(char::is_alphabetic) {
            Self::Fit(text.to_string())
        } else {
            Self::Symmetric(value(text.trim_start_matches('±'))?)
        };
        let style = DimensionStyle {
            tolerance: Some(tolerance),
            text: String::new(),
        };
        style.validate()?;
        Ok(style.tolerance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_sheet_and_dimension_reencode_identically() {
        #[derive(Serialize)]
        struct Legacy {
            id: ObjectId,
            title: String,
            size: [f64; 2],
            bodies: BTreeSet<ObjectId>,
            hidden: bool,
            smooth: bool,
            views: Vec<SheetView>,
            dimensions: Vec<Dimension>,
        }
        #[derive(Serialize)]
        struct Dimension {
            #[serde(with = "View")]
            view: DrawingView,
            kind: DimensionKind,
            targets: Vec<DrawingTarget>,
            at: [f64; 2],
            automatic: bool,
        }
        let body = ObjectId::new();
        let legacy = Legacy {
            id: ObjectId::new(),
            title: "Cap".into(),
            size: [297., 210.],
            bodies: [body].into(),
            hidden: true,
            smooth: false,
            views: vec![
                SheetView {
                    view: DrawingView::Top,
                    center: [90., 40.],
                    scale: 1.,
                },
                SheetView {
                    view: DrawingView::Front,
                    center: [90., 120.],
                    scale: 1.,
                },
            ],
            dimensions: vec![Dimension {
                view: DrawingView::Top,
                kind: DimensionKind::Length,
                targets: vec![DrawingTarget {
                    body,
                    name: ReferenceMeaning {
                        producer: ObjectId::new(),
                        kind: EntityKind::Edge,
                        digest: ContentHash::of_bytes(b"top"),
                        selection: Selection::One,
                    },
                }],
                at: [75., 14.],
                automatic: false,
            }],
        };
        let mut bytes = vec![];
        ciborium::into_writer(&legacy, &mut bytes).expect("encode legacy sheet");
        let sheet: DrawingSheet =
            ciborium::from_reader(bytes.as_slice()).expect("decode legacy sheet");
        sheet.validate().expect("valid legacy plan");
        assert_eq!(sheet.views, legacy.views);
        assert!(sheet.layout.is_none());
        let mut after = vec![];
        ciborium::into_writer(&sheet, &mut after).expect("encode current sheet");
        assert_eq!(bytes, after);
    }
}
