// SPDX-License-Identifier: MIT
use crate::candidate::Candidate;

use crate::formula::Formula;

use ferritecad_types::{CadError, Dimension, ObjectId, Result, StableEntityId};
use serde::{Deserialize, Serialize};

use crate::{
    Document, EndCondition, Expression, ObjectPayload, RevolveExtent, SketchConstraintRule,
};

/// A stored expression, addressed independently of geometry or evaluation policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ExpressionSlot {
    ExtrudeDistance,
    ExtrudeEndOffset,
    DatumOffset,
    /// Signed rotation about a datum's reference line in radians.
    DatumAngle,
    FilletRadius,
    /// Radius at the other end of a variable fillet.
    FilletEndRadius,
    ChamferDistance,
    RibThickness,
    RibDraft,
    BossDiameter,
    BossBore,
    BossDraft,
    BossFillet,
    BossHeight,
    HoleDiameter,
    HoleDepth,
    HoleTipAngle,
    HoleHeadDiameter,
    HoleHeadDepth,
    HoleHeadAngle,
    PipeDiameter,
    PipeThickness,
    BendRadius,
    PointRadius {
        point: StableEntityId,
    },
    PointX {
        point: StableEntityId,
    },
    PointY {
        point: StableEntityId,
    },
    PointZ {
        point: StableEntityId,
    },
    /// Axial travel in one turn.
    HelixPitch,
    /// Scalar turn count, possibly fractional.
    HelixTurns,
    PatternCount,
    PatternOffset,
    ScaleX,
    ScaleY,
    ScaleZ,
    DatumX,
    DatumY,
    DatumZ,
    PatternSpacing,
    PatternRowCount,
    PatternRowSpacing,
    PatternAngle,
    /// Taper in radians.
    DraftAngle,
    /// Translation along X, in millimetres.
    MoveX,
    /// Translation along Y, in millimetres.
    MoveY,
    /// Translation along Z, in millimetres.
    MoveZ,
    /// Signed rotation, in radians.
    MoveAngle,
    /// Offset of the selected faces along their outward normals.
    MoveFacesDistance,
    SnapX,
    SnapY,
    SnapDirection,
    SnapLength,
    SnapThickness,
    SnapWidth,
    SnapReach,
    SnapEntry,
    SnapRelease,
    SnapClearance,
    SnapCount,
    SnapPitch,
    GridSize,
    GridWall,
    GridMargin,
    GridDepth,
    JointCount,
    JointWidth,
    JointClearance,
    JointRadius,
    LipHeight,
    LipThickness,
    LipClearance,
    LipDraft,
    LipFillet,
    ShellThickness,
    RevolveAngle,
    TextHeight {
        curve: StableEntityId,
    },
    TextAngle {
        curve: StableEntityId,
    },
    SketchCount {
        constraint: StableEntityId,
    },
    SketchRows {
        constraint: StableEntityId,
    },
    SketchStepX {
        constraint: StableEntityId,
    },
    SketchStepY {
        constraint: StableEntityId,
    },
    SketchStepAngle {
        constraint: StableEntityId,
    },
    BoltDiameter {
        constraint: StableEntityId,
    },
    Distance {
        constraint: StableEntityId,
    },
    Radius {
        constraint: StableEntityId,
    },
    DirectedAngle {
        constraint: StableEntityId,
    },
    FixedX {
        constraint: StableEntityId,
    },
    FixedY {
        constraint: StableEntityId,
    },
}

impl ExpressionSlot {
    pub fn dimension(self) -> Dimension {
        match self {
            Self::ScaleX
            | Self::ScaleY
            | Self::ScaleZ
            | Self::PatternRowCount
            | Self::PatternCount
            | Self::SnapCount
            | Self::JointCount
            | Self::HelixTurns => Dimension::Scalar,
            Self::RibDraft
            | Self::BossDraft
            | Self::SnapDirection
            | Self::SnapEntry
            | Self::SnapRelease
            | Self::LipDraft
            | Self::HoleTipAngle
            | Self::HoleHeadAngle
            | Self::MoveAngle
            | Self::DraftAngle
            | Self::DatumAngle
            | Self::PatternAngle
            | Self::RevolveAngle
            | Self::TextAngle { .. }
            | Self::SketchStepAngle { .. }
            | Self::DirectedAngle { .. } => Dimension::Angle,
            Self::SketchCount { .. } | Self::SketchRows { .. } => Dimension::Scalar,
            _ => Dimension::Length,
        }
    }
}

impl std::fmt::Display for ExpressionSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (kind, constraint) = match self {
            Self::DatumOffset => ("datum_offset", None),
            Self::DatumAngle => ("datum_angle", None),
            Self::ExtrudeEndOffset => ("extrude_end_offset", None),
            Self::ExtrudeDistance => ("extrude_distance", None),
            Self::FilletRadius => ("fillet_radius", None),
            Self::FilletEndRadius => ("fillet_end_radius", None),
            Self::ChamferDistance => ("chamfer_distance", None),
            Self::RibThickness => ("rib_thickness", None),
            Self::RibDraft => ("rib_draft", None),
            Self::BossDiameter => ("boss_diameter", None),
            Self::BossBore => ("boss_bore", None),
            Self::BossDraft => ("boss_draft", None),
            Self::BossFillet => ("boss_fillet", None),
            Self::BossHeight => ("boss_height", None),
            Self::HoleDiameter => ("hole_diameter", None),
            Self::HoleDepth => ("hole_depth", None),
            Self::HoleTipAngle => ("hole_tip_angle", None),
            Self::HoleHeadDiameter => ("hole_head_diameter", None),
            Self::HoleHeadDepth => ("hole_head_depth", None),
            Self::HoleHeadAngle => ("hole_head_angle", None),
            Self::PipeDiameter => ("pipe_diameter", None),
            Self::PipeThickness => ("pipe_thickness", None),
            Self::BendRadius => ("bend_radius", None),
            Self::PointRadius { point } => ("point_radius", Some(point)),
            Self::PointX { point } => ("point_x", Some(point)),
            Self::PointY { point } => ("point_y", Some(point)),
            Self::PointZ { point } => ("point_z", Some(point)),
            Self::HelixPitch => ("helix_pitch", None),
            Self::HelixTurns => ("helix_turns", None),
            Self::PatternCount => ("pattern_count", None),
            Self::PatternRowCount => ("pattern_row_count", None),
            Self::PatternRowSpacing => ("pattern_row_spacing", None),
            Self::PatternOffset => ("pattern_offset", None),
            Self::ScaleX => ("scale_x", None),
            Self::ScaleY => ("scale_y", None),
            Self::ScaleZ => ("scale_z", None),
            Self::DatumX => ("datum_x", None),
            Self::DatumY => ("datum_y", None),
            Self::DatumZ => ("datum_z", None),
            Self::PatternSpacing => ("pattern_spacing", None),
            Self::PatternAngle => ("pattern_angle", None),
            Self::MoveX => ("move_x", None),
            Self::MoveY => ("move_y", None),
            Self::MoveZ => ("move_z", None),
            Self::MoveAngle => ("move_angle", None),
            Self::DraftAngle => ("draft_angle", None),
            Self::MoveFacesDistance => ("move_faces_distance", None),
            Self::SnapX => ("snap_x", None),
            Self::SnapY => ("snap_y", None),
            Self::SnapDirection => ("snap_direction", None),
            Self::SnapLength => ("snap_length", None),
            Self::SnapThickness => ("snap_thickness", None),
            Self::SnapWidth => ("snap_width", None),
            Self::SnapReach => ("snap_reach", None),
            Self::SnapEntry => ("snap_entry", None),
            Self::SnapRelease => ("snap_release", None),
            Self::SnapClearance => ("snap_clearance", None),
            Self::SnapCount => ("snap_count", None),
            Self::SnapPitch => ("snap_pitch", None),
            Self::GridSize => ("grid_size", None),
            Self::GridWall => ("grid_wall", None),
            Self::GridMargin => ("grid_margin", None),
            Self::GridDepth => ("grid_depth", None),
            Self::JointCount => ("joint_count", None),
            Self::JointWidth => ("joint_width", None),
            Self::JointClearance => ("joint_clearance", None),
            Self::JointRadius => ("joint_radius", None),
            Self::LipHeight => ("lip_height", None),
            Self::LipThickness => ("lip_thickness", None),
            Self::LipClearance => ("lip_clearance", None),
            Self::LipDraft => ("lip_draft", None),
            Self::LipFillet => ("lip_fillet", None),
            Self::ShellThickness => ("shell_thickness", None),
            Self::RevolveAngle => ("revolve_angle", None),
            Self::TextHeight { curve } => ("text_height", Some(curve)),
            Self::TextAngle { curve } => ("text_angle", Some(curve)),
            Self::SketchCount { constraint } => ("sketch_count", Some(constraint)),
            Self::SketchRows { constraint } => ("sketch_rows", Some(constraint)),
            Self::SketchStepX { constraint } => ("sketch_step_x", Some(constraint)),
            Self::SketchStepY { constraint } => ("sketch_step_y", Some(constraint)),
            Self::SketchStepAngle { constraint } => ("sketch_step_angle", Some(constraint)),
            Self::BoltDiameter { constraint } => ("bolt_diameter", Some(constraint)),
            Self::Distance { constraint } => ("distance", Some(constraint)),
            Self::Radius { constraint } => ("radius", Some(constraint)),
            Self::DirectedAngle { constraint } => ("directed_angle", Some(constraint)),
            Self::FixedX { constraint } => ("fixed_x", Some(constraint)),
            Self::FixedY { constraint } => ("fixed_y", Some(constraint)),
        };
        f.write_str(kind)?;
        if let Some(id) = constraint {
            write!(f, " ({id})")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum EditChange {
    Assembly(Box<crate::AssemblyEdit>),
    SetSizes(Box<crate::SizeTable>),
    /// Forget the table, retaining the inputs already materialised by its active row.
    RemoveSizes {
        object: ObjectId,
    },
    SetDrawing(Box<crate::DrawingSheet>),
    SetRib {
        object: ObjectId,
        side: crate::RibSide,
    },
    SetBoss {
        object: ObjectId,
        extent: crate::BossExtent,
        reversed: bool,
    },
    /// Insert an embedded STEP reading, claiming its bytes in this transaction.
    AddStep {
        /// Identity of this import, independent of the shared source.
        object: ObjectId,
        /// Label in the model tree.
        name: Option<String>,
        /// A complete reading prepared outside the transaction.
        reading: Box<crate::StoredStepImport>,
    },
    /// Replace one source and all of its existing Body root correspondences.
    ReplaceStep {
        /// Imported object.
        object: ObjectId,
        /// Preflight result for this version.
        replacement: Box<crate::StepReplacement>,
    },

    /// Assign a uniform material or clear the assignment.
    SetMaterial {
        object: ObjectId,
        material: Option<crate::Material>,
    },
    /// Change the cutting reference and retained material together.
    SetSplit {
        object: ObjectId,
        plane: crate::DatumReference,
        side: crate::SplitSide,
    },
    /// Replace the whole motion, including any reference changes.
    SetMotion {
        object: ObjectId,
        motion: crate::Motion,
    },
    /// Read another Body or branch from a particular feature.
    SetCopySource {
        object: ObjectId,
        source: crate::CopySource,
    },
    AddParameter {
        object: ObjectId,
        name: String,
        dimension: Dimension,
        expression: String,
    },
    SetParameter {
        object: ObjectId,
        expression: String,
    },
    /// Rename a stored object without changing its identity.
    RenameObject {
        object: ObjectId,
        name: String,
    },
    RenameParameter {
        object: ObjectId,
        name: String,
    },
    RemoveObject {
        object: ObjectId,
    },
    /// Set the shown history position of a Body; absence shows its tip.
    SetRollback {
        /// Body whose displayed result and insertion position change.
        object: ObjectId,
        /// Earlier feature in that Body, or no rollback marker.
        feature: Option<ObjectId>,
    },
    SetSuppressed {
        object: ObjectId,
        suppressed: bool,
    },
    SetExpressionText {
        object: ObjectId,
        slot: ExpressionSlot,
        source: String,
    },
    SetCombineTools {
        object: ObjectId,
        tools: Vec<ObjectId>,
    },
    SetKeepTools {
        object: ObjectId,
        keep_tools: bool,
    },
    SetKeepSelection {
        object: ObjectId,
        selection: crate::KeepSelection,
    },
    AddDatumPoint {
        object: ObjectId,
        name: Option<String>,
        point: crate::DatumPoint,
    },
    SetDatumPoint {
        object: ObjectId,
        point: crate::DatumPoint,
    },
    AddDatumAxis {
        object: ObjectId,
        name: Option<String>,
        axis: crate::DatumAxis,
    },
    SetDatumAxis {
        object: ObjectId,
        axis: crate::DatumAxis,
    },
    AddDatumPlane {
        object: ObjectId,
        name: Option<String>,
        plane: crate::DatumPlane,
    },
    /// Replace the definition and its supports without replacing the plane.
    SetDatumPlane {
        object: ObjectId,
        plane: crate::DatumPlane,
    },
    SetDatumFace {
        object: ObjectId,
        face: crate::EntityReference,
    },
    AddBody {
        object: ObjectId,
        name: Option<String>,
        feature_object: ObjectId,
        feature_name: Option<String>,
        feature: FeatureAddition,
    },
    SetRegions {
        object: ObjectId,
        regions: Vec<StableEntityId>,
    },
    /// Replace every section, retaining the supplied order.
    SetLoftProfiles {
        object: ObjectId,
        profiles: Vec<ObjectId>,
    },
    /// Switch between linear spans and smooth interpolation.
    SetLoftRuled {
        object: ObjectId,
        ruled: bool,
    },
    SetPipe {
        object: ObjectId,
        section: crate::PipeSection,
        path: crate::SpacePath,
    },
    /// Replace the Sweep profile sketch.
    SetSweepProfile {
        object: ObjectId,
        profile: ObjectId,
    },
    /// Replace the Sweep path sketch.
    SetSweepPath {
        object: ObjectId,
        path: ObjectId,
    },
    /// Replace the axis without replacing the profile.
    SetHelixAxis {
        object: ObjectId,
        axis: crate::RevolveAxis,
    },
    /// Change the sense of rotation relative to travel.
    SetHelixHandedness {
        object: ObjectId,
        left_handed: bool,
    },
    SetOperation {
        object: ObjectId,
        operation: crate::SolidOperation,
    },
    SetReversed {
        object: ObjectId,
        reversed: bool,
    },
    SetRevolveAxis {
        object: ObjectId,
        axis: crate::RevolveAxis,
    },
    SetRevolveExtent {
        object: ObjectId,
        extent: RevolveExtent,
    },
    AddSketch {
        object: ObjectId,
        name: Option<String>,
        sketch: crate::Sketch,
    },
    AddFeature {
        object: ObjectId,
        body: ObjectId,
        name: Option<String>,
        feature: FeatureAddition,
    },
    /// Replace the start and end radius together, or restore a constant fillet.
    SetFilletVariable {
        object: ObjectId,
        variable: Option<crate::VariableFillet>,
    },
    SetEdges {
        object: ObjectId,
        edges: Vec<crate::EntityReference>,
    },
    /// Change the end condition or tip and retain shared expression slots.
    SetHoleExtent {
        object: ObjectId,
        extent: crate::HoleExtent,
    },
    SetSnapStyle {
        object: ObjectId,
        style: crate::SnapStyle,
    },
    SetGridOptions {
        object: ObjectId,
        cell: crate::CellShape,
        through: bool,
    },
    /// Change the thread specification on the same cylindrical face.
    SetThread {
        object: ObjectId,
        spec: crate::ThreadSpec,
    },
    /// Replace the metric size and its dependent dimensions together.
    SetHoleScrew {
        object: ObjectId,
        screw: Option<crate::Screw>,
        recess: crate::Recess,
    },
    /// Change the entrance style, retaining an existing recess diameter.
    SetHoleHead {
        object: ObjectId,
        head: crate::HoleHead,
    },
    /// Choose the drilling direction relative to the sketch normal.
    SetHoleDirection {
        object: ObjectId,
        reversed: bool,
    },
    SetPatternSource {
        object: ObjectId,
        source: crate::PatternSource,
    },
    SetPatternSecond {
        object: ObjectId,
        second: Option<Box<crate::PatternRows>>,
    },
    SetPatternGeometry {
        object: ObjectId,
        geometry: crate::PatternGeometry,
    },
    /// Replace the neutral datum of a Draft.
    SetDraftPlane {
        object: ObjectId,
        plane: ObjectId,
    },
    /// Reverse or restore the pull direction of a Draft.
    SetDraftDirection {
        object: ObjectId,
        reversed: bool,
    },
    /// Grow a Shell wall on the other side or restore its original side.
    SetShellDirection {
        object: ObjectId,
        direction: crate::ShellDirection,
    },
    SetFaces {
        object: ObjectId,
        faces: Vec<crate::EntityReference>,
    },
    SetEndCondition {
        object: ObjectId,
        end_condition: EndCondition,
    },
    SetExpression {
        object: ObjectId,
        slot: ExpressionSlot,
        expression: Expression,
    },
    /// Rebind an existing projection without replacing its curve ID or rules.
    ReplaceProjection {
        sketch: ObjectId,
        curve: StableEntityId,
        source: crate::Projection,
        geometry: crate::SketchGeometry,
    },
    /// Keep the last available coordinates as ordinary sketch geometry.
    DetachProjection {
        sketch: ObjectId,
        curve: StableEntityId,
    },
    /// Append a caller-identified curve to the drawing.
    AddCurve {
        /// Sketch receiving the curve.
        sketch: ObjectId,
        /// Saved geometry and identity to append.
        curve: crate::SketchCurve,
    },
    /// Remove the portion between the intersections enclosing this sketch-space pick.
    TrimCurve {
        sketch: ObjectId,
        curve: StableEntityId,
        point: crate::Point2,
    },
    /// Continue one end to the nearest target in the drawing.
    ExtendCurve {
        sketch: ObjectId,
        curve: StableEntityId,
        end: crate::SketchPointSelector,
    },
    /// Shorten two meeting ends and insert a tangent arc.
    FilletCorner {
        sketch: ObjectId,
        a: crate::SketchPointRef,
        b: crate::SketchPointRef,
        radius: f64,
        /// Share a new length across corners of one transaction.
        parameter: Option<String>,
    },
    /// Distances from the vertex to each new end, measured as chords.
    ChamferCorner {
        sketch: ObjectId,
        a: crate::SketchPointRef,
        b: crate::SketchPointRef,
        distance: f64,
        second: Option<f64>,
    },
    /// Reflect the selection about a straight sketch line.
    MirrorCurves {
        sketch: ObjectId,
        curves: Vec<StableEntityId>,
        axis: StableEntityId,
    },
    /// Copy one connected chain at a positive distance in millimetres.
    OffsetCurves {
        sketch: ObjectId,
        curves: Vec<StableEntityId>,
        distance: f64,
        side: crate::OffsetSide,
        /// If present, create this length parameter for the copied chain.
        keep_distance: Option<String>,
    },
    /// Remove exactly one curve; final sketch validation protects its constraints.
    RemoveCurve {
        /// Sketch containing the curve.
        sketch: ObjectId,
        /// Identity to remove.
        curve: StableEntityId,
    },
    /// Set whether a curve guides the drawing instead of bounding a profile.
    SetConstruction {
        /// Sketch containing the curve.
        sketch: ObjectId,
        /// Identity whose flag changes.
        curve: StableEntityId,
        /// New construction flag.
        construction: bool,
    },
    SetCurveGeometry {
        sketch: ObjectId,
        curve: StableEntityId,
        geometry: crate::SketchGeometry,
    },
    AddConstraint {
        sketch: ObjectId,
        constraint: crate::SketchConstraint,
    },
    /// Change mode at the currently solved value, preserving identity.
    SetReference {
        sketch: ObjectId,
        constraint: StableEntityId,
        reference: bool,
    },
    RemoveConstraint {
        sketch: ObjectId,
        constraint: StableEntityId,
    },
}

/// A feature's stated inputs; the candidate Body supplies its predecessor.
#[derive(Debug, Clone, PartialEq)]
pub enum FeatureAddition {
    /// Cut the preceding result at a plane.
    SplitBody {
        plane: crate::DatumReference,
        side: crate::SplitSide,
    },
    /// Move the preceding result.
    MoveBody {
        motion: crate::Motion,
    },
    /// Take a single placed occurrence out of an imported scene.
    StepBody {
        /// Imported scene object.
        import: ObjectId,
        /// Saved instance in that scene.
        occurrence: ferritecad_types::OccurrenceId,
    },
    /// Begin a Body with a linked copy.
    CopyBody {
        source: crate::CopySource,
        motion: crate::Motion,
    },
    Combine {
        tools: Vec<ObjectId>,
        operation: crate::SolidOperation,
        keep_tools: bool,
    },
    KeepSolids {
        selection: crate::KeepSelection,
    },
    Extrude {
        profile: ObjectId,
        regions: Vec<StableEntityId>,
        end_condition: EndCondition,
        reversed: bool,
        operation: crate::SolidOperation,
    },
    Pipe {
        section: crate::PipeSection,
        path: crate::SpacePath,
        operation: crate::SolidOperation,
    },
    /// Transport a section along another sketch.
    Sweep {
        profile: ObjectId,
        path: ObjectId,
        reversed: bool,
        operation: crate::SolidOperation,
    },
    /// Build a constant-pitch helical sweep.
    Helix {
        profile: ObjectId,
        axis: crate::RevolveAxis,
        pitch: Expression,
        turns: Expression,
        left_handed: bool,
        reversed: bool,
        operation: crate::SolidOperation,
    },
    /// Build a solid through the ordered sections.
    Loft {
        profiles: Vec<ObjectId>,
        ruled: bool,
        operation: crate::SolidOperation,
    },
    Revolve {
        profile: ObjectId,
        regions: Vec<StableEntityId>,
        axis: crate::RevolveAxis,
        extent: RevolveExtent,
        operation: crate::SolidOperation,
    },
    Fillet {
        /// Additional endpoint data for a variable radius.
        variable: Option<crate::VariableFillet>,
        edges: Vec<crate::EntityReference>,
        radius_mm: Expression,
    },
    Chamfer {
        edges: Vec<crate::EntityReference>,
        distance_mm: Expression,
    },
    Rib {
        sketch: ObjectId,
        thickness: Expression,
        draft: Expression,
        side: crate::RibSide,
    },
    Boss {
        sketch: ObjectId,
        diameter: Expression,
        bore: Expression,
        draft: Expression,
        fillet: Expression,
        extent: crate::BossExtent,
        reversed: bool,
    },
    ScrewHole {
        sketch: ObjectId,
        reversed: bool,
        extent: crate::HoleExtent,
        screw: crate::Screw,
        recess: crate::Recess,
    },
    /// Cut one common profile at all main points of the selected sketch.
    Hole {
        sketch: ObjectId,
        reversed: bool,
        diameter: Expression,
        extent: crate::HoleExtent,
        head: crate::HoleHead,
    },
    Pattern {
        source: crate::PatternSource,
        transform: crate::PatternTransform,
    },
    Hook {
        faces: Vec<crate::EntityReference>,
        style: crate::SnapStyle,
        dimensions: Box<crate::SnapDimensions>,
    },
    Catch {
        faces: Vec<crate::EntityReference>,
        hook: ObjectId,
    },
    Grid {
        faces: Vec<crate::EntityReference>,
        cell: crate::CellShape,
        through: bool,
        dimensions: Box<crate::GridDimensions>,
    },
    Fingers {
        faces: Vec<crate::EntityReference>,
        dimensions: Box<crate::JointDimensions>,
    },
    Sockets {
        faces: Vec<crate::EntityReference>,
        fingers: ObjectId,
    },
    Lip {
        faces: Vec<crate::EntityReference>,
        dimensions: Box<crate::LipDimensions>,
    },
    Groove {
        faces: Vec<crate::EntityReference>,
        lip: ObjectId,
    },
    Thread {
        faces: Vec<crate::EntityReference>,
        spec: crate::ThreadSpec,
    },
    /// Extend the neighbours of all selected faces.
    DeleteFaces {
        faces: Vec<crate::EntityReference>,
    },
    /// Offset each selected face along its own outward normal.
    MoveFaces {
        faces: Vec<crate::EntityReference>,
        distance_mm: Expression,
    },
    /// Draft all selected faces at one angle.
    Draft {
        faces: Vec<crate::EntityReference>,
        plane: ObjectId,
        reversed: bool,
        angle: Expression,
    },
    Shell {
        direction: crate::ShellDirection,
        faces: Vec<crate::EntityReference>,
        thickness_mm: Expression,
    },
}

impl FeatureAddition {
    pub fn payload(&self, previous: Option<ObjectId>) -> Result<ObjectPayload> {
        Ok(match self {
            Self::SplitBody { plane, side } => ObjectPayload::SplitBody(crate::SplitBody {
                previous: previous
                    .ok_or_else(|| CadError::input("Split needs a preceding result"))?,
                plane: *plane,
                side: *side,
            }),
            Self::MoveBody { motion } => ObjectPayload::MoveBody(crate::MoveBody {
                previous: previous
                    .ok_or_else(|| CadError::input("Move needs a preceding result"))?,
                motion: motion.clone(),
            }),
            Self::StepBody { import, occurrence } => {
                if previous.is_some() {
                    return Err(CadError::input("a STEP part needs an empty Body"));
                }
                ObjectPayload::StepBody(crate::StepBody {
                    import: *import,
                    occurrence: *occurrence,
                    retained: Default::default(),
                })
            }
            Self::CopyBody { source, motion } => {
                if previous.is_some() {
                    return Err(CadError::input("Copy needs an empty Body"));
                }
                ObjectPayload::CopyBody(crate::CopyBody {
                    source: *source,
                    motion: motion.clone(),
                })
            }
            Self::Combine {
                tools,
                operation,
                keep_tools,
            } => ObjectPayload::Combine(crate::Combine {
                previous: previous.ok_or_else(|| {
                    CadError::input("Combine needs a target Body with a previous feature")
                })?,
                tools: tools.clone(),
                operation: *operation,
                keep_tools: *keep_tools,
            }),
            Self::KeepSolids { selection } => ObjectPayload::KeepSolids(crate::KeepSolids {
                previous: previous
                    .ok_or_else(|| CadError::input("KeepSolids needs a predecessor"))?,
                selection: selection.clone(),
            }),
            Self::Extrude {
                profile,
                regions,
                end_condition,
                reversed,
                operation,
            } => ObjectPayload::Extrude(crate::Extrude {
                profile: *profile,
                regions: regions.clone(),
                end_condition: end_condition.clone(),
                reversed: *reversed,
                operation: *operation,
                previous,
            }),
            Self::Pipe {
                section,
                path,
                operation,
            } => ObjectPayload::Pipe(crate::Pipe {
                section: section.clone(),
                path: path.clone(),
                operation: *operation,
                previous,
            }),
            Self::Sweep {
                profile,
                path,
                reversed,
                operation,
            } => ObjectPayload::Sweep(crate::Sweep {
                profile: *profile,
                path: *path,
                reversed: *reversed,
                operation: *operation,
                previous,
            }),
            Self::Helix {
                profile,
                axis,
                pitch,
                turns,
                left_handed,
                reversed,
                operation,
            } => ObjectPayload::Helix(crate::Helix {
                profile: *profile,
                axis: *axis,
                pitch: pitch.clone(),
                turns: turns.clone(),
                left_handed: *left_handed,
                reversed: *reversed,
                operation: *operation,
                previous,
            }),
            Self::Loft {
                profiles,
                ruled,
                operation,
            } => ObjectPayload::Loft(crate::Loft {
                profiles: profiles.clone(),
                ruled: *ruled,
                operation: *operation,
                previous,
            }),
            Self::Revolve {
                profile,
                regions,
                axis,
                extent,
                operation,
            } => ObjectPayload::Revolve(crate::Revolve {
                profile: *profile,
                regions: regions.clone(),
                axis: *axis,
                extent: extent.clone(),
                operation: *operation,
                previous,
            }),
            Self::Fillet {
                edges,
                radius_mm,
                variable,
            } => ObjectPayload::Fillet(crate::Fillet {
                variable: variable.clone(),
                previous: previous
                    .ok_or_else(|| CadError::input("edge feature needs a predecessor"))?,
                edges: edges.clone(),
                radius_mm: radius_mm.clone(),
            }),
            Self::Chamfer { edges, distance_mm } => ObjectPayload::Chamfer(crate::Chamfer {
                previous: previous
                    .ok_or_else(|| CadError::input("edge feature needs a predecessor"))?,
                edges: edges.clone(),
                distance_mm: distance_mm.clone(),
            }),
            Self::Rib {
                sketch,
                thickness,
                draft,
                side,
            } => ObjectPayload::Rib(crate::Rib {
                previous: previous.ok_or_else(|| CadError::input("Rib needs a predecessor"))?,
                sketch: *sketch,
                thickness: thickness.clone(),
                draft: draft.clone(),
                side: *side,
            }),
            Self::Boss {
                sketch,
                diameter,
                bore,
                draft,
                fillet,
                extent,
                reversed,
            } => ObjectPayload::Boss(crate::Boss {
                previous: previous.ok_or_else(|| CadError::input("Boss needs a predecessor"))?,
                sketch: *sketch,
                diameter: diameter.clone(),
                bore: bore.clone(),
                draft: draft.clone(),
                fillet: fillet.clone(),
                extent: extent.clone(),
                reversed: *reversed,
            }),
            Self::ScrewHole {
                sketch,
                reversed,
                extent,
                screw,
                recess,
            } => {
                let (diameter, head) = screw.dimensions(*recess)?;
                ObjectPayload::Hole(crate::Hole {
                    previous: previous
                        .ok_or_else(|| CadError::input("Hole needs a predecessor"))?,
                    sketch: *sketch,
                    reversed: *reversed,
                    extent: extent.clone(),
                    diameter,
                    head,
                    screw: Some(*screw),
                })
            }
            Self::Hole {
                sketch,
                reversed,
                diameter,
                extent,
                head,
            } => ObjectPayload::Hole(crate::Hole {
                screw: None,
                previous: previous.ok_or_else(|| CadError::input("Hole needs a predecessor"))?,
                sketch: *sketch,
                reversed: *reversed,
                diameter: diameter.clone(),
                extent: extent.clone(),
                head: head.clone(),
            }),
            Self::Pattern { source, transform } => ObjectPayload::Pattern(crate::Pattern {
                previous: previous.ok_or_else(|| CadError::input("Pattern needs a predecessor"))?,
                source: source.clone(),
                transform: transform.clone(),
            }),
            Self::Hook {
                faces,
                dimensions,
                style,
            } => ObjectPayload::Hook(Box::new(crate::Hook {
                previous: previous.ok_or_else(|| CadError::input("Hook needs a mounting face."))?,
                faces: faces.clone(),
                style: *style,
                dimensions: *dimensions.clone(),
            })),
            Self::Catch { faces, hook } => ObjectPayload::Catch(crate::Catch {
                previous: previous.ok_or_else(|| CadError::input("Catch needs a wall."))?,
                faces: faces.clone(),
                hook: *hook,
            }),
            Self::Grid {
                faces,
                cell,
                through,
                dimensions,
            } => ObjectPayload::Grid(Box::new(crate::Grid {
                previous: previous.ok_or_else(|| CadError::input("Grid needs a solid."))?,
                faces: faces.clone(),
                cell: *cell,
                through: *through,
                dimensions: *dimensions.clone(),
            })),
            Self::Fingers { faces, dimensions } => {
                ObjectPayload::Fingers(Box::new(crate::Fingers {
                    previous: previous
                        .ok_or_else(|| CadError::input("Choose a plate end for the fingers."))?,
                    faces: faces.clone(),
                    dimensions: *dimensions.clone(),
                }))
            }
            Self::Sockets { faces, fingers } => ObjectPayload::Sockets(crate::Sockets {
                previous: previous
                    .ok_or_else(|| CadError::input("Choose the opposite plate end."))?,
                faces: faces.clone(),
                fingers: *fingers,
            }),
            Self::Lip { faces, dimensions } => ObjectPayload::Lip(crate::Lip {
                previous: previous.ok_or_else(|| CadError::input("Lip needs a wall"))?,
                faces: faces.clone(),
                dimensions: *dimensions.clone(),
            }),
            Self::Groove { faces, lip } => ObjectPayload::Groove(crate::Groove {
                previous: previous.ok_or_else(|| CadError::input("Groove needs a lid"))?,
                faces: faces.clone(),
                lip: *lip,
            }),
            Self::Thread { faces, spec } => ObjectPayload::Thread(crate::Thread {
                previous: previous.ok_or_else(|| CadError::input("Thread needs a predecessor"))?,
                faces: faces.clone(),
                spec: *spec,
            }),
            Self::DeleteFaces { faces } => ObjectPayload::DeleteFaces(crate::DeleteFaces {
                previous: previous
                    .ok_or_else(|| CadError::input("Delete faces needs a predecessor"))?,
                faces: faces.clone(),
            }),
            Self::MoveFaces { faces, distance_mm } => ObjectPayload::MoveFaces(crate::MoveFaces {
                previous: previous
                    .ok_or_else(|| CadError::input("Move faces needs a predecessor"))?,
                faces: faces.clone(),
                distance_mm: distance_mm.clone(),
            }),
            Self::Draft {
                faces,
                plane,
                reversed,
                angle,
            } => ObjectPayload::Draft(crate::Draft {
                previous: previous.ok_or_else(|| CadError::input("Draft needs a predecessor"))?,
                faces: faces.clone(),
                plane: *plane,
                reversed: *reversed,
                angle: angle.clone(),
            }),
            Self::Shell {
                direction,
                faces,
                thickness_mm,
            } => ObjectPayload::Shell(crate::Shell {
                direction: *direction,
                previous: previous.ok_or_else(|| CadError::input("Shell needs a predecessor"))?,
                faces: faces.clone(),
                thickness_mm: thickness_mm.clone(),
            }),
        })
    }
}

impl EditChange {
    pub fn expression(&self) -> Option<&Expression> {
        match self {
            Self::SetExpression { expression, .. } => Some(expression),
            Self::Assembly(_)
            | Self::SetSizes(_)
            | Self::RemoveSizes { .. }
            | Self::SetDrawing(_)
            | Self::AddParameter { .. }
            | Self::SetParameter { .. }
            | Self::RenameObject { .. }
            | Self::RenameParameter { .. }
            | Self::RemoveObject { .. }
            | Self::SetSuppressed { .. }
            | Self::SetRollback { .. }
            | Self::SetExpressionText { .. }
            | Self::SetSplit { .. }
            | Self::SetMaterial { .. }
            | Self::SetMotion { .. }
            | Self::SetCopySource { .. }
            | Self::SetCombineTools { .. }
            | Self::SetKeepTools { .. }
            | Self::SetKeepSelection { .. }
            | Self::AddDatumPoint { .. }
            | Self::AddDatumAxis { .. }
            | Self::AddDatumPlane { .. }
            | Self::SetDatumPoint { .. }
            | Self::SetDatumAxis { .. }
            | Self::SetDatumPlane { .. }
            | Self::SetDatumFace { .. }
            | Self::AddStep { .. }
            | Self::ReplaceStep { .. }
            | Self::AddBody { .. }
            | Self::SetRegions { .. }
            | Self::SetLoftProfiles { .. }
            | Self::SetLoftRuled { .. }
            | Self::SetHelixHandedness { .. }
            | Self::SetSweepProfile { .. }
            | Self::SetPipe { .. }
            | Self::SetSweepPath { .. }
            | Self::SetHelixAxis { .. }
            | Self::SetOperation { .. }
            | Self::SetReversed { .. }
            | Self::SetRevolveAxis { .. }
            | Self::SetRevolveExtent { .. }
            | Self::AddSketch { .. }
            | Self::AddFeature { .. }
            | Self::SetEdges { .. }
            | Self::SetFilletVariable { .. }
            | Self::SetHoleExtent { .. }
            | Self::SetThread { .. }
            | Self::SetSnapStyle { .. }
            | Self::SetGridOptions { .. }
            | Self::SetHoleScrew { .. }
            | Self::SetHoleHead { .. }
            | Self::SetRib { .. }
            | Self::SetBoss { .. }
            | Self::SetHoleDirection { .. }
            | Self::SetDraftDirection { .. }
            | Self::SetDraftPlane { .. }
            | Self::SetPatternSource { .. }
            | Self::SetPatternSecond { .. }
            | Self::SetPatternGeometry { .. }
            | Self::SetShellDirection { .. }
            | Self::SetFaces { .. }
            | Self::SetEndCondition { .. }
            | Self::ReplaceProjection { .. }
            | Self::DetachProjection { .. }
            | Self::AddCurve { .. }
            | Self::TrimCurve { .. }
            | Self::ExtendCurve { .. }
            | Self::FilletCorner { .. }
            | Self::ChamferCorner { .. }
            | Self::MirrorCurves { .. }
            | Self::OffsetCurves { .. }
            | Self::RemoveCurve { .. }
            | Self::SetConstruction { .. }
            | Self::SetCurveGeometry { .. }
            | Self::AddConstraint { .. }
            | Self::SetReference { .. }
            | Self::RemoveConstraint { .. } => None,
        }
    }
    pub fn constant(object: ObjectId, slot: ExpressionSlot, value: f64) -> Result<Self> {
        Ok(Self::SetExpression {
            object,
            slot,
            expression: Expression::constant(value)?,
        })
    }

    pub fn object(&self) -> ObjectId {
        match self {
            Self::Assembly(edit) => edit.target_id(),
            Self::SetSizes(table) => table.id,
            Self::RemoveSizes { object } => *object,
            Self::SetDrawing(sheet) => sheet.id,
            Self::AddParameter { object, .. }
            | Self::SetParameter { object, .. }
            | Self::RenameObject { object, .. }
            | Self::RenameParameter { object, .. }
            | Self::RemoveObject { object }
            | Self::SetSuppressed { object, .. }
            | Self::SetRollback { object, .. }
            | Self::SetExpressionText { object, .. }
            | Self::SetSplit { object, .. }
            | Self::SetMaterial { object, .. }
            | Self::SetMotion { object, .. }
            | Self::SetCopySource { object, .. }
            | Self::SetCombineTools { object, .. }
            | Self::SetKeepTools { object, .. }
            | Self::SetKeepSelection { object, .. }
            | Self::AddDatumPoint { object, .. }
            | Self::AddDatumAxis { object, .. }
            | Self::AddDatumPlane { object, .. }
            | Self::SetDatumPoint { object, .. }
            | Self::SetDatumAxis { object, .. }
            | Self::SetDatumPlane { object, .. }
            | Self::SetDatumFace { object, .. }
            | Self::AddStep { object, .. }
            | Self::ReplaceStep { object, .. }
            | Self::AddBody { object, .. }
            | Self::SetEdges { object, .. }
            | Self::SetFilletVariable { object, .. }
            | Self::SetHoleExtent { object, .. }
            | Self::SetThread { object, .. }
            | Self::SetSnapStyle { object, .. }
            | Self::SetGridOptions { object, .. }
            | Self::SetHoleScrew { object, .. }
            | Self::SetHoleHead { object, .. }
            | Self::SetRib { object, .. }
            | Self::SetBoss { object, .. }
            | Self::SetHoleDirection { object, .. }
            | Self::SetDraftDirection { object, .. }
            | Self::SetDraftPlane { object, .. }
            | Self::SetPatternSource { object, .. }
            | Self::SetPatternSecond { object, .. }
            | Self::SetPatternGeometry { object, .. }
            | Self::SetShellDirection { object, .. }
            | Self::SetFaces { object, .. }
            | Self::SetRegions { object, .. }
            | Self::SetLoftProfiles { object, .. }
            | Self::SetLoftRuled { object, .. }
            | Self::SetHelixHandedness { object, .. }
            | Self::SetSweepProfile { object, .. }
            | Self::SetPipe { object, .. }
            | Self::SetSweepPath { object, .. }
            | Self::SetHelixAxis { object, .. }
            | Self::SetOperation { object, .. }
            | Self::SetReversed { object, .. }
            | Self::SetRevolveAxis { object, .. }
            | Self::SetRevolveExtent { object, .. }
            | Self::SetExpression { object, .. }
            | Self::SetEndCondition { object, .. }
            | Self::AddSketch { object, .. }
            | Self::AddFeature { object, .. } => *object,
            Self::AddCurve { sketch, .. }
            | Self::ReplaceProjection { sketch, .. }
            | Self::DetachProjection { sketch, .. }
            | Self::TrimCurve { sketch, .. }
            | Self::ExtendCurve { sketch, .. }
            | Self::FilletCorner { sketch, .. }
            | Self::ChamferCorner { sketch, .. }
            | Self::MirrorCurves { sketch, .. }
            | Self::OffsetCurves { sketch, .. }
            | Self::RemoveCurve { sketch, .. }
            | Self::SetConstruction { sketch, .. }
            | Self::SetCurveGeometry { sketch, .. }
            | Self::AddConstraint { sketch, .. }
            | Self::SetReference { sketch, .. }
            | Self::RemoveConstraint { sketch, .. } => *sketch,
        }
    }

    pub(crate) fn apply(&self, payload: &mut ObjectPayload) -> Result<()> {
        if let Self::SetEndCondition { end_condition, .. } = self {
            let ObjectPayload::Extrude(extrude) = payload else {
                return Err(CadError::input(format!(
                    "object {} is not an Extrude or Cut",
                    self.object()
                )));
            };
            extrude.end_condition = end_condition.clone();
            return Ok(());
        }
        if let Self::SetExpression {
            slot, expression, ..
        } = self
        {
            return set_expression(payload, *slot, expression.clone(), true);
        }
        if let Self::SetExpressionText { slot, source, .. } = self {
            if let (ExpressionSlot::RevolveAngle, ObjectPayload::Revolve(r)) = (slot, &mut *payload)
            {
                r.extent = RevolveExtent::ByAngle {
                    angle: Expression::new(source, 0.)?,
                };
                return Ok(());
            }
            return set_expression(payload, *slot, Expression::new(source, 0.)?, false);
        }
        match self {
            Self::SetDatumPoint { point, .. } => {
                let ObjectPayload::DatumPoint(saved) = payload else {
                    return Err(CadError::input("the selected object is not a datum point"));
                };
                *saved = point.clone();
                return Ok(());
            }
            Self::SetDatumAxis { axis, .. } => {
                let ObjectPayload::DatumAxis(saved) = payload else {
                    return Err(CadError::input("the selected object is not a datum axis"));
                };
                *saved = axis.clone();
                return Ok(());
            }
            Self::SetDatumPlane { plane, .. } => {
                let ObjectPayload::DatumPlane(saved) = payload else {
                    return Err(CadError::input("the selected object is not a datum plane"));
                };
                *saved = plane.clone();
                return Ok(());
            }
            Self::SetDatumFace { face, .. } => {
                let ObjectPayload::DatumPlane(crate::DatumPlane::Face { face: saved, .. }) =
                    payload
                else {
                    return Err(CadError::input("face belongs to a face datum plane"));
                };
                crate::entity_reference::validate_kind(face, crate::EntityKind::Face)?;
                *saved = *face;
                return Ok(());
            }
            Self::SetSplit { plane, side, .. } => {
                let ObjectPayload::SplitBody(saved) = payload else {
                    return Err(CadError::input("Only a Split has a cutting plane and side"));
                };
                saved.plane = *plane;
                saved.side = *side;
                return Ok(());
            }
            Self::SetMaterial { material, .. } => {
                let ObjectPayload::Body(body) = payload else {
                    return Err(CadError::input("Material requires a Body."));
                };
                body.material = material.clone();
                return Ok(());
            }
            Self::SetMotion { motion, .. } => {
                match payload {
                    ObjectPayload::MoveBody(m) => m.motion = motion.clone(),
                    ObjectPayload::CopyBody(c) => c.motion = motion.clone(),
                    _ => return Err(CadError::input("Motion requires a Move or Copy")),
                }
                return Ok(());
            }
            Self::SetCopySource { source, .. } => {
                let ObjectPayload::CopyBody(c) = payload else {
                    return Err(CadError::input("Changing the source requires a Copy"));
                };
                c.source = *source;
                return Ok(());
            }
            Self::SetCombineTools { tools, .. } => {
                let ObjectPayload::Combine(c) = payload else {
                    return Err(CadError::input("Tool list requires Combine"));
                };
                c.tools.clone_from(tools);
                return Ok(());
            }
            Self::SetKeepTools { keep_tools, .. } => {
                let ObjectPayload::Combine(c) = payload else {
                    return Err(CadError::input("Keep tools requires Combine"));
                };
                c.keep_tools = *keep_tools;
                return Ok(());
            }
            Self::SetKeepSelection { selection, .. } => {
                let ObjectPayload::KeepSolids(keep) = payload else {
                    return Err(CadError::input("selection edit requires KeepSolids"));
                };
                keep.selection = selection.clone();
                return Ok(());
            }
            Self::SetHoleExtent { extent, .. } => {
                let ObjectPayload::Hole(h) = payload else {
                    return Err(CadError::input("only a Hole has a hole extent"));
                };
                if let (
                    crate::HoleExtent::Blind { tip: a, .. },
                    crate::HoleExtent::Blind { tip: b, .. },
                ) = (extent, &h.extent)
                    && std::mem::discriminant(a) == std::mem::discriminant(b)
                {
                    return Ok(());
                }
                let mut new = extent.clone();
                if let (
                    crate::HoleExtent::Blind { depth, .. },
                    crate::HoleExtent::Blind {
                        depth: retained, ..
                    },
                ) = (&mut new, &h.extent)
                {
                    depth.clone_from(retained);
                }
                h.extent = new;
                return Ok(());
            }
            Self::SetHoleScrew { screw, recess, .. } => {
                let ObjectPayload::Hole(h) = payload else {
                    return Err(CadError::input("Select a Hole for a screw size"));
                };
                if let Some(s) = screw {
                    (h.diameter, h.head) = s.dimensions(*recess)?;
                }
                h.screw = *screw;
                return Ok(());
            }
            Self::SetHoleHead { head, .. } => {
                let ObjectPayload::Hole(h) = payload else {
                    return Err(CadError::input("only a Hole has a hole head"));
                };
                if std::mem::discriminant(head) == std::mem::discriminant(&h.head) {
                    return Ok(());
                }
                let mut new = head.clone();
                use crate::HoleHead::{Counterbore, Countersink};
                if let (
                    Counterbore { diameter, .. } | Countersink { diameter, .. },
                    Counterbore {
                        diameter: retained, ..
                    }
                    | Countersink {
                        diameter: retained, ..
                    },
                ) = (&mut new, &h.head)
                {
                    diameter.clone_from(retained);
                }
                h.screw = None;
                h.head = new;
                return Ok(());
            }
            Self::SetRib { side, .. } => {
                let ObjectPayload::Rib(h) = payload else {
                    return Err(CadError::input("select a rib feature"));
                };
                h.side = *side;
                return Ok(());
            }
            Self::SetBoss {
                extent, reversed, ..
            } => {
                let ObjectPayload::Boss(h) = payload else {
                    return Err(CadError::input("select a boss feature"));
                };
                h.reversed = *reversed;
                h.extent = extent.clone();
                return Ok(());
            }
            Self::SetHoleDirection { reversed, .. } => {
                let ObjectPayload::Hole(h) = payload else {
                    return Err(CadError::input("only a Hole has a hole direction"));
                };
                h.reversed = *reversed;
                return Ok(());
            }
            Self::SetPatternSource { source, .. } => {
                let ObjectPayload::Pattern(p) = payload else {
                    return Err(CadError::input("only a pattern has a pattern source"));
                };
                p.source = source.clone();
                return Ok(());
            }
            Self::SetPatternSecond { second, .. } => {
                let ObjectPayload::Pattern(crate::Pattern {
                    transform: crate::PatternTransform::Linear { second: rows, .. },
                    ..
                }) = payload
                else {
                    return Err(CadError::input(
                        "only a linear pattern has a second direction",
                    ));
                };
                rows.clone_from(second);
                return Ok(());
            }
            Self::SetPatternGeometry { geometry, .. } => {
                let ObjectPayload::Pattern(p) = payload else {
                    return Err(CadError::input("only a pattern has pattern geometry"));
                };
                return p.replace_geometry(geometry.clone());
            }
            Self::SetDraftPlane { plane, .. } => {
                let ObjectPayload::Draft(d) = payload else {
                    return Err(CadError::input("only a Draft has a neutral plane"));
                };
                d.plane = *plane;
                return Ok(());
            }
            Self::SetDraftDirection { reversed, .. } => {
                let ObjectPayload::Draft(d) = payload else {
                    return Err(CadError::input("only a Draft has a pull direction"));
                };
                d.reversed = *reversed;
                return Ok(());
            }
            Self::SetShellDirection { direction, .. } => {
                let ObjectPayload::Shell(shell) = payload else {
                    return Err(CadError::input("only a Shell has a wall direction"));
                };
                shell.direction = *direction;
                return Ok(());
            }
            Self::SetSnapStyle { style, .. } => {
                let ObjectPayload::Hook(h) = payload else {
                    return Err(CadError::input("Select a hook to edit."));
                };
                h.style = *style;
                return Ok(());
            }
            Self::SetGridOptions { cell, through, .. } => {
                let ObjectPayload::Grid(g) = payload else {
                    return Err(CadError::input("Select a grid to edit."));
                };
                g.cell = *cell;
                g.through = *through;
                return Ok(());
            }
            Self::SetThread { spec, .. } => {
                let ObjectPayload::Thread(t) = payload else {
                    return Err(CadError::input("Select a Thread to edit."));
                };
                t.spec = *spec;
                return Ok(());
            }
            Self::SetFaces { faces, .. } => {
                if let ObjectPayload::Hook(hook) = payload {
                    hook.faces.clone_from(faces);
                    return Ok(());
                }
                if let ObjectPayload::Catch(catch) = payload {
                    catch.faces.clone_from(faces);
                    return Ok(());
                }
                if let ObjectPayload::Grid(grid) = payload {
                    grid.faces.clone_from(faces);
                    return Ok(());
                }
                if let ObjectPayload::Fingers(fingers) = payload {
                    fingers.faces.clone_from(faces);
                    return Ok(());
                }
                if let ObjectPayload::Sockets(sockets) = payload {
                    sockets.faces.clone_from(faces);
                    return Ok(());
                }
                if let ObjectPayload::Lip(crate::Lip { faces: target, .. })
                | ObjectPayload::Groove(crate::Groove { faces: target, .. }) = payload
                {
                    target.clone_from(faces);
                    return Ok(());
                }
                if let ObjectPayload::Thread(t) = payload {
                    t.faces.clone_from(faces);
                    return Ok(());
                }
                if let ObjectPayload::DeleteFaces(edit) = payload {
                    crate::entity_reference::validate_direct_faces(faces, "Delete faces")?;
                    edit.faces.clone_from(faces);
                    return Ok(());
                }
                if let ObjectPayload::MoveFaces(edit) = payload {
                    crate::entity_reference::validate_direct_faces(faces, "Move faces")?;
                    edit.faces.clone_from(faces);
                    return Ok(());
                }
                if let ObjectPayload::Draft(d) = payload {
                    crate::entity_reference::validate_draft_faces(faces)?;
                    d.faces.clone_from(faces);
                    return Ok(());
                }
                crate::entity_reference::validate_faces(faces)?;
                let ObjectPayload::Shell(shell) = payload else {
                    return Err(CadError::input("opening faces belong to a Shell"));
                };
                shell.faces = faces.clone();
                return Ok(());
            }
            Self::SetFilletVariable { variable, .. } => {
                let ObjectPayload::Fillet(fillet) = payload else {
                    return Err(CadError::input("a variable radius belongs to a Fillet"));
                };
                fillet.variable = variable.clone();
                return Ok(());
            }
            Self::SetEdges { edges, .. } => {
                crate::entity_reference::validate_edges(edges)?;
                match payload {
                    ObjectPayload::Fillet(feature) => feature.edges = edges.clone(),
                    ObjectPayload::Chamfer(feature) => feature.edges = edges.clone(),
                    _ => return Err(CadError::input("edges belong to a Fillet or Chamfer")),
                }
                return Ok(());
            }
            Self::SetRegions { regions, .. } => {
                match payload {
                    ObjectPayload::Extrude(e) => e.regions = regions.clone(),
                    ObjectPayload::Revolve(r) => r.regions = regions.clone(),
                    _ => return Err(CadError::input("regions belong to an Extrude or Revolve")),
                }
                return Ok(());
            }
            Self::SetLoftProfiles { profiles, .. } => {
                let ObjectPayload::Loft(loft) = payload else {
                    return Err(CadError::input("sections belong to a Loft"));
                };
                loft.profiles.clone_from(profiles);
                return Ok(());
            }
            Self::SetLoftRuled { ruled, .. } => {
                let ObjectPayload::Loft(loft) = payload else {
                    return Err(CadError::input("ruled belongs to a Loft"));
                };
                loft.ruled = *ruled;
                return Ok(());
            }
            Self::SetSweepProfile { profile, .. } => {
                let ObjectPayload::Sweep(s) = payload else {
                    return Err(CadError::input("the profile belongs to a Sweep"));
                };
                s.profile = *profile;
                return Ok(());
            }
            Self::SetPipe { section, path, .. } => {
                let ObjectPayload::Pipe(p) = payload else {
                    return Err(CadError::input("This path belongs to a Pipe"));
                };
                p.section.clone_from(section);
                p.path.clone_from(path);
                return Ok(());
            }
            Self::SetSweepPath { path, .. } => {
                let ObjectPayload::Sweep(s) = payload else {
                    return Err(CadError::input("the path belongs to a Sweep"));
                };
                s.path = *path;
                return Ok(());
            }
            Self::SetHelixAxis { axis, .. } => {
                let ObjectPayload::Helix(h) = payload else {
                    return Err(CadError::input("helix axis belongs to a Helix"));
                };
                h.axis = *axis;
                return Ok(());
            }
            Self::SetHelixHandedness { left_handed, .. } => {
                let ObjectPayload::Helix(h) = payload else {
                    return Err(CadError::input("handedness belongs to a Helix"));
                };
                h.left_handed = *left_handed;
                return Ok(());
            }
            Self::SetOperation { operation, .. } => {
                match payload {
                    ObjectPayload::Extrude(e) => e.operation = *operation,
                    ObjectPayload::Revolve(r) => r.operation = *operation,
                    ObjectPayload::Loft(loft) => loft.operation = *operation,
                    ObjectPayload::Combine(c) => c.operation = *operation,
                    ObjectPayload::Pipe(h) => h.operation = *operation,
                    ObjectPayload::Sweep(h) => h.operation = *operation,
                    ObjectPayload::Helix(h) => h.operation = *operation,
                    _ => {
                        return Err(CadError::input(
                            "operation belongs to an Extrude, Revolve, Loft, Sweep, Helix or Combine",
                        ));
                    }
                }
                return Ok(());
            }
            Self::SetReversed { reversed, .. } => {
                match payload {
                    ObjectPayload::Extrude(e) => e.reversed = *reversed,
                    ObjectPayload::Sweep(h) => h.reversed = *reversed,
                    ObjectPayload::Helix(h) => h.reversed = *reversed,
                    _ => {
                        return Err(CadError::input(
                            "reversed belongs to an Extrude, Sweep or Helix",
                        ));
                    }
                }
                return Ok(());
            }
            Self::SetRevolveAxis { axis, .. } => {
                let ObjectPayload::Revolve(r) = payload else {
                    return Err(CadError::input("axis belongs to a Revolve"));
                };
                r.axis = *axis;
                return Ok(());
            }
            Self::SetRevolveExtent { extent, .. } => {
                let ObjectPayload::Revolve(r) = payload else {
                    return Err(CadError::input("revolution extent belongs to a Revolve"));
                };
                r.extent = extent.clone();
                return Ok(());
            }
            Self::Assembly(_)
            | Self::SetSizes(_)
            | Self::RemoveSizes { .. }
            | Self::SetDrawing(_)
            | Self::AddParameter { .. }
            | Self::SetParameter { .. }
            | Self::RenameObject { .. }
            | Self::RenameParameter { .. }
            | Self::RemoveObject { .. }
            | Self::SetSuppressed { .. }
            | Self::SetRollback { .. }
            | Self::SetExpressionText { .. }
            | Self::AddDatumPoint { .. }
            | Self::AddDatumAxis { .. }
            | Self::AddDatumPlane { .. }
            | Self::AddStep { .. }
            | Self::ReplaceStep { .. }
            | Self::AddBody { .. }
            | Self::AddSketch { .. }
            | Self::AddFeature { .. }
            | Self::SetEndCondition { .. }
            | Self::SetExpression { .. }
            | Self::ReplaceProjection { .. }
            | Self::DetachProjection { .. }
            | Self::AddCurve { .. }
            | Self::TrimCurve { .. }
            | Self::ExtendCurve { .. }
            | Self::FilletCorner { .. }
            | Self::ChamferCorner { .. }
            | Self::MirrorCurves { .. }
            | Self::OffsetCurves { .. }
            | Self::RemoveCurve { .. }
            | Self::SetConstruction { .. }
            | Self::SetCurveGeometry { .. }
            | Self::AddConstraint { .. }
            | Self::SetReference { .. }
            | Self::RemoveConstraint { .. } => {}
        }
        let ObjectPayload::Sketch(sketch) = payload else {
            return Err(CadError::input(format!(
                "object {} is not a Sketch",
                self.object()
            )));
        };
        match self {
            Self::ReplaceProjection { curve, .. } | Self::DetachProjection { curve, .. } => {
                let saved = sketch
                    .curves
                    .iter_mut()
                    .find(|c| c.id == *curve)
                    .ok_or_else(|| CadError::input("The sketch has no such projection"))?;
                if saved.projection.is_none() {
                    return Err(CadError::input("Select a projected curve"));
                }
                if let Self::ReplaceProjection {
                    source, geometry, ..
                } = self
                {
                    saved.projection = Some(Box::new(*source));
                    saved.geometry.clone_from(geometry);
                } else {
                    saved.projection = None;
                }
            }
            Self::AddCurve { curve, .. } => {
                if sketch.curves.iter().any(|saved| saved.id == curve.id) {
                    return Err(CadError::input(format!(
                        "curve {} already exists",
                        curve.id
                    )));
                }
                sketch.curves.push(curve.clone());
            }
            Self::TrimCurve { .. }
            | Self::ExtendCurve { .. }
            | Self::FilletCorner { .. }
            | Self::ChamferCorner { .. }
            | Self::MirrorCurves { .. }
            | Self::OffsetCurves { .. } => {
                (*sketch, _) = self.edit_curve(
                    sketch,
                    "Unnamed",
                    crate::SketchUnits::default(),
                    ferritecad_types::Tolerance::default().linear(),
                    false,
                    |_| Ok(None),
                )?;
            }
            Self::RemoveCurve { curve, .. } => {
                let index = sketch
                    .curves
                    .iter()
                    .position(|saved| saved.id == *curve)
                    .ok_or_else(|| CadError::input(format!("sketch has no curve {curve}")))?;
                sketch.curves.remove(index);
            }
            Self::SetConstruction {
                curve,
                construction,
                ..
            } => {
                let saved = sketch
                    .curves
                    .iter_mut()
                    .find(|saved| saved.id == *curve)
                    .ok_or_else(|| CadError::input(format!("sketch has no curve {curve}")))?;
                saved.construction = *construction;
            }
            Self::SetCurveGeometry {
                curve, geometry, ..
            } => {
                let saved = sketch
                    .curves
                    .iter_mut()
                    .find(|c| c.id == *curve)
                    .ok_or_else(|| CadError::input(format!("sketch has no curve {curve}")))?;
                if saved.projection.is_some() {
                    return Err(CadError::input(
                        "Detach the projection before changing its geometry",
                    ));
                }
                if std::mem::discriminant(&saved.geometry) != std::mem::discriminant(geometry) {
                    return Err(CadError::input(format!(
                        "curve {curve} must keep its geometry kind"
                    )));
                }
                saved.geometry = geometry.clone();
            }
            Self::AddConstraint { constraint, .. } => {
                if sketch.constraints.iter().any(|c| c.id == constraint.id) {
                    return Err(CadError::input(format!(
                        "constraint {} already exists",
                        constraint.id
                    )));
                }
                sketch.constraints.push(constraint.clone());
            }
            Self::SetReference {
                constraint,
                reference,
                ..
            } => {
                let saved = sketch
                    .constraints
                    .iter_mut()
                    .find(|c| c.id == *constraint)
                    .ok_or_else(|| CadError::input("Select an existing dimension"))?;
                saved.rule = saved.rule.convert(*reference, &sketch.curves)?;
            }
            Self::RemoveConstraint { constraint, .. } => {
                let index = sketch
                    .constraints
                    .iter()
                    .position(|c| c.id == *constraint)
                    .ok_or_else(|| {
                        CadError::input(format!("sketch has no constraint {constraint}"))
                    })?;
                sketch.constraints.remove(index);
            }
            Self::Assembly(_)
            | Self::SetSizes(_)
            | Self::RemoveSizes { .. }
            | Self::SetDrawing(_)
            | Self::AddParameter { .. }
            | Self::SetParameter { .. }
            | Self::RenameObject { .. }
            | Self::RenameParameter { .. }
            | Self::RemoveObject { .. }
            | Self::SetSuppressed { .. }
            | Self::SetRollback { .. }
            | Self::AddDatumPoint { .. }
            | Self::AddDatumAxis { .. }
            | Self::AddDatumPlane { .. }
            | Self::AddStep { .. }
            | Self::ReplaceStep { .. }
            | Self::AddBody { .. }
            | Self::AddSketch { .. }
            | Self::AddFeature { .. } => {
                return Err(CadError::input(
                    "an object addition must be applied to the document",
                ));
            }
            Self::SetSplit { .. }
            | Self::SetMaterial { .. }
            | Self::SetMotion { .. }
            | Self::SetCopySource { .. }
            | Self::SetCombineTools { .. }
            | Self::SetKeepTools { .. }
            | Self::SetKeepSelection { .. }
            | Self::SetDatumPoint { .. }
            | Self::SetDatumAxis { .. }
            | Self::SetDatumPlane { .. }
            | Self::SetDatumFace { .. }
            | Self::SetEdges { .. }
            | Self::SetFilletVariable { .. }
            | Self::SetHoleExtent { .. }
            | Self::SetThread { .. }
            | Self::SetSnapStyle { .. }
            | Self::SetGridOptions { .. }
            | Self::SetHoleScrew { .. }
            | Self::SetHoleHead { .. }
            | Self::SetRib { .. }
            | Self::SetBoss { .. }
            | Self::SetHoleDirection { .. }
            | Self::SetDraftDirection { .. }
            | Self::SetDraftPlane { .. }
            | Self::SetPatternSource { .. }
            | Self::SetPatternSecond { .. }
            | Self::SetPatternGeometry { .. }
            | Self::SetShellDirection { .. }
            | Self::SetFaces { .. }
            | Self::SetRegions { .. }
            | Self::SetLoftProfiles { .. }
            | Self::SetLoftRuled { .. }
            | Self::SetHelixHandedness { .. }
            | Self::SetSweepProfile { .. }
            | Self::SetPipe { .. }
            | Self::SetSweepPath { .. }
            | Self::SetHelixAxis { .. }
            | Self::SetOperation { .. }
            | Self::SetReversed { .. }
            | Self::SetRevolveAxis { .. }
            | Self::SetRevolveExtent { .. }
            | Self::SetExpression { .. }
            | Self::SetExpressionText { .. }
            | Self::SetEndCondition { .. } => {
                unreachable!("expressions were handled before reading the sketch")
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExpressionSlotValue {
    pub object: ObjectId,
    pub name: Option<String>,
    pub slot: ExpressionSlot,
    pub expression: Expression,
    pub dimension: Dimension,
    pub refusal: Option<String>,
    payload: ObjectPayload,
}

impl ExpressionSlotValue {
    /// Forms use precisely the persistence invariants, without predicting a rebuild.
    pub fn validate(&self, value: f64) -> Result<()> {
        if let Some(reason) = &self.refusal {
            return Err(CadError::unsupported(reason.clone()));
        }
        let mut payload = self.payload.clone();
        set_expression(&mut payload, self.slot, Expression::constant(value)?, true)?;
        payload.validate()
    }
}

// Keep the read and write traversals exhaustive over the same stored slots.
macro_rules! visit_slots {
    ($payload:ident, $visit:ident $(, $mutable:ident)?) => {{
        use ExpressionSlot as S;
        match $payload {
ObjectPayload::DatumPoint(crate::DatumPoint::Coordinates{xyz:[x,y,z]})=>{$visit(S::DatumX,x);$visit(S::DatumY,y);$visit(S::DatumZ,z);}
ObjectPayload::DatumPoint(_)|ObjectPayload::DatumAxis(_)=>{}

            ObjectPayload::DatumPlane(
                crate::DatumPlane::Tangent { angle, .. } | crate::DatumPlane::Angle { angle, .. },
            ) => $visit(S::DatumAngle, angle),
            ObjectPayload::DatumPlane(crate::DatumPlane::Offset { distance_mm, .. }) => {
                $visit(S::DatumOffset, distance_mm)
            }
            ObjectPayload::DatumPlane(crate::DatumPlane::Face { offset_mm, .. }) => {
                $visit(S::DatumOffset, offset_mm)
            }
            ObjectPayload::Extrude(crate::Extrude { end_condition, .. }) => match end_condition {
                EndCondition::Blind { distance } | EndCondition::Symmetric { distance } => {
                    $visit(S::ExtrudeDistance, distance)
                }
                EndCondition::UpToFace { offset_mm, .. } => $visit(S::ExtrudeEndOffset, offset_mm),
                EndCondition::ThroughAll
                | EndCondition::UpToNext
                | EndCondition::UpToVertex { .. } => {}
            },
            ObjectPayload::Fillet(crate::Fillet {
                radius_mm,
                variable,
                ..
            }) => {
                $visit(S::FilletRadius, radius_mm);
                if let Some(crate::VariableFillet { end_radius_mm, .. }) = variable {
                    $visit(S::FilletEndRadius, end_radius_mm);
                }
            }
            ObjectPayload::Chamfer(crate::Chamfer { distance_mm, .. }) => {
                $visit(S::ChamferDistance, distance_mm)
            }
            ObjectPayload::Rib(crate::Rib { thickness, draft, .. }) => {
                $visit(S::RibThickness, thickness);
                $visit(S::RibDraft, draft);
            }
            ObjectPayload::Boss(crate::Boss { diameter, bore, draft, fillet, extent, .. }) => {
                $visit(S::BossDiameter, diameter);
                $visit(S::BossBore, bore);
                $visit(S::BossDraft, draft);
                $visit(S::BossFillet, fillet);
                if let crate::BossExtent::Height { height } = extent {
                    $visit(S::BossHeight, height);
                }
            }
            ObjectPayload::Hole(crate::Hole {
                diameter,
                extent,
                head,
                ..
            }) => {
                $visit(S::HoleDiameter, diameter);
                if let crate::HoleExtent::Blind { depth, tip } = extent {
                    $visit(S::HoleDepth, depth);
                    if let crate::HoleTip::Drill { angle } = tip {
                        $visit(S::HoleTipAngle, angle);
                    }
                }
                match head {
                    crate::HoleHead::Simple => {}
                    crate::HoleHead::Counterbore { diameter, depth } => {
                        $visit(S::HoleHeadDiameter, diameter);
                        $visit(S::HoleHeadDepth, depth);
                    }
                    crate::HoleHead::Countersink { diameter, angle } => {
                        $visit(S::HoleHeadDiameter, diameter);
                        $visit(S::HoleHeadAngle, angle);
                    }
                }
            }
            ObjectPayload::Pattern(crate::Pattern { transform, .. }) => match transform {
                crate::PatternTransform::Linear {
                    count, spacing_mm, second, ..
                } => {
                    $visit(S::PatternCount, count);
                    $visit(S::PatternSpacing, spacing_mm);
                    if let Some(rows) = second {
                        $visit(S::PatternRowCount, & $($mutable)? rows.count);
                        $visit(S::PatternRowSpacing, & $($mutable)? rows.spacing_mm);
                    }
                }
                crate::PatternTransform::Circular { count, angle, .. } => {
                    $visit(S::PatternCount, count);
                    $visit(S::PatternAngle, angle);
                }
crate::PatternTransform::AlongCurve(c) => {
                    $visit(S::PatternOffset, & $($mutable)? c.offset_mm);
                    if let Some(n)= & $($mutable)? c.count { $visit(S::PatternCount, n); }
                    if let Some(d)= & $($mutable)? c.spacing_mm { $visit(S::PatternSpacing, d); }
                }
                crate::PatternTransform::Mirror { .. } => {}
            },
            ObjectPayload::Pipe(crate::Pipe { section, path, .. }) => {
                if let crate::PipeSection::Round { diameter, thickness } = section {
                    $visit(S::PipeDiameter, diameter);
                    $visit(S::PipeThickness, thickness);
                }
                if let crate::SpacePath::Points { points, radius, .. } = path {
                    $visit(S::BendRadius, radius);
                    for crate::PathPoint { id, xyz: [x, y, z], radius, .. } in points {
                        let point = *id;
                        $visit(S::PointX { point }, x);
                        $visit(S::PointY { point }, y);
                        $visit(S::PointZ { point }, z);
                        if let Some(r) = radius {
                            $visit(S::PointRadius { point }, r);
                        }
                    }
                }
            }
            ObjectPayload::Helix(crate::Helix { pitch, turns, .. }) => {
                $visit(S::HelixPitch, pitch);
                $visit(S::HelixTurns, turns);
            }
            ObjectPayload::MoveBody(crate::MoveBody { motion, .. })
            | ObjectPayload::CopyBody(crate::CopyBody { motion, .. }) => match motion {
                crate::Motion::Scale { factors: [x, y, z], .. } => {
                    $visit(S::ScaleX, x);
                    $visit(S::ScaleY, y);
                    $visit(S::ScaleZ, z);
                }
                crate::Motion::Translate { x, y, z } => {
                    $visit(S::MoveX, x);
                    $visit(S::MoveY, y);
                    $visit(S::MoveZ, z);
                }
                crate::Motion::Rotate { angle, .. } => $visit(S::MoveAngle, angle),
                crate::Motion::Align { .. } => {}
            },
            ObjectPayload::MoveFaces(crate::MoveFaces { distance_mm, .. }) => {
                $visit(S::MoveFacesDistance, distance_mm)
            }
            ObjectPayload::Hook(h) => {
                $visit(S::SnapX, & $($mutable)? h.dimensions.x);
                $visit(S::SnapY, & $($mutable)? h.dimensions.y);
                $visit(S::SnapDirection, & $($mutable)? h.dimensions.direction);
                $visit(S::SnapLength, & $($mutable)? h.dimensions.length);
                $visit(S::SnapThickness, & $($mutable)? h.dimensions.thickness);
                $visit(S::SnapWidth, & $($mutable)? h.dimensions.width);
                $visit(S::SnapReach, & $($mutable)? h.dimensions.reach);
                $visit(S::SnapEntry, & $($mutable)? h.dimensions.entry);
                $visit(S::SnapRelease, & $($mutable)? h.dimensions.release);
                $visit(S::SnapClearance, & $($mutable)? h.dimensions.clearance);
                $visit(S::SnapCount, & $($mutable)? h.dimensions.count);
                $visit(S::SnapPitch, & $($mutable)? h.dimensions.pitch);
            }
            ObjectPayload::Catch(_) => {}
            ObjectPayload::Grid(g) => {
                $visit(S::GridSize, & $($mutable)? g.dimensions.size);
                $visit(S::GridWall, & $($mutable)? g.dimensions.wall);
                $visit(S::GridMargin, & $($mutable)? g.dimensions.margin);
                $visit(S::GridDepth, & $($mutable)? g.dimensions.depth);
            }
            ObjectPayload::Fingers(h) => {
                $visit(S::JointCount, & $($mutable)? h.dimensions.count);
                $visit(S::JointWidth, & $($mutable)? h.dimensions.width);
                $visit(S::JointClearance, & $($mutable)? h.dimensions.clearance);
                $visit(S::JointRadius, & $($mutable)? h.dimensions.radius);
            }
            ObjectPayload::Sockets(_) => {}
            ObjectPayload::Lip(crate::Lip { dimensions: crate::LipDimensions { height, thickness, clearance, draft, fillet }, .. }) => {
                $visit(S::LipHeight, height);
                $visit(S::LipThickness, thickness);
                $visit(S::LipClearance, clearance);
                $visit(S::LipDraft, draft);
                $visit(S::LipFillet, fillet);
            }
            ObjectPayload::Groove(_) => {}
            ObjectPayload::Thread(_) | ObjectPayload::DeleteFaces(_) => {}
            ObjectPayload::Draft(crate::Draft { angle, .. }) => $visit(S::DraftAngle, angle),
            ObjectPayload::Shell(crate::Shell { thickness_mm, .. }) => {
                $visit(S::ShellThickness, thickness_mm)
            }
            ObjectPayload::Revolve(crate::Revolve { extent, .. }) => match extent {
                RevolveExtent::Partial { angle } | RevolveExtent::ByAngle { angle } => {
                    $visit(S::RevolveAngle, angle)
                }
                RevolveExtent::FullTurn => {}
            },
            ObjectPayload::Sketch(crate::Sketch { curves, constraints, .. }) => {
                for crate::SketchCurve {id,geometry,..} in curves {
                    if let crate::SketchGeometry::Text {text,..}=geometry {
                        let curve=*id;
                        $visit(S::TextHeight {curve}, & $($mutable)? text.height);
                        $visit(S::TextAngle {curve}, & $($mutable)? text.angle);
                    }
                }
                for crate::SketchConstraint { id, rule } in constraints {
                    let constraint = *id;
                    match rule {
                        SketchConstraintRule::Pattern { pattern } => match pattern {
                            crate::SketchPattern::Rectangular {
                                columns,
                                rows,
                                x_step,
                                y_step,
                                ..
                            } => {
                                $visit(S::SketchCount { constraint }, columns);
                                $visit(S::SketchRows { constraint }, rows);
                                $visit(S::SketchStepX { constraint }, x_step);
                                $visit(S::SketchStepY { constraint }, y_step);
                            }
                            crate::SketchPattern::Circular { count, step, .. } => {
                                $visit(S::SketchCount { constraint }, count);
                                if let Some(step) = step {
                                    $visit(S::SketchStepAngle { constraint }, step);
                                }
                            }
                            crate::SketchPattern::BoltCircle {
                                count, diameter, ..
                            } => {
                                $visit(S::SketchCount { constraint }, count);
                                $visit(S::BoltDiameter { constraint }, diameter);
                            }
                        },
                        SketchConstraintRule::Distance { distance, .. }
                        | SketchConstraintRule::RadiusDifference { distance, .. }
                        | SketchConstraintRule::PointLineDistance { distance, .. } => {
                            $visit(S::Distance { constraint }, distance)
                        }
                        SketchConstraintRule::Radius { radius, .. } => {
                            $visit(S::Radius { constraint }, radius)
                        }
                        SketchConstraintRule::DirectedAngle { angle, .. } => {
                            $visit(S::DirectedAngle { constraint }, angle)
                        }
                        SketchConstraintRule::Fixed { x, y, .. } => {
                            $visit(S::FixedX { constraint }, x);
                            $visit(S::FixedY { constraint }, y);
                        }
                        _ => {}
                    }
                }
            }
            ObjectPayload::Combine(_)
            | ObjectPayload::StepBody(_)
            | ObjectPayload::SplitBody(_)
            | ObjectPayload::KeepSolids(_)
            | ObjectPayload::Loft(_)
            | ObjectPayload::Sweep(_)
            | ObjectPayload::DatumPlane(
                crate::DatumPlane::Fixed { .. }
                | crate::DatumPlane::Points { .. }
                | crate::DatumPlane::Normal { .. }
                | crate::DatumPlane::Midplane { .. },
            )
            | ObjectPayload::Body(_)
            | ObjectPayload::Parameter(_)
            | ObjectPayload::ImportedStep(_) => {}
        }
    }};
}

pub(crate) fn expressions(
    payload: &mut ObjectPayload,
    mut visit: impl FnMut(ExpressionSlot, &mut Expression),
) {
    visit_slots!(payload, visit, mut);
}

pub(crate) fn read_expressions(
    payload: &ObjectPayload,
    mut visit: impl FnMut(ExpressionSlot, &Expression),
) {
    visit_slots!(payload, visit);
}

fn set_expression(
    payload: &mut ObjectPayload,
    slot: ExpressionSlot,
    expression: Expression,
    literal_only: bool,
) -> Result<()> {
    if slot == ExpressionSlot::FilletEndRadius
        && matches!(
            payload,
            ObjectPayload::Fillet(crate::Fillet { variable: None, .. })
        )
    {
        return Err(CadError::input("a constant fillet has no end radius"));
    }
    if let ObjectPayload::Hole(h) = &mut *payload
        && matches!(
            slot,
            ExpressionSlot::HoleDiameter
                | ExpressionSlot::HoleHeadDiameter
                | ExpressionSlot::HoleHeadDepth
                | ExpressionSlot::HoleHeadAngle
        )
    {
        h.screw = None;
    }
    let mut replace = Some(expression);
    let mut result = Err(CadError::input(format!(
        "object has no expression slot {slot}"
    )));
    expressions(payload, |candidate, value| {
        if candidate == slot {
            if literal_only && let Some(reason) = value.numeric_form_refusal() {
                result = Err(CadError::unsupported(reason));
            } else {
                *value = replace.take().expect("unique expression slot");
                result = Ok(());
            }
        }
    });
    result
}

impl Expression {
    pub fn references_parameter(&self, name: &str) -> bool {
        Formula::parse(&self.source).is_ok_and(|f| f.names().any(|(n, _)| n == name))
    }

    pub fn numeric_form_refusal(&self) -> Option<&'static str> {
        (!Formula::parse(&self.source).is_ok_and(|f| f.is_literal()))
            .then_some("this value is an expression; send a text `expression` through `edit`")
    }
}

impl Document {
    pub fn expression_slots(&self) -> Result<Vec<ExpressionSlotValue>> {
        let mut result = Vec::new();
        for object in self.objects()? {
            read_expressions(&object.payload, |slot, expression| {
                result.push(ExpressionSlotValue {
                    object: object.id,
                    name: object.name.clone(),
                    slot,
                    expression: expression.clone(),
                    dimension: slot.dimension(),
                    refusal: expression.numeric_form_refusal().map(str::to_owned),
                    payload: object.payload.clone(),
                });
            });
        }
        Ok(result)
    }

    /// Apply in request order and write each changed object once in one SQLite transaction.
    /// Use [Self::write_changes_with_solver] to trim or extend constrained geometry.
    pub fn write_changes(&mut self, changes: &[EditChange]) -> Result<()> {
        self.write_changes_with_solver(
            changes,
            ferritecad_types::Tolerance::default(),
            false,
            |_, _| Ok(None),
        )
        .map(|_| ())
    }

    /// Check each curve edit in request order. Within this request an
    /// unchanged input can reuse the preceding solve, including its DOF.
    /// Return the labelled results only after the transaction succeeds.
    pub fn write_changes_with_solver(
        &mut self,
        changes: &[EditChange],
        tolerance: ferritecad_types::Tolerance,
        solver_available: bool,
        mut solve: impl FnMut(ObjectId, &crate::Sketch) -> Result<Option<(crate::Sketch, usize)>>,
    ) -> Result<Vec<crate::CurveEditReport>> {
        self.write_reading(|document, writer| {
            let mut reports = Vec::new();
            let mut radii = std::collections::BTreeMap::new();
            // Parameter evaluation or another edit can change the input
            // between operations. Compare the complete ordered payload,
            // including stored values, before reusing either half of a solve.
            let mut last = None;
            let units = crate::SketchUnits::from(document.meta());
            let mut candidate = Candidate::read(document)?;
            for change in changes {
                let id = change.object();
                let cannot_edit = |source: CadError| CadError::Context {
                    kind: source.kind(),
                    message: ferritecad_types::Refusal::new("cannot edit object ")
                        .object(id, None)
                        .then(": ")
                        .followed_by(&source),
                    source: Box::new(source),
                };
                match change {
                    EditChange::Assembly(edit) => candidate.apply_assembly_edit(edit, writer)?,
                    EditChange::SetSizes(table) => candidate.set_sizes((**table).clone())?,
                    EditChange::RemoveSizes { object } => candidate.remove_sizes(*object)?,
                    EditChange::SetDrawing(sheet) => writer.set_drawing(sheet)?,
                    EditChange::AddParameter {
                        name,
                        dimension,
                        expression,
                        ..
                    } => {
                        candidate.add_parameter(id, name, *dimension, expression)?;
                    }
                    EditChange::SetParameter { expression, .. } => {
                        candidate.set_parameter(id, expression)?;
                        candidate.record_input(id)?;
                    }
                    EditChange::RenameObject { name, .. } => {
                        candidate.rename_object(id, name).map_err(cannot_edit)?;
                    }
                    EditChange::RenameParameter { name, .. } => candidate.rename(id, name)?,
                    EditChange::RemoveObject { .. } => candidate.remove(id)?,
                    EditChange::SetRollback { feature, .. } => {
                        candidate.set_rollback(id, *feature)?;
                    }
                    EditChange::SetSuppressed { suppressed, .. } => {
                        candidate.set_suppressed(id, *suppressed)?;
                        candidate.record_input(id)?;
                    }
                    EditChange::AddStep { reading, name, .. } => {
                        let mut step = reading.imported.clone();
                        step.source = writer.put_step_source(&reading.source)?;
                        candidate.add(id, name, ObjectPayload::ImportedStep(step))?;
                    }
                    EditChange::ReplaceStep { replacement, .. } => {
                        let target = &mut candidate.edit(id)?.payload;
                        let ObjectPayload::ImportedStep(saved) = target else {
                            return Err(CadError::input("choose an imported STEP source"));
                        };
                        if saved.source_hash != replacement.previous {
                            return Err(CadError::input(
                                "the STEP source changed before replacement",
                            ));
                        }
                        *saved = replacement.reading.clone();
                        saved.source = writer.put_step_source(&replacement.bytes)?;
                        for (&root, part) in &replacement.roots {
                            let payload = &mut candidate.edit(root)?.payload;
                            if !matches!(payload,ObjectPayload::StepBody(s) if s.import==id)
                                || part.import != id
                            {
                                return Err(CadError::input("the part belongs to another import"));
                            }
                            *payload = ObjectPayload::StepBody(part.clone());
                        }
                    }
                    EditChange::AddBody {
                        name,
                        feature_object,
                        feature_name,
                        feature,
                        ..
                    } => {
                        let payload = feature.payload(None)?;
                        candidate.add(*feature_object, feature_name, payload)?;
                        let body_name = name.clone().or(candidate.part_name(feature)?);
                        candidate.add(
                            id,
                            &body_name,
                            ObjectPayload::Body(crate::Body {
                                material: candidate.initial_material(feature)?,
                                tip_feature: Some(*feature_object),
                                rollback: None,
                            }),
                        )?;
                    }
                    EditChange::AddDatumPoint { name, point, .. } => {
                        candidate.add(id, name, ObjectPayload::DatumPoint(point.clone()))?;
                    }
                    EditChange::AddDatumAxis { name, axis, .. } => {
                        candidate.add(id, name, ObjectPayload::DatumAxis(axis.clone()))?;
                    }
                    EditChange::AddDatumPlane { name, plane, .. } => {
                        candidate.add(id, name, ObjectPayload::DatumPlane(plane.clone()))?;
                    }
                    EditChange::AddSketch { name, sketch, .. } => {
                        candidate.add(id, name, ObjectPayload::Sketch(sketch.clone()))?;
                    }
                    EditChange::AddFeature {
                        body,
                        name,
                        feature,
                        ..
                    } => {
                        candidate.add_feature(id, *body, name, feature)?;
                    }
                    EditChange::TrimCurve { .. }
                    | EditChange::ExtendCurve { .. }
                    | EditChange::FilletCorner { .. }
                    | EditChange::ChamferCorner { .. }
                    | EditChange::MirrorCurves { .. }
                    | EditChange::OffsetCurves { .. } => {
                        if solver_available
                            && let EditChange::FilletCorner {
                                parameter: Some(name),
                                radius,
                                ..
                            } = change
                        {
                            if let Some(previous) = radii.insert(name, *radius) {
                                if previous != *radius {
                                    return Err(CadError::input(format!(
                                        "use one radius for {name}"
                                    )));
                                }
                            } else {
                                candidate.add_parameter(
                                    ObjectId::new(),
                                    name,
                                    Dimension::Length,
                                    &format!("{radius} mm"),
                                )?;
                            }
                        }
                        if let EditChange::OffsetCurves {
                            keep_distance: Some(name),
                            distance,
                            ..
                        } = change
                        {
                            candidate.add_parameter(
                                ObjectId::new(),
                                name,
                                Dimension::Length,
                                &format!("{distance} mm"),
                            )?;
                        }
                        candidate.prepare_edits(tolerance.linear())?;
                        let (name, sketch) = candidate.edit_sketch(id)?;
                        let (edited, outcome) = change
                            .edit_curve(
                                sketch,
                                name,
                                units,
                                tolerance.linear(),
                                solver_available,
                                |s| {
                                    if !solver_available || changes.len() < 2 {
                                        return solve(id, s);
                                    }
                                    let input = (id, crate::Envelope::encode("Sketch", s)?.payload);
                                    if let Some((key, answer)) = &last
                                        && key == &input
                                    {
                                        return Ok(Some(Clone::clone(answer)));
                                    }
                                    let answer = solve(id, s)?;
                                    last = answer.clone().map(|result| (input, result));
                                    Ok(answer)
                                },
                            )
                            .map_err(|source| CadError::Context {
                                kind: source.kind(),
                                message: ferritecad_types::Refusal::new(format!(
                                    "Sketch {name:?}: "
                                ))
                                .followed_by(&source),
                                source: Box::new(source),
                            })?;
                        reports.push(outcome);
                        *sketch = edited;
                    }
                    EditChange::SetReference {
                        constraint,
                        reference,
                        ..
                    } => {
                        candidate.prepare_edits(tolerance.linear())?;
                        let (_, sketch) = candidate.edit_sketch(id)?;
                        let index = sketch
                            .constraints
                            .iter()
                            .position(|c| c.id == *constraint)
                            .ok_or_else(|| CadError::input("Select an existing dimension"))?;
                        // When releasing the last driving value, the visible
                        // position becomes the new free position.
                        let solved = solve(id, sketch)?;
                        let visible = solved.as_ref().map_or(&sketch.curves, |(s, _)| &s.curves);
                        sketch.constraints[index].rule = sketch.constraints[index]
                            .rule
                            .convert(*reference, visible)?;
                        if *reference && let Some((shown, _)) = solved {
                            for (stored, drawn) in sketch.curves.iter_mut().zip(shown.curves) {
                                if stored.projection.is_none() {
                                    stored.geometry = drawn.geometry;
                                }
                            }
                        }
                    }
                    EditChange::AddCurve { .. }
                    | EditChange::ReplaceProjection { .. }
                    | EditChange::DetachProjection { .. }
                    | EditChange::RemoveCurve { .. }
                    | EditChange::SetConstruction { .. } => {
                        let object = candidate.edit(id)?;
                        if !matches!(object.payload, ObjectPayload::Sketch(_)) {
                            return Err(CadError::input(format!(
                                "{} is not a Sketch; only a Sketch has editable curves.",
                                object.payload.label(object.name.as_deref(), id)
                            )));
                        }
                        change.apply(&mut object.payload).map_err(cannot_edit)?;
                    }
                    EditChange::SetSplit { .. }
                    | EditChange::SetMaterial { .. }
                    | EditChange::SetMotion { .. }
                    | EditChange::SetCopySource { .. } => {
                        let object = candidate.edit(id)?;
                        object.reject_import()?;
                        change.apply(&mut object.payload).map_err(cannot_edit)?;
                    }
                    EditChange::SetExpressionText { .. }
                    | EditChange::SetCombineTools { .. }
                    | EditChange::SetKeepTools { .. }
                    | EditChange::SetKeepSelection { .. }
                    | EditChange::SetDatumPoint { .. }
                    | EditChange::SetDatumAxis { .. }
                    | EditChange::SetDatumPlane { .. }
                    | EditChange::SetDatumFace { .. }
                    | EditChange::SetRegions { .. }
                    | EditChange::SetLoftProfiles { .. }
                    | EditChange::SetLoftRuled { .. }
                    | EditChange::SetHelixHandedness { .. }
                    | EditChange::SetSweepProfile { .. }
                    | EditChange::SetPipe { .. }
                    | EditChange::SetSweepPath { .. }
                    | EditChange::SetHelixAxis { .. }
                    | EditChange::SetOperation { .. }
                    | EditChange::SetReversed { .. }
                    | EditChange::SetRevolveAxis { .. }
                    | EditChange::SetRevolveExtent { .. }
                    | EditChange::SetEdges { .. }
                    | EditChange::SetFilletVariable { .. }
                    | EditChange::SetHoleExtent { .. }
                    | EditChange::SetThread { .. }
                    | EditChange::SetSnapStyle { .. }
                    | EditChange::SetGridOptions { .. }
                    | EditChange::SetHoleScrew { .. }
                    | EditChange::SetHoleHead { .. }
                    | EditChange::SetRib { .. }
                    | EditChange::SetBoss { .. }
                    | EditChange::SetHoleDirection { .. }
                    | EditChange::SetDraftDirection { .. }
                    | EditChange::SetDraftPlane { .. }
                    | EditChange::SetPatternSource { .. }
                    | EditChange::SetPatternSecond { .. }
                    | EditChange::SetPatternGeometry { .. }
                    | EditChange::SetShellDirection { .. }
                    | EditChange::SetFaces { .. }
                    | EditChange::SetEndCondition { .. }
                    | EditChange::SetExpression { .. }
                    | EditChange::SetCurveGeometry { .. }
                    | EditChange::AddConstraint { .. }
                    | EditChange::RemoveConstraint { .. } => {
                        let object = candidate.edit(id)?;
                        change.apply(&mut object.payload).map_err(cannot_edit)?;
                    }
                }
            }
            candidate.write(document, writer, tolerance.linear())?;
            Ok(reports)
        })
    }
}
