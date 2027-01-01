// SPDX-License-Identifier: MIT
use ferritecad_document::{ExpressionSlot, ObjectPayload};
use ferritecad_types::{Dimension, ObjectId};
use ferritecad_ui::{Language, Text};

use crate::language::tr;
use crate::sketch_facts::Source;

pub(super) fn value(
    units: ferritecad_document::SketchUnits,
    value: f64,
    dimension: Dimension,
    lang: Language,
) -> String {
    match dimension {
        Dimension::Length => units.length(value),
        Dimension::Angle => units.angle(value),
        Dimension::Scalar => value.to_string(),
        // Dimension is non-exhaustive; never assign an unknown dimension a known unit.
        _ => tr!(lang, "Unsupported dimension").into(),
    }
}

/// The same slot words in Values and in the list of parameter consumers.
pub(super) fn slot(
    source: &Source,
    object: ObjectId,
    slot: ExpressionSlot,
    lang: Language,
) -> String {
    let (label, constraint) = match slot {
        ExpressionSlot::DatumX => (tr!(lang, "Datum X"), None),
        ExpressionSlot::DatumY => (tr!(lang, "Datum Y"), None),
        ExpressionSlot::DatumZ => (tr!(lang, "Datum Z"), None),
        ExpressionSlot::ScaleX => (tr!(lang, "Scale X"), None),
        ExpressionSlot::ScaleY => (tr!(lang, "Scale Y"), None),
        ExpressionSlot::ScaleZ => (tr!(lang, "Scale Z"), None),
        ExpressionSlot::PatternOffset => (tr!(lang, "Start offset"), None),
        ExpressionSlot::TextHeight { curve } | ExpressionSlot::TextAngle { curve } => {
            let field = if matches!(slot, ExpressionSlot::TextHeight { .. }) {
                Text::new("height", "высота").get(lang)
            } else {
                Text::new("angle", "угол").get(lang)
            };
            if let Some(row) = source.objects.iter().find(|r| r.id == object)
                && let ObjectPayload::Sketch(sketch) = &row.payload
            {
                let labels = ferritecad_document::SketchLabels::new(sketch, source.sketch_units);
                return format!(
                    "{} {field}",
                    crate::language::messages::sketch(lang, labels.curve(curve))
                );
            }
            return format!("{} {field}", tr!(lang, "Text"));
        }
        ExpressionSlot::ExtrudeDistance => (tr!(lang, "Extrude distance"), None),
        ExpressionSlot::ExtrudeEndOffset => (tr!(lang, "Extrude end offset"), None),
        ExpressionSlot::DatumAngle => (tr!(lang, "Datum plane angle"), None),
        ExpressionSlot::DatumOffset => (tr!(lang, "Datum plane offset"), None),
        ExpressionSlot::FilletRadius => (tr!(lang, "Fillet radius"), None),
        ExpressionSlot::FilletEndRadius => (tr!(lang, "Fillet end radius"), None),
        ExpressionSlot::RibThickness => (tr!(lang, "Rib thickness"), None),
        ExpressionSlot::RibDraft => (tr!(lang, "Rib draft"), None),
        ExpressionSlot::BossDiameter => (tr!(lang, "Boss diameter"), None),
        ExpressionSlot::BossBore => (tr!(lang, "Boss bore"), None),
        ExpressionSlot::BossDraft => (tr!(lang, "Boss draft"), None),
        ExpressionSlot::BossFillet => (tr!(lang, "Boss fillet"), None),
        ExpressionSlot::BossHeight => (tr!(lang, "Boss height"), None),
        ExpressionSlot::HoleDiameter => (tr!(lang, "Hole diameter"), None),
        ExpressionSlot::HoleDepth => (tr!(lang, "Hole depth"), None),
        ExpressionSlot::HoleTipAngle => (tr!(lang, "Hole tip angle"), None),
        ExpressionSlot::HoleHeadDiameter => (tr!(lang, "Hole head diameter"), None),
        ExpressionSlot::HoleHeadDepth => (tr!(lang, "Hole head depth"), None),
        ExpressionSlot::HoleHeadAngle => (tr!(lang, "Hole head angle"), None),
        ExpressionSlot::PatternCount => (tr!(lang, "Pattern count"), None),
        ExpressionSlot::PatternRowCount => (tr!(lang, "Pattern row count"), None),
        ExpressionSlot::PatternRowSpacing => (tr!(lang, "Pattern row spacing"), None),
        ExpressionSlot::PatternSpacing => (tr!(lang, "Pattern spacing"), None),
        ExpressionSlot::PatternAngle => (tr!(lang, "Pattern angle"), None),
        ExpressionSlot::PipeDiameter => (tr!(lang, "Pipe diameter"), None),
        ExpressionSlot::PipeThickness => (tr!(lang, "Wall thickness"), None),
        ExpressionSlot::BendRadius => (tr!(lang, "Bend radius"), None),
        ExpressionSlot::PointRadius { point } => (tr!(lang, "Bend radius"), Some(point)),
        ExpressionSlot::PointX { point } => (tr!(lang, "Point X"), Some(point)),
        ExpressionSlot::PointY { point } => (tr!(lang, "Point Y"), Some(point)),
        ExpressionSlot::PointZ { point } => (tr!(lang, "Point Z"), Some(point)),
        ExpressionSlot::HelixPitch => (tr!(lang, "Helix pitch"), None),
        ExpressionSlot::HelixTurns => (tr!(lang, "Helix turns"), None),
        ExpressionSlot::MoveX => (tr!(lang, "Move x"), None),
        ExpressionSlot::MoveY => (tr!(lang, "Move y"), None),
        ExpressionSlot::MoveZ => (tr!(lang, "Move z"), None),
        ExpressionSlot::MoveAngle => (tr!(lang, "Move angle"), None),
        ExpressionSlot::DraftAngle => (tr!(lang, "Draft angle"), None),
        ExpressionSlot::MoveFacesDistance => (tr!(lang, "Move faces distance"), None),
        ExpressionSlot::SnapX => (tr!(lang, "Snap X"), None),
        ExpressionSlot::SnapY => (tr!(lang, "Snap Y"), None),
        ExpressionSlot::SnapDirection => (tr!(lang, "Snap direction"), None),
        ExpressionSlot::SnapLength => (tr!(lang, "Snap length"), None),
        ExpressionSlot::SnapThickness => (tr!(lang, "Snap thickness"), None),
        ExpressionSlot::SnapWidth => (tr!(lang, "Snap width"), None),
        ExpressionSlot::SnapReach => (tr!(lang, "Snap reach"), None),
        ExpressionSlot::SnapEntry => (tr!(lang, "Snap entry"), None),
        ExpressionSlot::SnapRelease => (tr!(lang, "Snap release"), None),
        ExpressionSlot::SnapClearance => (tr!(lang, "Snap clearance"), None),
        ExpressionSlot::SnapCount => (tr!(lang, "Snap count"), None),
        ExpressionSlot::SnapPitch => (tr!(lang, "Snap pitch"), None),
        ExpressionSlot::GridSize => (tr!(lang, "Grid size"), None),
        ExpressionSlot::GridWall => (tr!(lang, "Grid wall"), None),
        ExpressionSlot::GridMargin => (tr!(lang, "Grid margin"), None),
        ExpressionSlot::GridDepth => (tr!(lang, "Grid depth"), None),
        ExpressionSlot::JointCount => (tr!(lang, "Joint count"), None),
        ExpressionSlot::JointWidth => (tr!(lang, "Joint width"), None),
        ExpressionSlot::JointClearance => (tr!(lang, "Joint clearance"), None),
        ExpressionSlot::JointRadius => (tr!(lang, "Joint radius"), None),
        ExpressionSlot::LipHeight => (tr!(lang, "Lip height"), None),
        ExpressionSlot::LipThickness => (tr!(lang, "Lip thickness"), None),
        ExpressionSlot::LipClearance => (tr!(lang, "Lip clearance"), None),
        ExpressionSlot::LipDraft => (tr!(lang, "Lip draft"), None),
        ExpressionSlot::LipFillet => (tr!(lang, "Lip fillet"), None),
        ExpressionSlot::ShellThickness => (tr!(lang, "Shell thickness"), None),
        ExpressionSlot::ChamferDistance => (tr!(lang, "Chamfer distance"), None),
        ExpressionSlot::RevolveAngle => (tr!(lang, "Revolve angle"), None),
        ExpressionSlot::SketchCount { constraint } => (tr!(lang, "Count"), Some(constraint)),
        ExpressionSlot::SketchRows { constraint } => (tr!(lang, "Rows"), Some(constraint)),
        ExpressionSlot::SketchStepX { constraint } => (tr!(lang, "X step"), Some(constraint)),
        ExpressionSlot::SketchStepY { constraint } => (tr!(lang, "Y step"), Some(constraint)),
        ExpressionSlot::SketchStepAngle { constraint } => (
            Text::new("Angle step", "Угловой шаг").get(lang),
            Some(constraint),
        ),
        ExpressionSlot::BoltDiameter { constraint } => (
            Text::new("Bolt circle diameter", "Диаметр окружности").get(lang),
            Some(constraint),
        ),
        ExpressionSlot::Distance { constraint } => (tr!(lang, "Distance"), Some(constraint)),
        ExpressionSlot::Radius { constraint } => (tr!(lang, "Radius"), Some(constraint)),
        ExpressionSlot::DirectedAngle { constraint } => (
            Text::new("Directed angle", "Направленный угол").get(lang),
            Some(constraint),
        ),
        ExpressionSlot::FixedX { constraint } => {
            (Text::new("Fixed X", "Фикс. X").get(lang), Some(constraint))
        }
        ExpressionSlot::FixedY { constraint } => {
            (Text::new("Fixed Y", "Фикс. Y").get(lang), Some(constraint))
        }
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
        return format!(
            "{label} · {}",
            crate::language::messages::sketch(lang, &labels.rule(&constraint.rule))
        );
    }
    let missing = Text::new("missing constraint", "отсутствующее ограничение").get(lang);
    format!("{label} – {missing}")
}
