// SPDX-License-Identifier: MIT
use std::collections::{BTreeMap, BTreeSet};

use ferritecad_types::{CadError, ObjectId, Result};

use crate::formula::check_name;
use crate::parameters::{ParameterEdges, names_in, references, rename_references};
use crate::{
    Dependency, DependencyRole, Document, DocumentWriter, ObjectPayload, Parameter, ParameterValues,
};

mod assembly;
mod sizes;
mod tree;

pub(crate) struct Row {
    id: ObjectId,
    parent: Option<ObjectId>,
    ordinal: i64,
    pub(crate) name: Option<String>,
    pub(crate) payload: ObjectPayload,
    suppressed: bool,
    saved: Option<Vec<u8>>,
}

pub(crate) struct Candidate {
    assembly: Option<crate::Assembly>,
    assembly_dirty: bool,
    sizes: Option<crate::SizeTable>,
    sizes_dirty: bool,
    targets: BTreeMap<ObjectId, crate::curve_edit::OffsetTargets>,
    objects: BTreeMap<ObjectId, Row>,
    // Keep exactly the old outgoing payload links of edited rows. Unrelated rows retain their IDs.
    old: BTreeMap<ObjectId, Vec<Dependency>>,
    added: BTreeSet<ObjectId>,
    removed: BTreeSet<ObjectId>,
    ordinal: i64,
}

impl Candidate {
    pub(crate) fn read(document: &Document) -> Result<Self> {
        let objects = document.objects()?;
        let ordinal = objects.iter().map(|o| o.ordinal).max().unwrap_or(0);
        Ok(Self {
            assembly: document.assembly()?,
            assembly_dirty: false,
            sizes: document.sizes()?,
            sizes_dirty: false,
            targets: objects
                .iter()
                .filter_map(|o| match &o.payload {
                    ObjectPayload::Sketch(s) => {
                        Some((o.id, crate::curve_edit::OffsetTargets::read(s)))
                    }
                    _ => None,
                })
                .collect(),
            objects: objects
                .into_iter()
                .map(|o| {
                    (
                        o.id,
                        Row {
                            id: o.id,
                            parent: o.parent,
                            ordinal: o.ordinal,
                            name: o.name,
                            payload: o.payload,
                            suppressed: o.suppressed,
                            saved: Some(o.storage_bytes),
                        },
                    )
                })
                .collect(),
            old: BTreeMap::new(),
            added: BTreeSet::new(),
            removed: BTreeSet::new(),
            ordinal,
        })
    }

    pub(crate) fn edit(&mut self, id: ObjectId) -> Result<&mut Row> {
        let obj = self
            .objects
            .get_mut(&id)
            .ok_or_else(|| CadError::input(format!("unknown object {id}")))?;
        if let std::collections::btree_map::Entry::Vacant(entry) = self.old.entry(id) {
            if obj.saved.as_deref()
                != Some(obj.payload.encode_suppressed(obj.suppressed)?.as_slice())
            {
                return Err(CadError::unsupported(format!(
                    "object {id}'s saved payload cannot be rewritten losslessly by this build"
                )));
            }
            entry.insert(obj.payload.dependencies(id));
        }
        Ok(obj)
    }

    pub(crate) fn edit_sketch(&mut self, id: ObjectId) -> Result<(&str, &mut crate::Sketch)> {
        if !self.objects.contains_key(&id) {
            return Err(CadError::input("the selected sketch is missing"));
        }
        let object = self.edit(id)?;
        let name = object.name.as_deref().unwrap_or("Unnamed");
        match &mut object.payload {
            ObjectPayload::Sketch(sketch) => Ok((name, sketch)),
            payload => {
                let kind = payload.kind().expect("decoded object kind").label();
                Err(CadError::input(format!("{kind} {name:?} is not a sketch")))
            }
        }
    }

    pub(crate) fn check_name(&self, id: ObjectId, name: &str) -> Result<()> {
        check_name(name)?;
        if self.objects.values().any(|o| {
            o.id != id && matches!(&o.payload, ObjectPayload::Parameter(p) if p.name == name)
        }) {
            return Err(CadError::input(format!(
                "duplicate parameter name '{name}'"
            )));
        }
        Ok(())
    }

    pub(crate) fn add_parameter(
        &mut self,
        id: ObjectId,
        name: &str,
        dimension: ferritecad_types::Dimension,
        expression: &str,
    ) -> Result<()> {
        self.check_name(id, name)?;
        self.add(
            id,
            &Some(name.to_owned()),
            ObjectPayload::Parameter(Parameter {
                name: name.to_owned(),
                dimension,
                expression: crate::Expression::new(expression, 0.)?,
            }),
        )
    }

    pub(crate) fn parameter_mut(&mut self, id: ObjectId) -> Result<&mut Parameter> {
        match &mut self.edit(id)?.payload {
            ObjectPayload::Parameter(p) => Ok(p),
            _ => Err(CadError::input(format!("object {id} is not a parameter"))),
        }
    }

    pub(crate) fn initial_material(
        &self,
        feature: &crate::FeatureAddition,
    ) -> Result<Option<crate::Material>> {
        use crate::{CopySource, FeatureAddition};
        match feature {
            FeatureAddition::CopyBody { source, .. } => {
                for row in self.objects.values() {
                    let ObjectPayload::Body(body) = &row.payload else {
                        continue;
                    };
                    match source {
                        CopySource::Body(id) if *id == row.id => return Ok(body.material.clone()),
                        CopySource::Feature(id) => {
                            let mut next = body.tip_feature;
                            let mut seen = BTreeSet::new();
                            while let Some(current) = next
                                && seen.insert(current)
                            {
                                if *id == current {
                                    return Ok(body.material.clone());
                                }
                                next = self
                                    .objects
                                    .get(&current)
                                    .and_then(|r| r.payload.previous_feature());
                            }
                        }
                        _ => {}
                    }
                }
            }
            FeatureAddition::StepBody { import, occurrence } => {
                if let Some(ObjectPayload::ImportedStep(source)) =
                    self.objects.get(import).map(|r| &r.payload)
                {
                    let leaf = source.part(*occurrence)?.0;
                    return Ok(source
                        .scene
                        .definitions
                        .iter()
                        .find(|d| d.key == leaf.definition)
                        .and_then(|d| d.material.clone()));
                }
            }
            _ => {}
        }
        Ok(None)
    }

    pub(crate) fn part_name(&self, feature: &crate::FeatureAddition) -> Result<Option<String>> {
        if let crate::FeatureAddition::StepBody { import, occurrence } = feature
            && let Some(ObjectPayload::ImportedStep(source)) =
                self.objects.get(import).map(|r| &r.payload)
        {
            return Ok(Some(
                source.part_name(source.part(*occurrence)?.0).to_owned(),
            ));
        }
        Ok(None)
    }

    pub(crate) fn add(
        &mut self,
        id: ObjectId,
        name: &Option<String>,
        payload: ObjectPayload,
    ) -> Result<()> {
        if self.objects.contains_key(&id) || self.removed.contains(&id) {
            return Err(CadError::input(format!("object {id} already exists")));
        }
        self.ordinal = self
            .ordinal
            .checked_add(1)
            .ok_or_else(|| CadError::input("new object ordinal overflows"))?;
        self.objects.insert(
            id,
            Row {
                id,
                parent: None,
                ordinal: self.ordinal,
                name: name.clone(),
                payload,
                suppressed: false,
                saved: None,
            },
        );
        self.old.insert(id, Vec::new());
        self.added.insert(id);
        Ok(())
    }

    fn users(&self, name: &str) -> Result<Vec<ObjectId>> {
        let mut ids = Vec::new();
        for o in self.objects.values() {
            if names_in(o.id, &o.payload, name)? {
                ids.push(o.id);
            }
        }
        Ok(ids)
    }

    pub(crate) fn rename_object(&mut self, id: ObjectId, name: &str) -> Result<()> {
        let row = self.edit(id)?;
        if matches!(row.payload, ObjectPayload::Parameter(_)) {
            return self.rename(id, name);
        }
        if name.trim().is_empty() || name.contains(char::is_control) {
            return Err(CadError::input(
                "enter a non-empty, single-line object name",
            ));
        }
        row.name = Some(name.to_owned());
        Ok(())
    }

    pub(crate) fn rename(&mut self, id: ObjectId, name: &str) -> Result<()> {
        self.check_name(id, name)?;
        let p = self.parameter_mut(id)?;
        let old = std::mem::replace(&mut p.name, name.to_owned());
        self.rename_size_inputs(&old, name)?;
        for owner in self.users(&old)? {
            rename_references(owner, &mut self.edit(owner)?.payload, &old, name)?;
        }
        let o = self.edit(id)?;
        if o.name.as_deref() == Some(&old) {
            o.name = Some(name.to_owned());
        }
        Ok(())
    }

    // Follow all model dependencies, including face supports, tools
    // and earlier sketches. A direct self-reference is only one case.
    fn reaches(&self, from: ObjectId, target: ObjectId) -> bool {
        let mut pending = vec![from];
        let mut seen = BTreeSet::new();
        while let Some(id) = pending.pop() {
            if id == target {
                return true;
            }
            if seen.insert(id)
                && let Some(node) = self.objects.get(&id)
            {
                pending.extend(
                    node.payload
                        .dependencies(id)
                        .into_iter()
                        .map(|e| e.dependency),
                );
            }
        }
        false
    }

    fn check_geometry_sources(&self) -> Result<()> {
        for row in self.objects.values() {
            if let ObjectPayload::Groove(g) = &row.payload {
                if !matches!(
                    self.objects.get(&g.lip).map(|o| &o.payload),
                    Some(ObjectPayload::Lip(_))
                ) {
                    return Err(CadError::input("Select a lip as the source of the groove."));
                }
                let mut next = Some(g.previous);
                let mut seen = BTreeSet::new();
                while let Some(id) = next.filter(|id| seen.insert(*id)) {
                    if id == g.lip {
                        return Err(CadError::input("Choose a different body for the groove."));
                    }
                    next = self
                        .objects
                        .get(&id)
                        .and_then(|r| r.payload.previous_feature());
                }
            }
            if let ObjectPayload::Catch(g) = &row.payload {
                if !matches!(
                    self.objects.get(&g.hook).map(|o| &o.payload),
                    Some(ObjectPayload::Hook(_))
                ) {
                    return Err(CadError::input("Select a hook as the source of the catch."));
                }
                let mut next = Some(g.previous);
                let mut seen = BTreeSet::new();
                while let Some(id) = next.filter(|id| seen.insert(*id)) {
                    if id == g.hook {
                        return Err(CadError::input("Choose a different body for the catch."));
                    }
                    next = self
                        .objects
                        .get(&id)
                        .and_then(|r| r.payload.previous_feature());
                }
            }
            if let ObjectPayload::Sockets(g) = &row.payload {
                if !matches!(
                    self.objects.get(&g.fingers).map(|o| &o.payload),
                    Some(ObjectPayload::Fingers(_))
                ) {
                    return Err(CadError::input(
                        "Select the fingers that define the sockets.",
                    ));
                }
                let mut next = Some(g.previous);
                let mut seen = BTreeSet::new();
                while let Some(id) = next.filter(|id| seen.insert(*id)) {
                    if id == g.fingers {
                        return Err(CadError::input("Choose a different body for the sockets."));
                    }
                    next = self
                        .objects
                        .get(&id)
                        .and_then(|r| r.payload.previous_feature());
                }
            }
            if matches!(
                &row.payload,
                ObjectPayload::DatumPlane(_)
                    | ObjectPayload::DatumAxis(_)
                    | ObjectPayload::DatumPoint(_)
            ) && self.old.contains_key(&row.id)
            {
                let name = row.name.as_deref().unwrap_or("Unnamed");
                let kind = match &row.payload {
                    ObjectPayload::DatumAxis(_) => "Axis",
                    ObjectPayload::DatumPoint(_) => "Point",
                    _ => "Datum plane",
                };
                for (source, _) in row.payload.construction_inputs() {
                    let (from, _) = source.dependency();
                    let Some(support) = self.objects.get(&from) else {
                        return Err(CadError::input(format!(
                            "{kind} ‘{name}’ has a missing support"
                        )));
                    };
                    if self.reaches(from, row.id) {
                        let via = support
                            .name
                            .as_deref()
                            .unwrap_or_else(|| support.payload.display_kind());
                        return Err(CadError::input(format!(
                            "{kind} ‘{name}’ would create a cycle through ‘{via}’"
                        )));
                    }
                }
            }
            let ObjectPayload::Sketch(sketch) = &row.payload else {
                continue;
            };
            let mut checked = BTreeSet::new();
            for source in sketch.curves.iter().filter_map(|c| c.projection.as_deref()) {
                if !checked.insert(source.result) {
                    continue;
                }
                let result = self
                    .objects
                    .get(&source.result)
                    .ok_or_else(|| CadError::input("The projection source operation is missing"))?;
                let fail = |why: &str| {
                    CadError::input(format!(
                        "{} cannot project from {} because {why}",
                        row.payload.label(row.name.as_deref(), row.id),
                        result.payload.label(result.name.as_deref(), result.id)
                    ))
                };
                if matches!(result.payload, ObjectPayload::ImportedStep(_)) {
                    return Err(fail("imported STEP objects have no named feature result"));
                }
                if !result
                    .payload
                    .kind()
                    .is_some_and(crate::ObjectKind::is_feature)
                {
                    return Err(fail("a projection needs a feature result"));
                }
                if self.reaches(result.id, row.id) {
                    return Err(fail(
                        "the operation depends on this sketch and would create a cycle",
                    ));
                }
            }
        }
        Ok(())
    }

    fn validate_target(&self, edge: Dependency) -> Result<()> {
        let target = self
            .objects
            .get(&edge.dependency)
            .ok_or_else(|| CadError::input(format!("unknown object {}", edge.dependency)))?;
        let valid = match edge.role {
            DependencyRole::Plane => matches!(
                target.payload,
                ObjectPayload::DatumPlane(_)
                    | ObjectPayload::DatumAxis(_)
                    | ObjectPayload::DatumPoint(_)
            ),
            DependencyRole::ToolBody => matches!(target.payload, ObjectPayload::Body(_)),
            DependencyRole::Profile => matches!(target.payload, ObjectPayload::Sketch(_)),
            DependencyRole::Support
                if matches!(
                    self.objects[&edge.dependent].payload,
                    ObjectPayload::StepBody(_)
                ) =>
            {
                matches!(target.payload, ObjectPayload::ImportedStep(_))
            }
            DependencyRole::Predecessor | DependencyRole::BodyTip | DependencyRole::Support => {
                target
                    .payload
                    .kind()
                    .is_some_and(crate::ObjectKind::is_feature)
            }
            DependencyRole::Parameter => matches!(target.payload, ObjectPayload::Parameter(_)),
        };
        if !valid {
            if matches!(
                self.objects[&edge.dependent].payload,
                ObjectPayload::MoveBody(_)
                    | ObjectPayload::CopyBody(_)
                    | ObjectPayload::SplitBody(_)
            ) {
                target.reject_import()?;
            }
            if edge.role == DependencyRole::Plane
                && matches!(
                    self.objects[&edge.dependent].payload,
                    ObjectPayload::Draft(_)
                )
            {
                return Err(CadError::input(format!(
                    "Draft {} requires a datum plane, got {}",
                    edge.dependent, edge.dependency
                )));
            }
            if edge.role == DependencyRole::Profile
                && matches!(
                    self.objects[&edge.dependent].payload,
                    ObjectPayload::Rib(_)
                        | ObjectPayload::Boss(_)
                        | ObjectPayload::Hole(_)
                        | ObjectPayload::Loft(_)
                        | ObjectPayload::Sweep(_)
                        | ObjectPayload::Pipe(_)
                        | ObjectPayload::Helix(_)
                )
            {
                let kind = self.objects[&edge.dependent]
                    .payload
                    .kind()
                    .expect("feature")
                    .label();
                return Err(CadError::input(format!(
                    "{kind} {} requires a sketch, got {}",
                    edge.dependent, edge.dependency
                )));
            }
            return Err(CadError::input(format!(
                "object {} has the wrong kind for {}",
                edge.dependency,
                edge.role.as_str()
            )));
        }
        Ok(())
    }

    /// Evaluate parameter dependencies before their users. An unrelated failed object stays
    /// repairable. Its stale value is never used to compute a newly edited dependent.
    fn evaluate(&mut self, edges: &ParameterEdges) -> Result<()> {
        let nodes: Vec<_> = self.objects.keys().copied().collect();
        let links: Vec<_> = edges.iter().copied().collect();
        let order = crate::graph::order_with_cycle(&nodes, &links, |remaining| {
            let mut current = *remaining.keys().next().expect("unresolved graph");
            let mut path = Vec::new();
            let mut seen = BTreeMap::new();
            loop {
                if let Some(start) = seen.insert(current, path.len()) {
                    path.push(current);
                    let names: Vec<_> = path[start..]
                        .iter()
                        .map(|id| {
                            let ObjectPayload::Parameter(p) = &self.objects[id].payload else {
                                unreachable!("only parameters can close a parameter cycle")
                            };
                            p.name.as_str()
                        })
                        .collect();
                    break format!("parameter cycle: {}", names.join(" → "));
                }
                path.push(current);
                current = *remaining[&current].first().expect("unresolved dependency");
            }
        })?;
        let mut values = ParameterValues::default();
        let mut failed = BTreeSet::new();
        let mut reasons = Vec::new();
        let mut affected: BTreeSet<_> = self.old.keys().copied().collect();
        let mut inputs = BTreeMap::<ObjectId, Vec<ObjectId>>::new();
        for e in edges {
            inputs.entry(e.dependent).or_default().push(e.dependency);
        }
        for id in order {
            let deps = inputs.get(&id).map(Vec::as_slice).unwrap_or_default();
            let dirty = affected.contains(&id) || deps.iter().any(|d| affected.contains(d));
            if dirty {
                affected.insert(id);
            }
            let p = &self.objects[&id].payload;
            if !dirty && !matches!(p, ObjectPayload::Parameter(_)) {
                continue;
            }
            let result = if let Some(bad) = deps.iter().find(|d| failed.contains(*d)) {
                let ObjectPayload::Parameter(dep) = &self.objects[bad].payload else {
                    unreachable!("resolved parameter")
                };
                let owner = match p {
                    ObjectPayload::Parameter(p) => format!("parameter {}", p.name),
                    _ => p.type_name().to_owned(),
                };
                Err(CadError::input(format!(
                    "object {id} {owner} depends on parameter {}, which failed",
                    dep.name
                )))
            } else if dirty {
                values.update(id, &mut self.edit(id)?.payload)
            } else {
                let ObjectPayload::Parameter(parameter) = p else {
                    unreachable!("unmodified parameter")
                };
                values.verify(id, p).and_then(|()| values.bind(parameter))
            };
            if let Err(e) = result {
                failed.insert(id);
                if dirty {
                    reasons.push(e);
                }
            }
        }
        if let Some((first, rest)) = reasons.split_first() {
            return Err(CadError::invalid(
                rest.iter().fold(first.description(), |text, cause| {
                    text.then("; ").followed_by(cause)
                }),
            ));
        }
        Ok(())
    }

    pub(crate) fn prepare_edits(&mut self, eps: f64) -> Result<ParameterEdges> {
        let edges = self.evaluate_parameters()?;
        for id in self.old.keys() {
            if let Some(row) = self.objects.get_mut(id)
                && let ObjectPayload::Sketch(sketch) = &mut row.payload
            {
                self.targets.entry(*id).or_default().seed(sketch, eps);
            }
        }
        Ok(edges)
    }

    fn evaluate_parameters(&mut self) -> Result<ParameterEdges> {
        let edges = references(self.objects.iter().map(|(id, o)| (*id, &o.payload)))?;
        self.evaluate(&edges)?;
        Ok(edges)
    }

    pub(crate) fn write(
        mut self,
        document: &Document,
        writer: &mut DocumentWriter<'_>,
        eps: f64,
    ) -> Result<()> {
        self.finish_removals(document)?;
        self.write_sizes(writer)?;
        self.write_assembly(writer)?;
        crate::step_body::check(self.objects.iter().map(|(id, row)| (*id, &row.payload)))?;
        for o in self.objects.values() {
            if let ObjectPayload::Pattern(p) = &o.payload {
                p.check_sources(|id| self.objects.get(&id).map(|o| &o.payload))?;
            }
        }
        if self.objects.values().any(|o| {
            matches!(
                o.payload,
                ObjectPayload::Combine(_) | ObjectPayload::CopyBody(_)
            )
        }) {
            let mut records = self.objects.values().collect::<Vec<_>>();
            records.sort_by_key(|o| (o.parent, o.ordinal, o.id));
            crate::combine::check(
                records
                    .into_iter()
                    .map(|o| (o.id, o.name.as_deref(), &o.payload)),
            )?;
        }
        self.check_geometry_sources()?;
        let new_parameters = self.prepare_edits(eps)?;
        let mut old: BTreeSet<_> = document
            .dependencies()?
            .into_iter()
            .filter(|e| e.role == DependencyRole::Parameter)
            .collect();
        let mut new = new_parameters;
        let mut ordered: Vec<_> = self.old.keys().map(|id| &self.objects[id]).collect();
        ordered.sort_by_key(|o| o.ordinal);
        for o in ordered {
            o.payload.validate().map_err(|error| {
                if matches!(
                    o.payload,
                    ObjectPayload::Rib(_)
                        | ObjectPayload::Boss(_)
                        | ObjectPayload::Hole(_)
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
                        | ObjectPayload::Loft(_)
                        | ObjectPayload::Sweep(_)
                        | ObjectPayload::Pipe(_)
                        | ObjectPayload::Helix(_)
                ) {
                    let mut records = self.objects.values().collect::<Vec<_>>();
                    records.sort_by_key(|r| (r.parent, r.ordinal, r.id));
                    let labels = crate::ObjectLabels::from_rows(
                        records
                            .into_iter()
                            .map(|r| (r.id, r.name.as_deref(), &r.payload)),
                    );
                    let label = labels.get(o.id);
                    CadError::Context {
                        kind: error.kind(),
                        message: ferritecad_types::Refusal::new("")
                            .object(
                                o.id,
                                Some((o.payload.kind().expect("feature kind").label(), label)),
                            )
                            .then(": ")
                            .followed_by(&error),
                        source: Box::new(error),
                    }
                } else {
                    error
                }
            })?;
            let original = &self.old[&o.id];
            for edge in o.payload.dependencies(o.id) {
                if !original.contains(&edge) {
                    self.validate_target(edge)?;
                }
                new.insert(edge);
            }
            old.extend(original);
            if let ObjectPayload::ImportedStep(step) = &o.payload {
                writer.put_imported_step(o.id, o.parent, o.ordinal, o.name.as_deref(), step)?;
            } else if self.added.contains(&o.id) || matches!(o.payload, ObjectPayload::Parameter(_))
            {
                writer.put_object_state(
                    o.id,
                    o.parent,
                    o.ordinal,
                    o.name.as_deref(),
                    (&o.payload, o.suppressed),
                )?;
            } else {
                writer.update_object(o.id, o.name.as_deref(), &o.payload, o.suppressed)?;
            }
        }
        for edge in old.difference(&new) {
            writer.remove_dependency(*edge)?;
        }
        for edge in new.difference(&old) {
            writer.add_dependency(*edge)?;
        }
        for edge in document.dependencies()? {
            if self.removed.contains(&edge.dependent) {
                writer.remove_dependency(edge)?;
            }
        }
        for id in self.removed {
            writer.remove_object(id)?;
        }
        Ok(())
    }
}
