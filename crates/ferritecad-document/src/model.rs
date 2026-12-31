// SPDX-License-Identifier: MIT
//! The typed objects a document stores.
//!
//! These are the source of truth: parameters, sketch geometry, feature inputs
//! and the semantic contracts that name produced geometry. Nothing here refers
//! to a geometry kernel, a face index or a traversal order, because none of
//! those survive a rebuild.

use ferritecad_exchange::{Diagnostic as ImportDiagnostic, PersistedScene};
use ferritecad_kernel::KernelIdentity;
use ferritecad_types::{
    CadError, CanonicalHasher, ContentHash, Dimension, ImportedSourceId, ObjectId, Result,
    StableEntityId, Transform, normalize_f64,
};
use ferritecad_types::{Refusal, Spelling};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

use crate::envelope::Envelope;

/// The `format` tag written to `imported_sources` for STEP bytes.
pub const STEP_SOURCE_FORMAT: &str = "exchange.step";

/// An object type this build implements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ObjectKind {
    Parameter,
    DatumAxis,
    DatumPoint,
    DatumPlane,
    Sketch,
    Body,
    Extrude,
    ImportedStep,
    /// A profile turned about an axis (§27A: full turn, NewBody only).
    Revolve,
    /// A solid through ordered section sketches.
    Loft,
    /// One section swept along a planar path.
    Sweep,
    /// A round or sketch section along a spatial path.
    Pipe,
    /// A section swept around and along an axis.
    Helix,
    /// One edge of an earlier feature's result, rounded (§28A).
    Fillet,
    /// One edge of an earlier feature's result, cut away at equal distances
    /// along its two faces (§29A).
    Chamfer,
    /// A solid set with an open or closed wall.
    Shell,
    /// Removal of named faces by extending their neighbours.
    Thread,
    Lip,
    Hook,
    Fingers,
    Grid,
    Groove,
    Catch,
    Sockets,
    DeleteFaces,
    /// An offset along the material normal of each selected face.
    MoveFaces,
    /// A set of faces tapered about a neutral plane.
    Draft,
    /// A common bore profile at the main points of a sketch.
    Hole,
    Rib,
    Boss,
    /// Repetition of earlier tools or of the complete predecessor.
    Pattern,
    Combine,
    /// A rigid motion within a body.
    MoveBody,
    /// A placed part of a STEP import.
    StepBody,
    /// A linked body root.
    CopyBody,
    /// A plane cut with a choice of side.
    SplitBody,
    KeepSolids,
}

impl ObjectKind {
    /// The discriminator written to the `kind` column and the envelope.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Parameter => "parameter",
            Self::DatumAxis => "datum.axis",
            Self::DatumPoint => "datum.point",
            Self::DatumPlane => "datum.plane",
            Self::Sketch => "sketch",
            Self::Body => "body",
            Self::Extrude => "feature.extrude",
            Self::ImportedStep => "exchange.step.imported",
            Self::Revolve => "feature.revolve",
            Self::Loft => "feature.loft",
            Self::Sweep => "feature.sweep",
            Self::Pipe => "feature.pipe",
            Self::Helix => "feature.helix",
            Self::Fillet => "feature.fillet",
            Self::Chamfer => "feature.chamfer",
            Self::Hole => "feature.hole",
            Self::Rib => "feature.rib",
            Self::Boss => "feature.boss",
            Self::MoveFaces => "feature.move_faces",
            Self::Thread => "feature.thread",
            Self::Lip => "feature.lip",
            Self::Hook => "feature.hook",
            Self::Fingers => "feature.fingers",
            Self::Grid => "feature.grid",
            Self::Groove => "feature.groove",
            Self::Catch => "feature.catch",
            Self::Sockets => "feature.sockets",
            Self::DeleteFaces => "feature.delete_faces",
            Self::Draft => "feature.draft",
            Self::Pattern => "feature.pattern",
            Self::Shell => "feature.shell",
            Self::Combine => "feature.combine",
            Self::MoveBody => "feature.move_body",
            Self::StepBody => "feature.step_body",
            Self::CopyBody => "feature.copy_body",
            Self::SplitBody => "feature.split_body",
            Self::KeepSolids => "feature.keep_solids",
        }
    }

    /// Returns `None` for a type this build does not implement, which is a
    /// normal outcome rather than an error.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "parameter" => Some(Self::Parameter),
            "datum.axis" => Some(Self::DatumAxis),
            "datum.point" => Some(Self::DatumPoint),
            "datum.plane" => Some(Self::DatumPlane),
            "sketch" => Some(Self::Sketch),
            "body" => Some(Self::Body),
            "feature.extrude" => Some(Self::Extrude),
            "exchange.step.imported" => Some(Self::ImportedStep),
            "feature.revolve" => Some(Self::Revolve),
            "feature.loft" => Some(Self::Loft),
            "feature.sweep" => Some(Self::Sweep),
            "feature.pipe" => Some(Self::Pipe),
            "feature.helix" => Some(Self::Helix),
            "feature.fillet" => Some(Self::Fillet),
            "feature.chamfer" => Some(Self::Chamfer),
            "feature.hole" => Some(Self::Hole),
            "feature.rib" => Some(Self::Rib),
            "feature.boss" => Some(Self::Boss),
            "feature.move_faces" => Some(Self::MoveFaces),
            "feature.thread" => Some(Self::Thread),
            "feature.lip" => Some(Self::Lip),
            "feature.hook" => Some(Self::Hook),
            "feature.fingers" => Some(Self::Fingers),
            "feature.grid" => Some(Self::Grid),
            "feature.groove" => Some(Self::Groove),
            "feature.catch" => Some(Self::Catch),
            "feature.sockets" => Some(Self::Sockets),
            "feature.delete_faces" => Some(Self::DeleteFaces),
            "feature.draft" => Some(Self::Draft),
            "feature.pattern" => Some(Self::Pattern),
            "feature.shell" => Some(Self::Shell),
            "feature.combine" => Some(Self::Combine),
            "feature.move_body" => Some(Self::MoveBody),
            "feature.step_body" => Some(Self::StepBody),
            "feature.copy_body" => Some(Self::CopyBody),
            "feature.split_body" => Some(Self::SplitBody),
            "feature.keep_solids" => Some(Self::KeepSolids),
            _ => None,
        }
    }

    /// Whether an object of this kind participates in the rebuild as a feature.
    pub fn is_feature(self) -> bool {
        matches!(
            self,
            Self::Extrude
                | Self::Revolve
                | Self::Loft
                | Self::Sweep
                | Self::Pipe
                | Self::Helix
                | Self::Fillet
                | Self::Chamfer
                | Self::Hole
                | Self::Rib
                | Self::Boss
                | Self::MoveFaces
                | Self::Thread
                | Self::Lip
                | Self::Hook
                | Self::Fingers
                | Self::Grid
                | Self::Groove
                | Self::Catch
                | Self::Sockets
                | Self::DeleteFaces
                | Self::Draft
                | Self::Pattern
                | Self::Shell
                | Self::Combine
                | Self::MoveBody
                | Self::StepBody
                | Self::CopyBody
                | Self::SplitBody
                | Self::KeepSolids
        )
    }

    /// Human-readable kind shared by transaction refusals and window commands.
    pub fn label(self) -> &'static str {
        match self {
            Self::Parameter => "parameter",
            Self::DatumAxis => "datum axis",
            Self::DatumPoint => "datum point",
            Self::DatumPlane => "datum plane",
            Self::Sketch => "sketch",
            Self::Body => "body",
            Self::Extrude => "Extrude",
            Self::ImportedStep => "imported STEP",
            Self::Revolve => "Revolve",
            Self::Loft => "Loft",
            Self::Sweep => "Sweep",
            Self::Pipe => "Pipe",
            Self::Helix => "Helix",
            Self::Fillet => "Fillet",
            Self::Chamfer => "Chamfer",
            Self::Hole => "Hole",
            Self::Rib => "Rib",
            Self::Boss => "Boss",
            Self::MoveFaces => "Move faces",
            Self::Thread => "Thread",
            Self::Lip => "Lip",
            Self::Hook => "Hook",
            Self::Fingers => "Fingers",
            Self::Grid => "Grid",
            Self::Groove => "Groove",
            Self::Catch => "Catch",
            Self::Sockets => "Sockets",
            Self::DeleteFaces => "Delete faces",
            Self::Draft => "Draft",
            Self::Pattern => "Pattern",
            Self::Shell => "Shell",
            Self::Combine => "Combine",
            Self::MoveBody => "Move",
            Self::StepBody => "STEP part",
            Self::CopyBody => "Copy",
            Self::SplitBody => "Split",
            Self::KeepSolids => "KeepSolids",
        }
    }
}

/// A user-editable value together with how it was written.
///
/// Both halves are stored. The source text is what the user sees and edits and
/// is the only thing that can be re-evaluated when a referenced parameter
/// changes; the value is the normalised result in internal units, kept so a
/// rebuilds can verify it before using geometry or cached results.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Expression {
    pub source: String,
    value: f64,
}

impl Expression {
    pub fn new(source: impl Into<String>, value: f64) -> Result<Self> {
        Ok(Self {
            source: source.into(),
            value: normalize_f64(value)?,
        })
    }

    /// An expression that is just a number.
    pub fn constant(value: f64) -> Result<Self> {
        let value = normalize_f64(value)?;
        Ok(Self {
            source: value.to_string(),
            value,
        })
    }

    pub(crate) fn store_value(&mut self, value: f64) {
        self.value = value;
    }

    /// The last evaluated value, in internal units.
    pub fn value(&self) -> f64 {
        self.value
    }

    fn feed(&self, hasher: &mut CanonicalHasher) {
        hasher
            .f64(self.value)
            .expect("expression values are validated finite on construction");
    }

    fn validate(&self) -> Result<()> {
        normalize_f64(self.value)?;
        Ok(())
    }
}

/// A named value other objects can refer to by name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Parameter {
    pub name: String,
    pub dimension: Dimension,
    pub expression: Expression,
}

/// A plane features and sketches can be built on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DatumPlane {
    Tangent {
        surface: crate::DatumReference,
        base: crate::DatumReference,
        angle: Expression,
    },
    /// Rotate the base normal around an oriented straight line in that plane.
    Angle {
        base: crate::DatumReference,
        line: crate::DatumReference,
        angle: Expression,
    },
    /// The first point is the origin, the second defines X and the third defines positive Y.
    Points {
        points: Box<[crate::DatumReference; 3]>,
    },
    /// Bisect two supports, measuring from the first.
    Midplane {
        first: crate::DatumReference,
        second: crate::DatumReference,
    },
    /// Normal to a curve at a named end.
    Normal {
        curve: crate::DatumReference,
        end: crate::DatumEnd,
    },
    /// Maps the plane's local XY frame into model space.
    Fixed { placement: Transform },
    Offset {
        from: ObjectId,
        distance_mm: Expression,
    },
    Face {
        result: ObjectId,
        face: crate::EntityReference,
        offset_mm: Expression,
    },
}

impl DatumPlane {
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Tangent { .. } => "tangent",
            Self::Angle { .. } => "angle",
            Self::Points { .. } => "points",
            Self::Midplane { .. } => "midplane",
            Self::Normal { .. } => "normal",
            Self::Fixed { .. } => "fixed",
            Self::Offset { .. } => "offset",
            Self::Face { .. } => "face",
        }
    }
}

/// A point in a sketch's own plane, in millimetres.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2 {
    pub x: f64,
    pub y: f64,
}

impl Point2 {
    pub const ORIGIN: Self = Self { x: 0.0, y: 0.0 };

    pub fn new(x: f64, y: f64) -> Result<Self> {
        Ok(Self {
            x: normalize_f64(x)?,
            y: normalize_f64(y)?,
        })
    }

    fn validate(self) -> Result<()> {
        normalize_f64(self.x)?;
        normalize_f64(self.y)?;
        Ok(())
    }
}

/// One interpolation point. Its position in the list is editable.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplinePoint {
    pub id: StableEntityId,
    #[serde(deserialize_with = "read_spline_position")]
    pub at: Point2,
}

fn read_spline_position<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Point2, D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Position {
        x: f64,
        y: f64,
    }
    let Position { x, y } = Position::deserialize(deserializer)?;
    Ok(Point2 { x, y })
}

// Reject future interpolation options on this variant alone. Existing
// geometry readers retain their original handling of unknown fields.
fn read_spline<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<(Vec<SplinePoint>, bool), D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Fields {
        points: Vec<SplinePoint>,
        closed: bool,
    }
    let Fields { points, closed } = Fields::deserialize(deserializer)?;
    Ok((points, closed))
}

/// The shape of one sketch element.
///
/// Angles are radians measured counter-clockwise from the sketch plane's local
/// X axis. An arc runs from `start_angle` to `end_angle` with the sign of their difference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum SketchGeometry {
    Text {
        at: Point2,
        text: Box<crate::SketchText>,
    },
    Point {
        at: Point2,
    },
    Line {
        start: Point2,
        end: Point2,
    },
    Circle {
        center: Point2,
        radius: f64,
    },
    Arc {
        center: Point2,
        radius: f64,
        start_angle: f64,
        end_angle: f64,
    },
    /// Local parameter t runs from the first semi-axis towards the second.
    Ellipse {
        center: Point2,
        semi_a: f64,
        semi_b: f64,
        angle: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trim: Option<[f64; 2]>,
    },
    /// One clamped cubic span, in Bernstein order.
    Bezier {
        poles: [Point2; 4],
    },
    #[serde(deserialize_with = "read_spline")]
    Spline {
        points: Vec<SplinePoint>,
        closed: bool,
    },
}

impl SketchGeometry {
    pub fn ellipse(&self) -> Option<ferritecad_kernel::Ellipse> {
        let Self::Ellipse {
            center,
            semi_a: a,
            semi_b: b,
            angle,
            trim,
        } = *self
        else {
            return None;
        };
        Some(ferritecad_kernel::Ellipse {
            center: ferritecad_kernel::PlanarPoint {
                x: center.x,
                y: center.y,
            },
            a,
            b,
            angle,
            trim,
        })
    }

    pub fn ellipse_point(&self, selector: SketchPointSelector) -> Option<Point2> {
        use SketchPointSelector::*;
        let e = self.ellipse()?;
        let p = match selector {
            Center => e.center,
            AxisA => e.point(0.),
            AxisB => e.point(std::f64::consts::FRAC_PI_2),
            OppositeA => e.point(std::f64::consts::PI),
            OppositeB => e.point(-std::f64::consts::FRAC_PI_2),
            Start => e.point(e.trim?[0]),
            End => e.point(e.trim?[1]),
            _ => return None,
        };
        Some(Point2 { x: p.x, y: p.y })
    }

    /// What to call this shape in a message about it.
    fn kind_name(&self) -> &'static str {
        match self {
            Self::Spline { .. } | Self::Bezier { .. } => "spline",
            Self::Text { .. } => "text",
            Self::Point { .. } => "point",
            Self::Line { .. } => "line",
            Self::Ellipse { trim: None, .. } => "ellipse",
            Self::Ellipse { .. } => "elliptical arc",
            Self::Circle { .. } => "circle",
            Self::Arc { .. } => "arc",
        }
    }

    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Bezier { poles } => {
                for p in poles {
                    p.validate()?;
                }
                if poles.iter().all(|p| *p == poles[0]) {
                    return Err(CadError::input("a cubic needs distinct control points"));
                }
                Ok(())
            }
            Self::Spline { points, closed, .. } => {
                let coords: Vec<_> = points.iter().map(|p| p.at).collect();
                crate::CubicSpline::interpolate(
                    &coords,
                    *closed,
                    ferritecad_types::Tolerance::DEFAULT_LINEAR,
                )?;
                Ok(())
            }
            Self::Text { at, text } => {
                at.validate()?;
                text.validate()
            }
            Self::Ellipse { .. } => self.ellipse().expect("ellipse").validate(),
            Self::Point { at } => at.validate(),
            Self::Line { start, end } => {
                start.validate()?;
                end.validate()
            }
            Self::Circle { center, radius } => {
                center.validate()?;
                validate_positive(*radius, "circle radius")
            }
            Self::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => {
                center.validate()?;
                validate_positive(*radius, "arc radius")?;
                normalize_f64(*start_angle)?;
                normalize_f64(*end_angle)?;
                Ok(())
            }
        }
    }
}

/// A single occurrence in a particular operation's result. The named
/// entity can have been created by an earlier operation or a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Projection {
    pub result: ObjectId,
    pub entity: crate::EntityReference,
}

/// One element of a sketch.
///
/// The identifier is the durable half of the naming scheme: a topology
/// reference names *this segment*, not "the third curve", so inserting a
/// segment ahead of it does not silently retarget anything.
#[derive(Debug, Clone, PartialEq)]
pub struct SketchCurve {
    pub id: StableEntityId,
    /// Construction geometry guides the sketch but produces no edges.
    pub construction: bool,
    /// When present, geometry is the last available drawing for recovery.
    /// A rebuild always reads the named entity again.
    pub projection: Option<Box<Projection>>,
    pub geometry: SketchGeometry,
}

// Keep the ordinary wire shape (including field order). A reader without
// projection support must never mistake recovery coordinates for free geometry.
impl Serialize for SketchCurve {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut row = serializer
            .serialize_struct("SketchCurve", if self.projection.is_some() { 4 } else { 3 })?;
        row.serialize_field("id", &self.id)?;
        row.serialize_field("construction", &self.construction)?;
        if let Some(source) = &self.projection {
            row.serialize_field("projection", source)?;
            row.serialize_field("last_geometry", &self.geometry)?;
        } else {
            row.serialize_field("geometry", &self.geometry)?;
        }
        row.end()
    }
}

impl<'de> Deserialize<'de> for SketchCurve {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Row {
            id: StableEntityId,
            construction: bool,
            geometry: Option<SketchGeometry>,
            projection: Option<Box<Projection>>,
            last_geometry: Option<SketchGeometry>,
        }
        let row = Row::deserialize(deserializer)?;
        let geometry = match (&row.projection, row.geometry, row.last_geometry) {
            (None, Some(g), None) | (Some(_), None, Some(g)) => g,
            _ => {
                return Err(serde::de::Error::custom(
                    "expected geometry or a projection with last_geometry",
                ));
            }
        };
        Ok(Self {
            id: row.id,
            construction: row.construction,
            projection: row.projection,
            geometry,
        })
    }
}

/// Which point of a curve a constraint names. Arc ends are derived from
/// the stored angles and keep their identities in either sweep direction.
// Ordered so that a point reference can key a map. The order itself carries no
// meaning and nothing stored depends on it; what is stored is the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SketchPointSelector {
    /// The position of a [`SketchGeometry::Point`].
    At,
    /// The start of a line or arc.
    Start,
    /// The end of a line or arc.
    End,
    /// The centre of a circle or arc.
    ///
    /// Its own word rather than `At` or `Start` borrowed for the occasion. A
    /// centre is not the position of a point and not an endpoint of a line;
    /// spelling it as either would make every stored constraint ambiguous the
    /// moment a sketch held both kinds of curve, and would make a document
    /// written by this build unreadable by any build that took the name at
    /// face value.
    Center,
    /// Any interpolation point, including either end of an open spline.
    SplinePoint(StableEntityId),
    AxisA,
    AxisB,
    OppositeA,
    OppositeB,
}

impl SketchPointSelector {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AxisA => "first axis",
            Self::AxisB => "second axis",
            Self::OppositeA => "opposite first axis",
            Self::OppositeB => "opposite second axis",
            Self::SplinePoint(_) => "spline point",
            Self::At => "at",
            Self::Start => "start",
            Self::End => "end",
            Self::Center => "center",
        }
    }

    /// Whether this selector names a point that the given geometry stores.
    fn fits(self, geometry: &SketchGeometry) -> bool {
        if geometry.ellipse_point(self).is_some() {
            return true;
        }
        if let (Self::SplinePoint(id), SketchGeometry::Spline { points, .. }) = (self, geometry) {
            return points.iter().any(|p| p.id == id);
        }
        matches!(
            (self, geometry),
            (
                Self::At,
                SketchGeometry::Point { .. } | SketchGeometry::Text { .. }
            ) | (
                Self::Start | Self::End,
                SketchGeometry::Line { .. } | SketchGeometry::Bezier { .. }
            ) | (Self::Center, SketchGeometry::Circle { .. })
                | (
                    Self::Start | Self::End | Self::Center,
                    SketchGeometry::Arc { .. }
                )
        )
    }
}

/// One point of one curve, named the way the document names things.
///
/// A curve by its [`StableEntityId`] and a point of it by which point it is.
/// Nothing here is a position in an array, a coordinate, a solver identifier or
/// anything else that a later edit or a later session could re-issue: reordering
/// the curve list moves nothing, and two curves drawn on top of one another stay
/// two curves with two identities, which is exactly why `Coincident` has to be
/// said rather than inferred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SketchPointRef {
    pub curve: StableEntityId,
    pub at: SketchPointSelector,
}

impl SketchPointRef {
    pub fn new(curve: StableEntityId, at: SketchPointSelector) -> Self {
        Self { curve, at }
    }
}

impl std::fmt::Display for SketchPointRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let SketchPointSelector::SplinePoint(id) = self.at {
            return write!(f, "{}.spline_point({id})", self.curve);
        }
        write!(f, "{}.{}", self.curve, self.at.as_str())
    }
}

/// A straight run between two named points.
///
/// Two point references and not a curve, because the relationships that take a
/// segment — equal length, perpendicular, parallel — are about the line joining
/// two points, and saying "the third curve" would make the meaning depend on an
/// ordinal that any edit can change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SketchSegmentRef {
    pub from: SketchPointRef,
    pub to: SketchPointRef,
}

impl SketchSegmentRef {
    pub fn new(from: SketchPointRef, to: SketchPointRef) -> Self {
        Self { from, to }
    }
}

/// Tangency of supporting curves or a smooth joint at two stored ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum SketchTangency {
    /// A line and a circular or elliptical curve, or two circular curves.
    Curves {
        curve_a: StableEntityId,
        curve_b: StableEntityId,
    },
    /// One open spline endpoint and the end of a line or arc.
    SplineEnd {
        spline: SketchPointRef,
        neighbour: SketchPointRef,
    },
    /// The joint includes coincidence of the two ends.
    Ends {
        a: SketchPointRef,
        b: SketchPointRef,
    },
}

/// Side of a directed sketch line, looking from start to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineSide {
    Left,
    Right,
}

/// Which radius is larger in a signed radius difference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RadiusSide {
    Smaller,
    Larger,
}

impl RadiusSide {
    pub fn signed(self, distance: f64) -> f64 {
        match self {
            Self::Smaller => -distance,
            Self::Larger => distance,
        }
    }
}

/// What one constraint says.
///
/// The supported families in the document's own
/// words. Nothing here is wider than the sketch solver's contract, and nothing
/// here is that crate's types: a document that imported them would make its
/// stored meaning depend on which solver was chosen, and which solver was
/// chosen is the one thing a stored meaning has to outlive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum SketchConstraintRule {
    /// A read-only dimension with no driving value or expression slot.
    Reference {
        measurement: crate::ReferenceDimension,
    },
    /// The point lies on the infinite line or supporting circle of the curve.
    PointOnCurve {
        point: SketchPointRef,
        curve: StableEntityId,
    },
    /// Positive perpendicular distance to the oriented infinite line.
    PointLineDistance {
        point: SketchPointRef,
        line: StableEntityId,
        side: LineSide,
        distance: Expression,
    },
    /// The second radius differs from the first by a positive length.
    RadiusDifference {
        source: StableEntityId,
        copy: StableEntityId,
        side: RadiusSide,
        distance: Expression,
    },
    /// Two points occupy the same place.
    Coincident {
        a: SketchPointRef,
        b: SketchPointRef,
    },
    /// A point is pinned where it is told.
    Fixed {
        point: SketchPointRef,
        x: Expression,
        y: Expression,
    },
    /// The distance between two points.
    Distance {
        a: SketchPointRef,
        b: SketchPointRef,
        distance: Expression,
    },
    /// Two points share a y coordinate.
    Horizontal {
        a: SketchPointRef,
        b: SketchPointRef,
    },
    /// Two points share an x coordinate.
    Vertical {
        a: SketchPointRef,
        b: SketchPointRef,
    },
    /// Two segments are the same length.
    EqualLength {
        a: SketchSegmentRef,
        b: SketchSegmentRef,
    },
    /// Two segments meet at a right angle.
    Perpendicular {
        a: SketchSegmentRef,
        b: SketchSegmentRef,
    },
    /// Two segments run in the same direction.
    Parallel {
        a: SketchSegmentRef,
        b: SketchSegmentRef,
    },
    /// A circle or arc has the radius it is told, in millimetres.
    ///
    /// A radius belongs to the curve. Use [`SketchPointSelector::Center`]
    /// to constrain the centre independently.
    Radius {
        curve: StableEntityId,
        radius: Expression,
    },
    /// The vector `b.from -> b.to` is the vector `a.from -> a.to` turned
    /// counter-clockwise by `angle` radians in the sketch's local XY (§31F).
    ///
    /// `angle` is canonical in `(-π, π]`; the opposite direction is `+π` only.
    /// Each segment is a *directed* run: unlike `Parallel` and `Perpendicular`,
    /// which ignore which way a segment is written, here `from` and `to` are
    /// the vector, and exchanging them adds half a turn.
    DirectedAngle {
        a: SketchSegmentRef,
        b: SketchSegmentRef,
        angle: Expression,
    },
    /// The two segments lie on the same infinite line (§31G).
    ///
    /// Neither the direction nor the order of the ends matters, and the
    /// segments need not touch. Not `Parallel`, which two parallel segments on
    /// different lines also satisfy: the offset between the lines is part of
    /// what this holds.
    Collinear {
        a: SketchSegmentRef,
        b: SketchSegmentRef,
    },
    /// Tangency with or without an explicit joint.
    Tangent(SketchTangency),
    /// Reflection of two points about the line through the axis segment.
    Symmetric {
        a: SketchPointRef,
        b: SketchPointRef,
        axis: SketchSegmentRef,
    },
    /// The point bisects the segment.
    Midpoint {
        point: SketchPointRef,
        segment: SketchSegmentRef,
    },
    /// Build dependent instances in the solved sketch plane.
    Pattern { pattern: crate::SketchPattern },
}

impl SketchConstraintRule {
    /// Every point this rule names, in the order it names them.
    ///
    /// The one enumeration. Validation checks these, and the evaluator's
    /// translation into solver terms resolves these, so a constraint cannot be
    /// checked against one set of references and solved against another.
    /// Each new family must declare its point references here.
    pub fn points(&self) -> Vec<SketchPointRef> {
        match *self {
            Self::Reference { measurement } => match measurement {
                crate::ReferenceDimension::Distance { a, b } => vec![a, b],
                crate::ReferenceDimension::PointLineDistance { point, .. } => vec![point],
                crate::ReferenceDimension::DirectedAngle { a, b } => {
                    vec![a.from, a.to, b.from, b.to]
                }
                _ => Vec::new(),
            },
            Self::RadiusDifference { .. }
            | Self::Radius { .. }
            | Self::Tangent(SketchTangency::Curves { .. }) => Vec::new(),
            Self::Pattern { ref pattern } => pattern.center_point().into_iter().collect(),
            Self::Tangent(
                SketchTangency::Ends { a, b }
                | SketchTangency::SplineEnd {
                    spline: a,
                    neighbour: b,
                },
            ) => vec![a, b],
            Self::Symmetric { a, b, axis } => vec![a, b, axis.from, axis.to],
            Self::Midpoint { point, segment } => vec![point, segment.from, segment.to],
            Self::Fixed { point, .. }
            | Self::PointOnCurve { point, .. }
            | Self::PointLineDistance { point, .. } => vec![point],
            Self::Coincident { a, b }
            | Self::Distance { a, b, .. }
            | Self::Horizontal { a, b }
            | Self::Vertical { a, b } => vec![a, b],
            Self::EqualLength { a, b }
            | Self::Perpendicular { a, b }
            | Self::Parallel { a, b }
            | Self::DirectedAngle { a, b, .. }
            | Self::Collinear { a, b } => vec![a.from, a.to, b.from, b.to],
        }
    }

    /// Whether this rule holds the named circle's radius.
    ///
    /// Radius reads the circle's own scalar. Point and segment rules can refer
    /// only to its centre, whose coordinates are independent of that scalar.
    /// Tangency relates the radius to other geometry without setting its value.
    /// Every new rule family must decide whether it constrains the radius here.
    pub fn holds_radius_of(&self, circle: StableEntityId) -> bool {
        match *self {
            Self::Reference { .. } => false,
            Self::Radius { curve, .. } => curve == circle,
            // Neither radius is fixed by a difference alone.
            Self::Pattern { .. } | Self::RadiusDifference { .. } => false,
            Self::PointOnCurve { .. }
            | Self::PointLineDistance { .. }
            | Self::Coincident { .. }
            | Self::Fixed { .. }
            | Self::Distance { .. }
            | Self::Horizontal { .. }
            | Self::Vertical { .. }
            | Self::EqualLength { .. }
            | Self::Perpendicular { .. }
            | Self::Parallel { .. }
            | Self::DirectedAngle { .. }
            | Self::Collinear { .. }
            | Self::Tangent(_)
            | Self::Symmetric { .. }
            | Self::Midpoint { .. } => false,
        }
    }

    /// Every whole curve this rule names, which is none for the families that
    /// speak in points and segments.
    ///
    /// The counterpart of [`SketchConstraintRule::points`], and kept apart
    /// from it for the same reason the solver keeps its two identifier types
    /// apart: a list that mixed a curve with a point of a curve would have to
    /// be read with a rule about which entries meant which.
    pub fn curves(&self) -> Vec<StableEntityId> {
        match *self {
            Self::Reference { measurement } => match measurement {
                crate::ReferenceDimension::Radius { curve } => vec![curve],
                crate::ReferenceDimension::PointLineDistance { line, .. } => vec![line],
                crate::ReferenceDimension::RadiusDifference { source, copy } => vec![source, copy],
                _ => Vec::new(),
            },
            Self::RadiusDifference { source, copy, .. } => vec![source, copy],
            Self::PointLineDistance { line, .. } => vec![line],
            Self::Radius { curve, .. } | Self::PointOnCurve { curve, .. } => vec![curve],
            Self::Pattern { ref pattern } => pattern.sources().to_vec(),
            Self::Tangent(SketchTangency::Curves { curve_a, curve_b }) => vec![curve_a, curve_b],
            _ => Vec::new(),
        }
    }

    /// The segments this rule names, which is none for the point families.
    fn segments(&self) -> Vec<SketchSegmentRef> {
        match *self {
            Self::Reference {
                measurement: crate::ReferenceDimension::DirectedAngle { a, b },
            } => vec![a, b],
            Self::EqualLength { a, b }
            | Self::Perpendicular { a, b }
            | Self::Parallel { a, b }
            | Self::DirectedAngle { a, b, .. }
            | Self::Collinear { a, b } => vec![a, b],
            Self::Symmetric { axis, .. } => vec![axis],
            Self::Midpoint { segment, .. } => vec![segment],
            _ => Vec::new(),
        }
    }

    fn validate_values(&self) -> Result<()> {
        match self {
            Self::Pattern { pattern } => pattern.validate()?,
            Self::Fixed { x, y, .. } => {
                normalize_f64(x.value())?;
                normalize_f64(y.value())?;
            }
            Self::RadiusDifference { distance, .. } => {
                validate_positive(distance.value(), "radius difference")?;
            }
            Self::PointLineDistance { distance, .. } => {
                if normalize_f64(distance.value())? <= 0. {
                    return Err(CadError::input(
                        "Point-line distance must be positive. For zero use Point on curve or Collinear.",
                    ));
                }
            }
            Self::Distance { distance, .. } => {
                validate_positive(distance.value(), "constraint distance")?;
            }
            Self::Radius { radius, .. } => {
                validate_positive(radius.value(), "constraint radius")?;
            }
            // Canonical or refused: a stored `3π/2` would be read as `-π/2` by
            // arithmetic nobody chose, so the range is the persistence rule.
            Self::DirectedAngle { angle, .. } => {
                let angle = normalize_f64(angle.value())?;
                if angle <= -std::f64::consts::PI || angle > std::f64::consts::PI {
                    return Err(CadError::input(format!(
                        "a directed angle is canonical in (-pi, pi] radians, found {angle}"
                    )));
                }
            }
            _ => {}
        }

        Ok(())
    }

    fn validate_segments(&self) -> Result<()> {
        // A segment is two points. The solver contract does not refuse one that
        // names a single point twice, but it does not mean anything either:
        // perpendicular and parallel over a zero-length segment score exactly
        // zero, so such a constraint is silently satisfied and never diagnosed.
        // Refusing it here is the only place it can be said out loud.
        //
        // Nothing else structural is refused. `Distance` between a point and
        // itself is impossible to satisfy, but that is a conflict, and telling
        // the user which constraint conflicts is what the solver is for; a
        // document that would not store it is a document in which they never
        // find out.
        for segment in self.segments() {
            if segment.from == segment.to {
                return Err(CadError::input(format!(
                    "a segment runs between two points, but this one names {} twice",
                    segment.from
                )));
            }
        }
        Ok(())
    }
}

/// One durably identified constraint of a sketch.
///
/// The identifier is the whole point. A solver reports a conflict against
/// whichever constraint conflicts, and that report has to survive being handed
/// back to a document that has since had constraints added to it, removed from
/// it or reordered. An ordinal would not; this does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchConstraint {
    pub id: StableEntityId,
    pub rule: SketchConstraintRule,
}

impl SketchCurve {
    /// Whether this curve contributes a boundary to the profile reading.
    pub fn bounds_profile(&self) -> bool {
        !self.construction
            && matches!(
                self.geometry,
                SketchGeometry::Text { .. }
                    | SketchGeometry::Bezier { .. }
                    | SketchGeometry::Spline { .. }
                    | SketchGeometry::Line { .. }
                    | SketchGeometry::Arc { .. }
                    | SketchGeometry::Ellipse { .. }
                    | SketchGeometry::Circle { .. }
            )
    }
}

/// A drawing on a plane, and the relationships between its elements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sketch {
    /// The datum plane this sketch lies on.
    pub plane: ObjectId,
    pub curves: Vec<SketchCurve>,
    /// Stored in the order the user added them, and read back in it, because a
    /// document should give back what it was given. No answer depends on that
    /// order: a diagnosis names a [`SketchConstraint::id`].
    ///
    pub constraints: Vec<SketchConstraint>,
}

impl Sketch {
    /// Only driving constraints require a solver.
    pub fn has_driving_constraints(&self) -> bool {
        self.constraints.iter().any(|c| !c.rule.is_reference())
    }

    /// Whether this drawing needs model geometry before it can be solved.
    pub fn has_projections(&self) -> bool {
        self.curves.iter().any(|curve| curve.projection.is_some())
    }

    /// Everything the persistence boundary has to be sure of about a sketch.
    ///
    /// One implementation, called from [`ObjectPayload::validate`], which is
    /// on both the read and the write path. There is no second copy of these
    /// rules in document validation or in the evaluator to drift away from
    /// this one.
    pub(crate) fn validate(&self) -> Result<()> {
        let mut geometry_of = BTreeMap::new();
        for curve in &self.curves {
            if geometry_of.insert(curve.id, &curve.geometry).is_some() {
                return Err(CadError::input(format!(
                    "sketch contains duplicate curve id {}",
                    curve.id
                )));
            }
            if let Some(source) = &curve.projection {
                let meaning = source.entity.meaning;
                if meaning.selection != crate::Selection::One
                    || !matches!(
                        (meaning.kind, &curve.geometry),
                        (crate::EntityKind::Vertex, SketchGeometry::Point { .. })
                            | (
                                crate::EntityKind::Edge,
                                SketchGeometry::Line { .. }
                                    | SketchGeometry::Ellipse { .. }
                                    | SketchGeometry::Circle { .. }
                                    | SketchGeometry::Arc { .. }
                            )
                    )
                {
                    return Err(CadError::input(
                        "A projection needs one edge or vertex and its matching sketch geometry",
                    ));
                }
            }
            curve.geometry.validate()?;
        }

        let mut point_ids = BTreeSet::new();
        for curve in &self.curves {
            if let SketchGeometry::Spline { points, .. } = &curve.geometry {
                for p in points {
                    if !point_ids.insert(p.id) || geometry_of.contains_key(&p.id) {
                        return Err(CadError::input("each spline point needs its own ID"));
                    }
                }
            }
        }

        let mut clamped = BTreeSet::new();
        let mut named = BTreeSet::new();
        for constraint in &self.constraints {
            if point_ids.contains(&constraint.id) || !named.insert(constraint.id) {
                return Err(CadError::input(format!(
                    "sketch contains duplicate constraint id {}",
                    constraint.id
                )));
            }
            constraint.rule.validate_segments()?;
            let label = || {
                crate::SketchLabels::from_parts(&self.curves, &[], Default::default())
                    .rule(&constraint.rule)
            };

            // Construction geometry is reached through exactly this lookup and
            // is never filtered out of it. A construction line is what most
            // constrained sketches are held together by, and a document that
            // dropped constraints on it would lose the sketch's skeleton while
            // keeping its skin.
            for curve in constraint.rule.curves() {
                let Some(geometry) = geometry_of.get(&curve) else {
                    return Err(CadError::input(format!(
                        "constraint {} refers to curve {curve}, which is not a curve of this \
                         sketch",
                        constraint.id
                    )));
                };
                if let Some(crate::ReferenceDimension::PointLineDistance { point, .. }) =
                    constraint.rule.measurement()
                    && (point.curve == curve
                        || !matches!(geometry, SketchGeometry::Line { start, end } if start != end))
                {
                    return Err(CadError::input(format!(
                        "{}. Select a point and a separate line of nonzero length",
                        label()
                    )));
                }
                if matches!(constraint.rule, SketchConstraintRule::PointOnCurve { .. })
                    && !matches!(
                        geometry,
                        SketchGeometry::Line { .. }
                            | SketchGeometry::Ellipse { .. }
                            | SketchGeometry::Circle { .. }
                            | SketchGeometry::Arc { .. }
                    )
                {
                    return Err(CadError::input(format!(
                        "{}. Select a line, circle or arc as the target",
                        label()
                    )));
                }
                if let Some(crate::ReferenceDimension::RadiusDifference { source, copy }) =
                    constraint.rule.measurement()
                    && (source == copy
                        || !matches!(
                            geometry,
                            SketchGeometry::Circle { .. } | SketchGeometry::Arc { .. }
                        ))
                {
                    return Err(CadError::input(format!(
                        "{} needs two distinct arcs or circles",
                        label()
                    )));
                }
                if matches!(
                    constraint.rule.measurement(),
                    Some(crate::ReferenceDimension::Radius { .. })
                ) && !matches!(
                    geometry,
                    SketchGeometry::Circle { .. } | SketchGeometry::Arc { .. }
                ) {
                    return Err(CadError::input(format!(
                        "constraint {} gives a radius to {curve}, which is a {} and has none",
                        constraint.id,
                        geometry.kind_name(),
                    )));
                }
            }
            if let SketchConstraintRule::Tangent(tangent) = constraint.rule {
                use SketchPointSelector::{End, Start};
                let check_pair = |a, b| {
                    if [a, b].iter().any(|id| {
                        matches!(geometry_of.get(id), Some(SketchGeometry::Spline { .. }))
                    }) {
                        return Err(CadError::unsupported(format!(
                            "{}. Use spline and neighbour to join an open spline end to a line or arc end",
                            label()
                        )));
                    }
                    Ok(())
                };
                let valid = match tangent {
                    SketchTangency::Curves { curve_a, curve_b } => {
                        use SketchGeometry::{Arc, Circle, Ellipse, Line};
                        check_pair(curve_a, curve_b)?;
                        curve_a != curve_b
                            && matches!(
                                (geometry_of[&curve_a], geometry_of[&curve_b]),
                                (
                                    Arc { .. } | Circle { .. },
                                    Arc { .. } | Circle { .. } | Line { .. }
                                ) | (Line { .. }, Arc { .. } | Circle { .. } | Ellipse { .. })
                                    | (Ellipse { .. }, Line { .. })
                            )
                    }
                    SketchTangency::SplineEnd { spline, neighbour } => {
                        SketchTangency::spline_end(&self.curves, spline, neighbour)
                            .map_err(|why| CadError::input(format!("{}. {why}", label())))?;
                        if !clamped.insert(spline) {
                            return Err(CadError::input(format!(
                                "{}. Remove the existing tangent at this spline end first",
                                label()
                            )));
                        }
                        true
                    }
                    SketchTangency::Ends { a, b } => {
                        check_pair(a.curve, b.curve)?;
                        if [a, b].iter().any(|p| {
                            geometry_of
                                .get(&p.curve)
                                .is_some_and(|g| g.ellipse().is_some())
                        }) {
                            return Err(CadError::input(
                                "Use a line tangent to the ellipse and a separate endpoint coincidence.",
                            ));
                        }
                        a.curve != b.curve
                            && matches!(a.at, Start | End)
                            && matches!(b.at, Start | End)
                    }
                };
                if !valid {
                    if let SketchTangency::Curves { curve_a, curve_b } = tangent
                        && [curve_a, curve_b].iter().any(|id| {
                            matches!(geometry_of.get(id), Some(SketchGeometry::Ellipse { .. }))
                        })
                    {
                        return Err(CadError::input(format!(
                            "{}. For tangency with an ellipse, select a straight line.",
                            label()
                        )));
                    }
                    return Err(CadError::input(format!(
                        "{}. For tangency, select a line and a circular curve, two circular curves, \
                         or the ends of two different curves",
                        label()
                    )));
                }
            }
            for point in constraint.rule.points() {
                let Some(geometry) = geometry_of.get(&point.curve) else {
                    return Err(CadError::input(format!(
                        "constraint {} refers to {}, which is not a curve of this sketch",
                        constraint.id, point
                    )));
                };
                if matches!(geometry, SketchGeometry::Spline { .. })
                    && !matches!(point.at, SketchPointSelector::SplinePoint(_))
                {
                    return Err(CadError::input(format!(
                        "{}. Use spline_point with the point ID, including at either end of a spline",
                        label()
                    )));
                }
                if matches!(point.at, SketchPointSelector::SplinePoint(_))
                    && !point.at.fits(geometry)
                {
                    return Err(CadError::input(format!(
                        "{}. This rule refers to a missing spline point. Remove the rule before deleting its point",
                        label()
                    )));
                }
                if !point.at.fits(geometry) {
                    return Err(CadError::input(format!(
                        "constraint {} names the {} of {}, which is a {} and has no such point",
                        constraint.id,
                        point.at.as_str(),
                        point.curve,
                        geometry.kind_name(),
                    )));
                }
            }
        }
        Ok(())
    }
}

/// A complete feature history exposing the solid set at its shown position.
/// Rebuild never creates document objects for disconnected pieces.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Body {
    /// The last feature of the complete history, or `None` for an empty Body.
    pub tip_feature: Option<ObjectId>,
    /// An earlier history feature to show and insert after; absence shows the tip.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "rollback_id"
    )]
    pub rollback: Option<ObjectId>,
    /// Uniform density, independent of geometry and the displayed history step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<ferritecad_types::Material>,
}

fn rollback_id<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<ObjectId>, D::Error> {
    ObjectId::deserialize(d).map(Some).map_err(|error| {
        serde::de::Error::custom(format!("rollback must name a feature UUID: {error}"))
    })
}

impl Body {
    /// The result displayed and consumed by new feature additions, without truncating history.
    pub fn shown_feature(&self) -> Option<ObjectId> {
        self.rollback.or(self.tip_feature)
    }
}

/// How far an extrusion runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum EndCondition {
    /// A fixed distance in one direction.
    Blind { distance: Expression },
    /// The same distance either side of the sketch plane.
    Symmetric { distance: Expression },
    /// Through everything present, in the given direction.
    ThroughAll,
    /// The first forward boundary of the complete predecessor.
    UpToNext,
    /// The untrimmed surface of a named face, offset along its outward normal.
    UpToFace {
        result: ObjectId,
        face: crate::EntityReference,
        offset_mm: Expression,
    },
    /// A plane through a named vertex, perpendicular to the sweep direction.
    UpToVertex {
        result: ObjectId,
        vertex: crate::EntityReference,
    },
}

impl EndCondition {
    pub fn support(&self) -> Option<ObjectId> {
        match self {
            Self::UpToFace { result, .. } | Self::UpToVertex { result, .. } => Some(*result),
            Self::Blind { .. } | Self::Symmetric { .. } | Self::ThroughAll | Self::UpToNext => None,
        }
    }
}

impl std::fmt::Display for EndCondition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Blind { distance } => write!(f, "blind {} mm", distance.value()),
            Self::Symmetric { distance } => write!(f, "symmetric {} mm", distance.value()),
            Self::ThroughAll => f.write_str("through all"),
            Self::UpToNext => f.write_str("up to next"),
            Self::UpToFace {
                face, offset_mm, ..
            } => write!(f, "up to face {}, offset {} mm", face.id, offset_mm.value()),
            Self::UpToVertex { vertex, .. } => write!(f, "up to vertex {}", vertex.id),
        }
    }
}

/// How a feature's result combines with an existing body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SolidOperation {
    NewBody,
    Add,
    Cut,
    Intersect,
}

/// A solid through one outer profile per sketch, in section order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Loft {
    /// Two to one hundred distinct sketches.
    pub profiles: Vec<ObjectId>,
    /// Connect consecutive profiles linearly instead of interpolating all sections.
    #[serde(default)]
    pub ruled: bool,
    /// How to combine this tool with the Body.
    pub operation: SolidOperation,
    /// The result to modify, absent only for NewBody.
    pub previous: Option<ObjectId>,
}

/// Transport one planar section along a continuous chain in another sketch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sweep {
    /// Sketch with one region, optionally with holes.
    pub profile: ObjectId,
    /// Sketch whose non-construction curves form the path.
    pub path: ObjectId,
    /// Reverse traversal when either direction is possible.
    #[serde(default)]
    pub reversed: bool,
    /// How to combine this tool with the Body.
    pub operation: SolidOperation,
    /// Absent only for NewBody.
    pub previous: Option<ObjectId>,
}

/// A solid swept about a directed sketch axis at constant pitch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Helix {
    /// Sketch containing both the section and its axis.
    pub profile: ObjectId,
    /// Direction of positive axial travel.
    pub axis: RevolveAxis,
    /// Axial travel per full turn, in millimetres.
    pub pitch: Expression,
    /// Number of turns, including a possible final fraction.
    pub turns: Expression,
    /// Rotate against the right-hand rule.
    #[serde(default)]
    pub left_handed: bool,
    /// Negate both rotation and travel.
    #[serde(default)]
    pub reversed: bool,
    /// How to combine this tool with the Body.
    pub operation: SolidOperation,
    /// The result to modify, absent only for NewBody.
    pub previous: Option<ObjectId>,
}

/// The axis a [`Revolve`] turns its profile about.
///
/// A sketch coordinate axis or an infinite Line, directed from its stored
/// start to its end. Construction Lines may supply the axis too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RevolveAxis {
    Datum(ObjectId),
    SketchX,
    SketchY,
    Line(StableEntityId),
}

impl std::fmt::Display for RevolveAxis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Datum(id) => write!(f, "Axis {id}"),
            Self::SketchX => f.write_str("the sketch X axis"),
            Self::SketchY => f.write_str("the sketch Y axis"),
            Self::Line(line) => write!(f, "Line {line}"),
        }
    }
}

/// How far a [`Revolve`] turns.
///
/// §27A: exactly one full turn, 2π, which closes on itself and has no end
/// faces. §27D: a partial angle, a sector with a start and an end face. The
/// two are different topology and never stand in for each other: 2π is not
/// a partial angle, and no partial angle is widened to a full turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RevolveExtent {
    FullTurn,
    Partial {
        angle: Expression,
    },
    /// A live angle expression chooses a full turn at exactly one revolution.
    ByAngle {
        angle: Expression,
    },
}

impl RevolveExtent {
    pub fn is_full_turn(&self) -> bool {
        match self {
            Self::FullTurn => true,
            Self::Partial { .. } => false,
            Self::ByAngle { angle } => angle.value() == std::f64::consts::TAU,
        }
    }
}

/// The angle of a partial [`Revolve`], in radians: the one domain policy for
/// it, applied by the UI draft, the CLI request, the create job and the payload
/// decoder alike (§27D); the evaluator reads only payloads that passed it.
///
/// A right-handed turn about the directed [`RevolveAxis`], starting at the
/// profile. Kept exactly as given: nothing is rounded, reduced modulo a turn or
/// turned into another operation. Accepted from [`Self::MIN_RADIANS`] to
/// [`Self::MAX_RADIANS`], both inclusive; 0, negative angles, angles closer
/// than the minimum to 0 or to a full turn, exactly 2π, several turns, NaN
/// and infinities are refused. The limits come from kernel and single-precision
/// mesh checks.
///
/// The refusals name no unit: the UI and the CLI take degrees, and each shows
/// the accepted range in its own unit beside the value it took.
#[derive(Debug, Clone, Copy)]
pub struct RevolveAngle(f64);

impl RevolveAngle {
    /// The thinnest sector this build keeps (0.01°).
    pub const MIN_RADIANS: f64 = 0.000_174_532_925_199_432_96;
    /// The widest partial sector: the minimum short of a full turn.
    pub const MAX_RADIANS: f64 = std::f64::consts::TAU - Self::MIN_RADIANS;

    pub fn new(radians: f64) -> Result<Self> {
        if !radians.is_finite() {
            return Err(CadError::input("the revolve angle is not a finite number"));
        }
        if radians <= 0.0 {
            return Err(CadError::input(
                "the revolve angle is not positive: a partial revolve turns right-handed about +Y, \
                 and a mirrored sweep is not supported",
            ));
        }
        if radians == std::f64::consts::TAU {
            return Err(CadError::input(
                "the revolve angle is a full turn, which has no end faces: state a full turn \
                 instead of a partial angle",
            ));
        }
        if radians > std::f64::consts::TAU {
            return Err(CadError::input(
                "the revolve angle is more than one turn: a solid turns at most once",
            ));
        }
        if radians < Self::MIN_RADIANS {
            return Err(CadError::input(
                "the revolve angle is below the minimum: the sector would be too thin to keep \
                 every face",
            ));
        }
        if radians > Self::MAX_RADIANS {
            return Err(CadError::input(
                "the revolve angle is within the minimum sector of a full turn: a partial revolve \
                 stops short of that, and a full turn is stated as one",
            ));
        }
        Ok(Self(radians))
    }

    pub fn radians(self) -> f64 {
        self.0
    }
}

// Validated finite and positive, so equality by bits is equality by value.
impl PartialEq for RevolveAngle {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}
impl Eq for RevolveAngle {}

/// Turns a sketch profile about an axis in its own plane.
///
/// The intent, stored whole: which profile, about which axis, how far. Never a
/// mesh, never an equivalent chain of extrusions. §27A writes and evaluates
/// exactly one class — a full turn about the sketch's Y axis starting a body —
/// and refuses every other combination rather than approximating it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Revolve {
    /// The sketch supplying the profile.
    pub profile: ObjectId,
    /// Curves on selected outer boundaries; empty selects every region.
    pub regions: Vec<StableEntityId>,
    pub axis: RevolveAxis,
    pub extent: RevolveExtent,
    pub operation: SolidOperation,
    /// The result this feature combines with; absent exactly for NewBody.
    pub previous: Option<ObjectId>,
}

impl Revolve {
    /// The cache key for this feature's own contribution; the caller adds the
    /// resolved profile and the kernel identity.
    pub fn cache_key(&self, tolerance: ferritecad_types::Tolerance) -> ContentHash {
        let mut hasher = CanonicalHasher::new("feature.revolve");
        hasher.algorithm_version(1);
        tolerance.feed(&mut hasher);
        hasher.field("profile").bytes(&self.profile.to_bytes());
        hasher.field("regions");
        for curve in self
            .regions
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
        {
            hasher.bytes(&curve.to_bytes());
        }
        hasher.field("axis");
        match self.axis {
            RevolveAxis::Datum(id) => {
                hasher.str("datum").bytes(&id.to_bytes());
            }
            RevolveAxis::SketchX => {
                hasher.str("sketch_x");
            }
            RevolveAxis::SketchY => {
                hasher.str("sketch_y");
            }
            RevolveAxis::Line(line) => {
                hasher.str("line").bytes(&line.to_bytes());
            }
        }
        if self.extent.is_full_turn() {
            hasher.field("extent").str("full_turn");
        } else if let RevolveExtent::Partial { angle } | RevolveExtent::ByAngle { angle } =
            &self.extent
        {
            hasher.field("extent").str("partial");
            angle.feed(&mut hasher);
        }
        hasher.field("operation").str(match self.operation {
            SolidOperation::NewBody => "new_body",
            SolidOperation::Add => "add",
            SolidOperation::Cut => "cut",
            SolidOperation::Intersect => "intersect",
        });
        if let Some(previous) = self.previous {
            hasher.field("previous").bytes(&previous.to_bytes());
        }
        hasher.finish()
    }
}

/// Chamfers named edges in an earlier feature's result at one equal distance.
///
/// Modifies a result, so it names the feature it consumes (ADR 0004). The
/// distance is an expression in millimetres measured along the adjacent faces,
/// not the width of the slanted face. References resolve in `previous`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chamfer {
    /// The feature whose result this cuts.
    pub previous: ObjectId,
    pub edges: Vec<crate::EntityReference>,
    pub distance_mm: Expression,
}

impl Chamfer {
    /// The cache key for this feature's own statement; the caller adds the
    /// predecessor's key and the kernel identity.
    pub fn cache_key(&self, tolerance: ferritecad_types::Tolerance) -> ContentHash {
        let mut hasher = CanonicalHasher::new("feature.chamfer");
        hasher.algorithm_version(1);
        tolerance.feed(&mut hasher);
        hasher.field("previous").bytes(&self.previous.to_bytes());
        hasher.field("edges");
        for meaning in self
            .edges
            .iter()
            .map(|edge| edge.meaning)
            .collect::<std::collections::BTreeSet<_>>()
        {
            meaning.feed(&mut hasher);
        }
        hasher.field("distance_mm");
        self.distance_mm.feed(&mut hasher);
        hasher.finish()
    }
}

fn feed_faces(faces: &[crate::EntityReference], h: &mut CanonicalHasher) {
    h.field("faces");
    let meanings: std::collections::BTreeSet<_> = faces.iter().map(|f| f.meaning).collect();
    for meaning in meanings {
        meaning.feed(h);
    }
}

/// The lip owns the fit. The mating groove has no independent dimensions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LipDimensions<T = Expression> {
    pub height: T,
    pub thickness: T,
    pub clearance: T,
    pub draft: T,
    pub fillet: T,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lip {
    pub previous: ObjectId,
    pub faces: Vec<crate::EntityReference>,
    pub dimensions: LipDimensions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Groove {
    pub previous: ObjectId,
    pub faces: Vec<crate::EntityReference>,
    pub lip: ObjectId,
}

fn validate_rim(faces: &[crate::EntityReference]) -> Result<()> {
    if faces.len() != 1 || faces[0].meaning.selection != crate::Selection::One {
        return Err(CadError::input("Select one planar rim face."));
    }
    crate::entity_reference::validate_faces(faces)
}

impl LipDimensions {
    fn validate(&self) -> Result<()> {
        for e in [
            &self.height,
            &self.thickness,
            &self.clearance,
            &self.draft,
            &self.fillet,
        ] {
            e.validate()?;
        }
        let [h, w, gap, angle, radius] = self.values();
        if !(h > 0. && w > 0. && gap >= 0. && radius >= 0.) {
            return Err(CadError::input(
                "Enter a positive height and thickness and a nonnegative clearance and top radius.",
            ));
        }
        if !(0.0..std::f64::consts::FRAC_PI_2).contains(&angle)
            || w <= 2. * (h * angle.tan() + radius)
            || radius >= h
        {
            return Err(CadError::input(
                "The draft or top radius leaves too little lip. Reduce the angle or radius.",
            ));
        }
        Ok(())
    }
    pub fn values(&self) -> [f64; 5] {
        [
            self.height.value(),
            self.thickness.value(),
            self.clearance.value(),
            self.draft.value(),
            self.fillet.value(),
        ]
    }
}

impl Lip {
    pub fn cache_key(
        &self,
        tolerance: ferritecad_types::Tolerance,
        mate: Option<(&Groove, ContentHash)>,
    ) -> ContentHash {
        let mut h = CanonicalHasher::new("feature.lip");
        h.algorithm_version(1);
        tolerance.feed(&mut h);
        feed_faces(&self.faces, &mut h);
        for value in self.dimensions.values() {
            h.f64(value).expect("validated lip dimension");
        }
        if let Some((g, key)) = mate {
            h.field("groove").bytes(&g.lip.to_bytes()).hash(&key);
            feed_faces(&g.faces, &mut h);
        }
        h.finish()
    }
}

/// The point lies on the mounting plane at the inner surface of the mating wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapStyle {
    Window,
    Ledge,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapDimensions<T = Expression> {
    pub x: T,
    pub y: T,
    pub direction: T,
    pub length: T,
    pub thickness: T,
    pub width: T,
    pub reach: T,
    pub entry: T,
    pub release: T,
    pub clearance: T,
    pub count: T,
    pub pitch: T,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hook {
    pub previous: ObjectId,
    pub faces: Vec<crate::EntityReference>,
    pub style: SnapStyle,
    pub dimensions: SnapDimensions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catch {
    pub previous: ObjectId,
    pub faces: Vec<crate::EntityReference>,
    pub hook: ObjectId,
}

fn validate_mount(faces: &[crate::EntityReference]) -> Result<()> {
    if faces.len() != 1 || faces[0].meaning.selection != crate::Selection::One {
        return Err(CadError::input("Select one flat face for the snap."));
    }
    crate::entity_reference::validate_faces(faces)
}

impl SnapDimensions {
    fn expressions(&self) -> [&Expression; 12] {
        [
            &self.x,
            &self.y,
            &self.direction,
            &self.length,
            &self.thickness,
            &self.width,
            &self.reach,
            &self.entry,
            &self.release,
            &self.clearance,
            &self.count,
            &self.pitch,
        ]
    }

    pub fn values(&self) -> [f64; 12] {
        self.expressions().map(Expression::value)
    }

    pub fn validate(&self) -> Result<()> {
        for item in self.expressions() {
            item.validate()?;
        }
        let [_, _, _, length, t, w, p, entry, release, gap, count, pitch] = self.values();
        if length <= t + gap || t <= 0. || w <= 0. || gap < 0. || p <= gap {
            return Err(CadError::input(
                "Use positive width and thickness, length greater than thickness plus clearance, and clearance from zero to less than the hook reach.",
            ));
        }
        if [entry, release]
            .iter()
            .any(|a| *a <= 0. || *a >= std::f64::consts::FRAC_PI_2)
        {
            return Err(CadError::input(
                "Enter entry and release angles between 0 and 90 degrees, excluding the endpoints.",
            ));
        }
        if count.fract() != 0.
            || !(1.0..=1000.).contains(&count)
            || pitch <= 0.
            || (count > 1. && pitch <= w + 2. * gap)
        {
            return Err(CadError::input(
                "Use 1 to 1000 hooks and positive pitch. Leave more than twice the clearance between hooks.",
            ));
        }
        Ok(())
    }

    /// Small-deflection estimate for a rectangular arm. See ADR 0063.
    pub fn strain(&self) -> f64 {
        1.5 * self.thickness.value() * (self.reach.value() - self.clearance.value())
            / self.length.value().powi(2)
    }

    pub fn strain_note(&self, material: Option<&ferritecad_types::Material>) -> String {
        let name = material.map_or("No material", ferritecad_types::Material::name);
        let limit = match name.to_ascii_lowercase().as_str() {
            "pc" | "polycarbonate" | "makrolon" | "apec" => Some(4.0),
            "pc/abs" | "pc-abs" | "bayblend" => Some(2.5),
            "makroblend" => Some(3.5),
            _ => None,
        };
        let strain = self.strain() * 100.;
        let Some(limit) = limit else {
            return format!("Root strain {strain:.2}% · {name}. Check the material limit.");
        };
        let status = if strain > limit {
            "Warning – lengthen the arm. "
        } else {
            ""
        };
        format!("{status}Root strain {strain:.2}% · {name} guide limit {limit:.1}%")
    }
}

impl Hook {
    pub fn material<'a>(
        &self,
        objects: &'a [crate::ObjectRecord],
    ) -> Option<&'a ferritecad_types::Material> {
        objects.iter().find_map(|row| {
            let ObjectPayload::Body(body) = &row.payload else {
                return None;
            };
            let mut current = body.tip_feature;
            for _ in 0..objects.len() {
                let id = current?;
                if id == self.previous {
                    return body.material.as_ref();
                }
                current = objects
                    .iter()
                    .find(|o| o.id == id)?
                    .payload
                    .previous_feature();
            }
            None
        })
    }
}
impl Hook {
    pub fn cache_key(
        &self,
        tolerance: ferritecad_types::Tolerance,
        mate: Option<(&Catch, ContentHash)>,
    ) -> ContentHash {
        let mut h = CanonicalHasher::new("feature.hook");
        h.algorithm_version(1);
        tolerance.feed(&mut h);
        h.u64(u64::from(self.style == SnapStyle::Ledge));
        feed_faces(&self.faces, &mut h);
        for value in self.dimensions.values() {
            h.f64(value).expect("validated hook dimension");
        }
        if let Some((g, key)) = mate {
            h.field("catch").bytes(&g.hook.to_bytes()).hash(&key);
            feed_faces(&g.faces, &mut h);
        }
        h.finish()
    }
}

/// The in-circle diameter defines the opening on a regular polygon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CellShape {
    Hexagon,
    Circle,
    Square,
    Triangle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridDimensions<T = Expression> {
    pub size: T,
    pub wall: T,
    pub margin: T,
    pub depth: T,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    pub previous: ObjectId,
    pub faces: Vec<crate::EntityReference>,
    pub cell: CellShape,
    pub through: bool,
    pub dimensions: GridDimensions,
}

fn validate_grid_face(faces: &[crate::EntityReference]) -> Result<()> {
    if faces.len() != 1 || faces[0].meaning.selection != crate::Selection::One {
        return Err(CadError::input("Select one flat face for the grid."));
    }
    crate::entity_reference::validate_faces(faces)
}

impl GridDimensions {
    pub fn values(&self) -> [f64; 4] {
        [
            self.size.value(),
            self.wall.value(),
            self.margin.value(),
            self.depth.value(),
        ]
    }
    pub fn validate(&self, through: bool) -> Result<()> {
        for e in [&self.size, &self.wall, &self.margin, &self.depth] {
            e.validate()?;
        }
        let [size, wall, margin, depth] = self.values();
        if size <= 0. || wall <= 0. || margin < 0. || depth < 0. || (!through && depth == 0.) {
            return Err(CadError::input(
                "Use a positive cell size, wall and pocket depth and a nonnegative margin.",
            ));
        }
        Ok(())
    }
}

impl Grid {
    pub fn cache_key(&self, tolerance: ferritecad_types::Tolerance) -> ContentHash {
        let mut h = CanonicalHasher::new("feature.grid");
        h.algorithm_version(1);
        tolerance.feed(&mut h);
        feed_faces(&self.faces, &mut h);
        h.u64(self.cell as u64).u64(u64::from(self.through));
        for value in self.dimensions.values() {
            h.f64(value).expect("validated grid dimension");
        }
        h.finish()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JointDimensions<T = Expression> {
    pub count: T,
    pub width: T,
    pub clearance: T,
    pub radius: T,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fingers {
    pub previous: ObjectId,
    pub faces: Vec<crate::EntityReference>,
    pub dimensions: JointDimensions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sockets {
    pub previous: ObjectId,
    pub faces: Vec<crate::EntityReference>,
    pub fingers: ObjectId,
}

fn validate_joint_face(faces: &[crate::EntityReference]) -> Result<()> {
    if faces.len() != 1 || faces[0].meaning.selection != crate::Selection::One {
        return Err(CadError::input("Select one flat end face for the joint."));
    }
    crate::entity_reference::validate_faces(faces)
}

impl JointDimensions {
    fn expressions(&self) -> [&Expression; 4] {
        [&self.count, &self.width, &self.clearance, &self.radius]
    }

    pub fn values(&self) -> [f64; 4] {
        self.expressions().map(Expression::value)
    }

    pub fn validate(&self) -> Result<()> {
        for item in self.expressions() {
            item.validate()?;
        }
        let [count, width, gap, radius] = self.values();
        if count.fract() != 0.
            || !(0.0..=1000.).contains(&count)
            || width < 0.
            || (count == 0.) == (width == 0.)
        {
            return Err(CadError::input(
                "Enter either a count from 1 to 1000 or a positive finger width. Set the other field to zero.",
            ));
        }
        if gap < 0. || radius < 0. {
            return Err(CadError::input(
                "Clearance and cutter radius must be zero or positive.",
            ));
        }
        Ok(())
    }
}
impl Fingers {
    pub fn cache_key(
        &self,
        tolerance: ferritecad_types::Tolerance,
        mate: Option<(&Sockets, ContentHash)>,
    ) -> ContentHash {
        let mut h = CanonicalHasher::new("feature.fingers");
        h.algorithm_version(1);
        tolerance.feed(&mut h);
        feed_faces(&self.faces, &mut h);
        for value in self.dimensions.values() {
            h.f64(value).expect("validated fingers dimension");
        }
        if let Some((g, key)) = mate {
            h.field("sockets").bytes(&g.fingers.to_bytes()).hash(&key);
            feed_faces(&g.faces, &mut h);
        }
        h.finish()
    }
}

/// Removes named faces by extending their neighbours.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteFaces {
    /// Feature whose result supplies the faces.
    pub previous: ObjectId,
    /// Named faces resolved in the predecessor.
    pub faces: Vec<crate::EntityReference>,
}

impl DeleteFaces {
    /// Identity of the edit, apart from the predecessor and kernel.
    pub fn cache_key(&self, tolerance: ferritecad_types::Tolerance) -> ContentHash {
        let mut h = CanonicalHasher::new("feature.delete_faces");
        h.algorithm_version(1);
        tolerance.feed(&mut h);
        feed_faces(&self.faces, &mut h);
        h.finish()
    }
}

/// A metric designation, optionally cut into a cylinder. All dimensions in mm.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThreadSpec {
    pub size: f64,
    pub pitch: f64,
    #[serde(default)]
    pub length_mm: Option<f64>,
    #[serde(default)]
    pub clearance_mm: f64,
    #[serde(default)]
    pub left_handed: bool,
    #[serde(default)]
    pub reversed: bool,
    #[serde(default)]
    pub chamfer: bool,
    #[serde(default)]
    pub cosmetic: bool,
}
impl ThreadSpec {
    fn validate(self) -> Result<()> {
        crate::MetricSize::get(self.size)?.tap_drill(self.pitch)?;
        if self.length_mm.is_some_and(|x| !x.is_finite() || x <= 0.) {
            return Err(CadError::input(
                "Thread length must be positive and finite.",
            ));
        }
        if !self.clearance_mm.is_finite()
            || self.clearance_mm < 0.
            || self.clearance_mm >= self.minor_radius()
        {
            return Err(CadError::input(
                "Choose a nonnegative clearance smaller than the thread root radius.",
            ));
        }
        Ok(())
    }
    pub fn minor_radius(self) -> f64 {
        self.size / 2. - self.pitch * 5. * 3_f64.sqrt() / 16.
    }
}
impl std::fmt::Display for ThreadSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "M{} × {}{}{}",
            self.size,
            self.pitch,
            if self.left_handed { " LH" } else { "" },
            if self.cosmetic {
                " · designation only"
            } else {
                ""
            }
        )
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thread {
    pub previous: ObjectId,
    pub faces: Vec<crate::EntityReference>,
    pub spec: ThreadSpec,
}
impl Thread {
    pub fn cache_key(&self, tolerance: ferritecad_types::Tolerance) -> ContentHash {
        let mut h = CanonicalHasher::new("feature.thread");
        h.algorithm_version(1);
        tolerance.feed(&mut h);
        feed_faces(&self.faces, &mut h);
        let s = self.spec;
        for value in [
            s.size,
            s.pitch,
            s.length_mm.unwrap_or_default(),
            s.clearance_mm,
        ] {
            h.f64(value).expect("validated thread dimension");
        }
        h.bool(s.left_handed)
            .bool(s.reversed)
            .bool(s.chamfer)
            .bool(s.cosmetic);
        h.finish()
    }
}

/// Offsets named faces by the same signed distance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveFaces {
    /// Feature whose result supplies the faces.
    pub previous: ObjectId,
    /// Named faces resolved in the predecessor.
    pub faces: Vec<crate::EntityReference>,
    /// Positive along the outward normal, in millimetres.
    pub distance_mm: Expression,
}

impl MoveFaces {
    /// Identity of the edit, apart from the predecessor and kernel.
    pub fn cache_key(&self, tolerance: ferritecad_types::Tolerance) -> ContentHash {
        let mut h = CanonicalHasher::new("feature.move_faces");
        h.algorithm_version(1);
        tolerance.feed(&mut h);
        feed_faces(&self.faces, &mut h);
        self.distance_mm.feed(&mut h);
        h.finish()
    }
}

/// Tapers named faces about a neutral datum plane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    /// Feature whose result supplies the faces.
    pub previous: ObjectId,
    /// Named faces resolved in the predecessor.
    pub faces: Vec<crate::EntityReference>,
    /// Neutral datum that fixes the section.
    pub plane: ObjectId,
    /// Pull against the neutral normal.
    pub reversed: bool,
    /// Positive angle in radians.
    pub angle: Expression,
}

impl Draft {
    /// Geometry inputs apart from kernel identity and the predecessor result key.
    pub fn cache_key(
        &self,
        tolerance: ferritecad_types::Tolerance,
        plane: &ferritecad_kernel::SketchPlane,
    ) -> ContentHash {
        let mut h = CanonicalHasher::new("feature.draft");
        h.algorithm_version(1);
        tolerance.feed(&mut h);
        plane.feed(&mut h);
        feed_faces(&self.faces, &mut h);
        h.bool(self.reversed);
        self.angle.feed(&mut h);
        h.finish()
    }
}

/// Side of the original surface occupied by the wall.
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellDirection {
    /// Keep the original exterior.
    #[default]
    Inward,
    /// Keep the original surface on the cavity side.
    Outward,
}

impl ShellDirection {
    fn is_inward(&self) -> bool {
        *self == Self::Inward
    }

    /// The direction as written in an edit request.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inward => "inward",
            Self::Outward => "outward",
        }
    }
}

/// Hollow the selected members, or enclose a cavity in one solid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shell {
    /// The feature whose solid set supplies the openings.
    pub previous: ObjectId,
    /// Openings on the predecessor. An empty list encloses the cavity.
    pub faces: Vec<crate::EntityReference>,
    /// Side on which to grow the wall. Preserve the original encoding for inward walls.
    #[serde(default, skip_serializing_if = "ShellDirection::is_inward")]
    pub direction: ShellDirection,
    /// Wall thickness in millimetres.
    pub thickness_mm: Expression,
}

impl Shell {
    /// The cache key for this feature's own statement; the caller adds the
    /// predecessor's key and the kernel identity.
    pub fn cache_key(&self, tolerance: ferritecad_types::Tolerance) -> ContentHash {
        let mut hasher = CanonicalHasher::new("feature.shell");
        hasher.algorithm_version(1);
        tolerance.feed(&mut hasher);
        hasher.field("previous").bytes(&self.previous.to_bytes());
        hasher.field("faces");
        for meaning in self
            .faces
            .iter()
            .map(|face| face.meaning)
            .collect::<std::collections::BTreeSet<_>>()
        {
            meaning.feed(&mut hasher);
        }
        hasher.field("thickness_mm");
        self.thickness_mm.feed(&mut hasher);
        if self.direction == ShellDirection::Outward {
            hasher.field("direction").bytes(b"outward");
        }
        hasher.finish()
    }
}

/// Rounds named edges in an earlier feature's result at one radius, or one
/// edge with a radius that varies linearly from a start vertex (ADR 0028).
///
/// Modifies a result, so it names the feature it consumes, exactly as a Cut
/// does (ADR 0004): the Body names its tip and ownership is derived. The
/// radius is an expression in millimetres; with `variable` it holds at the
/// start vertex.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fillet {
    /// The feature whose result this rounds.
    pub previous: ObjectId,
    pub edges: Vec<crate::EntityReference>,
    pub radius_mm: Expression,
    /// A start vertex and second radius for a linear transition along one edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variable: Option<VariableFillet>,
}

/// The first radius belongs to this vertex. The second belongs to the other end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VariableFillet {
    /// Exact vertex in the predecessor.
    pub start: crate::EntityReference,
    /// Length at the opposite endpoint.
    pub end_radius_mm: Expression,
}

impl Fillet {
    /// The cache key for this feature's own statement; the caller adds the
    /// predecessor's key and the kernel identity.
    pub fn cache_key(&self, tolerance: ferritecad_types::Tolerance) -> ContentHash {
        let mut hasher = CanonicalHasher::new("feature.fillet");
        hasher.algorithm_version(1);
        tolerance.feed(&mut hasher);
        hasher.field("previous").bytes(&self.previous.to_bytes());
        hasher.field("edges");
        for meaning in self
            .edges
            .iter()
            .map(|edge| edge.meaning)
            .collect::<std::collections::BTreeSet<_>>()
        {
            meaning.feed(&mut hasher);
        }
        hasher.field("radius_mm");
        self.radius_mm.feed(&mut hasher);
        if let Some(variable) = &self.variable {
            hasher.field("start");
            variable.start.meaning.feed(&mut hasher);
            hasher.field("end_radius_mm");
            variable.end_radius_mm.feed(&mut hasher);
        }
        hasher.finish()
    }
}

/// Sweeps a sketch profile along the plane normal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extrude {
    /// The sketch supplying the profile.
    pub profile: ObjectId,
    /// Curves on selected outer boundaries; empty selects every region.
    pub regions: Vec<StableEntityId>,
    pub end_condition: EndCondition,
    /// Runs against the plane normal when true.
    pub reversed: bool,
    pub operation: SolidOperation,
    /// The feature whose result this one modifies.
    ///
    /// `None` exactly when [`operation`][Self::operation] is
    /// [`SolidOperation::NewBody`]: a feature that starts a body consumes no
    /// earlier result, and one that changes an existing solid must say which.
    /// It names a **feature**, never a body, which is what keeps the evaluation
    /// graph acyclic by construction — see
    /// [`DependencyRole::Predecessor`][crate::DependencyRole::Predecessor].
    pub previous: Option<ObjectId>,
}

impl Extrude {
    /// The cache key for this feature's geometric result.
    ///
    /// The caller adds the resolved inputs of `profile` and `previous`; this
    /// covers only what the feature itself contributes.
    pub fn cache_key(&self, tolerance: ferritecad_types::Tolerance) -> ContentHash {
        let mut hasher = CanonicalHasher::new("feature.extrude");
        hasher.algorithm_version(1);
        tolerance.feed(&mut hasher);

        hasher.field("profile").bytes(&self.profile.to_bytes());
        hasher.field("regions");
        for curve in self
            .regions
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
        {
            hasher.bytes(&curve.to_bytes());
        }
        hasher.field("reversed").bool(self.reversed);
        hasher.field("operation").str(match self.operation {
            SolidOperation::NewBody => "new_body",
            SolidOperation::Add => "add",
            SolidOperation::Cut => "cut",
            SolidOperation::Intersect => "intersect",
        });

        hasher.field("end_condition");
        match &self.end_condition {
            EndCondition::Blind { distance } => {
                hasher.str("blind");
                distance.feed(&mut hasher);
            }
            EndCondition::Symmetric { distance } => {
                hasher.str("symmetric");
                distance.feed(&mut hasher);
            }
            EndCondition::UpToNext => {
                hasher.str("up_to_next");
            }
            EndCondition::ThroughAll => {
                hasher.str("through_all");
            }
            EndCondition::UpToFace {
                result,
                face,
                offset_mm,
            } => {
                hasher.str("up_to_face").bytes(&result.to_bytes());
                face.meaning.feed(&mut hasher);
                offset_mm.feed(&mut hasher);
            }
            EndCondition::UpToVertex { result, vertex } => {
                hasher.str("up_to_vertex").bytes(&result.to_bytes());
                vertex.meaning.feed(&mut hasher);
            }
        }

        // Which earlier result this one consumes is part of what it is. Two
        // cuts of one tool against two different solids are two features, and
        // a key that omitted this would let the cache serve either for the
        // other.
        hasher.field("previous");
        match &self.previous {
            Some(feature) => hasher.bytes(&feature.to_bytes()),
            None => hasher.str("none"),
        };

        hasher.finish()
    }
}

/// Which kernel read an imported file, at the moment it was read.
///
/// [`KernelIdentity`] written down. It is provenance and nothing else: a
/// document whose import was read by another build, another Open CASCADE or
/// another operating system still opens, still re-imports and is still checked
/// against what was stored. The identity is what lets a difference in the
/// result be explained rather than merely noticed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImporterIdentity {
    pub id: String,
    pub version: String,
    /// Whatever else changes results — patch level, compiler, target triple.
    /// This is why a differing identity is not grounds to refuse a document:
    /// the same release built for another platform differs here by design.
    pub build: String,
}

impl ImporterIdentity {
    pub fn of(kernel: &KernelIdentity) -> Self {
        Self {
            id: kernel.id().to_owned(),
            version: kernel.version().to_owned(),
            build: kernel.build().to_owned(),
        }
    }

    /// Reconstructs the kernel contract's own type, applying its validation.
    pub fn to_kernel_identity(&self) -> Result<KernelIdentity> {
        KernelIdentity::new(&self.id, &self.version, &self.build)
    }
}

impl std::fmt::Display for ImporterIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.build.is_empty() {
            write!(f, "{} {}", self.id, self.version)
        } else {
            write!(f, "{} {} ({})", self.id, self.version, self.build)
        }
    }
}

/// A lasting way to say "that part of that imported file".
///
/// Both halves are needed and neither is enough. The key identifies a
/// definition *inside one file*: `step.product_definition#31` names something
/// in the file that wrote it and something else, or nothing, in the next one.
/// The corpus makes that concrete — `01-single-part.step` and
/// `02-flat-assembly.step` both contain `step.product_definition#5`, and they
/// are a plate and a bracket. A reference carrying only the key would resolve
/// to whichever import it was asked about.
///
/// So the two travel together as one validated value rather than as two fields
/// a caller has to remember to check against each other.
///
/// # What it deliberately cannot do
///
/// It names a definition — a part the file describes — and not an occurrence
/// of one. A definition has an identity its source wrote down; an occurrence
/// is still only a position in a tree, and a reference mixing the two would
/// look durable while resting on an index.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawImportedDefinitionRef")]
pub struct ImportedDefinitionRef {
    source: ImportedSourceId,
    definition_key: String,
}

impl ImportedDefinitionRef {
    /// Names a definition in one imported source.
    ///
    /// Refuses an empty key: a reference that names nothing could only be
    /// resolved by guessing, and guessing is what this type exists to prevent.
    pub fn new(source: ImportedSourceId, definition_key: impl Into<String>) -> Result<Self> {
        let definition_key = definition_key.into();
        if definition_key.trim().is_empty() {
            return Err(CadError::input(
                "a reference into an imported file must name a definition; an empty key \
                 could only be resolved by guessing",
            ));
        }
        Ok(Self {
            source,
            definition_key,
        })
    }

    /// The source whose bytes this reference is about, and the only one it may
    /// ever be resolved against.
    pub fn source(&self) -> ImportedSourceId {
        self.source
    }

    pub fn definition_key(&self) -> &str {
        &self.definition_key
    }
}

impl std::fmt::Display for ImportedDefinitionRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} in source {}", self.definition_key, self.source)
    }
}

/// The wire form, so a stored reference is validated on the way in rather than
/// trusted for having decoded.
#[derive(Deserialize)]
struct RawImportedDefinitionRef {
    source: ImportedSourceId,
    definition_key: String,
}

impl TryFrom<RawImportedDefinitionRef> for ImportedDefinitionRef {
    type Error = CadError;

    fn try_from(raw: RawImportedDefinitionRef) -> Result<Self> {
        Self::new(raw.source, raw.definition_key)
    }
}

/// A STEP file this document carries, and what reading it once produced.
///
/// The bytes are not here. They live in `imported_sources`, addressed by
/// [`source`][Self::source], because a payload is something a reader decodes to
/// learn a document's shape and a source file is something it must not have to
/// decode for that. What is here is the reading: the portable scene, who read
/// it, and what they said about it.
///
/// # Two of these facts are repeated from the source row on purpose
///
/// [`source_hash`][Self::source_hash] and [`source_byte_len`][Self::source_byte_len]
/// also appear as columns beside the bytes. The duplication is the check: the
/// row proves its own bytes are intact, and this object proves the intact bytes
/// are the ones *it* was built from. A source row swapped underneath an object
/// would satisfy the first and fail the second.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedStep {
    /// The row holding the exact bytes. Immutable: importing different bytes
    /// mints a new source rather than editing this one.
    pub source: ImportedSourceId,
    pub source_hash: ContentHash,
    pub source_byte_len: u64,
    /// What the file was called where it came from, if that was worth keeping.
    /// A hint for a person, never a path anything opens: the bytes in this
    /// document are the source, and no external file is consulted.
    pub source_name: Option<String>,
    /// The handle-free projection of the scene that import produced.
    ///
    pub scene: PersistedScene,
    pub imported_by: ImporterIdentity,
    /// What the importer reported *then*.
    ///
    /// Historical, and never rewritten. Re-importing in a later session
    /// produces its own diagnostics from its own reading, possibly by a
    /// different kernel build; presenting either as the other would claim an
    /// observation nobody made.
    pub diagnostics_at_import: Vec<ImportDiagnostic>,
}

impl ImportedStep {
    fn validate(&self) -> Result<()> {
        self.scene.validate()?;
        self.imported_by.to_kernel_identity()?;
        if self.source_byte_len > i64::MAX as u64 {
            return Err(CadError::input(format!(
                "an imported source of {} bytes is beyond what this document addresses",
                self.source_byte_len
            )));
        }
        Ok(())
    }
}

/// The decoded content of a stored object.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ObjectPayload {
    Parameter(Parameter),
    DatumAxis(crate::DatumAxis),
    DatumPoint(crate::DatumPoint),
    DatumPlane(DatumPlane),
    Sketch(Sketch),
    Body(Body),
    Extrude(Extrude),
    /// A profile turned about an axis.
    Revolve(Revolve),
    /// A solid through ordered section sketches.
    Loft(Loft),
    /// One section swept along a planar path.
    Sweep(Sweep),
    Pipe(crate::Pipe),
    /// A section swept around and along an axis.
    Helix(Helix),
    /// One rounded edge of an earlier result (§28A).
    Fillet(Fillet),
    /// One cut edge of an earlier result (§29A).
    Chamfer(Chamfer),
    /// A wall with optional openings.
    Shell(Shell),
    /// Removal of named faces by extending their neighbours.
    Thread(Thread),
    Lip(Lip),
    Hook(Box<Hook>),
    Fingers(Box<Fingers>),
    Grid(Box<Grid>),
    Groove(Groove),
    Catch(Catch),
    Sockets(Sockets),
    DeleteFaces(DeleteFaces),
    /// An offset along the material normal of each selected face.
    MoveFaces(MoveFaces),
    /// A taper on named faces.
    Draft(Draft),
    /// A point-driven drilling operation.
    Hole(crate::Hole),
    Rib(crate::Rib),
    Boss(crate::Boss),
    /// Repeated tools or a whole Body.
    Pattern(crate::Pattern),
    Combine(crate::Combine),
    /// Apply a rigid motion to the previous result.
    MoveBody(crate::MoveBody),
    /// A placed part of a STEP import.
    StepBody(crate::StepBody),
    /// Start a Body with a transformed copy of another result.
    CopyBody(crate::CopyBody),
    /// Split a solid set at an oriented plane.
    SplitBody(crate::SplitBody),
    KeepSolids(crate::KeepSolids),
    /// A STEP file and the scene one reading of it produced.
    ImportedStep(ImportedStep),
}

impl ObjectPayload {
    pub(crate) fn construction_inputs(&self) -> Vec<(crate::DatumReference, crate::EntityKind)> {
        match self {
            Self::DatumAxis(a) => a.inputs(),
            Self::DatumPoint(p) => p.inputs(),
            Self::DatumPlane(p) => p.inputs(),
            _ => vec![],
        }
    }
    /// References implied by the payload, independent of modelling policy.
    pub fn dependencies(&self, object: ObjectId) -> Vec<crate::Dependency> {
        use crate::DependencyRole as R;
        let mut references = Vec::new();
        match self {
            Self::DatumPlane(DatumPlane::Offset { from, .. }) => {
                references.push((*from, R::Plane));
            }
            Self::DatumPlane(DatumPlane::Face { result, .. }) => {
                references.push((*result, R::Support));
            }
            Self::Sketch(s) => {
                references.push((s.plane, R::Plane));
                let sources = s
                    .curves
                    .iter()
                    .filter_map(|c| c.projection.as_ref().map(|p| p.result))
                    .collect::<BTreeSet<_>>();
                references.extend(sources.into_iter().map(|id| (id, R::Support)));
            }
            Self::Extrude(e) => {
                references.push((e.profile, R::Profile));
                references.extend(e.end_condition.support().map(|id| (id, R::Support)));
            }
            Self::Revolve(r) => references.push((r.profile, R::Profile)),
            Self::Pipe(p) => {
                if let crate::PipeSection::Sketch { profile } = p.section {
                    references.push((profile, R::Profile));
                }
                for source in p.references() {
                    let edge = source.dependency();
                    if !references.contains(&edge) {
                        references.push(edge);
                    }
                }
            }
            Self::Sweep(s) => references.extend([(s.profile, R::Profile), (s.path, R::Profile)]),
            Self::Helix(h) => references.push((h.profile, R::Profile)),
            Self::Loft(loft) => references.extend(loft.profiles.iter().map(|id| (*id, R::Profile))),
            Self::Groove(g) => references.push((g.lip, R::Support)),
            Self::Catch(g) => references.push((g.hook, R::Support)),
            Self::Sockets(g) => references.push((g.fingers, R::Support)),
            Self::Draft(d) => references.push((d.plane, R::Plane)),
            Self::Hole(h) => references.push((h.sketch, R::Profile)),
            Self::Rib(h) => {
                references.push((h.sketch, R::Profile));
            }
            Self::Boss(h) => {
                references.push((h.sketch, R::Profile));
                if let crate::BossExtent::UpToFace { result, .. } = h.extent {
                    references.push((result, R::Support));
                }
            }
            Self::Pattern(p) => {
                references.extend(p.features().iter().map(|id| (*id, R::Support)));
                if let Some(input) = p.guide() {
                    let edge = input.dependency();
                    if !references.contains(&edge) {
                        references.push(edge);
                    }
                }
                if let crate::PatternTransform::Mirror {
                    plane: crate::PatternPlane::Datum { object },
                } = p.transform
                {
                    references.push((object, R::Plane));
                }
            }
            Self::Body(b) => references.extend(b.tip_feature.map(|tip| (tip, R::BodyTip))),
            Self::DatumPoint(_) | Self::DatumAxis(_) => {
                for (input, _) in self.construction_inputs() {
                    let edge = input.dependency();
                    if !references.contains(&edge) {
                        references.push(edge);
                    }
                }
            }
            Self::DatumPlane(plane) => {
                for (input, _) in plane.inputs() {
                    let edge = input.dependency();
                    if !references.contains(&edge) {
                        references.push(edge);
                    }
                }
            }
            Self::Parameter(_)
            | Self::Fillet(_)
            | Self::Chamfer(_)
            | Self::MoveFaces(_)
            | Self::Lip(_)
            | Self::Hook(_)
            | Self::Fingers(_)
            | Self::Grid(_)
            | Self::Thread(_)
            | Self::DeleteFaces(_)
            | Self::Shell(_)
            | Self::KeepSolids(_)
            | Self::ImportedStep(_) => {}
            Self::MoveBody(crate::MoveBody { motion, .. })
            | Self::CopyBody(crate::CopyBody { motion, .. }) => {
                if let Self::CopyBody(copy) = self {
                    references.push(match copy.source {
                        crate::CopySource::Body(id) => (id, R::ToolBody),
                        crate::CopySource::Feature(id) => (id, R::Support),
                    });
                }
                for (input, _) in motion.inputs() {
                    let edge = input.dependency();
                    if !references.contains(&edge) {
                        references.push(edge);
                    }
                }
            }
            Self::StepBody(s) => references.push((s.import, R::Support)),
            Self::SplitBody(s) => references.push(s.plane.dependency()),
            Self::Combine(c) => references.extend(c.tools.iter().map(|id| (*id, R::ToolBody))),
        }
        references.extend(
            self.previous_feature()
                .map(|previous| (previous, R::Predecessor)),
        );
        if let Self::Revolve(Revolve {
            axis: RevolveAxis::Datum(id),
            ..
        })
        | Self::Helix(Helix {
            axis: RevolveAxis::Datum(id),
            ..
        }) = self
        {
            references.push((*id, R::Plane));
        }
        references
            .into_iter()
            .map(|(dependency, role)| crate::Dependency {
                dependent: object,
                dependency,
                role,
            })
            .collect()
    }

    /// The discriminator to store.
    pub fn type_name(&self) -> &str {
        match self {
            Self::Parameter(_) => ObjectKind::Parameter.as_str(),
            Self::DatumAxis(_) => ObjectKind::DatumAxis.as_str(),
            Self::DatumPoint(_) => ObjectKind::DatumPoint.as_str(),
            Self::DatumPlane(_) => ObjectKind::DatumPlane.as_str(),
            Self::Sketch(_) => ObjectKind::Sketch.as_str(),
            Self::Body(_) => ObjectKind::Body.as_str(),
            Self::Extrude(_) => ObjectKind::Extrude.as_str(),
            Self::Revolve(_) => ObjectKind::Revolve.as_str(),
            Self::Loft(_) => ObjectKind::Loft.as_str(),
            Self::Sweep(_) => ObjectKind::Sweep.as_str(),
            Self::Pipe(_) => ObjectKind::Pipe.as_str(),
            Self::Helix(_) => ObjectKind::Helix.as_str(),
            Self::Fillet(_) => ObjectKind::Fillet.as_str(),
            Self::Chamfer(_) => ObjectKind::Chamfer.as_str(),
            Self::Hole(_) => ObjectKind::Hole.as_str(),
            Self::Rib(_) => ObjectKind::Rib.as_str(),
            Self::Boss(_) => ObjectKind::Boss.as_str(),
            Self::MoveFaces(_) => ObjectKind::MoveFaces.as_str(),
            Self::Thread(_) => ObjectKind::Thread.as_str(),
            Self::Lip(_) => ObjectKind::Lip.as_str(),
            Self::Hook(_) => ObjectKind::Hook.as_str(),
            Self::Fingers(_) => ObjectKind::Fingers.as_str(),
            Self::Grid(_) => ObjectKind::Grid.as_str(),
            Self::Groove(_) => ObjectKind::Groove.as_str(),
            Self::Catch(_) => ObjectKind::Catch.as_str(),
            Self::Sockets(_) => ObjectKind::Sockets.as_str(),
            Self::DeleteFaces(_) => ObjectKind::DeleteFaces.as_str(),
            Self::Draft(_) => ObjectKind::Draft.as_str(),
            Self::Pattern(_) => ObjectKind::Pattern.as_str(),
            Self::Shell(_) => ObjectKind::Shell.as_str(),
            Self::Combine(_) => ObjectKind::Combine.as_str(),
            Self::MoveBody(_) => ObjectKind::MoveBody.as_str(),
            Self::StepBody(_) => ObjectKind::StepBody.as_str(),
            Self::CopyBody(_) => ObjectKind::CopyBody.as_str(),
            Self::SplitBody(_) => ObjectKind::SplitBody.as_str(),
            Self::KeepSolids(_) => ObjectKind::KeepSolids.as_str(),
            Self::ImportedStep(_) => ObjectKind::ImportedStep.as_str(),
        }
    }

    pub fn kind(&self) -> Option<ObjectKind> {
        ObjectKind::parse(self.type_name())
    }

    /// How a refusal names an object with this payload: kind, name and UUID.
    pub(crate) fn label(&self, name: Option<&str>, id: ObjectId) -> String {
        format!(
            "{} '{}' ({id})",
            self.kind().expect("decoded object kind").label(),
            name.unwrap_or("Unnamed"),
        )
    }

    /// Encodes the current payload for storage.
    pub fn to_storage_bytes(&self) -> Result<Vec<u8>> {
        self.validate()?;
        self.encode()
    }

    pub(crate) fn encode(&self) -> Result<Vec<u8>> {
        self.encode_suppressed(false)
    }

    pub(crate) fn encode_suppressed(&self, suppressed: bool) -> Result<Vec<u8>> {
        let name = self.type_name();
        let mut envelope = match self {
            Self::Parameter(v) => Envelope::encode(name, v)?,
            Self::DatumAxis(v) => Envelope::encode(name, v)?,
            Self::DatumPoint(v) => Envelope::encode(name, v)?,
            Self::DatumPlane(v) => Envelope::encode(name, v)?,
            Self::Sketch(v) => Envelope::encode(name, v)?,
            Self::Body(v) => Envelope::encode(name, v)?,
            Self::Extrude(v) => Envelope::encode(name, v)?,
            Self::Revolve(v) => Envelope::encode(name, v)?,
            Self::Loft(v) => Envelope::encode(name, v)?,
            Self::Sweep(v) => Envelope::encode(name, v)?,
            Self::Pipe(v) => Envelope::encode(name, v)?,
            Self::Helix(v) => Envelope::encode(name, v)?,
            Self::Fillet(v) => Envelope::encode(name, v)?,
            Self::Chamfer(v) => Envelope::encode(name, v)?,
            Self::Hole(v) => Envelope::encode(name, v)?,
            Self::Rib(v) => Envelope::encode(name, v)?,
            Self::Boss(v) => Envelope::encode(name, v)?,
            Self::MoveFaces(v) => Envelope::encode(name, v)?,
            Self::Thread(v) => Envelope::encode(name, v)?,
            Self::Lip(v) => Envelope::encode(name, v)?,
            Self::Hook(v) => Envelope::encode(name, v)?,
            Self::Fingers(v) => Envelope::encode(name, v)?,
            Self::Grid(v) => Envelope::encode(name, v)?,
            Self::Groove(v) => Envelope::encode(name, v)?,
            Self::Catch(v) => Envelope::encode(name, v)?,
            Self::Sockets(v) => Envelope::encode(name, v)?,
            Self::DeleteFaces(v) => Envelope::encode(name, v)?,
            Self::Draft(v) => Envelope::encode(name, v)?,
            Self::Pattern(v) => Envelope::encode(name, v)?,
            Self::Shell(v) => Envelope::encode(name, v)?,
            Self::Combine(v) => Envelope::encode(name, v)?,
            Self::MoveBody(v) => Envelope::encode(name, v)?,
            Self::StepBody(v) => Envelope::encode(name, v)?,
            Self::CopyBody(v) => Envelope::encode(name, v)?,
            Self::SplitBody(v) => Envelope::encode(name, v)?,
            Self::KeepSolids(v) => Envelope::encode(name, v)?,
            Self::ImportedStep(v) => Envelope::encode(name, v)?,
        };
        envelope.suppressed = suppressed.then_some(true);
        envelope.to_bytes()
    }

    /// Decodes a supported object; an unknown type or invalid payload is an error.
    pub fn from_storage_bytes(bytes: &[u8]) -> Result<Self> {
        let payload = Self::read_record(bytes)?;
        payload.validate_values()?;
        Ok(payload)
    }

    pub(crate) fn read_record(bytes: &[u8]) -> Result<Self> {
        let envelope = Envelope::from_bytes(bytes)?;
        Self::read_envelope(&envelope)
    }

    pub(crate) fn read_envelope(envelope: &Envelope) -> Result<Self> {
        let kind = ObjectKind::parse(&envelope.type_name).ok_or_else(|| {
            CadError::input(format!("unknown object type {}", envelope.type_name))
        })?;
        if envelope.suppressed.is_some() && !kind.is_feature() {
            return Err(CadError::input(format!(
                "a {} cannot carry a suppression flag",
                kind.label()
            )));
        }
        let payload = match kind {
            ObjectKind::Parameter => Self::Parameter(envelope.decode()?),
            ObjectKind::DatumAxis => Self::DatumAxis(envelope.decode()?),
            ObjectKind::DatumPoint => Self::DatumPoint(envelope.decode()?),
            ObjectKind::DatumPlane => Self::DatumPlane(envelope.decode()?),
            ObjectKind::Sketch => Self::Sketch(envelope.decode()?),
            ObjectKind::Body => Self::Body(envelope.decode()?),
            ObjectKind::Extrude => Self::Extrude(envelope.decode()?),
            ObjectKind::Revolve => Self::Revolve(envelope.decode()?),
            ObjectKind::Loft => Self::Loft(envelope.decode()?),
            ObjectKind::Sweep => Self::Sweep(envelope.decode()?),
            ObjectKind::Pipe => Self::Pipe(envelope.decode()?),
            ObjectKind::Helix => Self::Helix(envelope.decode()?),
            ObjectKind::Fillet => Self::Fillet(envelope.decode()?),
            ObjectKind::Chamfer => Self::Chamfer(envelope.decode()?),
            ObjectKind::Hole => Self::Hole(envelope.decode()?),
            ObjectKind::Rib => Self::Rib(envelope.decode()?),
            ObjectKind::Boss => Self::Boss(envelope.decode()?),
            ObjectKind::MoveFaces => Self::MoveFaces(envelope.decode()?),
            ObjectKind::Thread => Self::Thread(envelope.decode()?),
            ObjectKind::Lip => Self::Lip(envelope.decode()?),
            ObjectKind::Hook => Self::Hook(envelope.decode()?),
            ObjectKind::Fingers => Self::Fingers(envelope.decode()?),
            ObjectKind::Grid => Self::Grid(envelope.decode()?),
            ObjectKind::Groove => Self::Groove(envelope.decode()?),
            ObjectKind::Catch => Self::Catch(envelope.decode()?),
            ObjectKind::Sockets => Self::Sockets(envelope.decode()?),
            ObjectKind::DeleteFaces => Self::DeleteFaces(envelope.decode()?),
            ObjectKind::Draft => Self::Draft(envelope.decode()?),
            ObjectKind::Pattern => Self::Pattern(envelope.decode()?),
            ObjectKind::Shell => Self::Shell(envelope.decode()?),
            ObjectKind::Combine => Self::Combine(envelope.decode()?),
            ObjectKind::MoveBody => Self::MoveBody(envelope.decode()?),
            ObjectKind::StepBody => Self::StepBody(envelope.decode()?),
            ObjectKind::CopyBody => Self::CopyBody(envelope.decode()?),
            ObjectKind::SplitBody => Self::SplitBody(envelope.decode()?),
            ObjectKind::KeepSolids => Self::KeepSolids(envelope.decode()?),
            ObjectKind::ImportedStep => Self::ImportedStep(envelope.decode()?),
        };
        payload.validate_structure()?;
        Ok(payload)
    }

    /// Enforces numeric and local semantic invariants at the persistence
    /// boundary. `serde` can construct public structs without using their
    /// constructors, so constructors alone cannot keep non-finite values out
    /// of a document.
    pub(crate) fn validate(&self) -> Result<()> {
        self.validate_structure()?;
        self.validate_values()
    }

    pub(crate) fn validate_values(&self) -> Result<()> {
        match self {
            Self::Parameter(p) => p.expression.validate(),
            Self::DatumPlane(
                DatumPlane::Tangent { angle, .. } | DatumPlane::Angle { angle, .. },
            ) => angle.validate(),
            Self::DatumPlane(DatumPlane::Offset { distance_mm, .. }) => distance_mm.validate(),
            Self::DatumPlane(DatumPlane::Face { offset_mm, .. }) => offset_mm.validate(),
            Self::Sketch(s) => {
                for curve in &s.curves {
                    if let SketchGeometry::Text { text, .. } = &curve.geometry {
                        text.validate()?;
                    }
                }
                s.constraints
                    .iter()
                    .try_for_each(|c| c.rule.validate_values())
            }
            Self::Extrude(e) => match &e.end_condition {
                EndCondition::Blind { distance } | EndCondition::Symmetric { distance } => {
                    validate_positive(distance.value(), "extrude distance")
                }
                EndCondition::UpToFace { offset_mm, .. } => offset_mm.validate(),
                EndCondition::ThroughAll
                | EndCondition::UpToNext
                | EndCondition::UpToVertex { .. } => Ok(()),
            },
            Self::Revolve(r) => match &r.extent {
                RevolveExtent::Partial { angle } | RevolveExtent::ByAngle { angle }
                    if !r.extent.is_full_turn() =>
                {
                    RevolveAngle::new(angle.value()).map(|_| ())
                }
                RevolveExtent::Partial { .. }
                | RevolveExtent::ByAngle { .. }
                | RevolveExtent::FullTurn => Ok(()),
            },
            Self::Fillet(f) => {
                validate_amount(
                    f.radius_mm.value(),
                    "a fillet radius",
                    Spelling::Millimeters,
                )?;
                if let Some(variable) = &f.variable {
                    validate_amount(
                        variable.end_radius_mm.value(),
                        "a fillet end radius",
                        Spelling::Millimeters,
                    )?;
                }
                Ok(())
            }
            Self::Chamfer(c) => validate_amount(
                c.distance_mm.value(),
                "a chamfer distance",
                Spelling::Millimeters,
            ),
            Self::MoveFaces(m) => {
                let distance = m.distance_mm.value();
                if !distance.is_finite() || distance == 0. {
                    return Err(CadError::input(
                        "Move faces needs a finite, nonzero distance",
                    ));
                }
                Ok(())
            }
            Self::Lip(l) => l.dimensions.validate(),
            Self::Hook(l) => l.dimensions.validate(),
            Self::Fingers(l) => l.dimensions.validate(),
            Self::Grid(l) => l.dimensions.validate(l.through),
            Self::Groove(_) => Ok(()),
            Self::Catch(_) => Ok(()),
            Self::Sockets(_) => Ok(()),
            Self::Thread(t) => t.spec.validate(),
            Self::DeleteFaces(_) => Ok(()),
            Self::Draft(d) => {
                let a = d.angle.value();
                if !a.is_finite() || a <= 0. || a >= std::f64::consts::FRAC_PI_2 {
                    return Err(CadError::invalid(
                        Refusal::new("draft angle must be greater than 0 and less than ")
                            .number(90., Spelling::Degrees),
                    ));
                }
                Ok(())
            }
            Self::Pipe(_) => {
                let mut result = Ok(());
                crate::expression_edit::read_expressions(self, |_, e| {
                    if result.is_ok() {
                        result = e.validate()
                    }
                });
                result
            }
            Self::Sweep(_) => Ok(()),
            Self::Loft(_) => Ok(()),
            Self::Helix(h) => {
                validate_amount(h.pitch.value(), "pitch", Spelling::Millimeters)?;
                let turns = normalize_f64(h.turns.value())?;
                if turns <= 0. {
                    return Err(CadError::input(format!(
                        "turns must be positive, found {turns}"
                    )));
                };
                let limit = ferritecad_kernel::HelixRequest::MAX_TURNS;
                if h.turns.value() > limit {
                    return Err(CadError::input(format!("turns must not exceed {limit}")));
                }
                Ok(())
            }
            Self::Hole(hole) => hole.dimensions(),
            Self::Rib(rib) => rib.dimensions(),
            Self::Boss(boss) => boss.dimensions(),
            Self::DatumPoint(_) | Self::DatumAxis(_) => Ok(()),
            Self::MoveBody(crate::MoveBody {
                motion: crate::Motion::Scale { factors, .. },
                ..
            })
            | Self::CopyBody(crate::CopyBody {
                motion: crate::Motion::Scale { factors, .. },
                ..
            }) if factors.iter().any(|x| x.value() <= 0.) => {
                Err(CadError::input("Scale factors must be positive."))
            }
            Self::Pattern(p) => p.dimensions(),
            Self::Shell(shell) => validate_amount(
                shell.thickness_mm.value(),
                "a wall thickness",
                Spelling::Millimeters,
            ),
            Self::DatumPlane(
                DatumPlane::Fixed { .. }
                | DatumPlane::Normal { .. }
                | DatumPlane::Midplane { .. }
                | DatumPlane::Points { .. },
            )
            | Self::Body(_)
            | Self::Combine(_)
            | Self::MoveBody(_)
            | Self::StepBody(_)
            | Self::CopyBody(_)
            | Self::SplitBody(_)
            | Self::KeepSolids(_)
            | Self::ImportedStep(_) => Ok(()),
        }
    }

    fn validate_structure(&self) -> Result<()> {
        match self {
            Self::Parameter(_) => Ok(()),
            Self::DatumPlane(plane) => match plane {
                DatumPlane::Fixed { placement } => {
                    for row in placement.rows() {
                        for value in row {
                            normalize_f64(*value)?;
                        }
                    }
                    Ok(())
                }
                DatumPlane::Tangent { .. }
                | DatumPlane::Angle { .. }
                | DatumPlane::Points { .. }
                | DatumPlane::Midplane { .. }
                | DatumPlane::Normal { .. } => plane.validate_inputs(),
                DatumPlane::Offset { .. } => Ok(()),
                DatumPlane::Face { face, .. } => {
                    crate::entity_reference::validate_kind(face, crate::EntityKind::Face)
                }
            },
            Self::Sketch(sketch) => sketch.validate(),
            Self::Body(_) => Ok(()),
            Self::Extrude(extrude) => {
                match &extrude.end_condition {
                    EndCondition::Blind { .. } | EndCondition::Symmetric { .. } => {}
                    EndCondition::ThroughAll
                        if matches!(
                            extrude.operation,
                            SolidOperation::NewBody | SolidOperation::Add
                        ) =>
                    {
                        return Err(CadError::input(
                            "a new body or additive boss has nothing to go ThroughAll; \
                             ThroughAll requires Cut or Intersect",
                        ));
                    }
                    EndCondition::UpToNext if extrude.operation == SolidOperation::NewBody => {
                        return Err(CadError::input("a new body has no target for up to next"));
                    }
                    EndCondition::ThroughAll | EndCondition::UpToNext => {}
                    EndCondition::UpToFace { face, .. } => {
                        crate::entity_reference::validate_kind(face, crate::EntityKind::Face)?;
                    }
                    EndCondition::UpToVertex { vertex, .. } => {
                        crate::entity_reference::validate_kind(vertex, crate::EntityKind::Vertex)?;
                        if vertex.meaning.selection != crate::Selection::One {
                            return Err(CadError::input(format!(
                                "vertex reference {} requires selection one",
                                vertex.id
                            )));
                        }
                    }
                }
                match (extrude.operation, extrude.previous.is_some()) {
                    (SolidOperation::NewBody, false) => Ok(()),
                    (SolidOperation::NewBody, true) => Err(CadError::input(
                        "a new-body extrude consumes no earlier result",
                    )),
                    (_, false) => Err(CadError::input(
                        "an additive, cut, or intersect extrude must name the result it modifies",
                    )),
                    (_, true) => Ok(()),
                }
            }

            // The layout records any axis, extent and operation a later build
            // may write; this build stores and rebuilds only the §27A class,
            // and refuses to write anything else under its name.
            Self::Revolve(revolve) => match (revolve.operation, revolve.previous) {
                (SolidOperation::NewBody, None) => Ok(()),
                (SolidOperation::NewBody, Some(_)) => Err(CadError::input(
                    "a new-body revolve consumes no earlier result",
                )),
                (_, None) => Err(CadError::input(
                    "an additive, cut, or intersect revolve must name the result it modifies",
                )),
                (_, Some(_)) => Ok(()),
            },
            Self::Loft(loft) => {
                if !(2..=100).contains(&loft.profiles.len()) {
                    return Err(CadError::input("expected 2 to 100 profile sketches"));
                }
                let mut seen = BTreeSet::new();
                for id in &loft.profiles {
                    if !seen.insert(id) {
                        return Err(CadError::input(format!("repeated profile sketch {id}")));
                    }
                }
                validate_sweep_history(loft.operation, loft.previous)
            }
            Self::Pipe(p) => {
                p.validate_path()?;
                validate_sweep_history(p.operation, p.previous)
            }
            Self::Sweep(s) => {
                if s.profile == s.path {
                    return Err(CadError::input(
                        "Sweep needs 2 different sketches, choose a separate path",
                    ));
                }
                validate_sweep_history(s.operation, s.previous)
            }
            Self::Helix(h) => validate_sweep_history(h.operation, h.previous),
            Self::Fillet(f) => {
                if let Some(variable) = &f.variable {
                    variable.validate(&f.edges)?;
                }
                crate::entity_reference::validate_edges(&f.edges)
            }
            Self::Chamfer(c) => crate::entity_reference::validate_edges(&c.edges),
            Self::Lip(l) => validate_rim(&l.faces),
            Self::Hook(l) => validate_mount(&l.faces),
            Self::Fingers(l) => validate_joint_face(&l.faces),
            Self::Grid(l) => validate_grid_face(&l.faces),
            Self::Groove(g) => validate_rim(&g.faces),
            Self::Catch(g) => validate_mount(&g.faces),
            Self::Sockets(g) => validate_joint_face(&g.faces),
            Self::Thread(t) => {
                if t.faces.len() != 1 {
                    return Err(CadError::input("Select one cylindrical face for Thread"));
                }
                crate::entity_reference::validate_direct_faces(&t.faces, "Thread")
            }
            Self::DeleteFaces(d) => {
                crate::entity_reference::validate_direct_faces(&d.faces, "Delete faces")
            }
            Self::MoveFaces(d) => {
                crate::entity_reference::validate_direct_faces(&d.faces, "Move faces")
            }
            Self::Draft(d) => crate::entity_reference::validate_draft_faces(&d.faces),
            Self::Hole(_) => Ok(()),
            Self::Rib(_) => Ok(()),
            Self::Boss(_) => Ok(()),
            Self::DatumPoint(_) | Self::DatumAxis(_) => {
                crate::datum::validate_inputs(self.construction_inputs(), self.display_kind())
            }
            Self::Pattern(p) => p.structure(),
            Self::Shell(shell) => crate::entity_reference::validate_faces(&shell.faces),
            Self::StepBody(part) => part.validate(),
            Self::ImportedStep(imported) => imported.validate(),
            Self::Combine(c) => c.validate(),
            Self::MoveBody(crate::MoveBody { motion, .. })
            | Self::CopyBody(crate::CopyBody { motion, .. }) => {
                crate::datum::validate_inputs(motion.inputs(), self.display_kind())
            }
            Self::SplitBody(s) => {
                crate::datum::validate_inputs(vec![(s.plane, crate::EntityKind::Face)], "Split")
            }
            Self::KeepSolids(keep) => keep.selection.validate(),
        }
    }

    /// The feature this one consumes, for a feature that modifies a result.
    ///
    /// One answer for every feature kind that has one, so the history checks
    /// (`feature.forked-history`, `body.shared-history`) and the readers that
    /// walk a Body's history cannot forget a kind.
    pub fn previous_feature(&self) -> Option<ObjectId> {
        match self {
            Self::Extrude(extrude) => extrude.previous,
            Self::Revolve(revolve) => revolve.previous,
            Self::Loft(loft) => loft.previous,
            Self::Sweep(sweep) => sweep.previous,
            Self::Pipe(pipe) => pipe.previous,
            Self::Helix(helix) => helix.previous,
            Self::Fillet(fillet) => Some(fillet.previous),
            Self::Chamfer(chamfer) => Some(chamfer.previous),
            Self::MoveFaces(d) => Some(d.previous),
            Self::Thread(d) => Some(d.previous),
            Self::Lip(d) => Some(d.previous),
            Self::Hook(d) => Some(d.previous),
            Self::Fingers(d) => Some(d.previous),
            Self::Grid(d) => Some(d.previous),
            Self::Groove(d) => Some(d.previous),
            Self::Catch(d) => Some(d.previous),
            Self::Sockets(d) => Some(d.previous),
            Self::DeleteFaces(d) => Some(d.previous),
            Self::Draft(d) => Some(d.previous),
            Self::Hole(hole) => Some(hole.previous),
            Self::Rib(rib) => Some(rib.previous),
            Self::Boss(boss) => Some(boss.previous),
            Self::Pattern(p) => Some(p.previous),
            Self::Shell(shell) => Some(shell.previous),
            Self::Combine(c) => Some(c.previous),
            Self::MoveBody(m) => Some(m.previous),
            Self::StepBody(_) => None,
            Self::CopyBody(_) => None,
            Self::SplitBody(s) => Some(s.previous),
            Self::KeepSolids(keep) => Some(keep.previous),
            Self::Parameter(_)
            | Self::DatumAxis(_)
            | Self::DatumPoint(_)
            | Self::DatumPlane(_)
            | Self::Sketch(_)
            | Self::Body(_)
            | Self::ImportedStep(_) => None,
        }
    }
}

fn validate_sweep_history(operation: SolidOperation, previous: Option<ObjectId>) -> Result<()> {
    match (operation, previous) {
        (SolidOperation::NewBody, None) => Ok(()),
        (SolidOperation::NewBody, Some(_)) => {
            Err(CadError::input("NewBody consumes no earlier result"))
        }
        (_, None) => Err(CadError::input("Add, Cut and Intersect need a predecessor")),
        (_, Some(_)) => Ok(()),
    }
}

fn validate_positive(value: f64, what: &str) -> Result<()> {
    validate_amount(value, what, Spelling::ImplicitMillimeters)
}

fn validate_amount(value: f64, what: &str, unit: Spelling) -> Result<()> {
    let value = normalize_f64(value)?;
    if value <= 0.0 {
        return Err(CadError::invalid(
            Refusal::new(format!("{what} must be positive, found ")).number(value, unit),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferritecad_types::Tolerance;

    #[test]
    fn projection_snapshots_cannot_be_read_as_ordinary_geometry() {
        #[derive(Serialize, Deserialize)]
        struct Original {
            id: StableEntityId,
            construction: bool,
            geometry: SketchGeometry,
        }
        let mut curve = SketchCurve {
            id: StableEntityId::new(),
            construction: true,
            geometry: SketchGeometry::Point {
                at: Point2::new(3., 4.).expect("position"),
            },
            projection: None,
        };
        let original = Original {
            id: curve.id,
            construction: true,
            geometry: curve.geometry.clone(),
        };
        let encode = |value: &SketchCurve| {
            let mut bytes = Vec::new();
            ciborium::into_writer(value, &mut bytes).expect("curve");
            bytes
        };
        let mut bytes = Vec::new();
        ciborium::into_writer(&original, &mut bytes).expect("original");
        assert_eq!(encode(&curve), bytes);
        let decoded: SketchCurve = ciborium::from_reader(bytes.as_slice()).expect("old curve");
        assert_eq!(decoded, curve);
        let result = ObjectId::new();
        curve.projection = Some(Box::new(Projection {
            result,
            entity: crate::EntityReference::new(crate::ReferenceMeaning {
                producer: result,
                kind: crate::EntityKind::Vertex,
                digest: ContentHash::of_bytes(b"vertex"),
                selection: crate::Selection::One,
            }),
        }));
        let linked = encode(&curve);
        assert!(ciborium::from_reader::<Original, _>(linked.as_slice()).is_err());
        let decoded: SketchCurve = ciborium::from_reader(linked.as_slice()).expect("link");
        assert_eq!(decoded, curve);
    }

    #[test]
    fn a_partial_angle_validates_its_value_and_keys_geometry() {
        for bad in [
            0.0,
            -0.0,
            -90.0,
            0.009_999,
            359.990_001,
            360.0,
            400.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert!(RevolveAngle::new(f64::to_radians(bad)).is_err(), "{bad}");
        }
        for good in [0.01, 1.0, 90.0, 137.5, 100.0 / 3.0, 359.99] {
            assert_eq!(
                RevolveAngle::new(f64::to_radians(good))
                    .expect("sector")
                    .radians(),
                f64::to_radians(good)
            );
        }
        assert!(RevolveAngle::new(RevolveAngle::MIN_RADIANS.next_down()).is_err());
        assert!(RevolveAngle::new(RevolveAngle::MAX_RADIANS.next_up()).is_err());
        let mut revolve = Revolve {
            regions: Vec::new(),
            profile: ObjectId::new(),
            axis: RevolveAxis::SketchY,
            extent: RevolveExtent::FullTurn,
            operation: SolidOperation::NewBody,
            previous: None,
        };
        let tolerance = Tolerance::default();
        let full = revolve.cache_key(tolerance);
        revolve.extent = RevolveExtent::Partial {
            angle: crate::Expression::constant(f64::to_radians(90.0)).expect("sector"),
        };
        let quarter = revolve.cache_key(tolerance);
        assert_ne!(full, quarter);
        let payload = ObjectPayload::Revolve(revolve.clone());
        let bytes = payload.to_storage_bytes().expect("encode");
        assert_eq!(
            ObjectPayload::from_storage_bytes(&bytes).expect("decode"),
            payload
        );
        revolve.extent = RevolveExtent::Partial {
            angle: crate::Expression::constant(f64::to_radians(90.000_000_001)).expect("sector"),
        };
        assert_ne!(quarter, revolve.cache_key(tolerance));
        revolve.axis = RevolveAxis::Line(StableEntityId::new());
        assert_ne!(quarter, revolve.cache_key(tolerance));
    }

    #[test]
    fn only_a_radius_rule_holds_the_radius_of_its_own_circle() {
        use SketchConstraintRule as Rule;

        let circle = StableEntityId::new();
        let a = SketchPointRef::new(circle, SketchPointSelector::Center);
        let b = SketchPointRef::new(StableEntityId::new(), SketchPointSelector::At);
        let c = SketchPointRef::new(StableEntityId::new(), SketchPointSelector::At);
        let first = SketchSegmentRef::new(a, b);
        let second = SketchSegmentRef::new(a, c);
        let value = || Expression::constant(1.).expect("finite dimension");
        let radius = Rule::Radius {
            curve: circle,
            radius: value(),
        };
        assert!(radius.holds_radius_of(circle));
        assert!(!radius.holds_radius_of(StableEntityId::new()));

        for rule in [
            Rule::Coincident { a, b },
            Rule::Fixed {
                point: a,
                x: value(),
                y: value(),
            },
            Rule::Distance {
                a,
                b,
                distance: value(),
            },
            Rule::Horizontal { a, b },
            Rule::Vertical { a, b },
            Rule::EqualLength {
                a: first,
                b: second,
            },
            Rule::Perpendicular {
                a: first,
                b: second,
            },
            Rule::Parallel {
                a: first,
                b: second,
            },
            Rule::DirectedAngle {
                a: first,
                b: second,
                angle: value(),
            },
            Rule::Symmetric { a, b, axis: second },
            Rule::Midpoint {
                point: a,
                segment: second,
            },
            Rule::Tangent(SketchTangency::Curves {
                curve_a: circle,
                curve_b: b.curve,
            }),
            Rule::Collinear {
                a: first,
                b: second,
            },
        ] {
            assert!(!rule.holds_radius_of(circle), "{rule:?}");
        }
    }

    #[test]
    fn dimensional_constraints_round_trip_expressions_in_internal_units() {
        let point = SketchPointRef::new(StableEntityId::new(), SketchPointSelector::Start);
        let other = SketchPointRef::new(point.curve, SketchPointSelector::End);
        let segment = SketchSegmentRef::new(point, other);
        let constant = |value| Expression::constant(value).expect("finite dimension");
        for rule in [
            SketchConstraintRule::Fixed {
                point,
                x: constant(-12.5),
                y: constant(3.25),
            },
            SketchConstraintRule::Distance {
                a: point,
                b: other,
                distance: constant(20.0),
            },
            SketchConstraintRule::Radius {
                curve: point.curve,
                radius: constant(4.5),
            },
            SketchConstraintRule::DirectedAngle {
                a: segment,
                b: segment,
                angle: constant(std::f64::consts::FRAC_PI_2),
            },
        ] {
            rule.validate_values().expect("valid rule");
            let mut bytes = Vec::new();
            ciborium::into_writer(&rule, &mut bytes).expect("write rule");
            let read: SketchConstraintRule =
                ciborium::from_reader(bytes.as_slice()).expect("read rule");
            assert_eq!(read, rule);
            let values = match &read {
                SketchConstraintRule::Fixed { x, y, .. } => vec![x, y],
                SketchConstraintRule::Distance { distance, .. } => vec![distance],
                SketchConstraintRule::Radius { radius, .. } => vec![radius],
                SketchConstraintRule::DirectedAngle { angle, .. } => vec![angle],
                _ => unreachable!("dimensional rules only"),
            };
            for expression in values {
                assert_eq!(expression.source, expression.value().to_string());
            }
        }
    }

    #[test]
    fn constant_fillet_preserves_the_three_field_payload_and_key() -> Result<()> {
        #[derive(Serialize)]
        struct Original {
            previous: ObjectId,
            edges: Vec<crate::EntityReference>,
            radius_mm: Expression,
        }
        let previous = ObjectId::new();
        let edge = crate::EntityReference::new(crate::ReferenceMeaning {
            producer: previous,
            kind: crate::EntityKind::Edge,
            digest: ContentHash::of_bytes(b"edge"),
            selection: crate::Selection::One,
        });
        let old = Original {
            previous,
            edges: vec![edge],
            radius_mm: Expression::constant(2.)?,
        };
        let bytes = Envelope::encode("feature.fillet", &old)?.to_bytes()?;
        let payload = ObjectPayload::from_storage_bytes(&bytes)?;
        assert_eq!(payload.to_storage_bytes()?, bytes);
        let ObjectPayload::Fillet(mut f) = payload else {
            unreachable!("feature.fillet")
        };
        assert_eq!(f.variable, None);
        let tolerance = ferritecad_types::Tolerance::default();
        let mut key = CanonicalHasher::new("feature.fillet");
        key.algorithm_version(1);
        tolerance.feed(&mut key);
        key.field("previous").bytes(&previous.to_bytes());
        key.field("edges");
        edge.meaning.feed(&mut key);
        key.field("radius_mm");
        old.radius_mm.feed(&mut key);
        assert_eq!(f.cache_key(tolerance), key.finish());

        let start = crate::EntityReference::new(crate::ReferenceMeaning {
            producer: previous,
            kind: crate::EntityKind::Vertex,
            digest: ContentHash::of_bytes(b"vertex"),
            selection: crate::Selection::One,
        });
        f.variable = Some(VariableFillet {
            start,
            end_radius_mm: Expression::new("1 mm + 2 mm", 3.)?,
        });
        let variable_key = f.cache_key(tolerance);
        let v = f.variable.as_mut().expect("endpoint");
        v.start = crate::EntityReference::new(start.meaning);
        v.end_radius_mm = Expression::constant(3.)?;
        assert_eq!(f.cache_key(tolerance), variable_key);
        Ok(())
    }

    #[test]
    fn persistence_rejects_nonfinite_expression_values_in_every_dimension() {
        let point = SketchPointRef::new(StableEntityId::new(), SketchPointSelector::Start);
        let other = SketchPointRef::new(point.curve, SketchPointSelector::End);
        let segment = SketchSegmentRef::new(point, other);
        let edge = crate::EntityReference::new(crate::ReferenceMeaning {
            producer: ObjectId::new(),
            kind: crate::EntityKind::Edge,
            digest: ContentHash::of_bytes(b"test edge"),
            selection: crate::Selection::One,
        });
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let invalid = Expression {
                source: "1".into(),
                value,
            };
            for rule in [
                SketchConstraintRule::Fixed {
                    point,
                    x: invalid.clone(),
                    y: Expression::constant(0.0).expect("zero"),
                },
                SketchConstraintRule::Fixed {
                    point,
                    x: Expression::constant(0.0).expect("zero"),
                    y: invalid.clone(),
                },
                SketchConstraintRule::Distance {
                    a: point,
                    b: other,
                    distance: invalid.clone(),
                },
                SketchConstraintRule::Radius {
                    curve: point.curve,
                    radius: invalid.clone(),
                },
                SketchConstraintRule::DirectedAngle {
                    a: segment,
                    b: segment,
                    angle: invalid.clone(),
                },
            ] {
                assert!(rule.validate_values().is_err());
            }
            for payload in [
                ObjectPayload::Fillet(Fillet {
                    variable: None,
                    previous: edge.meaning.producer,
                    edges: vec![edge],
                    radius_mm: invalid.clone(),
                }),
                ObjectPayload::Chamfer(Chamfer {
                    previous: edge.meaning.producer,
                    edges: vec![edge],
                    distance_mm: invalid.clone(),
                }),
                ObjectPayload::Revolve(Revolve {
                    regions: Vec::new(),
                    profile: ObjectId::new(),
                    axis: RevolveAxis::SketchY,
                    extent: RevolveExtent::Partial { angle: invalid },
                    operation: SolidOperation::NewBody,
                    previous: None,
                }),
            ] {
                assert!(payload.to_storage_bytes().is_err());
            }
        }
    }

    fn sample_extrude() -> Extrude {
        Extrude {
            regions: Vec::new(),
            profile: ObjectId::new(),
            end_condition: EndCondition::Blind {
                distance: Expression::constant(10.0).expect("finite"),
            },
            reversed: false,
            operation: SolidOperation::NewBody,
            previous: None,
        }
    }

    #[test]
    fn every_known_payload_round_trips() {
        let payloads = vec![
            ObjectPayload::Parameter(Parameter {
                name: "width".to_owned(),
                dimension: Dimension::Length,
                expression: Expression::new("2 * 25 mm", 50.0).expect("finite"),
            }),
            ObjectPayload::DatumPlane(DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            }),
            ObjectPayload::Sketch(Sketch {
                plane: ObjectId::new(),
                curves: vec![SketchCurve {
                    projection: None,
                    id: StableEntityId::new(),
                    construction: false,
                    geometry: SketchGeometry::Line {
                        start: Point2::ORIGIN,
                        end: Point2::new(10.0, 0.0).expect("finite"),
                    },
                }],
                constraints: Vec::new(),
            }),
            ObjectPayload::Body(Body {
                material: None,
                tip_feature: None,
                rollback: None,
            }),
            ObjectPayload::Extrude(sample_extrude()),
        ];

        for payload in payloads {
            let bytes = payload.to_storage_bytes().expect("encodes");
            let read = ObjectPayload::from_storage_bytes(&bytes).expect("decodes");
            assert_eq!(read, payload, "{} did not round trip", payload.type_name());
        }
    }

    #[test]
    fn cache_key_tracks_every_input() {
        let tolerance = Tolerance::default();
        let base = sample_extrude();
        let key = base.cache_key(tolerance);

        let mut deeper = base.clone();
        deeper.end_condition = EndCondition::Blind {
            distance: Expression::constant(11.0).expect("finite"),
        };
        assert_ne!(deeper.cache_key(tolerance), key, "distance must matter");

        let mut flipped = base.clone();
        flipped.reversed = true;
        assert_ne!(flipped.cache_key(tolerance), key, "direction must matter");

        let mut cut = base.clone();
        cut.operation = SolidOperation::Cut;
        assert_ne!(cut.cache_key(tolerance), key, "operation must matter");

        let coarse = Tolerance::new(1e-3, 1e-6).expect("positive");
        assert_ne!(base.cache_key(coarse), key, "tolerance must matter");
    }

    #[test]
    fn the_same_inputs_produce_the_same_cache_key() {
        let tolerance = Tolerance::default();
        let extrude = sample_extrude();
        assert_eq!(extrude.cache_key(tolerance), extrude.cache_key(tolerance));
    }

    #[test]
    fn symmetric_and_blind_at_the_same_distance_differ() {
        let tolerance = Tolerance::default();
        let mut blind = sample_extrude();
        blind.end_condition = EndCondition::Blind {
            distance: Expression::constant(10.0).expect("finite"),
        };
        let mut symmetric = blind.clone();
        symmetric.end_condition = EndCondition::Symmetric {
            distance: Expression::constant(10.0).expect("finite"),
        };

        assert_ne!(blind.cache_key(tolerance), symmetric.cache_key(tolerance));
    }
}
