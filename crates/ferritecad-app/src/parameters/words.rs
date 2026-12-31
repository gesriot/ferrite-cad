// SPDX-License-Identifier: MIT
use ferritecad_document::{ExpressionSlot, ObjectPayload};
use ferritecad_types::{Dimension, ObjectId};

use crate::sketch_facts::Source;

pub(super) fn value(
    units: ferritecad_document::SketchUnits,
    value: f64,
    dimension: Dimension,
) -> String {
    match dimension {
        Dimension::Length => units.length(value),
        Dimension::Angle => units.angle(value),
        Dimension::Scalar => value.to_string(),
        // Dimension is non-exhaustive; never assign an unknown dimension a known unit.
        _ => "Unsupported dimension".into(),
    }
}

/// The same slot words in Values and in the list of parameter consumers.
pub(super) fn slot(source: &Source, object: ObjectId, slot: ExpressionSlot) -> String {
    let (label, constraint) = match slot {
        ExpressionSlot::DatumX => ("Datum X", None),
        ExpressionSlot::DatumY => ("Datum Y", None),
        ExpressionSlot::DatumZ => ("Datum Z", None),
        ExpressionSlot::ScaleX => ("Scale X", None),
        ExpressionSlot::ScaleY => ("Scale Y", None),
        ExpressionSlot::ScaleZ => ("Scale Z", None),
        ExpressionSlot::PatternOffset => ("Start offset", None),
        ExpressionSlot::TextHeight { curve } | ExpressionSlot::TextAngle { curve } => {
            let field = if matches!(slot, ExpressionSlot::TextHeight { .. }) {
                "height"
            } else {
                "angle"
            };
            if let Some(row) = source.objects.iter().find(|r| r.id == object)
                && let ObjectPayload::Sketch(sketch) = &row.payload
            {
                let labels = ferritecad_document::SketchLabels::new(sketch, source.sketch_units);
                return format!("{} {field}", labels.curve(curve));
            }
            return format!("Text {field}");
        }
        ExpressionSlot::ExtrudeDistance => ("Extrude distance", None),
        ExpressionSlot::ExtrudeEndOffset => ("Extrude end offset", None),
        ExpressionSlot::DatumAngle => ("Datum plane angle", None),
        ExpressionSlot::DatumOffset => ("Datum plane offset", None),
        ExpressionSlot::FilletRadius => ("Fillet radius", None),
        ExpressionSlot::FilletEndRadius => ("Fillet end radius", None),
        ExpressionSlot::RibThickness => ("Rib thickness", None),
        ExpressionSlot::RibDraft => ("Rib draft", None),
        ExpressionSlot::BossDiameter => ("Boss diameter", None),
        ExpressionSlot::BossBore => ("Boss bore", None),
        ExpressionSlot::BossDraft => ("Boss draft", None),
        ExpressionSlot::BossFillet => ("Boss fillet", None),
        ExpressionSlot::BossHeight => ("Boss height", None),
        ExpressionSlot::HoleDiameter => ("Hole diameter", None),
        ExpressionSlot::HoleDepth => ("Hole depth", None),
        ExpressionSlot::HoleTipAngle => ("Hole tip angle", None),
        ExpressionSlot::HoleHeadDiameter => ("Hole head diameter", None),
        ExpressionSlot::HoleHeadDepth => ("Hole head depth", None),
        ExpressionSlot::HoleHeadAngle => ("Hole head angle", None),
        ExpressionSlot::PatternCount => ("Pattern count", None),
        ExpressionSlot::PatternRowCount => ("Pattern row count", None),
        ExpressionSlot::PatternRowSpacing => ("Pattern row spacing", None),
        ExpressionSlot::PatternSpacing => ("Pattern spacing", None),
        ExpressionSlot::PatternAngle => ("Pattern angle", None),
        ExpressionSlot::PipeDiameter => ("Pipe diameter", None),
        ExpressionSlot::PipeThickness => ("Wall thickness", None),
        ExpressionSlot::BendRadius => ("Bend radius", None),
        ExpressionSlot::PointRadius { point } => ("Bend radius", Some(point)),
        ExpressionSlot::PointX { point } => ("Point X", Some(point)),
        ExpressionSlot::PointY { point } => ("Point Y", Some(point)),
        ExpressionSlot::PointZ { point } => ("Point Z", Some(point)),
        ExpressionSlot::HelixPitch => ("Helix pitch", None),
        ExpressionSlot::HelixTurns => ("Helix turns", None),
        ExpressionSlot::MoveX => ("Move x", None),
        ExpressionSlot::MoveY => ("Move y", None),
        ExpressionSlot::MoveZ => ("Move z", None),
        ExpressionSlot::MoveAngle => ("Move angle", None),
        ExpressionSlot::DraftAngle => ("Draft angle", None),
        ExpressionSlot::MoveFacesDistance => ("Move faces distance", None),
        ExpressionSlot::SnapX => ("Snap X", None),
        ExpressionSlot::SnapY => ("Snap Y", None),
        ExpressionSlot::SnapDirection => ("Snap direction", None),
        ExpressionSlot::SnapLength => ("Snap length", None),
        ExpressionSlot::SnapThickness => ("Snap thickness", None),
        ExpressionSlot::SnapWidth => ("Snap width", None),
        ExpressionSlot::SnapReach => ("Snap reach", None),
        ExpressionSlot::SnapEntry => ("Snap entry", None),
        ExpressionSlot::SnapRelease => ("Snap release", None),
        ExpressionSlot::SnapClearance => ("Snap clearance", None),
        ExpressionSlot::SnapCount => ("Snap count", None),
        ExpressionSlot::SnapPitch => ("Snap pitch", None),
        ExpressionSlot::GridSize => ("Grid size", None),
        ExpressionSlot::GridWall => ("Grid wall", None),
        ExpressionSlot::GridMargin => ("Grid margin", None),
        ExpressionSlot::GridDepth => ("Grid depth", None),
        ExpressionSlot::JointCount => ("Joint count", None),
        ExpressionSlot::JointWidth => ("Joint width", None),
        ExpressionSlot::JointClearance => ("Joint clearance", None),
        ExpressionSlot::JointRadius => ("Joint radius", None),
        ExpressionSlot::LipHeight => ("Lip height", None),
        ExpressionSlot::LipThickness => ("Lip thickness", None),
        ExpressionSlot::LipClearance => ("Lip clearance", None),
        ExpressionSlot::LipDraft => ("Lip draft", None),
        ExpressionSlot::LipFillet => ("Lip fillet", None),
        ExpressionSlot::ShellThickness => ("Shell thickness", None),
        ExpressionSlot::ChamferDistance => ("Chamfer distance", None),
        ExpressionSlot::RevolveAngle => ("Revolve angle", None),
        ExpressionSlot::SketchCount { constraint } => ("Count", Some(constraint)),
        ExpressionSlot::SketchRows { constraint } => ("Rows", Some(constraint)),
        ExpressionSlot::SketchStepX { constraint } => ("X step", Some(constraint)),
        ExpressionSlot::SketchStepY { constraint } => ("Y step", Some(constraint)),
        ExpressionSlot::SketchStepAngle { constraint } => ("Angle step", Some(constraint)),
        ExpressionSlot::BoltDiameter { constraint } => ("Bolt circle diameter", Some(constraint)),
        ExpressionSlot::Distance { constraint } => ("Distance", Some(constraint)),
        ExpressionSlot::Radius { constraint } => ("Radius", Some(constraint)),
        ExpressionSlot::DirectedAngle { constraint } => ("Directed angle", Some(constraint)),
        ExpressionSlot::FixedX { constraint } => ("Fixed X", Some(constraint)),
        ExpressionSlot::FixedY { constraint } => ("Fixed Y", Some(constraint)),
    };
    let Some(id) = constraint else {
        return label.into();
    };
    if let Some(row) = source.objects.iter().find(|o| o.id == object)
        && let ObjectPayload::Sketch(sketch) = &row.payload
        && let Some(constraint) = sketch.constraints.iter().find(|c| c.id == id)
    {
        let labels =
            ferritecad_document::SketchLabels::from_parts(&sketch.curves, &[], source.sketch_units);
        return format!("{label} · {}", labels.rule(&constraint.rule));
    }
    format!("{label} – missing constraint")
}
