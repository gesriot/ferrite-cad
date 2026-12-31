// SPDX-License-Identifier: MIT
//! Assembly components, placed instances, named mates and tree validation.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ferritecad_types::{
    CadError, ContentHash, ImportedSourceId, ObjectId, OccurrenceId, Result, Transform,
    normalize_f64,
};
use serde::{Deserialize, Serialize};

use crate::{EntityKind, EntityReference, ObjectPayload, ObjectRecord, Selection};

/// Orthogonality and determinant tolerance for proper rigid transforms.
pub const RIGID_TOLERANCE: f64 = 1.0e-10;

/// Boundary tolerance for mate limits (mm / rad).
pub const LIMIT_TOLERANCE: f64 = 1.0e-9;

/// Maximum embedded external `.fcad` snapshot size (64 MiB).
pub const MAX_EXTERNAL_SOURCE_BYTES: usize = 64 * 1024 * 1024;

/// Maximum encoded CBOR payload size for the `assembly` row (16 MiB).
pub const MAX_ASSEMBLY_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;

const MAX_NAME_CHARS: usize = 120;

fn default_true() -> bool {
    true
}

fn check_name(name: &str, what: &str) -> Result<()> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || name.chars().any(char::is_control)
        || name.chars().count() > MAX_NAME_CHARS
    {
        return Err(CadError::input(format!(
            "{what} name must be 1 to {MAX_NAME_CHARS} printable characters"
        )));
    }
    Ok(())
}

/// Validates that `transform` is a finite proper rigid motion (`R^T R = I`, `det R = +1`).
pub fn validate_rigid(transform: &Transform) -> Result<()> {
    let r = transform.rows();
    for row in r {
        for &v in row {
            if !v.is_finite() {
                return Err(CadError::input(
                    "assembly placement contains a non-finite value",
                ));
            }
        }
    }
    for i in 0..3 {
        for j in 0..3 {
            let dot = r[0][i] * r[0][j] + r[1][i] * r[1][j] + r[2][i] * r[2][j];
            let target = if i == j { 1.0 } else { 0.0 };
            if (dot - target).abs() > RIGID_TOLERANCE {
                return Err(CadError::input(
                    "assembly placement must be a rigid rotation and translation without scale or shear",
                ));
            }
        }
    }
    let det = determinant_3x3(r);
    if (det - 1.0).abs() > RIGID_TOLERANCE {
        return Err(CadError::input(
            "assembly placement must be a proper right-handed rigid motion without reflection",
        ));
    }
    Ok(())
}

fn determinant_3x3(r: &[[f64; 4]; 3]) -> f64 {
    r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1])
        - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0])
        + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0])
}

/// Computes the exact inverse of a proper rigid transform: `[R^T | -R^T t]`.
pub fn invert_rigid(transform: &Transform) -> Result<Transform> {
    validate_rigid(transform)?;
    let r = transform.rows();
    let t = [r[0][3], r[1][3], r[2][3]];
    let mut out = [[0.0f64; 4]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().take(3).enumerate() {
            *cell = r[j][i];
        }
        row[3] = -(r[0][i] * t[0] + r[1][i] * t[1] + r[2][i] * t[2]);
    }
    Transform::from_rows(out)
}

/// Re-orthonormalises a near-rigid transform onto `SO(3) x R^3` using polar iteration.
///
/// Keeps rotation matrices orthonormal to machine precision across hundreds of
/// repeated compositions without biasing toward any coordinate axis.
pub fn orthonormalize_rigid(transform: &Transform) -> Result<Transform> {
    let rows = transform.rows();
    let mut m = [
        [rows[0][0], rows[0][1], rows[0][2]],
        [rows[1][0], rows[1][1], rows[1][2]],
        [rows[2][0], rows[2][1], rows[2][2]],
    ];
    let det0 = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if !det0.is_finite() || det0 <= 0.5 {
        return Err(CadError::input(
            "assembly placement cannot be orthonormalised to a proper rotation",
        ));
    }
    for _ in 0..4 {
        let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        if !det.is_finite() || det.abs() < 1e-12 {
            return Err(CadError::input("singular rotation matrix"));
        }
        // Inverse-transpose of m is cofactor(m) / det(m).
        let cof = [
            [
                (m[1][1] * m[2][2] - m[1][2] * m[2][1]) / det,
                -(m[1][0] * m[2][2] - m[1][2] * m[2][0]) / det,
                (m[1][0] * m[2][1] - m[1][1] * m[2][0]) / det,
            ],
            [
                -(m[0][1] * m[2][2] - m[0][2] * m[2][1]) / det,
                (m[0][0] * m[2][2] - m[0][2] * m[2][0]) / det,
                -(m[0][0] * m[2][1] - m[0][1] * m[2][0]) / det,
            ],
            [
                (m[0][1] * m[1][2] - m[0][2] * m[1][1]) / det,
                -(m[0][0] * m[1][2] - m[0][2] * m[1][0]) / det,
                (m[0][0] * m[1][1] - m[0][1] * m[1][0]) / det,
            ],
        ];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] = 0.5 * (m[i][j] + cof[i][j]);
            }
        }
    }
    let out = Transform::from_rows([
        [m[0][0], m[0][1], m[0][2], rows[0][3]],
        [m[1][0], m[1][1], m[1][2], rows[1][3]],
        [m[2][0], m[2][1], m[2][2], rows[2][3]],
    ])?;
    validate_rigid(&out)?;
    Ok(out)
}

/// Sanitises an external source name so no absolute path or traversal is stored.
pub fn sanitize_source_name(name: Option<&str>) -> Result<Option<String>> {
    let Some(raw) = name else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let leaf = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed).trim();
    if leaf.is_empty() || leaf == "." || leaf == ".." || leaf.chars().any(char::is_control) {
        return Err(CadError::input(format!(
            "invalid external component file name {raw:?}"
        )));
    }
    Ok(Some(leaf.to_owned()))
}

/// One optional document assembly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assembly {
    pub id: ObjectId,
    pub name: String,
    pub components: Vec<AssemblyComponent>,
    pub instances: Vec<AssemblyInstance>,
    pub mates: Vec<AssemblyMate>,
}

/// One reusable part definition inside an assembly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssemblyComponent {
    pub id: ObjectId,
    pub name: String,
    pub source: ComponentSource,
}

/// Where a component's geometry and ADR 0007 names originate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ComponentSource {
    /// A Body stored in this document.
    LocalBody { body: ObjectId },
    /// A part definition inside an `ImportedStep` object of this document.
    StepDefinition {
        import: ObjectId,
        definition_key: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        retained: BTreeMap<u32, (ContentHash, u32)>,
    },
    /// A Body stored inside an embedded `.fcad` snapshot in `assembly_sources`.
    ExternalPart {
        source: ImportedSourceId,
        source_hash: ContentHash,
        source_byte_len: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_name: Option<String>,
        body: ObjectId,
    },
}

/// One placed occurrence of a component.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssemblyInstance {
    pub id: OccurrenceId,
    pub component: ObjectId,
    pub name: String,
    pub placement: Transform,
    #[serde(default)]
    pub grounded: bool,
    #[serde(default = "default_true")]
    pub visible: bool,
}

/// One endpoint of a mate: an instance plus a durable named anchor on its component.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MateEnd {
    pub instance: OccurrenceId,
    pub anchor: MateAnchor,
}

/// A named geometric anchor on a component's shown result (ADR 0007).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MateAnchor {
    /// Circular edge centre with outward planar normal (or circle axis).
    CircleCenter { entity: EntityReference },
    /// Planar face with outward solid normal.
    Face { entity: EntityReference },
    /// Cylindrical face or straight/circular edge axis.
    Axis { entity: EntityReference },
    /// Named topological vertex.
    Point { entity: EntityReference },
}

impl MateAnchor {
    pub fn entity(self) -> EntityReference {
        match self {
            Self::CircleCenter { entity }
            | Self::Face { entity }
            | Self::Axis { entity }
            | Self::Point { entity } => entity,
        }
    }

    pub fn kind_name(self) -> &'static str {
        match self {
            Self::CircleCenter { .. } => "circle_center",
            Self::Face { .. } => "face",
            Self::Axis { .. } => "axis",
            Self::Point { .. } => "point",
        }
    }

    /// Oriented anchors carry a direction and oppose each other by default.
    pub fn is_oriented(self) -> bool {
        !matches!(self, Self::Point { .. })
    }

    pub fn validate(self) -> Result<()> {
        let entity = self.entity();
        if entity.meaning.selection != Selection::One {
            return Err(CadError::input(
                "mate anchor must select exactly one entity (selection: one)",
            ));
        }
        let ok = match self {
            Self::CircleCenter { .. } => entity.meaning.kind == EntityKind::Edge,
            Self::Face { .. } => entity.meaning.kind == EntityKind::Face,
            Self::Axis { .. } => {
                matches!(entity.meaning.kind, EntityKind::Face | EntityKind::Edge)
            }
            Self::Point { .. } => entity.meaning.kind == EntityKind::Vertex,
        };
        if !ok {
            return Err(CadError::input(format!(
                "mate anchor {} cannot reference a {}",
                self.kind_name(),
                entity.meaning.kind.as_str()
            )));
        }
        Ok(())
    }
}

/// Which relative motion remains free between two mated instances.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MateKind {
    Rigid,
    Revolute,
    Slider,
    Cylindrical,
    Planar,
}

impl MateKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rigid => "rigid",
            Self::Revolute => "revolute",
            Self::Slider => "slider",
            Self::Cylindrical => "cylindrical",
            Self::Planar => "planar",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Rigid => "Rigid",
            Self::Revolute => "Revolute",
            Self::Slider => "Slider",
            Self::Cylindrical => "Cylindrical",
            Self::Planar => "Planar",
        }
    }

    /// Number of local degrees of freedom left by one mate of this kind.
    pub fn local_dof(self) -> u8 {
        match self {
            Self::Rigid => 0,
            Self::Revolute | Self::Slider => 1,
            Self::Cylindrical => 2,
            Self::Planar => 3,
        }
    }

    pub fn allows_linear_limits(self) -> bool {
        matches!(self, Self::Slider | Self::Cylindrical)
    }

    pub fn allows_angular_limits(self) -> bool {
        matches!(self, Self::Revolute | Self::Cylindrical | Self::Planar)
    }
}

/// Closed `[min, max]` range for a linear (mm) or angular (rad) mate coordinate.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MateLimits {
    pub min: f64,
    pub max: f64,
}

impl MateLimits {
    pub fn new(min: f64, max: f64) -> Result<Self> {
        let min = normalize_f64(min)?;
        let max = normalize_f64(max)?;
        if min > max {
            return Err(CadError::input(format!(
                "mate limits min ({min}) must not exceed max ({max})"
            )));
        }
        Ok(Self { min, max })
    }

    pub fn contains(self, value: f64) -> bool {
        value >= self.min - LIMIT_TOLERANCE && value <= self.max + LIMIT_TOLERANCE
    }
}

/// One assembly mate between two distinct instances.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssemblyMate {
    pub id: ObjectId,
    pub name: String,
    pub kind: MateKind,
    pub first: MateEnd,
    pub second: MateEnd,
    #[serde(default)]
    pub offset_mm: f64,
    #[serde(default)]
    pub slide_x_mm: f64,
    #[serde(default)]
    pub slide_y_mm: f64,
    #[serde(default)]
    pub angle_rad: f64,
    #[serde(default)]
    pub flipped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linear_limits: Option<MateLimits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angular_limits: Option<MateLimits>,
}

impl AssemblyMate {
    pub fn validate(&self) -> Result<()> {
        check_name(&self.name, "mate")?;
        if self.first.instance == self.second.instance {
            return Err(CadError::input(format!(
                "mate '{}' cannot connect an instance to itself",
                self.name
            )));
        }
        self.first.anchor.validate()?;
        self.second.anchor.validate()?;
        normalize_f64(self.offset_mm)?;
        normalize_f64(self.slide_x_mm)?;
        normalize_f64(self.slide_y_mm)?;
        normalize_f64(self.angle_rad)?;
        if self.kind != MateKind::Planar && (self.slide_x_mm != 0.0 || self.slide_y_mm != 0.0) {
            return Err(CadError::input(format!(
                "mate '{}' ({}) cannot use in-plane slide_x/slide_y offsets",
                self.name,
                self.kind.as_str()
            )));
        }
        if let Some(lim) = self.linear_limits {
            if !self.kind.allows_linear_limits() {
                return Err(CadError::input(format!(
                    "mate '{}' ({}) does not accept linear limits",
                    self.name,
                    self.kind.as_str()
                )));
            }
            MateLimits::new(lim.min, lim.max)?;
            if !lim.contains(self.offset_mm) {
                return Err(CadError::input(format!(
                    "mate '{}' offset {} mm is outside limits [{}..{} mm]",
                    self.name, self.offset_mm, lim.min, lim.max
                )));
            }
        }
        if let Some(lim) = self.angular_limits {
            if !self.kind.allows_angular_limits() {
                return Err(CadError::input(format!(
                    "mate '{}' ({}) does not accept angular limits",
                    self.name,
                    self.kind.as_str()
                )));
            }
            MateLimits::new(lim.min, lim.max)?;
            if !lim.contains(self.angle_rad) {
                return Err(CadError::input(format!(
                    "mate '{}' angle {:.6} deg is outside limits [{:.6}..{:.6} deg]",
                    self.name,
                    self.angle_rad.to_degrees(),
                    lim.min.to_degrees(),
                    lim.max.to_degrees()
                )));
            }
        }
        Ok(())
    }

    pub fn normalize(&mut self) -> Result<()> {
        self.offset_mm = normalize_f64(self.offset_mm)?;
        self.slide_x_mm = normalize_f64(self.slide_x_mm)?;
        self.slide_y_mm = normalize_f64(self.slide_y_mm)?;
        self.angle_rad = normalize_f64(self.angle_rad)?;
        if let Some(lim) = self.linear_limits {
            self.linear_limits = Some(MateLimits::new(lim.min, lim.max)?);
        }
        if let Some(lim) = self.angular_limits {
            self.angular_limits = Some(MateLimits::new(lim.min, lim.max)?);
        }
        Ok(())
    }
}

/// On-disk freshness status of an embedded external `.fcad` part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalSourceStatus {
    /// Sibling file matches the embedded snapshot hash.
    Current,
    /// Sibling file exists beside the assembly and its hash differs.
    ChangedOnDisk,
    /// Sibling file is absent or no source name was recorded; embedded copy is used.
    MissingOnDisk,
}

impl ExternalSourceStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::ChangedOnDisk => "changed_on_disk",
            Self::MissingOnDisk => "missing_on_disk",
        }
    }
}

/// One node in the direct evaluation order of an assembly mate forest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MateTreeNode {
    pub instance: OccurrenceId,
    pub parent: Option<OccurrenceId>,
    pub parent_mate: Option<ObjectId>,
    /// True when `mate.first.instance == parent` and `mate.second.instance == instance`.
    pub traversed_forward: bool,
    pub depth: usize,
    pub grounded_tree: bool,
    /// Structural remaining DOF upper bound from mate kinds alone (`0..=6`).
    pub structural_dof: u8,
}

/// Result of validating the mate graph as a forest of rooted trees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MateTreeAnalysis {
    pub order: Vec<MateTreeNode>,
    pub by_instance: BTreeMap<OccurrenceId, usize>,
}

impl MateTreeAnalysis {
    pub fn node(&self, instance: OccurrenceId) -> Option<&MateTreeNode> {
        self.by_instance.get(&instance).map(|&i| &self.order[i])
    }
}

impl Assembly {
    pub fn new(id: ObjectId, name: impl Into<String>) -> Result<Self> {
        let name = name.into();
        check_name(&name, "assembly")?;
        Ok(Self {
            id,
            name,
            components: Vec::new(),
            instances: Vec::new(),
            mates: Vec::new(),
        })
    }

    pub fn is_empty(&self) -> bool {
        self.components.is_empty() && self.instances.is_empty() && self.mates.is_empty()
    }

    pub fn component(&self, id: ObjectId) -> Option<&AssemblyComponent> {
        self.components.iter().find(|c| c.id == id)
    }

    pub fn instance(&self, id: OccurrenceId) -> Option<&AssemblyInstance> {
        self.instances.iter().find(|i| i.id == id)
    }

    pub fn mate(&self, id: ObjectId) -> Option<&AssemblyMate> {
        self.mates.iter().find(|m| m.id == id)
    }

    /// Local bodies claimed by at least one assembly component.
    pub fn claimed_bodies(&self) -> BTreeSet<ObjectId> {
        self.components
            .iter()
            .filter_map(|c| match c.source {
                ComponentSource::LocalBody { body } => Some(body),
                _ => None,
            })
            .collect()
    }

    /// Imported STEP objects claimed by at least one assembly component.
    pub fn claimed_step_imports(&self) -> BTreeSet<ObjectId> {
        self.components
            .iter()
            .filter_map(|c| match c.source {
                ComponentSource::StepDefinition { import, .. } => Some(import),
                _ => None,
            })
            .collect()
    }

    /// External source UUIDs referenced by components.
    pub fn referenced_external_sources(&self) -> BTreeSet<ImportedSourceId> {
        self.components
            .iter()
            .filter_map(|c| match c.source {
                ComponentSource::ExternalPart { source, .. } => Some(source),
                _ => None,
            })
            .collect()
    }

    /// Validates internal integrity, references to `objects`, rigid placements,
    /// limits and the tree-only mate topology.
    pub fn validate(&self, objects: &[ObjectRecord]) -> Result<MateTreeAnalysis> {
        let by_id: BTreeMap<ObjectId, &ObjectPayload> =
            objects.iter().map(|o| (o.id, &o.payload)).collect();
        self.validate_with(|id| by_id.get(&id).copied())
    }

    pub(crate) fn validate_with<'a>(
        &self,
        lookup: impl Fn(ObjectId) -> Option<&'a ObjectPayload>,
    ) -> Result<MateTreeAnalysis> {
        check_name(&self.name, "assembly")?;

        let mut comp_ids = BTreeSet::new();
        let mut seen_local = BTreeSet::new();
        let mut seen_step = BTreeSet::new();
        let mut seen_ext = BTreeSet::new();

        for comp in &self.components {
            check_name(&comp.name, "component")?;
            if !comp_ids.insert(comp.id) {
                return Err(CadError::input(format!(
                    "duplicate assembly component id {}",
                    comp.id
                )));
            }
            match &comp.source {
                ComponentSource::LocalBody { body } => {
                    if !matches!(lookup(*body), Some(ObjectPayload::Body(_))) {
                        return Err(CadError::input(format!(
                            "assembly component '{}' references missing or non-Body object {body}",
                            comp.name
                        )));
                    }
                    if !seen_local.insert(*body) {
                        return Err(CadError::input(format!(
                            "body {body} is already registered as an assembly component"
                        )));
                    }
                }
                ComponentSource::StepDefinition {
                    import,
                    definition_key,
                    retained,
                } => {
                    let Some(ObjectPayload::ImportedStep(step)) = lookup(*import) else {
                        return Err(CadError::input(format!(
                            "assembly component '{}' references missing STEP import {import}",
                            comp.name
                        )));
                    };
                    if definition_key.trim().is_empty()
                        || !step
                            .scene
                            .definitions
                            .iter()
                            .any(|d| d.key == *definition_key)
                    {
                        return Err(CadError::input(format!(
                            "STEP import {import} has no definition {definition_key:?}"
                        )));
                    }
                    if retained.keys().any(|k| *k == 0)
                        || retained.values().any(|(_, n)| *n == 0)
                        || retained.values().collect::<BTreeSet<_>>().len() != retained.len()
                    {
                        return Err(CadError::input(
                            "invalid STEP face correspondence on assembly component",
                        ));
                    }
                    if !seen_step.insert((*import, definition_key.clone())) {
                        return Err(CadError::input(format!(
                            "STEP definition {definition_key:?} of {import} is already registered as a component"
                        )));
                    }
                }
                ComponentSource::ExternalPart {
                    source,
                    source_byte_len,
                    source_name,
                    body,
                    ..
                } => {
                    if *source_byte_len == 0 || *source_byte_len > MAX_EXTERNAL_SOURCE_BYTES as u64
                    {
                        return Err(CadError::input(format!(
                            "external component '{}' has invalid snapshot length {source_byte_len}",
                            comp.name
                        )));
                    }
                    if let Some(name) = source_name.as_deref() {
                        let clean = sanitize_source_name(Some(name))?;
                        if clean.as_deref() != Some(name) {
                            return Err(CadError::input(format!(
                                "external component '{}' stores a non-canonical file name {name:?}",
                                comp.name
                            )));
                        }
                    }
                    if !seen_ext.insert((*source, *body)) {
                        return Err(CadError::input(format!(
                            "external part body {body} from source {source} is already registered as a component"
                        )));
                    }
                }
            }
        }

        let mut inst_ids = BTreeSet::new();
        for inst in &self.instances {
            check_name(&inst.name, "instance")?;
            if !inst_ids.insert(inst.id) {
                return Err(CadError::input(format!(
                    "duplicate assembly instance id {}",
                    inst.id
                )));
            }
            if !comp_ids.contains(&inst.component) {
                return Err(CadError::input(format!(
                    "instance '{}' references unknown component {}",
                    inst.name, inst.component
                )));
            }
            validate_rigid(&inst.placement)?;
        }

        let mut mate_ids = BTreeSet::new();
        for mate in &self.mates {
            if !mate_ids.insert(mate.id) {
                return Err(CadError::input(format!(
                    "duplicate assembly mate id {}",
                    mate.id
                )));
            }
            mate.validate()?;
            if !inst_ids.contains(&mate.first.instance) {
                return Err(CadError::input(format!(
                    "mate '{}' references unknown instance {}",
                    mate.name, mate.first.instance
                )));
            }
            if !inst_ids.contains(&mate.second.instance) {
                return Err(CadError::input(format!(
                    "mate '{}' references unknown instance {}",
                    mate.name, mate.second.instance
                )));
            }
        }

        self.analyze_tree()
    }

    /// Analyses the mate graph as a forest of trees rooted at grounded (or first) instances.
    ///
    /// Rejects closed mate loops, parallel mates and connected grounded pairs
    /// with participant names.
    pub fn analyze_tree(&self) -> Result<MateTreeAnalysis> {
        let inst_index: BTreeMap<OccurrenceId, usize> = self
            .instances
            .iter()
            .enumerate()
            .map(|(i, inst)| (inst.id, i))
            .collect();

        // Build adjacency list: instance_idx -> Vec<(neighbor_idx, mate_idx, forward)>
        let mut adj: Vec<Vec<(usize, usize, bool)>> = vec![Vec::new(); self.instances.len()];
        for (mi, mate) in self.mates.iter().enumerate() {
            let a = *inst_index.get(&mate.first.instance).ok_or_else(|| {
                CadError::input(format!(
                    "mate '{}' references unknown instance {}",
                    mate.name, mate.first.instance
                ))
            })?;
            let b = *inst_index.get(&mate.second.instance).ok_or_else(|| {
                CadError::input(format!(
                    "mate '{}' references unknown instance {}",
                    mate.name, mate.second.instance
                ))
            })?;
            adj[a].push((b, mi, true));
            adj[b].push((a, mi, false));
        }

        // Group into connected components in deterministic instance order.
        let mut comp_of: Vec<Option<usize>> = vec![None; self.instances.len()];
        let mut components: Vec<Vec<usize>> = Vec::new();
        for start in 0..self.instances.len() {
            if comp_of[start].is_some() {
                continue;
            }
            let cid = components.len();
            let mut members = Vec::new();
            let mut queue = VecDeque::new();
            comp_of[start] = Some(cid);
            queue.push_back(start);
            while let Some(u) = queue.pop_front() {
                members.push(u);
                for &(v, _, _) in &adj[u] {
                    if comp_of[v].is_none() {
                        comp_of[v] = Some(cid);
                        queue.push_back(v);
                    }
                }
            }
            members.sort_unstable();
            components.push(members);
        }

        let mut order = Vec::with_capacity(self.instances.len());
        let mut by_instance = BTreeMap::new();

        for members in components {
            // Check grounded count in this connected component.
            let grounded: Vec<usize> = members
                .iter()
                .copied()
                .filter(|&i| self.instances[i].grounded)
                .collect();
            if grounded.len() > 1 {
                let names: Vec<&str> = grounded
                    .iter()
                    .map(|&i| self.instances[i].name.as_str())
                    .collect();
                return Err(CadError::input(format!(
                    "Grounded instances {} are connected by mates; unground one or remove a mate.",
                    names.join(", ")
                )));
            }

            let root = grounded.first().copied().unwrap_or(members[0]);
            let grounded_tree = !grounded.is_empty();

            // BFS from root, detecting any cycle (non-tree edge) with explicit participants.
            let mut parent: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
            let mut visited = BTreeSet::new();
            let mut queue = VecDeque::new();
            visited.insert(root);
            queue.push_back((root, 0usize, if grounded_tree { 0u8 } else { 6u8 }));

            while let Some((u, depth, dof)) = queue.pop_front() {
                let (p_id, pm_id, forward) = match parent.get(&u) {
                    None => (None, None, true),
                    Some(&(p, mi)) => {
                        let mate = &self.mates[mi];
                        let fwd = mate.first.instance == self.instances[p].id;
                        (Some(self.instances[p].id), Some(mate.id), fwd)
                    }
                };
                let pos = order.len();
                let inst_id = self.instances[u].id;
                by_instance.insert(inst_id, pos);
                order.push(MateTreeNode {
                    instance: inst_id,
                    parent: p_id,
                    parent_mate: pm_id,
                    traversed_forward: forward,
                    depth,
                    grounded_tree,
                    structural_dof: dof,
                });

                for &(v, mi, _) in &adj[u] {
                    if let Some(&(pu, pmi)) = parent.get(&u)
                        && pu == v
                        && pmi == mi
                    {
                        continue;
                    }
                    if visited.contains(&v) {
                        return Err(self.describe_cycle(u, v, mi, &parent));
                    }
                    visited.insert(v);
                    parent.insert(v, (u, mi));
                    let child_dof = if grounded_tree {
                        dof.saturating_add(self.mates[mi].kind.local_dof()).min(6)
                    } else {
                        6
                    };
                    queue.push_back((v, depth + 1, child_dof));
                }
            }
        }

        Ok(MateTreeAnalysis { order, by_instance })
    }

    fn describe_cycle(
        &self,
        u: usize,
        v: usize,
        closing_mate: usize,
        parent: &BTreeMap<usize, (usize, usize)>,
    ) -> CadError {
        // Trace paths to root to find LCA and emit the exact simple cycle.
        let mut path_u = vec![u];
        let mut cur = u;
        while let Some(&(p, _)) = parent.get(&cur) {
            path_u.push(p);
            cur = p;
        }
        let mut path_v = vec![v];
        let mut cur = v;
        while let Some(&(p, _)) = parent.get(&cur) {
            path_v.push(p);
            cur = p;
        }
        let pos_u: BTreeMap<usize, usize> = path_u
            .iter()
            .enumerate()
            .map(|(i, &node)| (node, i))
            .collect();
        let mut lca_v = 0;
        let mut lca_u = 0;
        for (iv, &node) in path_v.iter().enumerate() {
            if let Some(&iu) = pos_u.get(&node) {
                lca_u = iu;
                lca_v = iv;
                break;
            }
        }
        let mut cycle_nodes: Vec<usize> = path_u[..=lca_u].to_vec();
        for &node in path_v[..lca_v].iter().rev() {
            cycle_nodes.push(node);
        }
        cycle_nodes.push(u);

        let mut mate_names = Vec::new();
        for i in 0..lca_u {
            let (_, mi) = parent[&path_u[i]];
            mate_names.push(self.mates[mi].name.as_str());
        }
        for i in (0..lca_v).rev() {
            let (_, mi) = parent[&path_v[i]];
            mate_names.push(self.mates[mi].name.as_str());
        }
        mate_names.push(self.mates[closing_mate].name.as_str());

        let node_names: Vec<&str> = cycle_nodes
            .iter()
            .map(|&idx| self.instances[idx].name.as_str())
            .collect();
        CadError::input(format!(
            "Closed mate loop is not supported: {} (via {}).",
            node_names.join(" – "),
            mate_names.join(", ")
        ))
    }
}

/// Prepared external `.fcad` snapshot ready to store in an atomic transaction.
#[derive(Clone, Debug, PartialEq)]
pub struct ExternalPartInput {
    pub bytes: Vec<u8>,
    pub source_hash: ContentHash,
    pub source_name: Option<String>,
    pub body: ObjectId,
    pub default_name: String,
}

/// One typed assembly edit inside a document transaction.
#[derive(Clone, Debug, PartialEq)]
pub enum AssemblyEdit {
    /// Set or rename the assembly container (creates it if absent).
    RenameAssembly { id: ObjectId, name: String },
    /// Remove the entire assembly and reclaim its external snapshots.
    RemoveAssembly { id: ObjectId },
    /// Register a local Body as an assembly component.
    AddLocalComponent {
        id: ObjectId,
        name: Option<String>,
        body: ObjectId,
    },
    /// Register a STEP definition as an assembly component.
    AddStepComponent {
        id: ObjectId,
        name: Option<String>,
        import: ObjectId,
        definition_key: String,
    },
    /// Embed an external `.fcad` snapshot and register one of its Bodies as a component.
    AddExternalComponent {
        id: ObjectId,
        name: Option<String>,
        part: Box<ExternalPartInput>,
    },
    /// Replace an external component's embedded `.fcad` snapshot with a new revision.
    UpdateExternalComponent {
        component: ObjectId,
        part: Box<ExternalPartInput>,
    },
    /// Remove an unused component.
    RemoveComponent { component: ObjectId },
    /// Place a new instance of a component.
    AddInstance {
        id: OccurrenceId,
        component: ObjectId,
        name: Option<String>,
        placement: Transform,
        grounded: bool,
        visible: bool,
    },
    /// Update an instance's placement, grounded flag, visibility or name.
    MoveInstance {
        instance: OccurrenceId,
        placement: Option<Transform>,
        delta: Option<Transform>,
        grounded: Option<bool>,
        visible: Option<bool>,
        name: Option<String>,
    },
    /// Remove an unmated instance.
    RemoveInstance { instance: OccurrenceId },
    /// Add a named mate between two distinct instances.
    AddMate { mate: Box<AssemblyMate> },
    /// Update mate parameters, limits, kind, name or replacement anchors.
    UpdateMate {
        mate: ObjectId,
        name: Option<String>,
        kind: Option<MateKind>,
        first: Option<MateEnd>,
        second: Option<MateEnd>,
        offset_mm: Option<f64>,
        slide_x_mm: Option<f64>,
        slide_y_mm: Option<f64>,
        angle_rad: Option<f64>,
        flipped: Option<bool>,
        linear_limits: Option<Option<MateLimits>>,
        angular_limits: Option<Option<MateLimits>>,
    },
    /// Remove a mate.
    RemoveMate { mate: ObjectId },
}

impl AssemblyEdit {
    pub fn target_id(&self) -> ObjectId {
        match self {
            Self::RenameAssembly { id, .. }
            | Self::RemoveAssembly { id }
            | Self::AddLocalComponent { id, .. }
            | Self::AddStepComponent { id, .. }
            | Self::AddExternalComponent { id, .. } => *id,
            Self::UpdateExternalComponent { component, .. }
            | Self::RemoveComponent { component } => *component,
            Self::AddInstance { id, .. } => {
                ObjectId::from_bytes(id.to_bytes()).expect("OccurrenceId is a UUIDv7")
            }
            Self::MoveInstance { instance, .. } | Self::RemoveInstance { instance } => {
                ObjectId::from_bytes(instance.to_bytes()).expect("OccurrenceId is a UUIDv7")
            }
            Self::AddMate { mate } => mate.id,
            Self::UpdateMate { mate, .. } | Self::RemoveMate { mate } => *mate,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferritecad_types::{Point3, Vec3};

    fn dummy_anchor(kind: EntityKind) -> MateAnchor {
        let entity = EntityReference::new(crate::ReferenceMeaning {
            producer: ObjectId::new(),
            kind,
            digest: ContentHash::of_bytes(b"anchor"),
            selection: Selection::One,
        });
        match kind {
            EntityKind::Face => MateAnchor::Face { entity },
            EntityKind::Edge => MateAnchor::CircleCenter { entity },
            EntityKind::Vertex => MateAnchor::Point { entity },
        }
    }

    #[test]
    fn rigid_inverse_and_orthonormalize_stay_exact_over_1000_steps() {
        let rot = Transform::from_rotation(
            Vec3::new(1.0, 2.0, 3.0)
                .expect("v")
                .normalized()
                .expect("u"),
            0.37,
        )
        .expect("rot");
        let shift =
            Transform::from_translation(Vec3::new(12.5, -7.25, 4.125).expect("v")).expect("shift");
        let step = rot.then(&shift).expect("compose");
        let back = invert_rigid(&step).expect("invert");

        let mut cur = Transform::IDENTITY;
        for _ in 0..1000 {
            cur = orthonormalize_rigid(&cur.then(&step).expect("f")).expect("ortho");
            cur = orthonormalize_rigid(&cur.then(&back).expect("b")).expect("ortho");
        }
        validate_rigid(&cur).expect("still rigid");
        let p = Point3::new(100.0, -50.0, 25.0).expect("p");
        let moved = cur.apply_to_point(p).expect("apply");
        assert!((moved.x - p.x).abs() < 1e-9);
        assert!((moved.y - p.y).abs() < 1e-9);
        assert!((moved.z - p.z).abs() < 1e-9);
    }

    #[test]
    fn rejects_non_rigid_scale_shear_and_reflection() {
        let scaled = Transform::from_rows([
            [2.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ])
        .expect("rows");
        assert!(validate_rigid(&scaled).is_err());

        let reflected = Transform::from_rows([
            [-1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ])
        .expect("rows");
        assert!(validate_rigid(&reflected).is_err());
    }

    #[test]
    fn cycle_detection_reports_participant_names() {
        let comp = ObjectId::new();
        let a = OccurrenceId::new();
        let b = OccurrenceId::new();
        let c = OccurrenceId::new();
        let asm = Assembly {
            id: ObjectId::new(),
            name: "Loop".into(),
            components: vec![AssemblyComponent {
                id: comp,
                name: "Part".into(),
                source: ComponentSource::LocalBody {
                    body: ObjectId::new(),
                },
            }],
            instances: vec![
                AssemblyInstance {
                    id: a,
                    component: comp,
                    name: "Housing".into(),
                    placement: Transform::IDENTITY,
                    grounded: true,
                    visible: true,
                },
                AssemblyInstance {
                    id: b,
                    component: comp,
                    name: "Bearing 1".into(),
                    placement: Transform::IDENTITY,
                    grounded: false,
                    visible: true,
                },
                AssemblyInstance {
                    id: c,
                    component: comp,
                    name: "Shaft".into(),
                    placement: Transform::IDENTITY,
                    grounded: false,
                    visible: true,
                },
            ],
            mates: vec![
                AssemblyMate {
                    id: ObjectId::new(),
                    name: "M1".into(),
                    kind: MateKind::Rigid,
                    first: MateEnd {
                        instance: a,
                        anchor: dummy_anchor(EntityKind::Face),
                    },
                    second: MateEnd {
                        instance: b,
                        anchor: dummy_anchor(EntityKind::Face),
                    },
                    offset_mm: 0.0,
                    slide_x_mm: 0.0,
                    slide_y_mm: 0.0,
                    angle_rad: 0.0,
                    flipped: false,
                    linear_limits: None,
                    angular_limits: None,
                },
                AssemblyMate {
                    id: ObjectId::new(),
                    name: "M2".into(),
                    kind: MateKind::Revolute,
                    first: MateEnd {
                        instance: b,
                        anchor: dummy_anchor(EntityKind::Edge),
                    },
                    second: MateEnd {
                        instance: c,
                        anchor: dummy_anchor(EntityKind::Edge),
                    },
                    offset_mm: 0.0,
                    slide_x_mm: 0.0,
                    slide_y_mm: 0.0,
                    angle_rad: 0.0,
                    flipped: false,
                    linear_limits: None,
                    angular_limits: None,
                },
                AssemblyMate {
                    id: ObjectId::new(),
                    name: "M3".into(),
                    kind: MateKind::Revolute,
                    first: MateEnd {
                        instance: c,
                        anchor: dummy_anchor(EntityKind::Edge),
                    },
                    second: MateEnd {
                        instance: a,
                        anchor: dummy_anchor(EntityKind::Edge),
                    },
                    offset_mm: 0.0,
                    slide_x_mm: 0.0,
                    slide_y_mm: 0.0,
                    angle_rad: 0.0,
                    flipped: false,
                    linear_limits: None,
                    angular_limits: None,
                },
            ],
        };
        let err = asm.analyze_tree().expect_err("cycle must fail").to_string();
        assert!(err.contains("Housing"), "{err}");
        assert!(err.contains("Bearing 1"), "{err}");
        assert!(err.contains("Shaft"), "{err}");
        assert!(err.contains("M3"), "{err}");
    }

    #[test]
    fn multiple_grounded_instances_in_one_tree_are_rejected() {
        let comp = ObjectId::new();
        let a = OccurrenceId::new();
        let b = OccurrenceId::new();
        let asm = Assembly {
            id: ObjectId::new(),
            name: "TwoGrounded".into(),
            components: vec![AssemblyComponent {
                id: comp,
                name: "Part".into(),
                source: ComponentSource::LocalBody {
                    body: ObjectId::new(),
                },
            }],
            instances: vec![
                AssemblyInstance {
                    id: a,
                    component: comp,
                    name: "Base".into(),
                    placement: Transform::IDENTITY,
                    grounded: true,
                    visible: true,
                },
                AssemblyInstance {
                    id: b,
                    component: comp,
                    name: "Lid".into(),
                    placement: Transform::IDENTITY,
                    grounded: true,
                    visible: true,
                },
            ],
            mates: vec![AssemblyMate {
                id: ObjectId::new(),
                name: "Seat".into(),
                kind: MateKind::Rigid,
                first: MateEnd {
                    instance: a,
                    anchor: dummy_anchor(EntityKind::Face),
                },
                second: MateEnd {
                    instance: b,
                    anchor: dummy_anchor(EntityKind::Face),
                },
                offset_mm: 0.0,
                slide_x_mm: 0.0,
                slide_y_mm: 0.0,
                angle_rad: 0.0,
                flipped: false,
                linear_limits: None,
                angular_limits: None,
            }],
        };
        let err = asm
            .analyze_tree()
            .expect_err("two grounded connected instances")
            .to_string();
        assert!(err.contains("Base") && err.contains("Lid"), "{err}");
    }
}
