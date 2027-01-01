// SPDX-License-Identifier: MIT
//! Checks that a document is rebuildable before anything tries to rebuild it.
//!
//! Every check here answers a question a user would otherwise discover as a
//! confusing failure much later: is the graph acyclic, does each semantic
//! reference have a matching dependency edge, has a payload been corrupted on
//! disk. A wrong answer delivered confidently is worse than a refusal, so
//! anything that would make a rebuild meaningless is an error, and anything
//! this build merely cannot interpret is a warning.

use std::collections::{BTreeMap, BTreeSet};

use ferritecad_types::{ContentHash, ObjectId, Result};

use crate::document::Document;
use crate::graph::{DependencyRole, evaluation_order};
use crate::model::{ObjectKind, ObjectPayload, SolidOperation};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// The document cannot be rebuilt as it stands.
    Error,
    /// The document is usable, but something was not fully understood.
    Warning,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostic {
    pub severity: Severity,
    /// Stable machine-readable identifier, safe to match on in tests and tools.
    pub code: &'static str,
    pub message: String,
    pub object: Option<ObjectId>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ValidationReport {
    pub diagnostics: Vec<Diagnostic>,
}

impl ValidationReport {
    /// True when nothing blocks a rebuild. Warnings do not block.
    pub fn is_ok(&self) -> bool {
        !self
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }

    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
    }

    pub fn warnings(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
    }

    fn error(&mut self, code: &'static str, object: Option<ObjectId>, message: String) {
        self.diagnostics.push(Diagnostic {
            severity: Severity::Error,
            code,
            message,
            object,
        });
    }
}

pub(crate) fn validate(document: &Document) -> Result<ValidationReport> {
    let mut report = ValidationReport::default();
    let objects = document.objects()?;
    crate::history::check_markers(&objects)?;
    check_occurrence_ownership(&objects, &mut report);
    let by_id: BTreeMap<ObjectId, &crate::document::ObjectRecord> =
        objects.iter().map(|o| (o.id, o)).collect();

    let mut edges: BTreeSet<(ObjectId, ObjectId, DependencyRole)> = BTreeSet::new();
    for dep in document.dependencies()? {
        edges.insert((dep.dependent, dep.dependency, dep.role));
    }

    for &(id, tool, role) in &edges {
        if role == DependencyRole::ToolBody
            && !matches!(
                by_id.get(&id).map(|o| &o.payload),
                Some(ObjectPayload::Combine(c)) if c.tools.contains(&tool)
            )
            && !matches!(by_id.get(&id).map(|o| &o.payload),
                Some(ObjectPayload::CopyBody(c)) if c.source == crate::CopySource::Body(tool))
        {
            report.error(
                "combine.extra-tool",
                Some(id),
                format!("Unexpected tool dependency on {tool}"),
            );
        }
    }
    for object in &objects {
        check_payload_integrity(object, &mut report);
        check_parent(object, &by_id, &mut report);
        check_semantic_references(object, &by_id, &edges, &mut report);
        if matches!(object.payload, ObjectPayload::ImportedStep(_))
            && let Err(error) = document.step_import(object.id)
        {
            report.error(
                "imported-source.invalid",
                Some(object.id),
                error.to_string(),
            );
        }
    }
    if let Err(error) = document.require_imported_source_reachability() {
        report.error("imported-source.unreachable", None, error.to_string());
    }
    if let Err(error) = crate::step_body::check(objects.iter().map(|o| (o.id, &o.payload))) {
        report.error("step.part", None, error.to_string());
    }
    if let Err(error) = crate::combine::check(
        objects
            .iter()
            .map(|o| (o.id, o.name.as_deref(), &o.payload)),
    ) {
        report.error("combine.inputs", None, error.to_string());
    }
    match document.assembly() {
        Ok(Some(assembly)) => {
            if let Err(error) = assembly.validate(&objects) {
                report.error("assembly.invalid", Some(assembly.id), error.to_string());
            }
            if let Err(error) = document.check_assembly_sources(Some(&assembly)) {
                report.error("assembly.source", Some(assembly.id), error.to_string());
            }
            let step_occurrences: BTreeSet<_> = objects
                .iter()
                .filter_map(|o| match &o.payload {
                    ObjectPayload::ImportedStep(step) => Some(step),
                    _ => None,
                })
                .flat_map(|step| step.scene.instances.iter().map(|i| i.occurrence))
                .collect();
            for inst in &assembly.instances {
                if step_occurrences.contains(&inst.id) {
                    report.error(
                        "occurrence.duplicate",
                        Some(assembly.id),
                        format!(
                            "assembly instance {} collides with an imported STEP occurrence",
                            inst.id
                        ),
                    );
                }
            }
        }
        Ok(None) => {
            if let Err(error) = document.check_assembly_sources(None) {
                report.error("assembly.source", None, error.to_string());
            }
        }
        Err(error) => {
            report.error("assembly.invalid", None, error.to_string());
        }
    }
    check_parent_cycles(&objects, &mut report);
    check_feature_history(&objects, &mut report);

    // Ordering subsumes the cycle and dangling-edge checks, and reports which
    // objects are involved rather than merely that something is wrong.
    let nodes: Vec<ObjectId> = objects.iter().map(|o| o.id).collect();
    if let Err(error) = evaluation_order(&nodes, &document.dependencies()?) {
        report.error("graph.not-orderable", None, error.to_string());
    }

    Ok(report)
}

/// Payload validation checks uniqueness inside each import. The document must
/// also reject an ID copied between otherwise valid imports, before any native
/// feature is rebuilt or any stored STEP is handed to an importer. Use the
/// objects already decoded for validation; no second document or source read.
fn check_occurrence_ownership(
    objects: &[crate::document::ObjectRecord],
    report: &mut ValidationReport,
) {
    let mut owners = BTreeMap::new();
    for object in objects {
        let ObjectPayload::ImportedStep(imported) = &object.payload else {
            continue;
        };
        let scene = &imported.scene;
        for instance in &scene.instances {
            if let Some(owner) = owners.insert(instance.occurrence, object.id)
                && owner != object.id
            {
                report.error(
                    "occurrence.duplicate",
                    Some(object.id),
                    format!(
                        "occurrence {} is claimed by imported objects {owner} and {}; \
                         one placement identity must belong to one object",
                        instance.occurrence, object.id
                    ),
                );
            }
        }
    }
}

fn check_payload_integrity(object: &crate::document::ObjectRecord, report: &mut ValidationReport) {
    // The stored hash covers the raw envelope, not a re-encoding of a known
    // payload. A different producer may use another valid CBOR map order, and
    // that must not be mistaken for disk corruption.
    if ContentHash::of_bytes(object.storage_bytes()) != object.payload_hash {
        report.error(
            "object.payload-hash-mismatch",
            Some(object.id),
            format!(
                "object {} does not match its stored hash; the file may be corrupt",
                object.id
            ),
        );
    }
}

fn check_parent(
    object: &crate::document::ObjectRecord,
    by_id: &BTreeMap<ObjectId, &crate::document::ObjectRecord>,
    report: &mut ValidationReport,
) {
    let Some(parent) = object.parent else {
        return;
    };

    if parent == object.id {
        report.error(
            "object.self-parent",
            Some(object.id),
            format!("object {} is its own parent", object.id),
        );
    } else if !by_id.contains_key(&parent) {
        report.error(
            "object.missing-parent",
            Some(object.id),
            format!("object {} names missing parent {parent}", object.id),
        );
    }
}

/// Confirms that what a payload refers to also exists as a dependency edge.
///
/// The payload says what the model means; the edge says what order to rebuild
/// in. If they disagree, a feature can be evaluated before the thing it reads,
/// which is exactly the class of bug that produces a plausible but wrong solid.
fn check_semantic_references(
    object: &crate::document::ObjectRecord,
    by_id: &BTreeMap<ObjectId, &crate::document::ObjectRecord>,
    edges: &BTreeSet<(ObjectId, ObjectId, DependencyRole)>,
    report: &mut ValidationReport,
) {
    let require = |target: ObjectId,
                   role: DependencyRole,
                   expected: ObjectKind,
                   what: &str,
                   report: &mut ValidationReport| {
        match by_id.get(&target) {
            None => report.error(
                "reference.missing-target",
                Some(object.id),
                format!("{} {} refers to missing object {target}", what, object.id),
            ),
            Some(found) if found.payload.kind() != Some(expected) => report.error(
                "reference.wrong-kind",
                Some(object.id),
                format!(
                    "{} {} expects {} to be a {}, found {}",
                    what,
                    object.id,
                    target,
                    expected.as_str(),
                    found.payload.type_name()
                ),
            ),
            Some(_) => {}
        }

        if !edges.contains(&(object.id, target, role)) {
            report.error(
                "reference.missing-edge",
                Some(object.id),
                format!(
                    "{} {} refers to {target} but no {} dependency records it",
                    what,
                    object.id,
                    role.as_str()
                ),
            );
        }
    };

    match &object.payload {
        ObjectPayload::DatumPlane(_)
        | ObjectPayload::DatumAxis(_)
        | ObjectPayload::DatumPoint(_) => {
            if let ObjectPayload::DatumPlane(crate::DatumPlane::Offset { from, .. }) =
                &object.payload
            {
                require(
                    *from,
                    DependencyRole::Plane,
                    ObjectKind::DatumPlane,
                    "offset plane",
                    report,
                );
            }
            if let ObjectPayload::DatumPlane(crate::DatumPlane::Face { result, .. }) =
                &object.payload
            {
                match by_id.get(result) {
                    Some(found) if found.payload.kind().is_some_and(ObjectKind::is_feature) => {}
                    _ => report.error(
                        "reference.wrong-kind",
                        Some(object.id),
                        format!("datum plane {} requires feature result {result}", object.id),
                    ),
                }
                if !edges.contains(&(object.id, *result, DependencyRole::Support)) {
                    report.error(
                        "reference.missing-edge",
                        Some(object.id),
                        format!(
                            "datum plane {} has no support dependency on {result}",
                            object.id
                        ),
                    );
                }
            }
            let expected = object.payload.dependencies(object.id);
            for (input, _) in object.payload.construction_inputs() {
                let (id, role) = input.dependency();
                match role {
                    DependencyRole::Plane => require(id, role, input.datum_kind(), "datum", report),
                    DependencyRole::Profile => {
                        require(id, role, ObjectKind::Sketch, "datum plane", report)
                    }
                    _ => {
                        if !by_id
                            .get(&id)
                            .and_then(|o| o.payload.kind())
                            .is_some_and(ObjectKind::is_feature)
                            || !edges.contains(&(object.id, id, role))
                        {
                            report.error(
                                "reference.invalid-support",
                                Some(object.id),
                                format!("datum plane {} needs a feature result at {id}", object.id),
                            );
                        }
                    }
                }
            }
            for &(dependent, dependency, role) in edges {
                if dependent == object.id
                    && matches!(
                        role,
                        DependencyRole::Plane | DependencyRole::Support | DependencyRole::Profile
                    )
                    && !expected
                        .iter()
                        .any(|d| d.dependency == dependency && d.role == role)
                {
                    report.error(
                        "reference.unexpected-edge",
                        Some(object.id),
                        format!(
                            "datum plane {} has an unexpected {} dependency on {dependency}",
                            object.id,
                            role.as_str()
                        ),
                    );
                }
            }
        }
        ObjectPayload::Sketch(sketch) => {
            require(
                sketch.plane,
                DependencyRole::Plane,
                ObjectKind::DatumPlane,
                "sketch",
                report,
            );
            let sources = sketch
                .curves
                .iter()
                .filter_map(|c| c.projection.as_ref().map(|p| p.result))
                .collect::<BTreeSet<_>>();
            for &id in &sources {
                if !by_id
                    .get(&id)
                    .is_some_and(|o| o.payload.kind().is_some_and(ObjectKind::is_feature))
                    || !edges.contains(&(object.id, id, DependencyRole::Support))
                {
                    report.error(
                        "projection.missing-result",
                        Some(object.id),
                        format!("Sketch needs a projection support on feature {id}"),
                    );
                }
            }
            for &(dependent, dependency, role) in edges {
                if dependent == object.id
                    && role == DependencyRole::Support
                    && !sources.contains(&dependency)
                {
                    report.error(
                        "projection.extra-support",
                        Some(object.id),
                        format!("Unexpected sketch support on {dependency}"),
                    );
                }
            }
        }
        ObjectPayload::Extrude(extrude) => {
            let support = extrude.end_condition.support();
            if let Some(result) = support {
                if !by_id
                    .get(&result)
                    .is_some_and(|o| o.payload.kind().is_some_and(ObjectKind::is_feature))
                {
                    report.error(
                        "reference.wrong-kind",
                        Some(object.id),
                        format!("extrude {} requires feature result {result}", object.id),
                    );
                }
                if !edges.contains(&(object.id, result, DependencyRole::Support)) {
                    report.error(
                        "reference.missing-edge",
                        Some(object.id),
                        format!(
                            "extrude {} has no support dependency on {result}",
                            object.id
                        ),
                    );
                }
            }
            for &(dependent, dependency, role) in edges {
                if dependent == object.id
                    && role == DependencyRole::Support
                    && support != Some(dependency)
                {
                    report.error(
                        "reference.unexpected-edge",
                        Some(object.id),
                        format!(
                            "extrude {} has an unexpected support dependency on {dependency}",
                            object.id
                        ),
                    );
                }
            }
            require(
                extrude.profile,
                DependencyRole::Profile,
                ObjectKind::Sketch,
                "extrude",
                report,
            );
            check_sweep_predecessor(
                object,
                extrude.operation,
                extrude.previous,
                by_id,
                edges,
                report,
            );
        }
        ObjectPayload::Fillet(fillet) => check_sweep_predecessor(
            object,
            crate::SolidOperation::Cut,
            Some(fillet.previous),
            by_id,
            edges,
            report,
        ),
        ObjectPayload::Chamfer(chamfer) => check_sweep_predecessor(
            object,
            crate::SolidOperation::Cut,
            Some(chamfer.previous),
            by_id,
            edges,
            report,
        ),
        ObjectPayload::Rib(h) => {
            require(
                h.sketch,
                DependencyRole::Profile,
                ObjectKind::Sketch,
                "rib",
                report,
            );
            check_sweep_predecessor(
                object,
                crate::SolidOperation::Add,
                Some(h.previous),
                by_id,
                edges,
                report,
            );
        }
        ObjectPayload::Boss(h) => {
            if let crate::BossExtent::UpToFace { result, .. } = h.extent {
                if !by_id
                    .get(&result)
                    .is_some_and(|o| o.payload.kind().is_some_and(ObjectKind::is_feature))
                {
                    report.error(
                        "reference.wrong-kind",
                        Some(object.id),
                        format!("boss {} requires feature result {result}", object.id),
                    );
                }
                if !edges.contains(&(object.id, result, DependencyRole::Support)) {
                    report.error(
                        "reference.missing-edge",
                        Some(object.id),
                        format!("boss {} has no support dependency on {result}", object.id),
                    );
                }
            }
            require(
                h.sketch,
                DependencyRole::Profile,
                ObjectKind::Sketch,
                "boss",
                report,
            );
            check_sweep_predecessor(
                object,
                crate::SolidOperation::Add,
                Some(h.previous),
                by_id,
                edges,
                report,
            );
        }
        ObjectPayload::Hole(h) => {
            require(
                h.sketch,
                DependencyRole::Profile,
                ObjectKind::Sketch,
                "hole",
                report,
            );
            check_sweep_predecessor(
                object,
                crate::SolidOperation::Cut,
                Some(h.previous),
                by_id,
                edges,
                report,
            );
        }
        ObjectPayload::Draft(d) => {
            require(
                d.plane,
                DependencyRole::Plane,
                ObjectKind::DatumPlane,
                "draft",
                report,
            );
            check_sweep_predecessor(
                object,
                crate::SolidOperation::Cut,
                Some(d.previous),
                by_id,
                edges,
                report,
            );
        }
        ObjectPayload::StepBody(part) => require(
            part.import,
            DependencyRole::Support,
            ObjectKind::ImportedStep,
            "STEP part",
            report,
        ),
        ObjectPayload::MoveBody(crate::MoveBody { motion, .. })
        | ObjectPayload::CopyBody(crate::CopyBody { motion, .. }) => {
            if let ObjectPayload::CopyBody(c) = &object.payload {
                match c.source {
                    crate::CopySource::Body(id) => require(
                        id,
                        DependencyRole::ToolBody,
                        ObjectKind::Body,
                        "Copy",
                        report,
                    ),
                    crate::CopySource::Feature(id) => {
                        if !by_id
                            .get(&id)
                            .and_then(|o| o.payload.kind())
                            .is_some_and(ObjectKind::is_feature)
                            || !edges.contains(&(object.id, id, DependencyRole::Support))
                        {
                            report.error(
                                "copy.source",
                                Some(object.id),
                                "Copy requires a feature result".to_owned(),
                            );
                        }
                    }
                }
            } else {
                check_sweep_predecessor(
                    object,
                    crate::SolidOperation::Cut,
                    object.payload.previous_feature(),
                    by_id,
                    edges,
                    report,
                );
            }
            for (source, _) in motion.inputs() {
                let (id, role) = source.dependency();
                match role {
                    DependencyRole::Plane => {
                        require(id, role, source.datum_kind(), "Motion", report)
                    }
                    DependencyRole::Profile => {
                        require(id, role, ObjectKind::Sketch, "Motion", report)
                    }
                    _ => {
                        if !by_id
                            .get(&id)
                            .and_then(|o| o.payload.kind())
                            .is_some_and(ObjectKind::is_feature)
                            || !edges.contains(&(object.id, id, role))
                        {
                            report.error(
                                "reference.invalid-support",
                                Some(object.id),
                                format!("Motion needs a feature result at {id}"),
                            );
                        }
                    }
                }
            }
        }
        ObjectPayload::SplitBody(s) => {
            check_sweep_predecessor(
                object,
                crate::SolidOperation::Cut,
                Some(s.previous),
                by_id,
                edges,
                report,
            );
            let (id, role) = s.plane.dependency();
            match s.plane {
                crate::DatumReference::Plane { .. } => {
                    require(id, role, ObjectKind::DatumPlane, "Split", report)
                }
                _ => {
                    if !by_id
                        .get(&id)
                        .and_then(|o| o.payload.kind())
                        .is_some_and(ObjectKind::is_feature)
                        || !edges.contains(&(object.id, id, role))
                    {
                        report.error(
                            "reference.invalid-support",
                            Some(object.id),
                            format!("Split needs a planar face at {id}"),
                        );
                    }
                }
            }
        }
        ObjectPayload::Combine(c) => {
            check_sweep_predecessor(object, c.operation, Some(c.previous), by_id, edges, report);
            for &tool in &c.tools {
                require(
                    tool,
                    DependencyRole::ToolBody,
                    ObjectKind::Body,
                    "Combine",
                    report,
                );
            }
        }
        ObjectPayload::Pattern(p) => {
            if let Some(source) = p.guide() {
                let (id, role) = source.dependency();
                match role {
                    DependencyRole::Plane => {
                        require(id, role, source.datum_kind(), "Pattern", report)
                    }
                    DependencyRole::Profile => {
                        require(id, role, ObjectKind::Sketch, "Pattern", report)
                    }
                    _ if !by_id
                        .get(&id)
                        .is_some_and(|o| o.payload.kind().is_some_and(ObjectKind::is_feature)) =>
                    {
                        report.error(
                            "pattern.guide",
                            Some(object.id),
                            "Select a model edge".to_owned(),
                        )
                    }
                    _ => {}
                }
            }
            check_sweep_predecessor(
                object,
                crate::SolidOperation::Cut,
                Some(p.previous),
                by_id,
                edges,
                report,
            );
            if let Err(e) = p.check_sources(|id| by_id.get(&id).map(|o| &o.payload)) {
                report.error("pattern.source", Some(object.id), e.to_string());
            }
            let expected: BTreeSet<_> = object
                .payload
                .dependencies(object.id)
                .into_iter()
                .map(|d| (d.dependency, d.role))
                .collect();
            let actual: BTreeSet<_> = edges
                .iter()
                .filter(|(id, _, r)| *id == object.id && *r != DependencyRole::Parameter)
                .map(|(_, id, r)| (*id, *r))
                .collect();
            if actual != expected {
                report.error(
                    "pattern.dependencies",
                    Some(object.id),
                    format!("pattern {} has inconsistent dependencies", object.id),
                );
            }
        }
        ObjectPayload::Lip(l) => check_sweep_predecessor(
            object,
            SolidOperation::Add,
            Some(l.previous),
            by_id,
            edges,
            report,
        ),
        ObjectPayload::Fingers(l) => check_sweep_predecessor(
            object,
            SolidOperation::Add,
            Some(l.previous),
            by_id,
            edges,
            report,
        ),
        ObjectPayload::Grid(l) => check_sweep_predecessor(
            object,
            SolidOperation::Cut,
            Some(l.previous),
            by_id,
            edges,
            report,
        ),
        ObjectPayload::Groove(g) => {
            check_sweep_predecessor(
                object,
                SolidOperation::Cut,
                Some(g.previous),
                by_id,
                edges,
                report,
            );
            if !matches!(
                by_id.get(&g.lip).map(|o| &o.payload),
                Some(ObjectPayload::Lip(_))
            ) || !edges.contains(&(object.id, g.lip, DependencyRole::Support))
            {
                report.error(
                    "groove.lip",
                    Some(object.id),
                    "A groove requires its matching lip.".to_owned(),
                );
            }
        }
        ObjectPayload::Hook(l) => check_sweep_predecessor(
            object,
            SolidOperation::Add,
            Some(l.previous),
            by_id,
            edges,
            report,
        ),
        ObjectPayload::Catch(g) => {
            check_sweep_predecessor(
                object,
                SolidOperation::Cut,
                Some(g.previous),
                by_id,
                edges,
                report,
            );
            if !matches!(
                by_id.get(&g.hook).map(|o| &o.payload),
                Some(ObjectPayload::Hook(_))
            ) || !edges.contains(&(object.id, g.hook, DependencyRole::Support))
            {
                report.error(
                    "catch.hook",
                    Some(object.id),
                    "A catch requires its matching hook.".to_owned(),
                );
            }
        }
        ObjectPayload::Sockets(g) => {
            check_sweep_predecessor(
                object,
                SolidOperation::Cut,
                Some(g.previous),
                by_id,
                edges,
                report,
            );
            if !matches!(
                by_id.get(&g.fingers).map(|o| &o.payload),
                Some(ObjectPayload::Fingers(_))
            ) || !edges.contains(&(object.id, g.fingers, DependencyRole::Support))
            {
                report.error(
                    "sockets.fingers",
                    Some(object.id),
                    "Sockets require matching fingers.".to_owned(),
                );
            }
        }
        ObjectPayload::Thread(edit) => check_sweep_predecessor(
            object,
            crate::SolidOperation::Cut,
            Some(edit.previous),
            by_id,
            edges,
            report,
        ),
        ObjectPayload::DeleteFaces(edit) => check_sweep_predecessor(
            object,
            crate::SolidOperation::Cut,
            Some(edit.previous),
            by_id,
            edges,
            report,
        ),
        ObjectPayload::MoveFaces(edit) => check_sweep_predecessor(
            object,
            crate::SolidOperation::Cut,
            Some(edit.previous),
            by_id,
            edges,
            report,
        ),
        ObjectPayload::Shell(shell) => check_sweep_predecessor(
            object,
            crate::SolidOperation::Cut,
            Some(shell.previous),
            by_id,
            edges,
            report,
        ),
        ObjectPayload::KeepSolids(keep) => check_sweep_predecessor(
            object,
            crate::SolidOperation::Cut,
            Some(keep.previous),
            by_id,
            edges,
            report,
        ),
        ObjectPayload::Pipe(p) => {
            for source in p.references() {
                let (id, role) = source.dependency();
                if role == DependencyRole::Plane {
                    require(id, role, source.datum_kind(), "Pipe", report);
                }
            }
            check_sweep_predecessor(object, p.operation, p.previous, by_id, edges, report);
            for dep in object.payload.dependencies(object.id) {
                let id = dep.dependency;
                match dep.role {
                    DependencyRole::Profile => {
                        require(id, dep.role, ObjectKind::Sketch, "Pipe", report)
                    }
                    DependencyRole::Support
                        if !by_id.get(&id).is_some_and(|o| {
                            o.payload.kind().is_some_and(ObjectKind::is_feature)
                        }) || !edges.contains(&(object.id, id, dep.role)) =>
                    {
                        report.error(
                            "pipe.support",
                            Some(object.id),
                            format!("Pipe needs a feature result at {id}"),
                        )
                    }
                    _ => {}
                }
            }
        }
        ObjectPayload::Sweep(s) => {
            check_sweep_predecessor(object, s.operation, s.previous, by_id, edges, report);
            for id in [s.profile, s.path] {
                require(
                    id,
                    DependencyRole::Profile,
                    ObjectKind::Sketch,
                    "sweep",
                    report,
                );
            }
        }
        ObjectPayload::Loft(loft) => {
            check_sweep_predecessor(object, loft.operation, loft.previous, by_id, edges, report);
            for id in &loft.profiles {
                require(
                    *id,
                    DependencyRole::Profile,
                    ObjectKind::Sketch,
                    "loft",
                    report,
                );
            }
        }
        ObjectPayload::Revolve(crate::Revolve {
            profile,
            axis,
            operation,
            previous,
            ..
        })
        | ObjectPayload::Helix(crate::Helix {
            profile,
            axis,
            operation,
            previous,
            ..
        }) => {
            let helix = matches!(object.payload, ObjectPayload::Helix(_));
            check_sweep_predecessor(object, *operation, *previous, by_id, edges, report);
            if let crate::RevolveAxis::Datum(id) = axis {
                require(
                    *id,
                    DependencyRole::Plane,
                    ObjectKind::DatumAxis,
                    "Axis",
                    report,
                );
            }
            if let crate::RevolveAxis::Line(line) = axis {
                let found = by_id.get(profile).and_then(|o| match &o.payload {
                    ObjectPayload::Sketch(s) => s.curves.iter().find(|c| c.id == *line),
                    _ => None,
                });
                if !found.is_some_and(|c| matches!(c.geometry, crate::SketchGeometry::Line { .. }))
                {
                    let (code, label) = if helix {
                        ("helix.axis", format!("Helix {}", object.id))
                    } else {
                        ("revolve.axis", "revolve".to_owned())
                    };
                    report.error(
                        code,
                        Some(object.id),
                        format!("{label} axis {line} is not a Line of its profile sketch"),
                    );
                }
            }
            require(
                *profile,
                DependencyRole::Profile,
                ObjectKind::Sketch,
                if helix { "helix" } else { "revolve" },
                report,
            );
        }
        ObjectPayload::Body(body) => {
            if let Some(tip) = body.tip_feature {
                match by_id.get(&tip) {
                    None => report.error(
                        "reference.missing-target",
                        Some(object.id),
                        format!("body {} refers to missing tip feature {tip}", object.id),
                    ),
                    Some(found) if !found.payload.kind().is_some_and(ObjectKind::is_feature) => {
                        report.error(
                            "reference.wrong-kind",
                            Some(object.id),
                            format!(
                                "body {} expects {tip} to be a feature, found {}",
                                object.id,
                                found.payload.type_name()
                            ),
                        );
                    }
                    Some(_) => {}
                }
                if !edges.contains(&(object.id, tip, DependencyRole::BodyTip)) {
                    report.error(
                        "reference.missing-edge",
                        Some(object.id),
                        format!(
                            "body {} refers to tip feature {tip} but no body_tip dependency records it",
                            object.id
                        ),
                    );
                }
            }
        }
        _ => {}
    }
}

/// A feature history is a chain, and every body has at most one of them.
///
/// Two features that both modify the same earlier result would be two versions
/// of one body, and nothing in this build says which of them the body is. Two
/// bodies naming one tip would be one solid shown twice. Both are refused here
/// rather than at the evaluator, because they are facts about what the document
/// says and not about what a kernel would do with it.
fn check_feature_history(objects: &[crate::document::ObjectRecord], report: &mut ValidationReport) {
    let mut consumers: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
    let mut owners: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
    for object in objects {
        match &object.payload {
            ObjectPayload::Extrude(_)
            | ObjectPayload::Revolve(_)
            | ObjectPayload::Loft(_)
            | ObjectPayload::Sweep(_)
            | ObjectPayload::Pipe(_)
            | ObjectPayload::Helix(_)
            | ObjectPayload::Fillet(_)
            | ObjectPayload::Chamfer(_)
            | ObjectPayload::Rib(_)
            | ObjectPayload::Boss(_)
            | ObjectPayload::Hole(_)
            | ObjectPayload::MoveBody(_)
            | ObjectPayload::StepBody(_)
            | ObjectPayload::CopyBody(_)
            | ObjectPayload::Combine(_)
            | ObjectPayload::Pattern(_)
            | ObjectPayload::MoveFaces(_)
            | ObjectPayload::Thread(_)
            | ObjectPayload::Lip(_)
            | ObjectPayload::Hook(_)
            | ObjectPayload::Fingers(_)
            | ObjectPayload::Grid(_)
            | ObjectPayload::Groove(_)
            | ObjectPayload::Catch(_)
            | ObjectPayload::Sockets(_)
            | ObjectPayload::DeleteFaces(_)
            | ObjectPayload::Draft(_)
            | ObjectPayload::Shell(_)
            | ObjectPayload::SplitBody(_)
            | ObjectPayload::KeepSolids(_) => {
                if let Some(previous) = object.payload.previous_feature() {
                    consumers.entry(previous).or_default().push(object.id);
                }
            }
            ObjectPayload::Body(body) => {
                if let Some(tip) = body.tip_feature {
                    owners.entry(tip).or_default().push(object.id);
                }
            }
            _ => {}
        }
    }
    for (feature, mut claimants) in consumers {
        if claimants.len() > 1 {
            claimants.sort_unstable();
            report.error(
                "feature.forked-history",
                Some(feature),
                format!(
                    "features {} all modify {feature}, and a body has one history rather than \
                         several",
                    claimants
                        .iter()
                        .map(ObjectId::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
        }
    }
    for (feature, mut bodies) in owners {
        if bodies.len() > 1 {
            bodies.sort_unstable();
            report.error(
                "body.shared-tip",
                Some(feature),
                format!(
                    "bodies {} all expose {feature} as their tip, so one solid would appear as \
                         several",
                    bodies
                        .iter()
                        .map(ObjectId::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
        }
    }

    // Different tips can still own the same history. Stop at an already
    // visited feature, both to avoid traversing a shared suffix repeatedly and
    // to leave malformed cycles to the existing graph validator.
    let predecessors: BTreeMap<_, _> = objects
        .iter()
        .filter_map(|object| match &object.payload {
            ObjectPayload::Extrude(_)
            | ObjectPayload::Revolve(_)
            | ObjectPayload::Loft(_)
            | ObjectPayload::Sweep(_)
            | ObjectPayload::Pipe(_)
            | ObjectPayload::Helix(_)
            | ObjectPayload::Fillet(_)
            | ObjectPayload::Chamfer(_)
            | ObjectPayload::Rib(_)
            | ObjectPayload::Boss(_)
            | ObjectPayload::Hole(_)
            | ObjectPayload::MoveBody(_)
            | ObjectPayload::StepBody(_)
            | ObjectPayload::CopyBody(_)
            | ObjectPayload::Combine(_)
            | ObjectPayload::Pattern(_)
            | ObjectPayload::MoveFaces(_)
            | ObjectPayload::Thread(_)
            | ObjectPayload::Lip(_)
            | ObjectPayload::Hook(_)
            | ObjectPayload::Fingers(_)
            | ObjectPayload::Grid(_)
            | ObjectPayload::Groove(_)
            | ObjectPayload::Catch(_)
            | ObjectPayload::Sockets(_)
            | ObjectPayload::DeleteFaces(_)
            | ObjectPayload::Draft(_)
            | ObjectPayload::Shell(_)
            | ObjectPayload::SplitBody(_)
            | ObjectPayload::KeepSolids(_) => Some((object.id, object.payload.previous_feature())),
            _ => None,
        })
        .collect();
    let mut history_owners = BTreeMap::new();
    for object in objects {
        let ObjectPayload::Body(body) = &object.payload else {
            continue;
        };
        let mut current = body.tip_feature;
        while let Some(feature) = current {
            if let Some(other) = history_owners.get(&feature) {
                if *other != object.id {
                    report.error(
                        "body.shared-history",
                        Some(feature),
                        format!(
                            "bodies {other} and {} both own feature {feature} through their tips",
                            object.id,
                        ),
                    );
                }
                break;
            }
            history_owners.insert(feature, object.id);
            current = predecessors.get(&feature).copied().flatten();
        }
    }
    for row in objects {
        if let ObjectPayload::Groove(g) = &row.payload
            && history_owners.get(&row.id) == history_owners.get(&g.lip)
        {
            report.error(
                "groove.body",
                Some(row.id),
                "Choose a different body for the groove.".to_owned(),
            );
        }
        if let ObjectPayload::Catch(g) = &row.payload
            && history_owners.get(&row.id) == history_owners.get(&g.hook)
        {
            report.error(
                "catch.body",
                Some(row.id),
                "Choose a different body for the catch.".to_owned(),
            );
        }
        if let ObjectPayload::Sockets(g) = &row.payload
            && history_owners.get(&row.id) == history_owners.get(&g.fingers)
        {
            report.error(
                "sockets.body",
                Some(row.id),
                "Choose a different body for the sockets.".to_owned(),
            );
        }
    }
}

/// The presentation hierarchy is distinct from the feature DAG, but it must
/// still be a forest. A two-node parent loop makes tree UI traversal recurse
/// forever even though the evaluator graph itself is acyclic.
fn check_parent_cycles(objects: &[crate::document::ObjectRecord], report: &mut ValidationReport) {
    let parents: BTreeMap<ObjectId, Option<ObjectId>> = objects
        .iter()
        .map(|object| (object.id, object.parent))
        .collect();

    for object in objects {
        let mut seen = BTreeSet::new();
        let mut current = Some(object.id);
        while let Some(id) = current {
            if !seen.insert(id) {
                report.error(
                    "object.parent-cycle",
                    Some(object.id),
                    format!("object hierarchy contains a parent cycle through {id}"),
                );
                break;
            }
            current = parents.get(&id).copied().flatten();
        }
    }
}

fn check_sweep_predecessor(
    object: &crate::ObjectRecord,
    operation: SolidOperation,
    previous: Option<ObjectId>,
    by_id: &BTreeMap<ObjectId, &crate::ObjectRecord>,
    edges: &BTreeSet<(ObjectId, ObjectId, DependencyRole)>,
    report: &mut ValidationReport,
) {
    match (operation, previous) {
        (SolidOperation::NewBody, Some(previous)) => report.error(
            "feature.unused-predecessor",
            Some(object.id),
            format!(
                "feature {} starts a body and also names {previous} as the result it \
                         modifies",
                object.id
            ),
        ),
        (SolidOperation::NewBody, None) => {}
        (_, None) => report.error(
            "feature.missing-predecessor",
            Some(object.id),
            format!(
                "feature {} modifies an existing solid but names no earlier feature",
                object.id
            ),
        ),
        (_, Some(previous)) if previous == object.id => report.error(
            "feature.self-predecessor",
            Some(object.id),
            format!(
                "feature {} names itself as the result it modifies",
                object.id
            ),
        ),
        (_, Some(previous)) => {
            match by_id.get(&previous) {
                None => report.error(
                    "reference.missing-target",
                    Some(object.id),
                    format!("feature {} modifies missing feature {previous}", object.id),
                ),
                Some(found) if !found.payload.kind().is_some_and(ObjectKind::is_feature) => {
                    report.error(
                        "reference.wrong-kind",
                        Some(object.id),
                        format!(
                            "feature {} expects {previous} to be a feature, found {}",
                            object.id,
                            found.payload.type_name()
                        ),
                    );
                }
                Some(_) => {}
            }
            if !edges.contains(&(object.id, previous, DependencyRole::Predecessor)) {
                report.error(
                    "reference.missing-edge",
                    Some(object.id),
                    format!(
                        "feature {} modifies {previous} but no predecessor dependency \
                                 records it",
                        object.id
                    ),
                );
            }
        }
    }
}
