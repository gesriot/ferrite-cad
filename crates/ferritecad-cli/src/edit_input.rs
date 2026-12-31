// SPDX-License-Identifier: MIT
use ferritecad_document::{
    EditChange, Expression, ExpressionSlot, Point2, SketchConstraint, SketchConstraintRule,
    SketchGeometry, SketchPointRef, SketchPointSelector, SketchSegmentRef, SketchTangency,
};
use ferritecad_document::{
    HoleExtent, HoleHead, HoleTip, PatternAxis, PatternDirection, PatternGeometry, PatternPlane,
    PatternSource, PatternTransform, SolidOperation,
};
use ferritecad_types::{CadError, Dimension, ObjectId, Quantity, Result, StableEntityId, Unit};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Change {
    AddDatumPoint {
        object: ObjectId,
        name: Option<String>,
        point: PointDefinition,
    },
    SetDatumPoint {
        object: ObjectId,
        point: PointDefinition,
    },
    AddDatumAxis {
        object: ObjectId,
        name: Option<String>,
        axis: AxisDefinition,
    },
    SetDatumAxis {
        object: ObjectId,
        axis: AxisDefinition,
    },
    SetRib {
        object: ObjectId,
        side: ferritecad_document::RibSide,
    },
    SetBoss {
        object: ObjectId,
        extent: BossEnd,
        reversed: bool,
    },
    RemoveSizes {
        object: ObjectId,
    },
    SetSizes {
        table: Box<ferritecad_document::SizeTable>,
    },
    SetDrawing {
        sheet: Box<ferritecad_document::DrawingSheet>,
    },
    SetMaterial {
        object: ObjectId,
        #[serde(deserialize_with = "Option::deserialize")]
        material: Option<ferritecad_types::Material>,
    },
    SetSplit {
        object: ObjectId,
        plane: PlaneInput,
        side: ferritecad_document::SplitSide,
    },
    SetMotion {
        object: ObjectId,
        motion: MotionInput,
    },
    AddStep {
        object: ObjectId,
        name: Option<String>,
        file: std::path::PathBuf,
        #[serde(default)]
        as_bodies: bool,
    },
    MakeStepBodies {
        object: ObjectId,
    },
    ReplaceStep {
        object: ObjectId,
        file: std::path::PathBuf,
    },
    SetCopySource {
        object: ObjectId,
        source: ferritecad_document::CopySource,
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
        selection: Keep,
    },
    AddDatumPlane {
        object: ObjectId,
        name: Option<String>,
        plane: Plane,
    },
    SetDatumPlane {
        object: ObjectId,
        plane: Plane,
    },
    SetDatumFace {
        object: ObjectId,
        face: Reference,
    },
    AddBody {
        object: ObjectId,
        name: Option<String>,
        feature_object: ObjectId,
        feature_name: Option<String>,
        feature: Feature,
    },
    SetFilletVariable {
        object: ObjectId,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        variable: Option<Variable>,
    },
    SetEdges {
        object: ObjectId,
        edges: Vec<Reference>,
    },
    SetHoleExtent {
        object: ObjectId,
        extent: HoleExtent<Measure>,
    },
    SetSnapStyle {
        object: ObjectId,
        style: ferritecad_document::SnapStyle,
    },
    SetGridOptions {
        object: ObjectId,
        cell: ferritecad_document::CellShape,
        through: bool,
    },
    SetThread {
        object: ObjectId,
        spec: ferritecad_document::ThreadSpec,
    },
    SetHoleScrew {
        object: ObjectId,
        screw: Option<ferritecad_document::Screw>,
        #[serde(default)]
        recess: ferritecad_document::Recess,
    },
    SetHoleHead {
        object: ObjectId,
        head: HoleHead<Measure>,
    },
    SetHoleDirection {
        object: ObjectId,
        reversed: bool,
    },
    SetPatternSource {
        object: ObjectId,
        source: PatternSource,
    },
    SetPatternSecond {
        object: ObjectId,
        second: Option<RowsInput>,
    },
    SetPatternGeometry {
        object: ObjectId,
        geometry: Placement,
    },
    SetDraftPlane {
        object: ObjectId,
        plane: ObjectId,
    },
    SetDraftDirection {
        object: ObjectId,
        reversed: bool,
    },
    SetShellDirection {
        object: ObjectId,
        direction: ferritecad_document::ShellDirection,
    },
    SetFaces {
        object: ObjectId,
        faces: Vec<Reference>,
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
        section: ferritecad_document::PipeSection<Measure>,
        path: PathInput,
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
    SetHelixAxis {
        object: ObjectId,
        axis: ferritecad_document::RevolveAxis,
    },
    SetHelixHandedness {
        object: ObjectId,
        left_handed: bool,
    },
    SetOperation {
        object: ObjectId,
        operation: ferritecad_document::SolidOperation,
    },
    SetReversed {
        object: ObjectId,
        reversed: bool,
    },
    SetRevolveAxis {
        object: ObjectId,
        axis: ferritecad_document::RevolveAxis,
    },
    SetRevolveExtent {
        object: ObjectId,
        extent: TurnInput,
    },
    AddSketch {
        object: ObjectId,
        name: Option<String>,
        plane: ObjectId,
        curves: Vec<Curve>,
        constraints: Vec<Constraint>,
    },
    AddFeature {
        object: ObjectId,
        body: ObjectId,
        name: Option<String>,
        feature: Feature,
    },
    SetEndCondition {
        object: ObjectId,
        end_condition: End,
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
    SetSuppressed {
        object: ObjectId,
        suppressed: bool,
    },
    SetRollback {
        object: ObjectId,
        feature: ObjectId,
    },
    ClearRollback {
        object: ObjectId,
    },
    SetExpression {
        object: ObjectId,
        slot: ExpressionSlot,
        #[serde(default, deserialize_with = "present")]
        value: Option<f64>,
        #[serde(default, deserialize_with = "present")]
        unit: Option<String>,
        #[serde(default, deserialize_with = "present")]
        expression: Option<String>,
    },
    AddProjection {
        sketch: ObjectId,
        curve: StableEntityId,
        result: ObjectId,
        entity: Reference,
        construction: Option<bool>,
    },
    ReplaceProjection {
        sketch: ObjectId,
        curve: StableEntityId,
        result: ObjectId,
        entity: Reference,
    },
    DetachProjection {
        sketch: ObjectId,
        curve: StableEntityId,
    },
    AddSlot {
        sketch: ObjectId,
        first: Point,
        second: Point,
        width: Number,
    },
    AddPolygon {
        sketch: ObjectId,
        center: Point,
        point: Point,
        sides: u8,
        circumscribed: bool,
    },
    AddCurve {
        sketch: ObjectId,
        curve: Curve,
    },
    TrimCurve {
        sketch: ObjectId,
        curve: StableEntityId,
        point: Point,
    },
    ExtendCurve {
        sketch: ObjectId,
        curve: StableEntityId,
        end: SketchPointSelector,
    },
    FilletCorner {
        sketch: ObjectId,
        a: PointRef,
        b: PointRef,
        radius: Number,
        parameter: Option<String>,
    },
    ChamferCorner {
        sketch: ObjectId,
        a: PointRef,
        b: PointRef,
        distance: Number,
        second: Option<Number>,
    },
    MirrorCurves {
        sketch: ObjectId,
        curves: Vec<StableEntityId>,
        axis: StableEntityId,
    },
    OffsetCurves {
        sketch: ObjectId,
        curves: Vec<StableEntityId>,
        distance: Number,
        side: ferritecad_document::OffsetSide,
        keep_distance: Option<String>,
    },
    RemoveCurve {
        sketch: ObjectId,
        curve: StableEntityId,
    },
    SetConstruction {
        sketch: ObjectId,
        curve: StableEntityId,
        construction: bool,
    },
    SetCurveGeometry {
        sketch: ObjectId,
        curve: StableEntityId,
        geometry: Geometry,
    },
    AddConstraint {
        sketch: ObjectId,
        constraint: Constraint,
    },
    SetReference {
        sketch: ObjectId,
        constraint: StableEntityId,
        reference: bool,
    },
    RemoveConstraint {
        sketch: ObjectId,
        constraint: StableEntityId,
    },
    RenameAssembly {
        id: ObjectId,
        name: String,
    },
    RemoveAssembly {
        id: ObjectId,
    },
    AddComponent {
        id: ObjectId,
        name: Option<String>,
        source: ComponentSourceInput,
    },
    UpdateComponent {
        component: ObjectId,
        file: Option<std::path::PathBuf>,
        body: Option<ObjectId>,
    },
    RemoveComponent {
        component: ObjectId,
    },
    AddInstance {
        id: ferritecad_types::OccurrenceId,
        component: ObjectId,
        name: Option<String>,
        placement: Option<[[f64; 4]; 3]>,
        #[serde(default)]
        grounded: bool,
        #[serde(default = "default_true")]
        visible: bool,
    },
    MoveInstance {
        instance: ferritecad_types::OccurrenceId,
        placement: Option<[[f64; 4]; 3]>,
        delta: Option<[[f64; 4]; 3]>,
        grounded: Option<bool>,
        visible: Option<bool>,
        name: Option<String>,
    },
    RemoveInstance {
        instance: ferritecad_types::OccurrenceId,
    },
    AddMate {
        mate: Box<MateInput>,
    },
    UpdateMate {
        mate: ObjectId,
        name: Option<String>,
        mate_kind: Option<ferritecad_document::MateKind>,
        first: Option<MateEndInput>,
        second: Option<MateEndInput>,
        offset: Option<Number>,
        slide_x: Option<Number>,
        slide_y: Option<Number>,
        angle: Option<Number>,
        flipped: Option<bool>,
        #[serde(default, deserialize_with = "present")]
        linear_limits: Option<Option<LimitsInput>>,
        #[serde(default, deserialize_with = "present")]
        angular_limits: Option<Option<LimitsInput>>,
    },
    RemoveMate {
        mate: ObjectId,
    },
}

fn default_true() -> bool {
    true
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> std::result::Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

impl Change {
    pub(super) fn into_edits(
        self,
        document: &ferritecad_document::Document,
        mut project: impl FnMut(ObjectId, ferritecad_document::Projection) -> Result<SketchGeometry>,
    ) -> Result<Vec<EditChange>> {
        use ferritecad_document::SketchProfile;
        let insert = |sketch, profile: SketchProfile| {
            let mut edits: Vec<_> = profile
                .curves
                .into_iter()
                .filter(|c| !c.construction || ferritecad_eval::solver_available())
                .map(|curve| EditChange::AddCurve { sketch, curve })
                .collect();
            if ferritecad_eval::solver_available() {
                edits.extend(
                    profile
                        .constraints
                        .into_iter()
                        .map(|constraint| EditChange::AddConstraint { sketch, constraint }),
                );
            }
            Ok(edits)
        };
        Ok(vec![match self {
            Self::AddSlot {
                sketch,
                first,
                second,
                width,
            } => {
                return insert(
                    sketch,
                    SketchProfile::slot(
                        first.into_point()?,
                        second.into_point()?,
                        width.base(Dimension::Length)?,
                    )?,
                );
            }
            Self::AddPolygon {
                sketch,
                center,
                point,
                sides,
                circumscribed,
            } => {
                return insert(
                    sketch,
                    SketchProfile::polygon(
                        center.into_point()?,
                        point.into_point()?,
                        sides,
                        circumscribed,
                    )?,
                );
            }
            Self::RemoveSizes { object } => EditChange::RemoveSizes { object },
            Self::SetSizes { table } => EditChange::SetSizes(table),
            Self::SetDrawing { sheet } => EditChange::SetDrawing(sheet),
            Self::SetMaterial { object, material } => EditChange::SetMaterial { object, material },
            Self::SetSplit {
                object,
                plane,
                side,
            } => EditChange::SetSplit {
                object,
                plane: plane.read()?,
                side,
            },
            Self::SetMotion { object, motion } => EditChange::SetMotion {
                object,
                motion: motion.read()?,
            },
            Self::AddStep { .. } | Self::MakeStepBodies { .. } | Self::ReplaceStep { .. } => {
                return Err(CadError::input("STEP edit needs its source"));
            }
            Self::SetCopySource { object, source } => EditChange::SetCopySource { object, source },
            Self::SetCombineTools { object, tools } => {
                EditChange::SetCombineTools { object, tools }
            }
            Self::SetKeepTools { object, keep_tools } => {
                EditChange::SetKeepTools { object, keep_tools }
            }
            Self::SetKeepSelection { object, selection } => EditChange::SetKeepSelection {
                object,
                selection: selection.into_selection()?,
            },
            Self::AddDatumAxis { object, name, axis } => EditChange::AddDatumAxis {
                object,
                name,
                axis: axis.read()?,
            },
            Self::SetDatumAxis { object, axis } => EditChange::SetDatumAxis {
                object,
                axis: axis.read()?,
            },
            Self::AddDatumPoint {
                object,
                name,
                point,
            } => EditChange::AddDatumPoint {
                object,
                name,
                point: point.read()?,
            },
            Self::SetDatumPoint { object, point } => EditChange::SetDatumPoint {
                object,
                point: point.read()?,
            },
            Self::AddDatumPlane {
                object,
                name,
                plane,
            } => EditChange::AddDatumPlane {
                object,
                name,
                plane: plane.into_plane()?,
            },
            Self::SetDatumPlane { object, plane } => EditChange::SetDatumPlane {
                object,
                plane: plane.into_plane()?,
            },
            Self::SetDatumFace { object, face } => EditChange::SetDatumFace {
                object,
                face: face.into_reference()?,
            },
            Self::AddBody {
                object,
                name,
                feature_object,
                feature_name,
                feature,
            } => EditChange::AddBody {
                object,
                name,
                feature_object,
                feature_name,
                feature: feature.into_feature(SolidOperation::NewBody)?,
            },
            Self::SetFilletVariable { object, variable } => EditChange::SetFilletVariable {
                object,
                variable: variable.map(Variable::into_variable).transpose()?,
            },
            Self::SetEdges { object, edges } => EditChange::SetEdges {
                object,
                edges: edges
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
            },
            Self::SetHoleExtent { object, extent } => EditChange::SetHoleExtent {
                object,
                extent: hole_extent(extent)?,
            },
            Self::SetSnapStyle { object, style } => EditChange::SetSnapStyle { object, style },
            Self::SetGridOptions {
                object,
                cell,
                through,
            } => EditChange::SetGridOptions {
                object,
                cell,
                through,
            },
            Self::SetThread { object, spec } => EditChange::SetThread { object, spec },
            Self::SetHoleScrew {
                object,
                screw,
                recess,
            } => EditChange::SetHoleScrew {
                object,
                screw,
                recess,
            },
            Self::SetHoleHead { object, head } => EditChange::SetHoleHead {
                object,
                head: hole_head(head)?,
            },
            Self::SetRib { object, side } => EditChange::SetRib { object, side },
            Self::SetBoss {
                object,
                extent,
                reversed,
            } => EditChange::SetBoss {
                object,
                reversed,
                extent: extent.read()?,
            },
            Self::SetHoleDirection { object, reversed } => {
                EditChange::SetHoleDirection { object, reversed }
            }
            Self::SetPatternSource { object, source } => {
                EditChange::SetPatternSource { object, source }
            }
            Self::SetPatternSecond { object, second } => EditChange::SetPatternSecond {
                object,
                second: second.map(RowsInput::convert).transpose()?,
            },
            Self::SetPatternGeometry { object, geometry } => EditChange::SetPatternGeometry {
                object,
                geometry: geometry.convert()?,
            },
            Self::SetDraftPlane { object, plane } => EditChange::SetDraftPlane { object, plane },
            Self::SetDraftDirection { object, reversed } => {
                EditChange::SetDraftDirection { object, reversed }
            }
            Self::SetShellDirection { object, direction } => {
                EditChange::SetShellDirection { object, direction }
            }
            Self::SetFaces { object, faces } => EditChange::SetFaces {
                object,
                faces: faces
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
            },
            Self::SetRegions { object, regions } => EditChange::SetRegions { object, regions },
            Self::SetLoftProfiles { object, profiles } => {
                EditChange::SetLoftProfiles { object, profiles }
            }
            Self::SetLoftRuled { object, ruled } => EditChange::SetLoftRuled { object, ruled },
            Self::SetPipe {
                object,
                section,
                path,
            } => EditChange::SetPipe {
                object,
                section: pipe_section(section)?,
                path: path.read()?,
            },
            Self::SetSweepProfile { object, profile } => {
                EditChange::SetSweepProfile { object, profile }
            }
            Self::SetSweepPath { object, path } => EditChange::SetSweepPath { object, path },
            Self::SetHelixAxis { object, axis } => EditChange::SetHelixAxis { object, axis },
            Self::SetHelixHandedness {
                object,
                left_handed,
            } => EditChange::SetHelixHandedness {
                object,
                left_handed,
            },
            Self::SetOperation { object, operation } => {
                EditChange::SetOperation { object, operation }
            }
            Self::SetReversed { object, reversed } => EditChange::SetReversed { object, reversed },
            Self::SetRevolveAxis { object, axis } => EditChange::SetRevolveAxis { object, axis },
            Self::SetRevolveExtent { object, extent } => EditChange::SetRevolveExtent {
                object,
                extent: extent.into_extent()?,
            },
            Self::AddSketch {
                object,
                name,
                plane,
                curves,
                constraints,
            } => EditChange::AddSketch {
                object,
                name,
                sketch: ferritecad_document::Sketch {
                    plane,
                    curves: curves
                        .into_iter()
                        .map(Curve::into_curve)
                        .collect::<Result<_>>()?,
                    constraints: constraints
                        .into_iter()
                        .map(Constraint::into_constraint)
                        .collect::<Result<_>>()?,
                },
            },
            Self::AddFeature {
                object,
                body,
                name,
                feature,
            } => EditChange::AddFeature {
                object,
                body,
                name,
                feature: feature.into_feature(SolidOperation::Add)?,
            },
            Self::SetEndCondition {
                object,
                end_condition,
            } => EditChange::SetEndCondition {
                object,
                end_condition: end_condition.into_end()?,
            },
            Self::AddParameter {
                object,
                name,
                dimension,
                expression,
            } => EditChange::AddParameter {
                object,
                name,
                dimension,
                expression,
            },
            Self::SetParameter { object, expression } => {
                EditChange::SetParameter { object, expression }
            }
            Self::RenameObject { object, name } => EditChange::RenameObject { object, name },
            Self::RenameParameter { object, name } => EditChange::RenameParameter { object, name },
            Self::RemoveObject { object } => EditChange::RemoveObject { object },
            Self::SetSuppressed { object, suppressed } => {
                EditChange::SetSuppressed { object, suppressed }
            }
            Self::SetRollback { object, feature } => EditChange::SetRollback {
                object,
                feature: Some(feature),
            },
            Self::ClearRollback { object } => EditChange::SetRollback {
                object,
                feature: None,
            },
            Self::SetExpression {
                object,
                slot,
                value,
                unit,
                expression,
            } => match (value, unit, expression) {
                (Some(value), Some(unit), None) => EditChange::constant(
                    object,
                    slot,
                    Number { value, unit }.base(slot.dimension())?,
                )?,
                (None, None, Some(source)) => EditChange::SetExpressionText {
                    object,
                    slot,
                    source,
                },
                _ => {
                    return Err(CadError::input(
                        "supply either expression or both value and unit",
                    ));
                }
            },
            Self::AddProjection {
                sketch,
                curve,
                result,
                entity,
                construction,
            } => {
                let source = ferritecad_document::Projection {
                    result,
                    entity: entity.into_reference()?,
                };
                EditChange::AddCurve {
                    sketch,
                    curve: ferritecad_document::SketchCurve {
                        id: curve,
                        construction: construction.unwrap_or(true),
                        projection: Some(Box::new(source)),
                        geometry: project(sketch, source)?,
                    },
                }
            }
            Self::ReplaceProjection {
                sketch,
                curve,
                result,
                entity,
            } => {
                let source = ferritecad_document::Projection {
                    result,
                    entity: entity.into_reference()?,
                };
                EditChange::ReplaceProjection {
                    sketch,
                    curve,
                    source,
                    geometry: project(sketch, source)?,
                }
            }
            Self::DetachProjection { sketch, curve } => {
                EditChange::DetachProjection { sketch, curve }
            }
            Self::AddCurve { sketch, curve } => EditChange::AddCurve {
                sketch,
                curve: curve.into_curve()?,
            },
            Self::TrimCurve {
                sketch,
                curve,
                point,
            } => EditChange::TrimCurve {
                sketch,
                curve,
                point: point.into_point()?,
            },
            Self::ExtendCurve { sketch, curve, end } => {
                EditChange::ExtendCurve { sketch, curve, end }
            }
            Self::FilletCorner {
                sketch,
                a,
                b,
                radius,
                parameter,
            } => EditChange::FilletCorner {
                sketch,
                a: a.into(),
                b: b.into(),
                radius: radius.base(Dimension::Length)?,
                parameter,
            },
            Self::ChamferCorner {
                sketch,
                a,
                b,
                distance,
                second,
            } => EditChange::ChamferCorner {
                sketch,
                a: a.into(),
                b: b.into(),
                distance: distance.base(Dimension::Length)?,
                second: second.map(|n| n.base(Dimension::Length)).transpose()?,
            },
            Self::MirrorCurves {
                sketch,
                curves,
                axis,
            } => EditChange::MirrorCurves {
                sketch,
                curves,
                axis,
            },
            Self::OffsetCurves {
                sketch,
                curves,
                distance,
                side,
                keep_distance,
            } => EditChange::OffsetCurves {
                keep_distance,
                sketch,
                curves,
                distance: distance.base(Dimension::Length)?,
                side,
            },
            Self::RemoveCurve { sketch, curve } => EditChange::RemoveCurve { sketch, curve },
            Self::SetConstruction {
                sketch,
                curve,
                construction,
            } => EditChange::SetConstruction {
                sketch,
                curve,
                construction,
            },
            Self::SetCurveGeometry {
                sketch,
                curve,
                geometry: Geometry::Text(input),
            } => {
                let row = document
                    .object(sketch)?
                    .ok_or_else(|| CadError::input("Choose a sketch."))?;
                let ferritecad_document::ObjectPayload::Sketch(drawing) = row.payload else {
                    return Err(CadError::input("Choose a sketch."));
                };
                let old = drawing
                    .curves
                    .iter()
                    .find_map(|c| match &c.geometry {
                        SketchGeometry::Text { text, .. } if c.id == curve => Some(text.as_ref()),
                        _ => None,
                    })
                    .ok_or_else(|| CadError::input("Choose an existing text element."))?;
                EditChange::SetCurveGeometry {
                    sketch,
                    curve,
                    geometry: input.geometry(Some(old))?,
                }
            }
            Self::SetCurveGeometry {
                sketch,
                curve,
                geometry,
            } => EditChange::SetCurveGeometry {
                sketch,
                curve,
                geometry: geometry.into_geometry()?,
            },
            Self::AddConstraint { sketch, constraint } => EditChange::AddConstraint {
                sketch,
                constraint: constraint.into_constraint()?,
            },
            Self::SetReference {
                sketch,
                constraint,
                reference,
            } => EditChange::SetReference {
                sketch,
                constraint,
                reference,
            },
            Self::RemoveConstraint { sketch, constraint } => {
                EditChange::RemoveConstraint { sketch, constraint }
            }
            Self::RenameAssembly { id, name } => EditChange::Assembly(Box::new(
                ferritecad_document::AssemblyEdit::RenameAssembly { id, name },
            )),
            Self::RemoveAssembly { id } => EditChange::Assembly(Box::new(
                ferritecad_document::AssemblyEdit::RemoveAssembly { id },
            )),
            Self::AddComponent { id, name, source } => {
                let edit = match source {
                    ComponentSourceInput::LocalBody { body } => {
                        ferritecad_document::AssemblyEdit::AddLocalComponent { id, name, body }
                    }
                    ComponentSourceInput::StepDefinition {
                        import,
                        definition_key,
                    } => ferritecad_document::AssemblyEdit::AddStepComponent {
                        id,
                        name,
                        import,
                        definition_key,
                    },
                    ComponentSourceInput::ExternalPart { file, body } => {
                        let part = ferritecad_jobs::prepare_external_part(&file, body)?;
                        ferritecad_document::AssemblyEdit::AddExternalComponent {
                            id,
                            name,
                            part: Box::new(part),
                        }
                    }
                };
                EditChange::Assembly(Box::new(edit))
            }
            Self::UpdateComponent {
                component,
                file,
                body,
            } => {
                let part = ferritecad_jobs::update_external_part(
                    document,
                    component,
                    file.as_deref(),
                    body,
                )?;
                EditChange::Assembly(Box::new(
                    ferritecad_document::AssemblyEdit::UpdateExternalComponent {
                        component,
                        part: Box::new(part),
                    },
                ))
            }
            Self::RemoveComponent { component } => EditChange::Assembly(Box::new(
                ferritecad_document::AssemblyEdit::RemoveComponent { component },
            )),
            Self::AddInstance {
                id,
                component,
                name,
                placement,
                grounded,
                visible,
            } => {
                let placement = match placement {
                    Some(rows) => ferritecad_types::Transform::from_rows(rows)?,
                    None => ferritecad_types::Transform::IDENTITY,
                };
                EditChange::Assembly(Box::new(ferritecad_document::AssemblyEdit::AddInstance {
                    id,
                    component,
                    name,
                    placement,
                    grounded,
                    visible,
                }))
            }
            Self::MoveInstance {
                instance,
                placement,
                delta,
                grounded,
                visible,
                name,
            } => {
                let placement = placement
                    .map(ferritecad_types::Transform::from_rows)
                    .transpose()?;
                let delta = delta
                    .map(ferritecad_types::Transform::from_rows)
                    .transpose()?;
                EditChange::Assembly(Box::new(ferritecad_document::AssemblyEdit::MoveInstance {
                    instance,
                    placement,
                    delta,
                    grounded,
                    visible,
                    name,
                }))
            }
            Self::RemoveInstance { instance } => EditChange::Assembly(Box::new(
                ferritecad_document::AssemblyEdit::RemoveInstance { instance },
            )),
            Self::AddMate { mate } => {
                EditChange::Assembly(Box::new(ferritecad_document::AssemblyEdit::AddMate {
                    mate: Box::new(mate.into_mate()?),
                }))
            }
            Self::UpdateMate {
                mate,
                name,
                mate_kind,
                first,
                second,
                offset,
                slide_x,
                slide_y,
                angle,
                flipped,
                linear_limits,
                angular_limits,
            } => {
                let linear_limits = match linear_limits {
                    None => None,
                    Some(None) => Some(None),
                    Some(Some(lim)) => Some(Some(lim.into_limits(Dimension::Length)?)),
                };
                let angular_limits = match angular_limits {
                    None => None,
                    Some(None) => Some(None),
                    Some(Some(lim)) => Some(Some(lim.into_limits(Dimension::Angle)?)),
                };
                EditChange::Assembly(Box::new(ferritecad_document::AssemblyEdit::UpdateMate {
                    mate,
                    name,
                    kind: mate_kind,
                    first: first.map(MateEndInput::into_end).transpose()?,
                    second: second.map(MateEndInput::into_end).transpose()?,
                    offset_mm: offset.map(|n| n.base(Dimension::Length)).transpose()?,
                    slide_x_mm: slide_x.map(|n| n.base(Dimension::Length)).transpose()?,
                    slide_y_mm: slide_y.map(|n| n.base(Dimension::Length)).transpose()?,
                    angle_rad: angle.map(|n| n.base(Dimension::Angle)).transpose()?,
                    flipped,
                    linear_limits,
                    angular_limits,
                }))
            }
            Self::RemoveMate { mate } => {
                EditChange::Assembly(Box::new(ferritecad_document::AssemblyEdit::RemoveMate {
                    mate,
                }))
            }
        }])
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum ComponentSourceInput {
    LocalBody {
        body: ObjectId,
    },
    StepDefinition {
        import: ObjectId,
        definition_key: String,
    },
    ExternalPart {
        file: std::path::PathBuf,
        body: Option<ObjectId>,
    },
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum MateAnchorInput {
    CircleCenter { entity: Reference },
    Face { entity: Reference },
    Axis { entity: Reference },
    Point { entity: Reference },
}

impl MateAnchorInput {
    fn into_anchor(self) -> Result<ferritecad_document::MateAnchor> {
        Ok(match self {
            Self::CircleCenter { entity } => ferritecad_document::MateAnchor::CircleCenter {
                entity: entity.into_reference()?,
            },
            Self::Face { entity } => ferritecad_document::MateAnchor::Face {
                entity: entity.into_reference()?,
            },
            Self::Axis { entity } => ferritecad_document::MateAnchor::Axis {
                entity: entity.into_reference()?,
            },
            Self::Point { entity } => ferritecad_document::MateAnchor::Point {
                entity: entity.into_reference()?,
            },
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MateEndInput {
    instance: ferritecad_types::OccurrenceId,
    anchor: MateAnchorInput,
}

impl MateEndInput {
    fn into_end(self) -> Result<ferritecad_document::MateEnd> {
        Ok(ferritecad_document::MateEnd {
            instance: self.instance,
            anchor: self.anchor.into_anchor()?,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LimitsInput {
    min: Number,
    max: Number,
}

impl LimitsInput {
    fn into_limits(self, dimension: Dimension) -> Result<ferritecad_document::MateLimits> {
        ferritecad_document::MateLimits::new(self.min.base(dimension)?, self.max.base(dimension)?)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MateInput {
    id: ObjectId,
    name: String,
    kind: ferritecad_document::MateKind,
    first: MateEndInput,
    second: MateEndInput,
    offset: Option<Number>,
    slide_x: Option<Number>,
    slide_y: Option<Number>,
    angle: Option<Number>,
    #[serde(default)]
    flipped: bool,
    linear_limits: Option<LimitsInput>,
    angular_limits: Option<LimitsInput>,
}

impl MateInput {
    fn into_mate(self) -> Result<ferritecad_document::AssemblyMate> {
        Ok(ferritecad_document::AssemblyMate {
            id: self.id,
            name: self.name,
            kind: self.kind,
            first: self.first.into_end()?,
            second: self.second.into_end()?,
            offset_mm: self
                .offset
                .map(|n| n.base(Dimension::Length))
                .transpose()?
                .unwrap_or(0.0),
            slide_x_mm: self
                .slide_x
                .map(|n| n.base(Dimension::Length))
                .transpose()?
                .unwrap_or(0.0),
            slide_y_mm: self
                .slide_y
                .map(|n| n.base(Dimension::Length))
                .transpose()?
                .unwrap_or(0.0),
            angle_rad: self
                .angle
                .map(|n| n.base(Dimension::Angle))
                .transpose()?
                .unwrap_or(0.0),
            flipped: self.flipped,
            linear_limits: self
                .linear_limits
                .map(|l| l.into_limits(Dimension::Length))
                .transpose()?,
            angular_limits: self
                .angular_limits
                .map(|l| l.into_limits(Dimension::Angle))
                .transpose()?,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Number {
    value: f64,
    unit: String,
}
impl Number {
    fn base(self, dimension: Dimension) -> Result<f64> {
        let unit: Unit = self.unit.parse()?;
        if unit.dimension() != dimension {
            return Err(CadError::input(format!(
                "expected {dimension}, got {}",
                unit.dimension()
            )));
        }
        Ok(Quantity::new(self.value, unit)?.base_value())
    }
    fn expression(self, dimension: Dimension) -> Result<Expression> {
        Expression::constant(self.base(dimension)?)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Point {
    x: Number,
    y: Number,
}
impl Point {
    fn into_point(self) -> Result<Point2> {
        Point2::new(
            self.x.base(Dimension::Length)?,
            self.y.base(Dimension::Length)?,
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct InterpolationPoint {
    id: StableEntityId,
    at: Point,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Geometry {
    Text(Box<TextInput>),
    Spline {
        points: Vec<InterpolationPoint>,
        closed: bool,
    },
    Point {
        at: Point,
    },
    Line {
        start: Point,
        end: Point,
    },
    Ellipse {
        center: Point,
        semi_a: Number,
        semi_b: Number,
        angle: Number,
        trim: Option<[Number; 2]>,
    },
    Circle {
        center: Point,
        radius: Number,
    },
    Arc {
        center: Point,
        radius: Number,
        start_angle: Number,
        end_angle: Number,
    },
}
impl Geometry {
    fn into_geometry(self) -> Result<SketchGeometry> {
        Ok(match self {
            Self::Text(input) => input.geometry(None)?,
            Self::Spline { points, closed } => SketchGeometry::Spline {
                points: points
                    .into_iter()
                    .map(|p| {
                        Ok(ferritecad_document::SplinePoint {
                            id: p.id,
                            at: p.at.into_point()?,
                        })
                    })
                    .collect::<Result<_>>()?,
                closed,
            },
            Self::Point { at } => SketchGeometry::Point {
                at: at.into_point()?,
            },
            Self::Line { start, end } => SketchGeometry::Line {
                start: start.into_point()?,
                end: end.into_point()?,
            },
            Self::Ellipse {
                center,
                semi_a,
                semi_b,
                angle,
                trim,
            } => SketchGeometry::Ellipse {
                center: center.into_point()?,
                semi_a: semi_a.base(Dimension::Length)?,
                semi_b: semi_b.base(Dimension::Length)?,
                angle: angle.base(Dimension::Angle)?,
                trim: match trim {
                    Some([a, b]) => Some([a.base(Dimension::Angle)?, b.base(Dimension::Angle)?]),
                    None => None,
                },
            },
            Self::Circle { center, radius } => SketchGeometry::Circle {
                center: center.into_point()?,
                radius: radius.base(Dimension::Length)?,
            },
            Self::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => SketchGeometry::Arc {
                center: center.into_point()?,
                radius: radius.base(Dimension::Length)?,
                start_angle: start_angle.base(Dimension::Angle)?,
                end_angle: end_angle.base(Dimension::Angle)?,
            },
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PointRef {
    curve: StableEntityId,
    at: SketchPointSelector,
}
impl From<PointRef> for SketchPointRef {
    fn from(p: PointRef) -> Self {
        Self::new(p.curve, p.at)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Segment {
    from: PointRef,
    to: PointRef,
}
impl From<Segment> for SketchSegmentRef {
    fn from(s: Segment) -> Self {
        Self::new(s.from.into(), s.to.into())
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Constraint {
    id: StableEntityId,
    rule: Rule,
}
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum Tangency {
    SplineEnd {
        spline: PointRef,
        neighbour: PointRef,
    },
    Curves {
        curve_a: StableEntityId,
        curve_b: StableEntityId,
    },
    Ends {
        a: PointRef,
        b: PointRef,
    },
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Rule {
    Reference {
        measurement: ferritecad_document::ReferenceDimension,
    },
    RadiusDifference {
        source: StableEntityId,
        copy: StableEntityId,
        side: ferritecad_document::RadiusSide,
        distance: Measure,
    },
    PointLineDistance {
        point: PointRef,
        line: StableEntityId,
        side: ferritecad_document::LineSide,
        distance: Measure,
    },
    PointOnCurve {
        point: PointRef,
        curve: StableEntityId,
    },
    Tangent(Tangency),
    Symmetric {
        a: PointRef,
        b: PointRef,
        axis: Segment,
    },
    Midpoint {
        point: PointRef,
        segment: Segment,
    },
    Coincident {
        a: PointRef,
        b: PointRef,
    },
    Horizontal {
        a: PointRef,
        b: PointRef,
    },
    Vertical {
        a: PointRef,
        b: PointRef,
    },
    Fixed {
        point: PointRef,
        x: Number,
        y: Number,
    },
    Distance {
        a: PointRef,
        b: PointRef,
        distance: Number,
    },
    Radius {
        curve: StableEntityId,
        radius: Number,
    },
    EqualLength {
        a: Segment,
        b: Segment,
    },
    Parallel {
        a: Segment,
        b: Segment,
    },
    Perpendicular {
        a: Segment,
        b: Segment,
    },
    Collinear {
        a: Segment,
        b: Segment,
    },
    Pattern {
        pattern: PatternRule,
    },
    DirectedAngle {
        a: Segment,
        b: Segment,
        angle: Number,
    },
}
#[derive(Deserialize)]
#[serde(tag = "layout", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum PatternRule {
    Rectangular {
        sources: Vec<StableEntityId>,
        columns: Measure,
        rows: Measure,
        x_step: Measure,
        y_step: Measure,
    },
    Circular {
        sources: Vec<StableEntityId>,
        center: Point,
        center_point: Option<PointRef>,
        count: Measure,
        step: Option<Measure>,
    },
    BoltCircle {
        center: Point,
        center_point: Option<PointRef>,
        count: Measure,
        diameter: Measure,
    },
}
impl PatternRule {
    fn convert(self) -> Result<ferritecad_document::SketchPattern> {
        use ferritecad_document::SketchPattern as P;
        Ok(match self {
            Self::Rectangular {
                sources,
                columns,
                rows,
                x_step,
                y_step,
            } => P::Rectangular {
                sources,
                columns: columns.read(Dimension::Scalar)?,
                rows: rows.read(Dimension::Scalar)?,
                x_step: x_step.read(Dimension::Length)?,
                y_step: y_step.read(Dimension::Length)?,
            },
            Self::Circular {
                sources,
                center,
                center_point,
                count,
                step,
            } => P::Circular {
                sources,
                center: center.into_point()?,
                center_point: center_point.map(Into::into),
                count: count.read(Dimension::Scalar)?,
                step: step.map(|s| s.read(Dimension::Angle)).transpose()?,
            },
            Self::BoltCircle {
                center,
                center_point,
                count,
                diameter,
            } => P::BoltCircle {
                center: center.into_point()?,
                center_point: center_point.map(Into::into),
                count: count.read(Dimension::Scalar)?,
                diameter: diameter.read(Dimension::Length)?,
            },
        })
    }
}
impl Rule {
    fn into_rule(self) -> Result<SketchConstraintRule> {
        use SketchConstraintRule as R;
        Ok(match self {
            Self::Reference { measurement } => SketchConstraintRule::Reference { measurement },
            Self::Tangent(t) => R::Tangent(match t {
                Tangency::Curves { curve_a, curve_b } => {
                    SketchTangency::Curves { curve_a, curve_b }
                }
                Tangency::SplineEnd { spline, neighbour } => SketchTangency::SplineEnd {
                    spline: spline.into(),
                    neighbour: neighbour.into(),
                },
                Tangency::Ends { a, b } => SketchTangency::Ends {
                    a: a.into(),
                    b: b.into(),
                },
            }),
            Self::Pattern { pattern } => R::Pattern {
                pattern: pattern.convert()?,
            },
            Self::Symmetric { a, b, axis } => R::Symmetric {
                a: a.into(),
                b: b.into(),
                axis: axis.into(),
            },
            Self::Midpoint { point, segment } => R::Midpoint {
                point: point.into(),
                segment: segment.into(),
            },
            Self::RadiusDifference {
                source,
                copy,
                side,
                distance,
            } => R::RadiusDifference {
                source,
                copy,
                side,
                distance: distance.read(Dimension::Length)?,
            },
            Self::PointLineDistance {
                point,
                line,
                side,
                distance,
            } => R::PointLineDistance {
                point: point.into(),
                line,
                side,
                distance: distance.read(Dimension::Length)?,
            },
            Self::PointOnCurve { point, curve } => R::PointOnCurve {
                point: point.into(),
                curve,
            },
            Self::Coincident { a, b } => R::Coincident {
                a: a.into(),
                b: b.into(),
            },
            Self::Horizontal { a, b } => R::Horizontal {
                a: a.into(),
                b: b.into(),
            },
            Self::Vertical { a, b } => R::Vertical {
                a: a.into(),
                b: b.into(),
            },
            Self::Fixed { point, x, y } => R::Fixed {
                point: point.into(),
                x: x.expression(Dimension::Length)?,
                y: y.expression(Dimension::Length)?,
            },
            Self::Distance { a, b, distance } => R::Distance {
                a: a.into(),
                b: b.into(),
                distance: distance.expression(Dimension::Length)?,
            },
            Self::Radius { curve, radius } => R::Radius {
                curve,
                radius: radius.expression(Dimension::Length)?,
            },
            Self::EqualLength { a, b } => R::EqualLength {
                a: a.into(),
                b: b.into(),
            },
            Self::Parallel { a, b } => R::Parallel {
                a: a.into(),
                b: b.into(),
            },
            Self::Perpendicular { a, b } => R::Perpendicular {
                a: a.into(),
                b: b.into(),
            },
            Self::Collinear { a, b } => R::Collinear {
                a: a.into(),
                b: b.into(),
            },
            Self::DirectedAngle { a, b, angle } => R::DirectedAngle {
                a: a.into(),
                b: b.into(),
                angle: {
                    let radians = angle.base(Dimension::Angle)?;
                    // The two half-turn spellings name the same directed angle.
                    Expression::constant(if radians == -std::f64::consts::PI {
                        std::f64::consts::PI
                    } else {
                        radians
                    })?
                },
            },
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Curve {
    id: StableEntityId,
    construction: bool,
    geometry: Geometry,
}
impl Curve {
    fn into_curve(self) -> Result<ferritecad_document::SketchCurve> {
        Ok(ferritecad_document::SketchCurve {
            projection: None,
            id: self.id,
            construction: self.construction,
            geometry: self.geometry.into_geometry()?,
        })
    }
}
impl Constraint {
    fn into_constraint(self) -> Result<SketchConstraint> {
        Ok(SketchConstraint {
            id: self.id,
            rule: self.rule.into_rule()?,
        })
    }
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum End {
    Blind {
        distance: Number,
    },
    Symmetric {
        distance: Number,
    },
    ThroughAll,
    UpToNext,
    UpToFace {
        result: ObjectId,
        face: Reference,
        offset: Number,
    },
    UpToVertex {
        result: ObjectId,
        vertex: Reference,
    },
}
impl End {
    fn into_end(self) -> Result<ferritecad_document::EndCondition> {
        Ok(match self {
            Self::Blind { distance } => ferritecad_document::EndCondition::Blind {
                distance: distance.expression(Dimension::Length)?,
            },
            Self::Symmetric { distance } => ferritecad_document::EndCondition::Symmetric {
                distance: distance.expression(Dimension::Length)?,
            },
            Self::UpToNext => ferritecad_document::EndCondition::UpToNext,
            Self::ThroughAll => ferritecad_document::EndCondition::ThroughAll,
            Self::UpToFace {
                result,
                face,
                offset,
            } => ferritecad_document::EndCondition::UpToFace {
                result,
                face: face.into_reference()?,
                offset_mm: offset.expression(Dimension::Length)?,
            },
            Self::UpToVertex { result, vertex } => ferritecad_document::EndCondition::UpToVertex {
                result,
                vertex: vertex.into_reference()?,
            },
        })
    }
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Feature {
    Scale(Box<ScaleInput>),
    SplitBody {
        plane: PlaneInput,
        side: ferritecad_document::SplitSide,
    },
    MoveBody {
        motion: MotionInput,
    },
    StepBody {
        import: ObjectId,
        occurrence: ferritecad_types::OccurrenceId,
    },
    CopyBody {
        source: ferritecad_document::CopySource,
        motion: MotionInput,
    },
    Combine {
        tools: Vec<ObjectId>,
        operation: SolidOperation,
        #[serde(default)]
        keep_tools: bool,
    },
    KeepSolids {
        selection: Keep,
    },
    Extrude {
        profile: ObjectId,
        #[serde(default)]
        regions: Vec<StableEntityId>,
        end_condition: End,
        reversed: bool,
        operation: ferritecad_document::SolidOperation,
    },
    Pipe {
        section: ferritecad_document::PipeSection<Measure>,
        path: PathInput,
        operation: Option<SolidOperation>,
    },
    Sweep {
        profile: ObjectId,
        path: ObjectId,
        #[serde(default)]
        reversed: bool,
        operation: Option<SolidOperation>,
    },
    Helix {
        profile: ObjectId,
        axis: ferritecad_document::RevolveAxis,
        pitch: Measure,
        turns: Measure,
        #[serde(default)]
        left_handed: bool,
        #[serde(default)]
        reversed: bool,
        operation: Option<SolidOperation>,
    },
    /// Build a solid through the ordered sections.
    Loft {
        profiles: Vec<ObjectId>,
        #[serde(default)]
        ruled: bool,
        operation: ferritecad_document::SolidOperation,
    },
    Revolve {
        profile: ObjectId,
        #[serde(default)]
        regions: Vec<StableEntityId>,
        axis: ferritecad_document::RevolveAxis,
        extent: TurnInput,
        operation: ferritecad_document::SolidOperation,
    },
    Fillet {
        edges: Vec<Reference>,
        radius: Number,
        #[serde(default, deserialize_with = "present")]
        start: Option<Reference>,
        #[serde(default, deserialize_with = "present")]
        end_radius: Option<Measure>,
    },
    Chamfer {
        edges: Vec<Reference>,
        distance: Number,
    },
    Rib {
        sketch: ObjectId,
        thickness: Measure,
        draft: Measure,
        side: ferritecad_document::RibSide,
    },
    Boss {
        sketch: ObjectId,
        diameter: Measure,
        #[serde(default = "solid_bore")]
        bore: Measure,
        draft: Measure,
        fillet: Measure,
        extent: BossEnd,
        reversed: bool,
    },
    ScrewHole {
        sketch: ObjectId,
        #[serde(default)]
        reversed: bool,
        extent: HoleExtent<Measure>,
        screw: ferritecad_document::Screw,
        #[serde(default)]
        recess: ferritecad_document::Recess,
    },
    Hole {
        sketch: ObjectId,
        #[serde(default)]
        reversed: bool,
        diameter: Measure,
        extent: HoleExtent<Measure>,
        head: HoleHead<Measure>,
    },
    Pattern {
        source: PatternSource,
        transform: PatternInput,
    },
    Hook {
        faces: Vec<Reference>,
        style: ferritecad_document::SnapStyle,
        dimensions: Box<ferritecad_document::SnapDimensions<Measure>>,
    },
    Catch {
        faces: Vec<Reference>,
        hook: ObjectId,
    },
    Grid {
        faces: Vec<Reference>,
        cell: ferritecad_document::CellShape,
        through: bool,
        dimensions: ferritecad_document::GridDimensions<Measure>,
    },
    Fingers {
        faces: Vec<Reference>,
        dimensions: Box<ferritecad_document::JointDimensions<Measure>>,
    },
    Sockets {
        faces: Vec<Reference>,
        fingers: ObjectId,
    },
    Lip {
        faces: Vec<Reference>,
        dimensions: ferritecad_document::LipDimensions<Measure>,
    },
    Groove {
        faces: Vec<Reference>,
        lip: ObjectId,
    },
    Thread {
        faces: Vec<Reference>,
        spec: ferritecad_document::ThreadSpec,
    },
    DeleteFaces {
        faces: Vec<Reference>,
    },
    MoveFaces {
        faces: Vec<Reference>,
        distance: Measure,
    },
    Draft {
        faces: Vec<Reference>,
        plane: ObjectId,
        #[serde(default)]
        reversed: bool,
        angle: Measure,
    },
    Shell {
        #[serde(default)]
        direction: ferritecad_document::ShellDirection,
        faces: Vec<Reference>,
        thickness: Number,
    },
}
impl Feature {
    fn into_feature(
        self,
        default_operation: SolidOperation,
    ) -> Result<ferritecad_document::FeatureAddition> {
        use ferritecad_document::FeatureAddition as F;
        Ok(match self {
            Self::SplitBody { plane, side } => F::SplitBody {
                plane: plane.read()?,
                side,
            },
            Self::Scale(k) => F::MoveBody { motion: k.read()? },
            Self::MoveBody { motion } => F::MoveBody {
                motion: motion.read()?,
            },
            Self::StepBody { import, occurrence } => F::StepBody { import, occurrence },
            Self::CopyBody { source, motion } => F::CopyBody {
                source,
                motion: motion.read()?,
            },
            Self::Combine {
                tools,
                operation,
                keep_tools,
            } => F::Combine {
                tools,
                operation,
                keep_tools,
            },
            Self::KeepSolids { selection } => F::KeepSolids {
                selection: selection.into_selection()?,
            },
            Self::Extrude {
                profile,
                regions,
                end_condition,
                reversed,
                operation,
            } => F::Extrude {
                profile,
                regions,
                end_condition: end_condition.into_end()?,
                reversed,
                operation,
            },
            Self::Pipe {
                section,
                path,
                operation,
            } => F::Pipe {
                section: pipe_section(section)?,
                path: path.read()?,
                operation: operation.unwrap_or(default_operation),
            },
            Self::Sweep {
                profile,
                path,
                reversed,
                operation,
            } => F::Sweep {
                profile,
                path,
                reversed,
                operation: operation.unwrap_or(default_operation),
            },
            Self::Helix {
                profile,
                axis,
                pitch,
                turns,
                left_handed,
                reversed,
                operation,
            } => F::Helix {
                profile,
                axis,
                pitch: pitch.read(Dimension::Length)?,
                turns: turns.read(Dimension::Scalar)?,
                left_handed,
                reversed,
                operation: operation.unwrap_or(default_operation),
            },
            Self::Loft {
                profiles,
                ruled,
                operation,
            } => F::Loft {
                profiles,
                ruled,
                operation,
            },
            Self::Revolve {
                profile,
                regions,
                axis,
                extent,
                operation,
            } => F::Revolve {
                profile,
                regions,
                axis,
                extent: extent.into_extent()?,
                operation,
            },
            Self::Fillet {
                edges,
                radius,
                start,
                end_radius,
            } => F::Fillet {
                variable: match (start, end_radius) {
                    (None, None) => None,
                    (Some(start), Some(end_radius)) => {
                        Some(Variable { start, end_radius }.into_variable()?)
                    }
                    _ => {
                        return Err(CadError::input(
                            "a variable fillet needs both start and end_radius",
                        ));
                    }
                },
                edges: edges
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
                radius_mm: radius.expression(Dimension::Length)?,
            },
            Self::Chamfer { edges, distance } => F::Chamfer {
                edges: edges
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
                distance_mm: distance.expression(Dimension::Length)?,
            },
            Self::Rib {
                sketch,
                thickness,
                draft,
                side,
            } => F::Rib {
                sketch,
                thickness: thickness.read(Dimension::Length)?,
                draft: draft.read(Dimension::Angle)?,
                side,
            },
            Self::Boss {
                sketch,
                diameter,
                bore,
                draft,
                fillet,
                extent,
                reversed,
            } => F::Boss {
                sketch,
                diameter: diameter.read(Dimension::Length)?,
                bore: bore.read(Dimension::Length)?,
                draft: draft.read(Dimension::Angle)?,
                fillet: fillet.read(Dimension::Length)?,
                reversed,
                extent: extent.read()?,
            },
            Self::ScrewHole {
                sketch,
                reversed,
                extent,
                screw,
                recess,
            } => F::ScrewHole {
                sketch,
                reversed,
                extent: hole_extent(extent)?,
                screw,
                recess,
            },
            Self::Hole {
                sketch,
                reversed,
                diameter,
                extent,
                head,
            } => F::Hole {
                sketch,
                reversed,
                diameter: diameter.read(Dimension::Length)?,
                extent: hole_extent(extent)?,
                head: hole_head(head)?,
            },
            Self::Pattern { source, transform } => F::Pattern {
                source,
                transform: transform.convert()?,
            },
            Self::Hook {
                faces,
                style,
                dimensions: d,
            } => F::Hook {
                faces: faces
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
                style,
                dimensions: Box::new(ferritecad_document::SnapDimensions {
                    x: d.x.read(Dimension::Length)?,
                    y: d.y.read(Dimension::Length)?,
                    direction: d.direction.read(Dimension::Angle)?,
                    length: d.length.read(Dimension::Length)?,
                    thickness: d.thickness.read(Dimension::Length)?,
                    width: d.width.read(Dimension::Length)?,
                    reach: d.reach.read(Dimension::Length)?,
                    entry: d.entry.read(Dimension::Angle)?,
                    release: d.release.read(Dimension::Angle)?,
                    clearance: d.clearance.read(Dimension::Length)?,
                    count: d.count.read(Dimension::Scalar)?,
                    pitch: d.pitch.read(Dimension::Length)?,
                }),
            },
            Self::Catch { faces, hook } => F::Catch {
                faces: faces
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
                hook,
            },
            Self::Grid {
                faces,
                cell,
                through,
                dimensions: d,
            } => F::Grid {
                faces: faces
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
                cell,
                through,
                dimensions: Box::new(ferritecad_document::GridDimensions {
                    size: d.size.read(Dimension::Length)?,
                    wall: d.wall.read(Dimension::Length)?,
                    margin: d.margin.read(Dimension::Length)?,
                    depth: d.depth.read(Dimension::Length)?,
                }),
            },
            Self::Fingers {
                faces,
                dimensions: d,
            } => F::Fingers {
                faces: faces
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
                dimensions: Box::new(ferritecad_document::JointDimensions {
                    count: d.count.read(Dimension::Scalar)?,
                    width: d.width.read(Dimension::Length)?,
                    clearance: d.clearance.read(Dimension::Length)?,
                    radius: d.radius.read(Dimension::Length)?,
                }),
            },
            Self::Sockets { faces, fingers } => F::Sockets {
                faces: faces
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
                fingers,
            },
            Self::Lip {
                faces,
                dimensions: d,
            } => F::Lip {
                faces: faces
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
                dimensions: Box::new(ferritecad_document::LipDimensions {
                    height: d.height.read(Dimension::Length)?,
                    thickness: d.thickness.read(Dimension::Length)?,
                    clearance: d.clearance.read(Dimension::Length)?,
                    draft: d.draft.read(Dimension::Angle)?,
                    fillet: d.fillet.read(Dimension::Length)?,
                }),
            },
            Self::Groove { faces, lip } => F::Groove {
                faces: faces
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
                lip,
            },
            Self::Thread { faces, spec } => F::Thread {
                faces: faces
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
                spec,
            },
            Self::DeleteFaces { faces } => F::DeleteFaces {
                faces: faces
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
            },
            Self::MoveFaces { faces, distance } => F::MoveFaces {
                faces: faces
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
                distance_mm: distance.read(Dimension::Length)?,
            },
            Self::Draft {
                faces,
                plane,
                reversed,
                angle,
            } => F::Draft {
                faces: faces
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
                plane,
                reversed,
                angle: angle.read(Dimension::Angle)?,
            },
            Self::Shell {
                direction,
                faces,
                thickness,
            } => F::Shell {
                direction,
                faces: faces
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
                thickness_mm: thickness.expression(Dimension::Length)?,
            },
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Variable {
    start: Reference,
    end_radius: Measure,
}

impl Variable {
    fn into_variable(self) -> Result<ferritecad_document::VariableFillet> {
        Ok(ferritecad_document::VariableFillet {
            start: self.start.into_reference()?,
            end_radius_mm: self.end_radius.read(Dimension::Length)?,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reference {
    id: Option<StableEntityId>,
    producer: ObjectId,
    kind: ferritecad_document::EntityKind,
    digest: String,
    selection: ferritecad_document::Selection,
}
impl Reference {
    fn into_reference(self) -> Result<ferritecad_document::EntityReference> {
        Ok(ferritecad_document::EntityReference {
            id: self.id.unwrap_or_else(StableEntityId::new),
            meaning: ferritecad_document::ReferenceMeaning {
                producer: self.producer,
                kind: self.kind,
                digest: self.digest.parse()?,
                selection: self.selection,
            },
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum TurnInput {
    FullTurn,
    Partial { angle: Number },
    ByAngle { expression: String },
}
impl TurnInput {
    fn into_extent(self) -> Result<ferritecad_document::RevolveExtent> {
        Ok(match self {
            Self::ByAngle { expression } => ferritecad_document::RevolveExtent::ByAngle {
                angle: Expression::new(expression, 0.)?,
            },
            Self::FullTurn => ferritecad_document::RevolveExtent::FullTurn,
            Self::Partial { angle } => ferritecad_document::RevolveExtent::Partial {
                angle: angle.expression(Dimension::Angle)?,
            },
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum PlaneInput {
    Axis {
        object: ObjectId,
    },
    DatumPoint {
        object: ObjectId,
    },
    Plane {
        object: ObjectId,
    },
    Point {
        sketch: ObjectId,
        point: SketchPointRef,
    },
    Curve {
        sketch: ObjectId,
        curve: StableEntityId,
    },
    Model {
        result: ObjectId,
        entity: Reference,
    },
}
impl PlaneInput {
    fn read(self) -> Result<ferritecad_document::DatumReference> {
        use ferritecad_document::DatumReference as R;
        Ok(match self {
            Self::Axis { object } => R::Axis { object },
            Self::DatumPoint { object } => R::DatumPoint { object },
            Self::Plane { object } => R::Plane { object },
            Self::Point { sketch, point } => R::Point { sketch, point },
            Self::Curve { sketch, curve } => R::Curve { sketch, curve },
            Self::Model { result, entity } => R::Model {
                result,
                entity: entity.into_reference()?,
            },
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Plane {
    Tangent {
        surface: PlaneInput,
        base: PlaneInput,
        angle: Measure,
    },
    Angle {
        base: PlaneInput,
        line: PlaneInput,
        angle: Measure,
    },
    Points {
        points: Box<[PlaneInput; 3]>,
    },
    Midplane {
        first: PlaneInput,
        second: PlaneInput,
    },
    Normal {
        curve: PlaneInput,
        end: ferritecad_document::DatumEnd,
    },
    Fixed {
        placement: ferritecad_types::Transform,
    },
    Offset {
        from: ObjectId,
        distance: Number,
    },
    Face {
        result: ObjectId,
        face: Reference,
        offset: Number,
    },
}

impl Plane {
    fn into_plane(self) -> Result<ferritecad_document::DatumPlane> {
        use ferritecad_document::DatumPlane as D;
        Ok(match self {
            Self::Tangent {
                surface,
                base,
                angle,
            } => D::Tangent {
                surface: surface.read()?,
                base: base.read()?,
                angle: angle.read(Dimension::Angle)?,
            },
            Self::Angle { base, line, angle } => D::Angle {
                base: base.read()?,
                line: line.read()?,
                angle: angle.read(Dimension::Angle)?,
            },
            Self::Points { points } => {
                let [a, b, c] = *points;
                D::Points {
                    points: Box::new([a.read()?, b.read()?, c.read()?]),
                }
            }
            Self::Midplane { first, second } => D::Midplane {
                first: first.read()?,
                second: second.read()?,
            },
            Self::Normal { curve, end } => D::Normal {
                curve: curve.read()?,
                end,
            },
            Self::Fixed { placement } => D::Fixed { placement },
            Self::Offset { from, distance } => D::Offset {
                from,
                distance_mm: distance.expression(Dimension::Length)?,
            },
            Self::Face {
                result,
                face,
                offset,
            } => D::Face {
                result,
                face: face.into_reference()?,
                offset_mm: offset.expression(Dimension::Length)?,
            },
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Keep {
    All,
    ContainingFaces { faces: Vec<Reference> },
}
impl Keep {
    fn into_selection(self) -> Result<ferritecad_document::KeepSelection> {
        Ok(match self {
            Self::All => ferritecad_document::KeepSelection::All,
            Self::ContainingFaces { faces } => ferritecad_document::KeepSelection::ContainingFaces(
                faces
                    .into_iter()
                    .map(Reference::into_reference)
                    .collect::<Result<_>>()?,
            ),
        })
    }
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum Measure {
    Formula { expression: String },
    Literal(Number),
    Scalar(f64),
}
fn solid_bore() -> Measure {
    Measure::Literal(Number {
        value: 0.,
        unit: "mm".into(),
    })
}

impl Measure {
    fn read(self, unit: Dimension) -> Result<Expression> {
        match self {
            Self::Formula { expression } => Expression::new(expression, 0.),
            Self::Literal(n) => n.expression(unit),
            Self::Scalar(n) if unit == Dimension::Scalar => Expression::constant(n),
            Self::Scalar(_) => Err(CadError::input("a length or angle needs a unit")),
        }
    }
}

fn hole_extent(e: HoleExtent<Measure>) -> Result<HoleExtent> {
    Ok(match e {
        HoleExtent::ThroughAll => HoleExtent::ThroughAll,
        HoleExtent::Blind { depth, tip } => HoleExtent::Blind {
            depth: depth.read(Dimension::Length)?,
            tip: match tip {
                HoleTip::Flat => HoleTip::Flat,
                HoleTip::Drill { angle } => HoleTip::Drill {
                    angle: angle.read(Dimension::Angle)?,
                },
            },
        },
    })
}
fn hole_head(h: HoleHead<Measure>) -> Result<HoleHead> {
    Ok(match h {
        HoleHead::Simple => HoleHead::Simple,
        HoleHead::Counterbore { diameter, depth } => HoleHead::Counterbore {
            diameter: diameter.read(Dimension::Length)?,
            depth: depth.read(Dimension::Length)?,
        },
        HoleHead::Countersink { diameter, angle } => HoleHead::Countersink {
            diameter: diameter.read(Dimension::Length)?,
            angle: angle.read(Dimension::Angle)?,
        },
    })
}

fn direction(d: PatternDirection<Reference>) -> Result<PatternDirection> {
    Ok(match d {
        PatternDirection::Vector { x, y, z } => PatternDirection::Vector { x, y, z },
        PatternDirection::Datum { object } => PatternDirection::Datum { object },
        PatternDirection::Edge { reference } => PatternDirection::Edge {
            reference: reference.into_reference()?,
        },
    })
}
fn axis(a: PatternAxis<Reference>) -> Result<PatternAxis> {
    Ok(match a {
        PatternAxis::Axis { origin, direction } => PatternAxis::Axis { origin, direction },
        PatternAxis::Datum { object } => PatternAxis::Datum { object },
        PatternAxis::Edge { reference } => PatternAxis::Edge {
            reference: reference.into_reference()?,
        },
    })
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Placement {
    AlongCurve(Box<CurveInput>),
    Linear {
        direction: PatternDirection<Reference>,
        reversed: bool,
    },
    Circular {
        axis: PatternAxis<Reference>,
        reversed: bool,
    },
    Mirror {
        plane: PatternPlane,
    },
}
impl Placement {
    fn convert(self) -> Result<PatternGeometry> {
        Ok(match self {
            Self::Linear {
                direction: d,
                reversed,
            } => PatternGeometry::Linear {
                direction: direction(d)?,
                reversed,
            },
            Self::Circular { axis: a, reversed } => PatternGeometry::Circular {
                axis: axis(a)?,
                reversed,
            },
            Self::AlongCurve(c) => PatternGeometry::AlongCurve(c.read()?),
            Self::Mirror { plane } => PatternGeometry::Mirror { plane },
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum PatternInput {
    AlongCurve(Box<CurveInput>),
    Linear {
        direction: PatternDirection<Reference>,
        reversed: bool,
        count: Measure,
        spacing: Measure,
        second: Option<RowsInput>,
    },
    Circular {
        axis: PatternAxis<Reference>,
        reversed: bool,
        count: Measure,
        angle: Measure,
    },
    Mirror {
        plane: PatternPlane,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RowsInput {
    direction: ferritecad_types::Vec3,
    reversed: bool,
    count: Measure,
    spacing: Measure,
}
impl RowsInput {
    fn convert(self) -> Result<Box<ferritecad_document::PatternRows>> {
        Ok(Box::new(ferritecad_document::PatternRows {
            direction: self.direction,
            reversed: self.reversed,
            count: self.count.read(Dimension::Scalar)?,
            spacing_mm: self.spacing.read(Dimension::Length)?,
        }))
    }
}
impl PatternInput {
    fn convert(self) -> Result<PatternTransform> {
        Ok(match self {
            Self::Linear {
                direction: d,
                reversed,
                count,
                spacing,
                second,
            } => PatternTransform::Linear {
                second: second.map(RowsInput::convert).transpose()?,
                direction: direction(d)?,
                reversed,
                count: count.read(Dimension::Scalar)?,
                spacing_mm: spacing.read(Dimension::Length)?,
            },
            Self::Circular {
                axis: a,
                reversed,
                count,
                angle,
            } => PatternTransform::Circular {
                axis: axis(a)?,
                reversed,
                count: count.read(Dimension::Scalar)?,
                angle: angle.read(Dimension::Angle)?,
            },
            Self::AlongCurve(c) => PatternTransform::AlongCurve(c.read()?),
            Self::Mirror { plane } => PatternTransform::Mirror { plane },
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum MotionInput {
    Scale(Box<ScaleInput>),
    Translate { x: Measure, y: Measure, z: Measure },
    Rotate { axis: PlaneInput, angle: Measure },
    Align { from: PlaneInput, to: PlaneInput },
}

impl MotionInput {
    fn read(self) -> Result<ferritecad_document::Motion> {
        use ferritecad_document::Motion;
        Ok(match self {
            Self::Scale(k) => k.read()?,
            Self::Translate { x, y, z } => Motion::Translate {
                x: x.read(Dimension::Length)?,
                y: y.read(Dimension::Length)?,
                z: z.read(Dimension::Length)?,
            },
            Self::Rotate { axis, angle } => Motion::Rotate {
                axis: axis.read()?,
                angle: angle.read(Dimension::Angle)?,
            },
            Self::Align { from, to } => Motion::Align {
                from: from.read()?,
                to: to.read()?,
            },
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum BossEnd {
    Height { height: Measure },
    UpToFace { result: ObjectId, face: Reference },
}
impl BossEnd {
    fn read(self) -> Result<ferritecad_document::BossExtent> {
        use ferritecad_document::BossExtent;
        Ok(match self {
            Self::Height { height } => BossExtent::Height {
                height: height.read(Dimension::Length)?,
            },
            Self::UpToFace { result, face } => BossExtent::UpToFace {
                result,
                face: face.into_reference()?,
            },
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TextInput {
    at: Point,
    string: String,
    height: String,
    angle: String,
    #[serde(default)]
    align: ferritecad_document::TextAlign,
    spacing: Option<Number>,
    font: Option<std::path::PathBuf>,
    #[serde(default)]
    index: u32,
    #[serde(default)]
    change_font: bool,
}
impl TextInput {
    fn geometry(self, old: Option<&ferritecad_document::SketchText>) -> Result<SketchGeometry> {
        use ferritecad_document::{FontData, SketchText};
        let font = match self.font {
            Some(path) => Some(FontData::open(&path, self.index)?),
            None if self.index != 0 => {
                return Err(CadError::input("A face index requires a font file."));
            }
            None if old.is_some()
                && !self.change_font
                && old.is_some_and(|t| t.font() != &FontData::ubuntu().face) =>
            {
                None
            }
            None => Some(FontData::ubuntu()),
        };
        // The ordered transaction evaluates both expressions with its own
        // parameter graph, including parameters added in the same request.
        let mut text = if let Some(old) = old {
            old.edited(&self.string, font.as_ref(), self.change_font)?
        } else {
            SketchText::new(
                &self.string,
                font.as_ref().expect("new text always has a font"),
                Expression::constant(1.)?,
                Expression::constant(0.)?,
            )?
        };
        text.height = Expression::new(self.height, 1.)?;
        text.angle = Expression::new(self.angle, 0.)?;
        text.align = self.align;
        text.spacing_mm = self
            .spacing
            .map(|n| n.base(Dimension::Length))
            .transpose()?
            .unwrap_or(0.);
        Ok(SketchGeometry::Text {
            at: self.at.into_point()?,
            text: Box::new(text),
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum PathInput {
    Points {
        points: Vec<Station>,
        radius: Measure,
        #[serde(default)]
        closed: bool,
    },
    Edges {
        seed: PlaneInput,
        #[serde(default)]
        reversed: bool,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Station {
    id: Option<StableEntityId>,
    anchor: Option<PlaneInput>,
    xyz: [Measure; 3],
    radius: Option<Measure>,
}

fn pipe_section(
    s: ferritecad_document::PipeSection<Measure>,
) -> Result<ferritecad_document::PipeSection> {
    use ferritecad_document::PipeSection::*;
    Ok(match s {
        Sketch { profile } => Sketch { profile },
        Round {
            diameter,
            thickness,
        } => Round {
            diameter: diameter.read(Dimension::Length)?,
            thickness: thickness.read(Dimension::Length)?,
        },
    })
}

impl PathInput {
    fn read(self) -> Result<ferritecad_document::SpacePath> {
        use ferritecad_document::{PathPoint, SpacePath};
        let length = |m: Measure| m.read(Dimension::Length);
        Ok(match self {
            Self::Edges { seed, reversed } => SpacePath::Edges {
                seed: seed.read()?,
                reversed,
            },
            Self::Points {
                points,
                radius,
                closed,
            } => SpacePath::Points {
                radius: length(radius)?,
                closed,
                points: points
                    .into_iter()
                    .map(|p| {
                        let [x, y, z] = p.xyz;
                        Ok(PathPoint {
                            id: p.id.unwrap_or_else(StableEntityId::new),
                            xyz: [length(x)?, length(y)?, length(z)?],
                            anchor: p.anchor.map(PlaneInput::read).transpose()?,
                            radius: p.radius.map(length).transpose()?,
                        })
                    })
                    .collect::<Result<_>>()?,
            },
        })
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum AxisDefinition {
    Points {
        first: PlaneInput,
        second: PlaneInput,
    },
    Planes {
        first: PlaneInput,
        second: PlaneInput,
    },
    Cylinder {
        face: PlaneInput,
    },
    Normal {
        point: PlaneInput,
        plane: PlaneInput,
    },
}
impl AxisDefinition {
    fn read(self) -> Result<ferritecad_document::DatumAxis> {
        use ferritecad_document::DatumAxis as D;
        Ok(match self {
            Self::Points { first, second } => D::Points {
                first: first.read()?,
                second: second.read()?,
            },
            Self::Planes { first, second } => D::Planes {
                first: first.read()?,
                second: second.read()?,
            },
            Self::Normal { point, plane } => D::Normal {
                point: point.read()?,
                plane: plane.read()?,
            },
            Self::Cylinder { face } => D::Cylinder { face: face.read()? },
        })
    }
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum PointDefinition {
    Coordinates { xyz: [Measure; 3] },
    Vertex { vertex: PlaneInput },
    Center { circle: PlaneInput },
    Intersection { axis: PlaneInput, plane: PlaneInput },
}
impl PointDefinition {
    fn read(self) -> Result<ferritecad_document::DatumPoint> {
        use ferritecad_document::DatumPoint as D;
        Ok(match self {
            Self::Coordinates { xyz } => {
                let [x, y, z] = xyz.map(|m| m.read(Dimension::Length));
                D::Coordinates { xyz: [x?, y?, z?] }
            }
            Self::Vertex { vertex } => D::Vertex {
                vertex: vertex.read()?,
            },
            Self::Center { circle } => D::Center {
                circle: circle.read()?,
            },
            Self::Intersection { axis, plane } => D::Intersection {
                axis: axis.read()?,
                plane: plane.read()?,
            },
        })
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CurveInput {
    path: PlaneInput,
    #[serde(default)]
    reversed: bool,
    #[serde(default)]
    tangent: bool,
    offset: Option<Measure>,
    count: Option<Measure>,
    spacing: Option<Measure>,
    #[serde(default)]
    skipped: Vec<u16>,
}
impl CurveInput {
    fn read(self) -> Result<Box<ferritecad_document::CurvePattern>> {
        Ok(Box::new(ferritecad_document::CurvePattern {
            path: self.path.read()?,
            reversed: self.reversed,
            tangent: self.tangent,
            offset_mm: self
                .offset
                .unwrap_or_else(solid_bore)
                .read(Dimension::Length)?,
            count: self.count.map(|m| m.read(Dimension::Scalar)).transpose()?,
            spacing_mm: self
                .spacing
                .map(|m| m.read(Dimension::Length))
                .transpose()?,
            skipped: self.skipped,
        }))
    }
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum CenterInput {
    Origin,
    Body,
    Point { point: PlaneInput },
    Coordinates { xyz: ferritecad_types::Point3 },
}
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Factor {
    Number(f64),
    Text(String),
    Formula { expression: String },
}
impl Factor {
    fn read(self, shrink: bool) -> Result<Expression> {
        let text = match self {
            Self::Number(n) => n.to_string(),
            Self::Text(s) | Self::Formula { expression: s } => s,
        };
        ferritecad_document::scale_factor(&text, shrink)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ScaleInput {
    center: CenterInput,
    factor: Option<Factor>,
    factors: Option<[Factor; 3]>,
    shrinkage: Option<Factor>,
}
impl ScaleInput {
    fn read(self) -> Result<ferritecad_document::Motion> {
        use ferritecad_document::ScaleCenter as S;
        let center = match self.center {
            CenterInput::Origin => S::Origin,
            CenterInput::Body => S::Body,
            CenterInput::Point { point } => S::Point {
                point: point.read()?,
            },
            CenterInput::Coordinates { xyz } => S::Coordinates { xyz },
        };
        let factors = match (self.factor, self.factors, self.shrinkage) {
            (Some(value), None, None) => {
                let k = value.read(false)?;
                [k.clone(), k.clone(), k]
            }
            (None, None, Some(value)) => {
                let k = value.read(true)?;
                [k.clone(), k.clone(), k]
            }
            (None, Some([a, b, c]), None) => [a.read(false)?, b.read(false)?, c.read(false)?],
            _ => {
                return Err(CadError::input(
                    "Specify one factor, three factors or shrinkage.",
                ));
            }
        };
        Ok(ferritecad_document::Motion::Scale { center, factors })
    }
}
