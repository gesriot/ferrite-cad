// SPDX-License-Identifier: MIT
#![allow(dead_code, clippy::panic)]

pub fn constraint_changes(
    document: &crate::Document,
    id: ferritecad_types::ObjectId,
    edits: &crate::SketchConstraintEdits,
) -> ferritecad_types::Result<Vec<crate::EditChange>> {
    let object = document
        .object(id)?
        .ok_or_else(|| ferritecad_types::CadError::input("fixture sketch is missing"))?;
    let crate::ObjectPayload::Sketch(sketch) = object.payload else {
        return Err(ferritecad_types::CadError::input(
            "fixture object is not a sketch",
        ));
    };
    crate::sketch_constraint_changes(id, &sketch, edits)
}
pub fn added_constraints(changes: &[crate::EditChange]) -> Vec<&crate::SketchConstraint> {
    changes
        .iter()
        .filter_map(|c| match c {
            crate::EditChange::AddConstraint { constraint, .. } => Some(constraint),
            crate::EditChange::AddParameter { .. }
            | crate::EditChange::SetParameter { .. }
            | crate::EditChange::RenameObject { .. }
            | crate::EditChange::RenameParameter { .. }
            | crate::EditChange::RemoveObject { .. }
            | crate::EditChange::SetSuppressed { .. }
            | crate::EditChange::SetRollback { .. }
            | crate::EditChange::SetExpressionText { .. }
            | crate::EditChange::SetSplit { .. }
            | crate::EditChange::Assembly(_)
            | crate::EditChange::SetSizes(_)
            | crate::EditChange::RemoveSizes { .. }
            | crate::EditChange::SetDrawing(_)
            | crate::EditChange::SetMaterial { .. }
            | crate::EditChange::SetMotion { .. }
            | crate::EditChange::AddStep { .. }
            | crate::EditChange::ReplaceStep { .. }
            | crate::EditChange::SetCopySource { .. }
            | crate::EditChange::SetCombineTools { .. }
            | crate::EditChange::SetKeepTools { .. }
            | crate::EditChange::SetKeepSelection { .. }
            | crate::EditChange::AddDatumPoint { .. }
            | crate::EditChange::AddDatumAxis { .. }
            | crate::EditChange::AddDatumPlane { .. }
            | crate::EditChange::SetDatumPoint { .. }
            | crate::EditChange::SetDatumAxis { .. }
            | crate::EditChange::SetDatumPlane { .. }
            | crate::EditChange::SetDatumFace { .. }
            | crate::EditChange::AddBody { .. }
            | crate::EditChange::SetRegions { .. }
            | crate::EditChange::SetLoftProfiles { .. }
            | crate::EditChange::SetLoftRuled { .. }
            | crate::EditChange::SetHelixHandedness { .. }
            | crate::EditChange::SetSweepProfile { .. }
            | crate::EditChange::SetPipe { .. }
            | crate::EditChange::SetSweepPath { .. }
            | crate::EditChange::SetHelixAxis { .. }
            | crate::EditChange::SetOperation { .. }
            | crate::EditChange::SetReversed { .. }
            | crate::EditChange::SetRevolveAxis { .. }
            | crate::EditChange::SetRevolveExtent { .. }
            | crate::EditChange::AddSketch { .. }
            | crate::EditChange::AddFeature { .. }
            | crate::EditChange::SetEdges { .. }
            | crate::EditChange::SetFilletVariable { .. }
            | crate::EditChange::SetHoleExtent { .. }
            | crate::EditChange::SetThread { .. }
            | crate::EditChange::SetSnapStyle { .. }
            | crate::EditChange::SetGridOptions { .. }
            | crate::EditChange::SetHoleScrew { .. }
            | crate::EditChange::SetHoleHead { .. }
            | crate::EditChange::SetRib { .. }
            | crate::EditChange::SetBoss { .. }
            | crate::EditChange::SetHoleDirection { .. }
            | crate::EditChange::SetDraftDirection { .. }
            | crate::EditChange::SetDraftPlane { .. }
            | crate::EditChange::SetPatternSource { .. }
            | crate::EditChange::SetPatternSecond { .. }
            | crate::EditChange::SetPatternGeometry { .. }
            | crate::EditChange::SetShellDirection { .. }
            | crate::EditChange::SetFaces { .. }
            | crate::EditChange::SetEndCondition { .. }
            | crate::EditChange::SetExpression { .. }
            | crate::EditChange::ReplaceProjection { .. }
            | crate::EditChange::DetachProjection { .. }
            | crate::EditChange::AddCurve { .. }
            | crate::EditChange::TrimCurve { .. }
            | crate::EditChange::ExtendCurve { .. }
            | crate::EditChange::FilletCorner { .. }
            | crate::EditChange::ChamferCorner { .. }
            | crate::EditChange::MirrorCurves { .. }
            | crate::EditChange::OffsetCurves { .. }
            | crate::EditChange::RemoveCurve { .. }
            | crate::EditChange::SetConstruction { .. }
            | crate::EditChange::SetCurveGeometry { .. }
            | crate::EditChange::SetReference { .. }
            | crate::EditChange::RemoveConstraint { .. } => None,
        })
        .collect()
}

pub fn vertex_changes(
    document: &crate::Document,
    id: ferritecad_types::ObjectId,
    vertices: &[crate::SketchVertex],
) -> ferritecad_types::Result<Vec<crate::EditChange>> {
    let object = document.object(id)?.expect("fixture sketch");
    let crate::ObjectPayload::Sketch(sketch) = object.payload else {
        panic!("fixture sketch")
    };
    crate::move_sketch_vertices(id, &sketch, vertices)
}
