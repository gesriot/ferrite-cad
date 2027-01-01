// SPDX-License-Identifier: MIT
//! Kernel-free presentation of stored history, never a claim of DAG ownership.

use std::collections::{BTreeMap, BTreeSet};

use crate::{EntityKind, EntityReference};
use ferritecad_types::{ContentHash, ObjectId, StableEntityId};
use std::sync::Arc;

use crate::{Dependency, DependencyRole, ObjectPayload, ObjectRecord, SolidOperation};

impl ObjectPayload {
    /// Tree label before duplicate names receive presentation-only suffixes.
    pub(crate) fn tree_label(&self, name: Option<&str>) -> String {
        name.filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| self.display_kind())
            .replace(['\n', '\r'], " ")
    }

    /// Operation name for people, including the subtractive case of Extrude.
    pub fn display_kind(&self) -> &'static str {
        match self {
            Self::Extrude(e) if e.operation == SolidOperation::Cut => "Cut",
            Self::MoveBody(crate::MoveBody {
                motion: crate::Motion::Scale { .. },
                ..
            }) => "Scale",
            _ => self.kind().map_or("object", |kind| kind.label()),
        }
    }
}

/// Short labels in document order. History and profile references share their object's rank.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ObjectLabels(BTreeMap<ObjectId, String>, Arc<ReferenceLabels>);

/// Presentation only. A name may still be known even after losing its last
/// descendant at one particular consumption.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReferenceLabels {
    pub names: BTreeMap<(ObjectId, EntityKind, ContentHash), String>,
    pub missing: BTreeSet<StableEntityId>,
    pub failures: BTreeMap<ObjectId, String>,
    pub problems: BTreeMap<ObjectId, (ObjectId, Vec<StableEntityId>)>,
}

impl ObjectLabels {
    /// Count stored objects once, before adding any references or status annotations.
    pub fn new(objects: &[ObjectRecord]) -> Self {
        Self::from_rows(
            objects
                .iter()
                .map(|o| (o.id, o.name.as_deref(), &o.payload)),
        )
    }

    /// Build the same labels for pending or evaluated rows in document order.
    pub fn from_rows<'a>(
        rows: impl Iterator<Item = (ObjectId, Option<&'a str>, &'a ObjectPayload)>,
    ) -> Self {
        Self::assemble(rows, true)
    }

    /// Preserve the original spellings of unnamed objects on the JSON wire.
    pub fn diagnostic_rows<'a>(
        rows: impl Iterator<Item = (ObjectId, Option<&'a str>, &'a ObjectPayload)>,
    ) -> Self {
        Self::assemble(rows, false)
    }

    fn assemble<'a>(
        rows: impl Iterator<Item = (ObjectId, Option<&'a str>, &'a ObjectPayload)>,
        number: bool,
    ) -> Self {
        let mut groups = BTreeMap::<String, Vec<_>>::new();
        let rows: Vec<_> = rows.collect();
        let mut taken: BTreeSet<_> = rows
            .iter()
            .filter_map(|(_, name, _)| name.map(str::to_owned))
            .collect();
        let mut counters = BTreeMap::new();
        for (id, name, payload) in rows {
            if number
                && name.is_none_or(|s| s.trim().is_empty())
                && let Some(prefix) = match payload {
                    ObjectPayload::DatumAxis(_) => Some("Axis"),
                    ObjectPayload::DatumPoint(_) => Some("Point"),
                    ObjectPayload::DatumPlane(_) => Some("Plane"),
                    ObjectPayload::Sketch(_) => Some("Sketch"),
                    _ => None,
                }
            {
                let n = counters.entry(prefix).or_insert(0);
                loop {
                    *n += 1;
                    let label = format!("{prefix} {n}");
                    if taken.insert(label.clone()) {
                        groups.entry(label).or_default().push(id);
                        break;
                    }
                }
                continue;
            }
            let label = payload.tree_label(name);
            groups.entry(label).or_default().push(id);
        }
        let mut names = BTreeMap::new();
        for (name, ids) in groups {
            if let [id] = ids.as_slice() {
                names.insert(*id, name);
            } else {
                for (i, id) in ids.into_iter().enumerate() {
                    names.insert(id, format!("{name} #{}", i + 1));
                }
            }
        }
        Self(names, Arc::default())
    }

    pub fn bind(&mut self, labels: ReferenceLabels) {
        self.1 = Arc::new(labels);
    }

    pub fn profile_problem(&self, object: ObjectId) -> Option<(ObjectId, &[StableEntityId])> {
        self.1
            .problems
            .get(&object)
            .map(|(sketch, curves)| (*sketch, curves.as_slice()))
    }

    pub fn mark_failure(&mut self, id: ObjectId, message: String) {
        Arc::make_mut(&mut self.1).failures.insert(id, message);
    }
    pub fn failure(&self, id: ObjectId) -> Option<&str> {
        self.1.failures.get(&id).map(String::as_str)
    }

    pub fn mark_profile(
        &mut self,
        object: ObjectId,
        sketch: ObjectId,
        curves: Vec<StableEntityId>,
    ) {
        Arc::make_mut(&mut self.1)
            .problems
            .insert(object, (sketch, curves));
    }

    pub fn geometry(
        &self,
        producer: ObjectId,
        kind: EntityKind,
        digest: ContentHash,
    ) -> Option<&str> {
        self.1
            .names
            .get(&(producer, kind, digest))
            .map(String::as_str)
    }

    pub fn missing_inputs(&self, payload: &ObjectPayload) -> Vec<String> {
        payload
            .model_inputs()
            .into_iter()
            .filter(|(_, r)| self.missing(*r))
            .map(|(_, r)| self.reference(r))
            .collect()
    }

    pub fn missing(&self, r: EntityReference) -> bool {
        self.1.missing.contains(&r.id)
    }

    pub fn reference(&self, r: EntityReference) -> String {
        let m = r.meaning;
        let known = self.geometry(m.producer, m.kind, m.digest);
        let mut label = known.map_or_else(
            || format!("{:?} of {}", m.kind, self.get(m.producer)),
            str::to_owned,
        );
        if known.is_none() || self.1.missing.contains(&r.id) {
            label.push_str(" – missing");
        }
        label
    }

    /// A name without status marks, suitable for forms and rebuild messages.
    pub fn get(&self, id: ObjectId) -> &str {
        self.0.get(&id).map_or("missing input", String::as_str)
    }
}

/// One occurrence: canonical object, history reference in a Body, or profile
/// reference in a feature. Fields: object, optional Body, optional profile
/// consumer. Contexts are stored UUIDs, never row positions.
pub type ModelRowId = (ObjectId, Option<ObjectId>, Option<ObjectId>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelTreeRow {
    pub id: ModelRowId,
    pub parent: Option<ModelRowId>,
    pub depth: usize,
    pub name: String,
    pub kind: String,
    pub note: String,
    pub input_hint: Option<String>,
    /// Evaluated scene fact; the stored-only projection has no solid count.
    pub solid_count: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelTree {
    /// Shared names of this version, independent of navigation and expansion.
    pub labels: ObjectLabels,
    pub unbuilt_features: usize,
    pub rows: Vec<ModelTreeRow>,
}

impl ModelTree {
    /// Keep the existing edit catalogue's refusal policy. An unreadable DAG
    /// can still list stored objects, but cannot claim a construction history.
    pub fn from_dependencies(
        objects: &[ObjectRecord],
        deps: ferritecad_types::Result<Vec<Dependency>>,
    ) -> Self {
        match deps {
            Ok(deps) => Self::project(objects, &deps),
            Err(reason) => {
                let mut tree = Self::project(objects, &[]);
                for row in &mut tree.rows {
                    row.note = format!("History unavailable: {reason}. {}", row.note);
                }
                tree
            }
        }
    }

    pub fn project(objects: &[ObjectRecord], deps: &[Dependency]) -> Self {
        let labels = ObjectLabels::new(objects);
        let by_id: BTreeMap<_, _> = objects.iter().map(|o| (o.id, o)).collect();
        let dependencies = |id, role| {
            deps.iter()
                .filter(|d| d.dependent == id && d.role == role)
                .map(|d| d.dependency)
                .collect::<BTreeSet<_>>()
        };
        let mut rows = Vec::new();
        let mut in_history = BTreeSet::new();
        for body in by_id
            .values()
            .filter(|o| matches!(o.payload, ObjectPayload::Body(_)))
        {
            let root = (body.id, None, None);
            rows.push(labels.row(body, root, None, 0, "Body history references"));
            let mut chain = Vec::new();
            let mut seen = BTreeSet::new();
            let mut next = dependencies(body.id, DependencyRole::BodyTip);
            // Valid native history is a chain. A branch is reported, never
            // flattened into a fictional order. All its objects remain below.
            while next.len() == 1 {
                let id = *next.first().expect("one dependency");
                if !seen.insert(id) {
                    rows.last_mut().expect("body row").note = "History cycle; see Objects".into();
                    chain.clear();
                    break;
                }
                let Some(object) = by_id.get(&id) else {
                    rows.last_mut().expect("body row").note =
                        format!("Missing history reference {id}");
                    chain.clear();
                    break;
                };
                chain.push(*object);
                next = dependencies(id, DependencyRole::Predecessor);
            }
            if next.len() > 1 {
                rows.last_mut().expect("body row").note =
                    "Branched history; see Objects and dependencies".into();
                // Do not advertise the partial tail as a complete history.
                chain.clear();
            }
            let ObjectPayload::Body(part) = &body.payload else {
                unreachable!("Body projection")
            };
            let marker = part
                .rollback
                .and_then(|id| chain.iter().position(|o| o.id == id));
            if let Some(later) = marker {
                let shown = chain[later];
                let name = labels.get(shown.id);
                let row = rows.last_mut().expect("Body row");
                row.name.push_str(" · rolled back");
                let count = if later == 1 {
                    "1 later feature is not shown.".to_owned()
                } else {
                    format!("{later} later features are not shown.")
                };
                row.note = format!("Shows the result of {name}; {count}");
            }
            let mut not_shown = false;
            for feature in chain.into_iter().rev() {
                let occurrence = (feature.id, Some(body.id), None);
                in_history.insert(feature.id);
                rows.push(labels.row(feature, occurrence, Some(root), 1, "History reference"));
                if not_shown {
                    rows.last_mut()
                        .expect("feature row")
                        .name
                        .push_str(" · not shown");
                }
                if marker.is_some() && part.rollback == Some(feature.id) {
                    not_shown = true;
                }
                for profile in dependencies(feature.id, DependencyRole::Profile) {
                    if let Some(object) = by_id.get(&profile) {
                        rows.push(labels.row(
                            object,
                            (profile, Some(body.id), Some(feature.id)),
                            Some(occurrence),
                            2,
                            if matches!(&feature.payload,ObjectPayload::Sweep(s) if s.path==profile)
                            {
                                "Path reference, also listed in Objects"
                            } else {
                                "Profile reference; also listed in Objects"
                            },
                        ));
                    }
                }
            }
        }
        for object in by_id
            .values()
            .filter(|o| !matches!(o.payload, ObjectPayload::Body(_)) && !in_history.contains(&o.id))
        {
            rows.push(labels.row(object, (object.id, None, None), None, 0, match object.payload {
                ObjectPayload::ImportedStep(_) => "Imported source; definitions and visibility remain in the viewport inspector",
                _ => "Stored object; references do not imply ownership",
            }));
        }
        Self {
            rows,
            labels,
            unbuilt_features: 0,
        }
    }

    /// Appends read-only Assembly -> Instances and Mates rows to the model tree.
    pub fn append_assembly(
        &mut self,
        assembly: &crate::Assembly,
        statuses: &BTreeMap<ObjectId, crate::ExternalSourceStatus>,
    ) {
        let root: ModelRowId = (assembly.id, None, None);
        let summary = format!(
            "{} {}, {} {}",
            assembly.instances.len(),
            if assembly.instances.len() == 1 {
                "instance"
            } else {
                "instances"
            },
            assembly.mates.len(),
            if assembly.mates.len() == 1 {
                "mate"
            } else {
                "mates"
            },
        );
        self.rows.push(ModelTreeRow {
            id: root,
            parent: None,
            depth: 0,
            name: assembly.name.clone(),
            kind: "Assembly".to_owned(),
            note: summary,
            input_hint: None,
            solid_count: None,
        });

        let analysis = assembly.analyze_tree().ok();
        let comp_names: BTreeMap<ObjectId, &str> = assembly
            .components
            .iter()
            .map(|c| (c.id, c.name.as_str()))
            .collect();
        let inst_names: BTreeMap<ferritecad_types::OccurrenceId, &str> = assembly
            .instances
            .iter()
            .map(|i| (i.id, i.name.as_str()))
            .collect();

        for inst in &assembly.instances {
            let inst_obj =
                ObjectId::from_bytes(inst.id.to_bytes()).expect("OccurrenceId is UUIDv7");
            let mut name = inst.name.clone();
            if !inst.visible {
                name.push_str(" · not shown");
            }
            if statuses.get(&inst.component) == Some(&crate::ExternalSourceStatus::ChangedOnDisk) {
                name.push_str(" · source changed");
            }
            let comp = comp_names.get(&inst.component).copied().unwrap_or("Part");
            let dof_note = if inst.grounded {
                "Grounded".to_owned()
            } else if let Some(node) = analysis.as_ref().and_then(|a| a.node(inst.id)) {
                if node.grounded_tree {
                    format!("{} DOF", node.structural_dof)
                } else {
                    "6 DOF (ungrounded)".to_owned()
                }
            } else {
                "6 DOF".to_owned()
            };
            self.rows.push(ModelTreeRow {
                id: (inst_obj, Some(assembly.id), None),
                parent: Some(root),
                depth: 1,
                name,
                kind: "Instance".to_owned(),
                note: format!("{comp} · {dof_note}"),
                input_hint: None,
                solid_count: None,
            });
        }

        for mate in &assembly.mates {
            let a = inst_names.get(&mate.first.instance).copied().unwrap_or("?");
            let b = inst_names
                .get(&mate.second.instance)
                .copied()
                .unwrap_or("?");
            self.rows.push(ModelTreeRow {
                id: (mate.id, Some(assembly.id), None),
                parent: Some(root),
                depth: 1,
                name: mate.name.clone(),
                kind: "Mate".to_owned(),
                note: format!("{} · {a} – {b}", mate.kind.label()),
                input_hint: None,
                solid_count: None,
            });
        }
    }
}

impl ObjectLabels {
    fn row(
        &self,
        object: &ObjectRecord,
        id: ModelRowId,
        parent: Option<ModelRowId>,
        depth: usize,
        note: &str,
    ) -> ModelTreeRow {
        ModelTreeRow {
            id,
            parent,
            depth,
            name: match &object.payload {
                ObjectPayload::Thread(t) => format!("{} · {}", self.get(object.id), t.spec),
                ObjectPayload::Hole(crate::Hole {
                    screw: Some(screw), ..
                }) => format!("{screw} · {}", self.get(object.id)),
                _ => self.get(object.id).to_owned(),
            },
            kind: object.payload.display_kind().to_owned(),
            note: note.into(),
            input_hint: None,
            solid_count: None,
        }
    }
}
