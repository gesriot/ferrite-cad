// SPDX-License-Identifier: MIT
//! Eager names derived from complete operation provenance.
use std::collections::{BTreeMap, BTreeSet};

use crate::derivation::{self, Derivation, Derivations};
use ferritecad_document::{ObjectPayload, ObjectRecord};
use ferritecad_kernel::{
    GeometryKernel, NamingInput, NamingOperation, NamingRelation, ShapeHandle, ShapeTopology,
    SubShapeHandle, SubShapeKind,
};
use ferritecad_types::{CadError, CanonicalHasher, ContentHash, ObjectId, Result, StableEntityId};

/// A compact Merkle name. Its derivation is reconstructed from the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Name {
    pub kind: SubShapeKind,
    pub digest: ContentHash,
}

#[derive(Debug, Clone)]
pub struct FeatureNaming {
    /// Nodes first created by this feature, including its unpublished boolean tool.
    pub derivations: Derivations,
    pub topology: ShapeTopology,
    pub entities: BTreeMap<SubShapeHandle, Name>,
    pub bindings: BTreeMap<Name, BTreeSet<SubShapeHandle>>,
    /// Surviving ancestry, plus empty rows for this feature's vanished output witnesses.
    pub ancestry: BTreeMap<Name, BTreeSet<SubShapeHandle>>,
}

pub use ferritecad_document::Selection;

impl FeatureNaming {
    pub fn resolve_set(
        &self,
        name: Name,
        selection: Selection,
    ) -> Result<&BTreeSet<SubShapeHandle>> {
        let found = self.ancestry.get(&name);
        if let Some(entities) = found
            && !entities.is_empty()
            && entities.iter().all(|s| s.kind() == name.kind)
            && (selection == Selection::AllDescendants || entities.len() == 1)
        {
            return Ok(entities);
        }
        Err(CadError::topology(format!(
            "name {} ({}) resolves to {} entities under {}; refusing to choose",
            name.digest,
            name.kind,
            found.map_or(0, BTreeSet::len),
            match selection {
                Selection::One => "one",
                Selection::AllDescendants => "all descendants",
            }
        )))
    }

    pub fn resolve(&self, name: Name) -> Result<SubShapeHandle> {
        Ok(*self
            .resolve_set(name, Selection::One)?
            .first()
            .expect("exact resolution has one member"))
    }

    pub fn ambiguous(&self) -> impl Iterator<Item = (Name, usize, &'static str)> + '_ {
        const REASON: &str = "identical input provenance and named face incidence; \
                              no history witness separates the descendants";
        self.bindings
            .iter()
            .filter(|(_, entities)| entities.len() > 1)
            .map(|(name, entities)| (*name, entities.len(), REASON))
    }
}

#[derive(Debug, Clone, Default)]
pub struct ModelNaming {
    derivations: Derivations,
    owners: BTreeMap<ContentHash, ObjectId>,
    lineage: BTreeMap<ObjectId, (usize, usize)>,
    pub(crate) operations: BTreeMap<ObjectId, NamingOperation>,
    pub(crate) planes: BTreeMap<ObjectId, ObjectId>,
    loft_planes: BTreeMap<ObjectId, Vec<ObjectId>>,
    pub(crate) parts: BTreeMap<ObjectId, (ContentHash, ferritecad_document::StepBody)>,
    boss_points: BTreeMap<ObjectId, BTreeSet<ferritecad_types::StableEntityId>>,
    hole_points: BTreeMap<ObjectId, BTreeSet<ferritecad_types::StableEntityId>>,
    pattern_indices: BTreeMap<ObjectId, Vec<u16>>,
    sweeps: BTreeMap<ObjectId, NamingOperation>,
    roots: BTreeMap<ObjectId, BTreeSet<NamingInput>>,
    outer_curves: BTreeMap<ObjectId, BTreeSet<StableEntityId>>,
    tool_sources: BTreeMap<ObjectId, Vec<ObjectId>>,
    pub(crate) previous: BTreeMap<ObjectId, ObjectId>,
    pub features: BTreeMap<ObjectId, FeatureNaming>,
    inherited: BTreeSet<ObjectId>,
}

impl ModelNaming {
    pub fn new() -> Self {
        Self::default()
    }

    /// Grid walls and floors are named by lattice address. A trimmed stock
    /// face can have the same producer but must keep its drawing lines.
    pub fn grid_faces(&self, shape: ferritecad_kernel::ShapeHandle) -> Vec<SubShapeHandle> {
        if !self
            .operations
            .values()
            .any(|op| *op == NamingOperation::Grid)
        {
            return Vec::new();
        }
        let Some(named) = self.features.values().find(|f| f.shape() == Some(shape)) else {
            return Vec::new();
        };
        named.entities.iter().filter_map(|(part, name)| {
            if part.kind() != SubShapeKind::Face {
                return None;
            }
            let Derivation::Expression { tag: "generated", inputs, .. } =
                self.derivations.get(&name.digest)?.as_ref()
            else {
                return None;
            };
            inputs.iter().any(|root| {
                matches!(self.derivations.get(&root.digest).map(AsRef::as_ref),
                    Some(Derivation::Detail(owner, _)) if self.operations.get(owner) == Some(&NamingOperation::Grid))
            }).then_some(*part)
        }).collect()
    }

    /// The published feature that minted `digest`: a reference's producer (ADR 0007 §4).
    pub fn producer(&self, digest: &ContentHash) -> Option<ObjectId> {
        self.owners.get(digest).copied()
    }

    /// End of an extrusion carried by a named cap, including through a
    /// single-source modification or a pattern. Mixed provenance has no end.
    pub fn cap_end(&self, mut name: Name) -> Option<bool> {
        loop {
            match self.derivations.get(&name.digest)?.as_ref() {
                Derivation::Cap(_, end, _) => return Some(*end),
                Derivation::Instance(_, _, parent) => name = *parent,
                Derivation::Expression { inputs, .. } if inputs.len() == 1 => {
                    name = *inputs.first()?
                }
                _ => return None,
            }
        }
    }

    pub fn resolve(
        &self,
        kind: ferritecad_document::EntityKind,
        consumer: ObjectId,
        at: ObjectId,
        references: &[ferritecad_document::EntityReference],
    ) -> Result<Vec<SubShapeHandle>> {
        use ferritecad_document::EntityKind;
        let shape_kind = match kind {
            EntityKind::Face => SubShapeKind::Face,
            EntityKind::Edge => SubShapeKind::Edge,
            EntityKind::Vertex => SubShapeKind::Vertex,
        };
        let label = kind.as_str();
        let plural = match kind {
            EntityKind::Face => "faces",
            EntityKind::Edge => "edges",
            EntityKind::Vertex => "vertices",
        };
        let article = if kind == EntityKind::Edge { "an" } else { "a" };
        let mut entities = BTreeSet::new();
        let mut refusals = Vec::new();
        for reference in references {
            let meaning = reference.meaning;
            let name = Name {
                kind: shape_kind,
                digest: meaning.digest,
            };
            let members = self.features.get(&at).and_then(|f| f.ancestry.get(&name));
            let count = members.map_or(0, BTreeSet::len);
            let reason = if meaning.kind != kind {
                Some(format!(
                    "wrong kind: the reference must name {article} {label}"
                ))
            } else if !self.in_lineage(at, meaning.producer) {
                Some(format!(
                    "producer {} is not in the consumed result's history",
                    meaning.producer
                ))
            } else if self.producer(&meaning.digest) != Some(meaning.producer) {
                Some("unknown name: the producer minted no name with this digest".to_owned())
            } else if self.derivations[&meaning.digest].kind() != shape_kind {
                Some(format!("wrong kind: the name is not {article} {label}"))
            } else if count == 0 {
                Some(format!("{label} deleted from the consumed result"))
            } else if meaning.selection == Selection::One && count != 1 {
                Some(format!(
                    "{label} split into {count} {plural}; selection one refuses to choose"
                ))
            } else {
                None
            };
            if let Some(reason) = reason {
                refusals.push(format!(
                    "feature {consumer}, reference {}: {reason}",
                    reference.id
                ));
            } else if let Some(members) = members {
                entities.extend(members);
            }
        }
        if !refusals.is_empty() {
            return Err(CadError::topology(refusals.join("; ")));
        }
        if entities.is_empty() {
            return Err(CadError::input(format!(
                "{article} {label} feature needs at least one reference"
            )));
        }
        Ok(entities.into_iter().collect())
    }

    pub fn prepare(&mut self, objects: &BTreeMap<ObjectId, ObjectRecord>) -> Result<()> {
        for object in objects.values() {
            let pair;
            let sections: &[ObjectId] = match &object.payload {
                ObjectPayload::Rib(r) => std::slice::from_ref(&r.sketch),
                ObjectPayload::Extrude(e) => std::slice::from_ref(&e.profile),
                ObjectPayload::Revolve(r) => std::slice::from_ref(&r.profile),
                ObjectPayload::Sweep(s) => {
                    pair = [s.profile, s.path];
                    &pair
                }
                ObjectPayload::Helix(r) => std::slice::from_ref(&r.profile),
                ObjectPayload::Loft(loft) => &loft.profiles,
                _ => &[],
            };
            let multiple = sections.len() > 1;
            for profile in sections {
                let Some(ObjectPayload::Sketch(sketch)) = objects.get(profile).map(|o| &o.payload)
                else {
                    return Err(CadError::input("feature profile has no plane"));
                };
                if multiple {
                    self.loft_planes
                        .entry(object.id)
                        .or_default()
                        .push(sketch.plane);
                } else {
                    self.planes.insert(object.id, sketch.plane);
                }
                let roots = self.roots.entry(object.id).or_default();
                let copies = ferritecad_document::Sketch::pattern_copies(
                    &sketch.curves,
                    &sketch.constraints,
                )?;
                for curve in sketch
                    .curves
                    .iter()
                    .chain(&copies)
                    .filter(|curve| curve.bounds_profile())
                {
                    if let ferritecad_document::SketchGeometry::Text { text, .. } = &curve.geometry
                    {
                        for (id, span) in
                            text.boundaries(curve.id, ferritecad_document::Point2::ORIGIN)?
                        {
                            let mut add = |end| {
                                roots.insert(if multiple {
                                    NamingInput::Section {
                                        plane: sketch.plane,
                                        curve: id,
                                        end,
                                    }
                                } else if let Some(end) = end {
                                    NamingInput::CurveEnd { curve: id, end }
                                } else {
                                    NamingInput::Curve(id)
                                });
                            };
                            add(None);
                            if span[0] != span[3] {
                                add(Some(false));
                                add(Some(true));
                            }
                        }
                        continue;
                    }
                    let root = |end| match end {
                        _ if multiple => NamingInput::Section {
                            plane: sketch.plane,
                            curve: curve.id,
                            end,
                        },
                        None => NamingInput::Curve(curve.id),
                        Some(end) => NamingInput::CurveEnd {
                            curve: curve.id,
                            end,
                        },
                    };
                    roots.insert(root(None));
                    if !matches!(
                        curve.geometry,
                        ferritecad_document::SketchGeometry::Circle { .. }
                            | ferritecad_document::SketchGeometry::Ellipse { trim: None, .. }
                            | ferritecad_document::SketchGeometry::Spline { closed: true, .. }
                    ) {
                        roots.insert(root(Some(false)));
                        roots.insert(root(Some(true)));
                    }
                }
            }
            match &object.payload {
                ObjectPayload::Extrude(_) => {
                    self.sweeps.insert(object.id, NamingOperation::Extrude);
                }
                ObjectPayload::Pipe(_) => {
                    self.sweeps.insert(object.id, NamingOperation::Sweep);
                }
                ObjectPayload::Sweep(_) => {
                    self.sweeps.insert(object.id, NamingOperation::Sweep);
                }
                ObjectPayload::Helix(_) => {
                    self.sweeps.insert(object.id, NamingOperation::Helix);
                }
                ObjectPayload::Loft(_) => {
                    self.sweeps.insert(object.id, NamingOperation::Loft);
                }
                ObjectPayload::Revolve(_) => {
                    self.sweeps.insert(object.id, NamingOperation::Revolve);
                }
                ObjectPayload::KeepSolids(_) => {}
                _ => {}
            }
            let operation = match &object.payload {
                ObjectPayload::Extrude(e) if e.previous.is_some() => {
                    boolean_operation(e.operation)?
                }
                ObjectPayload::Extrude(_) => NamingOperation::Extrude,
                ObjectPayload::Pipe(h) if h.previous.is_some() => boolean_operation(h.operation)?,
                ObjectPayload::Pipe(_) => NamingOperation::Sweep,
                ObjectPayload::Sweep(h) if h.previous.is_some() => boolean_operation(h.operation)?,
                ObjectPayload::Helix(h) if h.previous.is_some() => boolean_operation(h.operation)?,
                ObjectPayload::Sweep(_) => NamingOperation::Sweep,
                ObjectPayload::Helix(_) => NamingOperation::Helix,
                ObjectPayload::Loft(l) if l.previous.is_some() => boolean_operation(l.operation)?,
                ObjectPayload::Loft(_) => NamingOperation::Loft,
                ObjectPayload::Revolve(r) if r.previous.is_some() => {
                    boolean_operation(r.operation)?
                }
                ObjectPayload::Revolve(_) => NamingOperation::Revolve,
                ObjectPayload::Fillet(_) => NamingOperation::Fillet,
                ObjectPayload::Chamfer(_) => NamingOperation::Chamfer,
                ObjectPayload::Rib(_) => NamingOperation::Rib,
                ObjectPayload::Boss(h) => {
                    if let Some(ObjectPayload::Sketch(s)) =
                        objects.get(&h.sketch).map(|o| &o.payload)
                    {
                        self.boss_points
                            .insert(object.id, s.hole_points().collect());
                    }
                    NamingOperation::Boss
                }
                ObjectPayload::Hole(h) => {
                    if let Some(ObjectPayload::Sketch(s)) =
                        objects.get(&h.sketch).map(|o| &o.payload)
                    {
                        self.hole_points
                            .insert(object.id, s.hole_points().collect());
                    }
                    NamingOperation::Hole
                }
                ObjectPayload::Pattern(p) => {
                    // Reserve the maximum possible width for each row under
                    // the 1000-instance limit. Widening a grid never renumbers
                    // later rows, and the original row keeps its old indices.
                    let columns = p.columns() as u16;
                    let rows = p.rows().map_or(1, |r| r.count.value() as u16);
                    if columns < 2 || rows == 0 || columns.saturating_mul(rows) > 1000 {
                        return Err(CadError::input("invalid pattern size"));
                    }
                    let mut indices = Vec::new();
                    let mut offset = 0;
                    for row in 1..=rows {
                        indices.extend(offset..offset + columns);
                        offset += 1000 / row;
                    }
                    self.pattern_indices.insert(object.id, indices);
                    NamingOperation::Pattern
                }
                ObjectPayload::Lip(_) => NamingOperation::Lip,
                ObjectPayload::Fingers(_) => NamingOperation::Fingers,
                ObjectPayload::Grid(_) => NamingOperation::Grid,
                ObjectPayload::Groove(g) => {
                    self.tool_sources.insert(object.id, vec![g.lip]);
                    NamingOperation::Groove
                }
                ObjectPayload::Hook(_) => NamingOperation::Hook,
                ObjectPayload::Catch(g) => {
                    self.tool_sources.insert(object.id, vec![g.hook]);
                    NamingOperation::Catch
                }
                ObjectPayload::Sockets(g) => {
                    self.tool_sources.insert(object.id, vec![g.fingers]);
                    NamingOperation::Sockets
                }
                ObjectPayload::Thread(_) => NamingOperation::Thread,
                ObjectPayload::MoveFaces(_) => NamingOperation::MoveFaces,
                ObjectPayload::DeleteFaces(_) => NamingOperation::DeleteFaces,
                ObjectPayload::Draft(_) => NamingOperation::Draft,
                ObjectPayload::Shell(_) => NamingOperation::Shell,
                ObjectPayload::SplitBody(s) => {
                    let plane = match s.plane {
                        ferritecad_document::DatumReference::Plane { object } => object,
                        ferritecad_document::DatumReference::Model { result, .. } => result,
                        _ => return Err(CadError::input("Split needs a plane or a face")),
                    };
                    self.planes.insert(object.id, plane);
                    NamingOperation::Split
                }
                ObjectPayload::MoveBody(_) => NamingOperation::Move,
                ObjectPayload::StepBody(part) => {
                    let Some(ObjectPayload::ImportedStep(import)) =
                        objects.get(&part.import).map(|o| &o.payload)
                    else {
                        return Err(CadError::input("missing STEP source"));
                    };
                    self.parts
                        .insert(object.id, (import.source_hash, part.clone()));
                    // The kernel operation places the definition rigidly in the model.
                    NamingOperation::Move
                }
                ObjectPayload::CopyBody(copy) => {
                    if !object.suppressed
                        && let Some(shown) = copy.source.result(objects)
                    {
                        self.tool_sources.insert(object.id, vec![shown]);
                    }
                    NamingOperation::Move
                }
                ObjectPayload::Combine(c) => {
                    if !object.suppressed {
                        self.tool_sources.insert(
                            object.id,
                            c.tools
                                .iter()
                                .filter_map(|tool| {
                                    let ObjectPayload::Body(body) = &objects.get(tool)?.payload
                                    else {
                                        return None;
                                    };
                                    body.shown_feature()
                                })
                                .collect(),
                        );
                    }
                    boolean_operation(c.operation)?
                }
                ObjectPayload::KeepSolids(_) => NamingOperation::KeepSolids,
                _ => continue,
            };
            self.operations.insert(object.id, operation);
            if let Some(previous) = object.payload.previous_feature() {
                self.previous.insert(object.id, previous);
            }
        }
        self.index_lineage()
    }

    fn index_lineage(&mut self) -> Result<()> {
        let mut children = BTreeMap::<ObjectId, Vec<ObjectId>>::new();
        let mut pending = Vec::new();
        for owner in self.operations.keys() {
            if let Some(previous) = self.previous.get(owner) {
                children.entry(*previous).or_default().push(*owner);
            } else {
                pending.push((*owner, false));
            }
        }
        self.lineage.clear();
        let mut clock = 0;
        while let Some((owner, exit)) = pending.pop() {
            if exit {
                self.lineage.get_mut(&owner).expect("entered producer").1 = clock;
                continue;
            }
            if self.lineage.insert(owner, (clock, clock)).is_some() {
                return Err(CadError::topology("invalid naming producer lineage"));
            }
            clock += 1;
            pending.push((owner, true));
            pending.extend(
                children
                    .get(&owner)
                    .into_iter()
                    .flatten()
                    .map(|id| (*id, false)),
            );
        }
        if self.lineage.len() != self.operations.len() {
            return Err(CadError::topology("invalid naming producer lineage"));
        }
        Ok(())
    }

    // Ownership stays a forest. A Combine also admits the shown prefix
    // of each explicitly referenced tool, recursively, for name resolution.
    fn in_lineage(&self, at: ObjectId, ancestor: ObjectId) -> bool {
        if self.in_history(at, ancestor) {
            return true;
        }
        if self.tool_sources.is_empty() {
            return false;
        }
        let mut todo = vec![at];
        let mut seen = BTreeSet::new();
        while let Some(id) = todo.pop() {
            if !seen.insert(id) {
                continue;
            }
            for (&combine, sources) in &self.tool_sources {
                if self.in_history(id, combine) {
                    if sources.iter().any(|&s| self.in_history(s, ancestor)) {
                        return true;
                    }
                    todo.extend(sources);
                }
            }
        }
        false
    }

    fn in_history(&self, at: ObjectId, ancestor: ObjectId) -> bool {
        self.lineage
            .get(&at)
            .zip(self.lineage.get(&ancestor))
            .is_some_and(|((position, _), (start, end))| start <= position && position < end)
    }

    /// The union of nodes owned by all currently published features.
    pub fn derivations(&self) -> &Derivations {
        &self.derivations
    }

    /// The evaluated path can include tangent neighbours of a single stored edge.
    pub fn pipe_roots(&mut self, owner: ObjectId, request: &ferritecad_kernel::PipeRequest) {
        self.loft_planes.insert(owner, request.planes.to_vec());
        let mut roots = BTreeSet::new();
        let mut add = |plane, curve, closed: bool| {
            roots.insert(NamingInput::Section {
                plane,
                curve,
                end: None,
            });
            if !closed {
                for end in [false, true] {
                    roots.insert(NamingInput::Section {
                        plane,
                        curve,
                        end: Some(end),
                    });
                }
            }
        };
        for s in request.profile.segments() {
            add(request.planes[0], s.label, s.geometry.is_closed());
        }
        for r in &request.runs {
            add(owner, r.label, false);
        }
        self.roots.insert(owner, roots);
    }

    /// Restrict sweep provenance to the geometrically resolved selection.
    pub fn select_profile(
        &mut self,
        owner: ObjectId,
        profile: &ferritecad_kernel::Profile,
    ) -> Result<()> {
        let saved = self
            .roots
            .get_mut(&owner)
            .ok_or_else(|| CadError::topology("sweep has no profile roots"))?;
        let curves: BTreeSet<_> = profile.segments().map(|s| s.label).collect();
        if curves
            .iter()
            .any(|c| !saved.contains(&NamingInput::Curve(*c)))
        {
            return Err(CadError::topology("selected profile has a foreign curve"));
        }
        let outer = profile
            .regions()
            .iter()
            .flat_map(|r| r.outer.segments())
            .map(|s| s.label);
        self.outer_curves.insert(owner, outer.collect());
        saved.retain(|input| match input {
            NamingInput::Curve(c) | NamingInput::CurveEnd { curve: c, .. } => curves.contains(c),
            _ => false,
        });
        Ok(())
    }

    pub fn feature(&self, id: ObjectId) -> Option<&FeatureNaming> {
        self.features.get(&id)
    }

    /// Pass through a predecessor's complete bindings without minting or owning its nodes.
    pub fn inherit_result(&mut self, owner: ObjectId, previous: ObjectId) -> Result<()> {
        let mut named = self
            .feature(previous)
            .ok_or_else(|| CadError::topology(format!("feature {previous} has no named result")))?
            .clone();
        named.derivations.clear();
        self.insert_feature(owner, named)?;
        self.inherited.insert(owner);
        Ok(())
    }

    /// An alias must not add another selectable occurrence of the same shape's names.
    pub fn is_inherited_result(&self, feature: ObjectId) -> bool {
        self.inherited.contains(&feature)
    }
    pub fn producers(&self) -> impl ExactSizeIterator<Item = ObjectId> + '_ {
        self.features.keys().copied()
    }
    pub fn is_empty(&self) -> bool {
        self.features.is_empty()
    }
    pub fn remove_feature(&mut self, id: ObjectId) {
        self.inherited.remove(&id);
        if let Some(feature) = self.features.remove(&id) {
            for digest in feature.derivations.keys() {
                self.derivations.remove(digest);
                self.owners.remove(digest);
            }
        }
    }

    /// Carry file numbers through rigid placement, then name the incident boundaries.
    pub fn name_part(
        &self,
        owner: ObjectId,
        local: ShapeHandle,
        placed: ShapeHandle,
        labels: &[u32],
        kernel: &mut (impl GeometryKernel + ?Sized),
    ) -> Result<FeatureNaming> {
        let (hash, part) = self
            .parts
            .get(&owner)
            .ok_or_else(|| CadError::input("missing STEP part"))?;
        let topology = kernel.shape_topology(placed)?;
        let mut entities = BTreeMap::new();
        let mut derivations = Derivations::new();
        let mut seen = BTreeSet::new();
        let invalid = || CadError::topology("incomplete STEP face history after placement");
        for (input, relation, output) in kernel.naming_history(placed)?.relations {
            let Some(face) = output.filter(|s| s.kind() == SubShapeKind::Face) else {
                continue;
            };
            let NamingInput::SubShape(src) = input else {
                return Err(invalid());
            };
            if src.shape() != local
                || src.kind() != SubShapeKind::Face
                || relation != NamingRelation::Kept
                || !topology.adjacent_faces.contains_key(&face)
            {
                return Err(invalid());
            }
            let number = *labels.get(src.index() as usize).ok_or_else(invalid)?;
            let (source, id) = part.root(*hash, number);
            let name = derivation::intern(
                &mut derivations,
                &self.derivations,
                Derivation::Step(owner, source, id),
            )?;
            if !seen.insert(name) || entities.insert(face, name).is_some() {
                return Err(invalid());
            }
        }
        if seen.len() != labels.len()
            || seen.len() != topology.entities(SubShapeKind::Face).count()
            || !part.retained.keys().all(|key| labels.contains(key))
        {
            return Err(invalid());
        }
        for kind in [SubShapeKind::Edge, SubShapeKind::Vertex] {
            for entity in topology.entities(kind) {
                let name = boundary(
                    owner,
                    entity,
                    &topology,
                    &entities,
                    &mut derivations,
                    &self.derivations,
                    std::iter::empty(),
                )?;
                entities.insert(entity, name);
            }
        }
        bind(topology, entities, derivations, BTreeMap::new())
    }

    /// Name one STEP definition directly for an assembly component.
    #[allow(clippy::too_many_arguments)]
    pub fn name_step_definition(
        &mut self,
        owner: ObjectId,
        source_hash: ContentHash,
        retained: &BTreeMap<u32, (ContentHash, u32)>,
        local: ShapeHandle,
        placed: ShapeHandle,
        labels: &[u32],
        kernel: &mut (impl GeometryKernel + ?Sized),
    ) -> Result<()> {
        self.operations.insert(owner, NamingOperation::Move);
        self.parts.insert(
            owner,
            (
                source_hash,
                ferritecad_document::StepBody {
                    import: owner,
                    occurrence: ferritecad_types::OccurrenceId::from_bytes(owner.to_bytes())?,
                    retained: retained.clone(),
                },
            ),
        );
        self.index_lineage()?;
        let topology = kernel.shape_topology(placed)?;
        let mut entities = BTreeMap::new();
        let mut derivations = Derivations::new();
        let mut seen = BTreeSet::new();
        let invalid = || CadError::topology("incomplete STEP face history after placement");
        for (input, relation, output) in kernel.naming_history(placed)?.relations {
            let Some(face) = output.filter(|s| s.kind() == SubShapeKind::Face) else {
                continue;
            };
            let NamingInput::SubShape(src) = input else {
                return Err(invalid());
            };
            if src.shape() != local
                || src.kind() != SubShapeKind::Face
                || relation != NamingRelation::Kept
                || !topology.adjacent_faces.contains_key(&face)
            {
                return Err(invalid());
            }
            let number = *labels.get(src.index() as usize).ok_or_else(invalid)?;
            let (source, id) = retained
                .get(&number)
                .copied()
                .unwrap_or((source_hash, number));
            let name = derivation::intern(
                &mut derivations,
                &self.derivations,
                Derivation::Step(owner, source, id),
            )?;
            if !seen.insert(name) || entities.insert(face, name).is_some() {
                return Err(invalid());
            }
        }
        if seen.len() != labels.len()
            || seen.len() != topology.entities(SubShapeKind::Face).count()
            || !retained.keys().all(|key| labels.contains(key))
        {
            return Err(invalid());
        }
        for kind in [SubShapeKind::Edge, SubShapeKind::Vertex] {
            for entity in topology.entities(kind) {
                let name = boundary(
                    owner,
                    entity,
                    &topology,
                    &entities,
                    &mut derivations,
                    &self.derivations,
                    std::iter::empty(),
                )?;
                entities.insert(entity, name);
            }
        }
        let names = bind(topology, entities, derivations, BTreeMap::new())?;
        self.insert_feature(owner, names)
    }

    /// Map the dense kernel group back to the stable curve station numbers.
    /// Recompute before consulting either a live result or the archive.
    pub fn curve_indices(&mut self, id: ObjectId, indices: Vec<u16>) -> Result<()> {
        if self.operations.get(&id) != Some(&NamingOperation::Pattern)
            || indices.len() < 2
            || indices.first() != Some(&0)
            || !indices.windows(2).all(|w| w[0] < w[1] && w[1] < 1000)
        {
            return Err(CadError::topology("Invalid curve station indices."));
        }
        self.pattern_indices.insert(id, indices);
        Ok(())
    }

    /// Carry the original source slots through a rigid placement before
    /// applying the same history checks as a regular pattern.
    pub fn name_curve_group(
        &self,
        owner: ObjectId,
        shape: ShapeHandle,
        inputs: &[&FeatureNaming],
        kernel: &mut (impl GeometryKernel + ?Sized),
        history: ferritecad_kernel::NamingHistory,
    ) -> Result<FeatureNaming> {
        if history.operation != Some(NamingOperation::Pattern)
            || !self.pattern_indices.contains_key(&owner)
        {
            return Err(CadError::topology("Expected a curve pattern."));
        }
        derive(shape, owner, self, inputs, kernel, history)
    }

    pub fn name_operation(
        &self,
        owner: ObjectId,
        shape: ShapeHandle,
        inputs: &[&FeatureNaming],
        kernel: &mut (impl GeometryKernel + ?Sized),
    ) -> Result<FeatureNaming> {
        let history = kernel.naming_history(shape)?;
        let expected = self.operations.get(&owner).copied();
        if history.operation != expected
            && !(expected.is_some_and(is_boolean)
                && history.operation == self.sweeps.get(&owner).copied()
                && inputs.is_empty())
        {
            return Err(CadError::topology(
                "operation provenance disagrees with the feature",
            ));
        }
        // An unpublished Boss tool comes straight from point meridians.
        // Only the joined result has a predecessor in its history.
        if inputs.is_empty() && expected == Some(NamingOperation::Boss) {
            let points = self.boss_points.get(&owner);
            if history.relations.iter().any(|(input, _, _)| {
                !matches!(input, NamingInput::Boss {point, ..} if points.is_some_and(|p| p.contains(point)))
            }) {
                return Err(CadError::topology("foreign boss tool provenance"));
            }
        } else if inputs.is_empty() {
            let expected = self
                .roots
                .get(&owner)
                .ok_or_else(|| CadError::topology("sweep has no profile roots"))?;
            let found: BTreeSet<_> = history
                .relations
                .iter()
                .map(|(input, _, _)| *input)
                .filter(|i| !matches!(i, NamingInput::Cap { .. }))
                .collect();
            if &found != expected {
                return Err(CadError::topology(
                    "incomplete or foreign profile provenance",
                ));
            }
            if matches!(
                history.operation,
                Some(NamingOperation::Extrude | NamingOperation::Loft | NamingOperation::Helix)
            ) && [false, true].iter().any(|end| {
                !history
                    .relations
                    .iter()
                    .any(|(i, _, _)| *i == NamingInput::Cap { end: *end })
            }) {
                return Err(CadError::topology(
                    if history.operation == Some(NamingOperation::Helix) {
                        "Helix provenance is missing a cap"
                    } else if history.operation == Some(NamingOperation::Loft) {
                        "Loft provenance is missing a cap"
                    } else {
                        "extrusion provenance is missing a cap"
                    },
                ));
            }
        }
        derive(shape, owner, self, inputs, kernel, history)
    }

    /// Publishes a feature's names after checking its graph against the model.
    pub fn insert_feature(&mut self, owner: ObjectId, named: FeatureNaming) -> Result<()> {
        self.check_derivations(owner, &named.derivations)?;
        self.publish_feature(owner, named)
    }

    // Both live insertion and archive restoration validate before publishing any nodes.
    pub(crate) fn publish_feature(&mut self, owner: ObjectId, named: FeatureNaming) -> Result<()> {
        if self.features.contains_key(&owner)
            || named
                .derivations
                .keys()
                .any(|digest| self.owners.contains_key(digest))
        {
            return Err(CadError::topology(
                "a derivation already has a live owning feature",
            ));
        }
        for (digest, node) in &named.derivations {
            self.derivations.insert(*digest, node.clone());
            self.owners.insert(*digest, owner);
        }
        self.features.insert(owner, named);
        Ok(())
    }

    pub(crate) fn check_derivations(&self, producer: ObjectId, graph: &Derivations) -> Result<()> {
        if self.operations.get(&producer) == Some(&NamingOperation::KeepSolids) && !graph.is_empty()
        {
            return Err(CadError::topology(
                "KeepSolids cannot mint derivation nodes",
            ));
        }
        if !self.lineage.contains_key(&producer)
            || self
                .previous
                .get(&producer)
                .is_some_and(|p| !self.features.contains_key(p))
        {
            return Err(CadError::topology("invalid naming producer lineage"));
        }
        for (digest, node) in graph {
            if self
                .derivations
                .get(digest)
                .is_some_and(|prior| **prior != **node)
            {
                return Err(CadError::topology(format!(
                    "unequal derivations collide at {digest}; refusing to merge names"
                )));
            }
            if self
                .owners
                .get(digest)
                .is_some_and(|owner| *owner != producer)
            {
                return Err(CadError::topology(
                    "a derivation already has a live owning feature",
                ));
            }
            let valid = match &**node {
                Derivation::Step(owner, hash, number) => {
                    *owner == producer
                        && self.parts.get(owner).is_some_and(|(source, part)| {
                            (*source == *hash && !part.retained.contains_key(number))
                                || part.retained.values().any(|v| *v == (*hash, *number))
                        })
                }
                Derivation::Detail(owner, _) => {
                    *owner == producer
                        && matches!(
                            self.operations.get(owner),
                            Some(
                                NamingOperation::Hook
                                    | NamingOperation::Catch
                                    | NamingOperation::Grid
                                    | NamingOperation::Fingers
                                    | NamingOperation::Sockets
                            )
                        )
                }
                Derivation::Thread(owner, _) => {
                    *owner == producer
                        && self.operations.get(owner) == Some(&NamingOperation::Thread)
                }
                Derivation::Boss(owner, point, _) => {
                    self.in_history(producer, *owner)
                        && self
                            .boss_points
                            .get(owner)
                            .is_some_and(|points| points.contains(point))
                }
                Derivation::Hole(owner, point, _) => {
                    self.in_history(producer, *owner)
                        && self
                            .hole_points
                            .get(owner)
                            .is_some_and(|points| points.contains(point))
                }
                Derivation::Instance(owner, index, _) => {
                    *owner == producer
                        && *index > 0
                        && (self
                            .pattern_indices
                            .get(owner)
                            .is_some_and(|v| v.binary_search(index).is_ok())
                            || (*index == 1
                                && self.operations.get(owner) == Some(&NamingOperation::Move)
                                && self.tool_sources.contains_key(owner)))
                }
                Derivation::Curve(owner, curve, plane) => {
                    self.in_lineage(producer, *owner)
                        && self.roots.get(owner).is_some_and(|roots| {
                            if let Some(plane) = plane
                                && self.loft_planes.contains_key(owner)
                            {
                                roots.contains(&NamingInput::Section {
                                    plane: *plane,
                                    curve: *curve,
                                    end: None,
                                })
                            } else {
                                self.planes.get(owner).copied() == *plane
                                    && roots.contains(&NamingInput::Curve(*curve))
                            }
                        })
                }
                Derivation::Cap(owner, end, plane) => {
                    self.in_lineage(producer, *owner)
                        && (self.roots.contains_key(owner)
                            || self.operations.get(owner) == Some(&NamingOperation::Split))
                        && self.cap_plane(*owner, *end) == *plane
                }
                Derivation::Expression {
                    feature,
                    tag,
                    extra,
                    ..
                } => {
                    feature.is_none_or(|f| self.in_lineage(producer, f))
                        && (!matches!(*tag, "generated" | "modified")
                            || feature.is_some_and(|f| {
                                self.operations.get(&f).is_some_and(|op| {
                                    op.tag() == *extra
                                        || (is_boolean(*op)
                                            && self
                                                .sweeps
                                                .get(&f)
                                                .is_some_and(|s| *extra == s.tag()))
                                })
                            }))
                }
            };
            if !valid {
                return Err(CadError::topology(
                    "cached derivation has a foreign model root",
                ));
            }
            for input in node.inputs() {
                let parent = self.check_name(producer, graph, input)?;
                derivation::validate_operand(node, input, parent)?;
            }
        }
        Ok(())
    }

    pub(crate) fn check_name<'a>(
        &'a self,
        producer: ObjectId,
        own: &'a Derivations,
        name: Name,
    ) -> Result<&'a Derivation> {
        let node = if let Some(node) = own.get(&name.digest) {
            Some(node)
        } else if self
            .owners
            .get(&name.digest)
            .is_some_and(|o| self.in_lineage(producer, *o))
        {
            self.derivations.get(&name.digest)
        } else {
            None
        };
        match node {
            Some(node) if node.kind() == name.kind => Ok(node),
            _ => Err(CadError::topology(
                "invalid or incomplete naming derivation graph",
            )),
        }
    }

    fn cap_plane(&self, owner: ObjectId, end: bool) -> Option<ObjectId> {
        if let Some(planes) = self.loft_planes.get(&owner) {
            return if end && self.sweeps.get(&owner) != Some(&NamingOperation::Sweep) {
                planes.last()
            } else {
                planes.first()
            }
            .copied();
        }
        self.planes.get(&owner).copied()
    }

    pub fn cache_key(&self, owner: ObjectId, geometry: ContentHash) -> ContentHash {
        let mut h = CanonicalHasher::new("naming.archive");
        h.algorithm_version(1)
            .hash(&geometry)
            .bytes(&owner.to_bytes());
        if let Some(planes) = self.loft_planes.get(&owner) {
            for plane in planes {
                h.bytes(&plane.to_bytes());
            }
        }
        if let Some(plane) = self.planes.get(&owner) {
            h.bytes(&plane.to_bytes());
        }
        h.finish()
    }
}

impl FeatureNaming {
    pub fn named_face_count(&self) -> usize {
        self.topology.entities(SubShapeKind::Face).count()
    }
    pub fn shape(&self) -> Option<ShapeHandle> {
        self.entities.keys().next().map(|s| s.shape())
    }
}

// Selection rebinds existing names, including ambiguous names, without deriving any nodes.
fn retain_names(
    topology: ShapeTopology,
    history: &ferritecad_kernel::NamingHistory,
    inputs: &[&FeatureNaming],
) -> Result<FeatureNaming> {
    let [source] = inputs else {
        return Err(CadError::topology("KeepSolids needs one named predecessor"));
    };
    let mut rebind = BTreeMap::new();
    let mut entities = BTreeMap::new();
    let mut bindings = BTreeMap::<Name, BTreeSet<_>>::new();
    for (input, relation, output) in &history.relations {
        match (input, relation, output) {
            (NamingInput::SubShape(old), NamingRelation::Kept, Some(new)) => {
                let name = source.entities[old];
                if rebind.insert(*old, *new).is_some() || entities.insert(*new, name).is_some() {
                    return Err(CadError::topology(
                        "selection history is not identity-preserving",
                    ));
                }
                bindings.entry(name).or_default().insert(*new);
            }
            (NamingInput::SubShape(_), NamingRelation::Deleted, None) => {}
            _ => {
                return Err(CadError::topology(
                    "selection history must only keep or delete",
                ));
            }
        }
    }
    if entities.keys().ne(topology.adjacent_faces.keys()) {
        return Err(CadError::topology("selection omitted an output entity"));
    }
    let ancestry = source
        .ancestry
        .iter()
        .filter_map(|(name, members)| {
            let retained: BTreeSet<_> = members
                .iter()
                .filter_map(|m| rebind.get(m).copied())
                .collect();
            (!retained.is_empty()).then_some((*name, retained))
        })
        .collect();
    Ok(FeatureNaming {
        derivations: Derivations::new(),
        topology,
        entities,
        bindings,
        ancestry,
    })
}

// A post splits the support into the common face and one floor per bore.
// The outer contact ring varies with the array size. Keep its full history
// for edge names, but only the inner ring witnesses a new floor (ADR 0054).
fn outer_post_contacts(tool: &FeatureNaming, inherited: &Derivations) -> BTreeSet<SubShapeHandle> {
    use ferritecad_kernel::BossSection;
    let node = |name: &Name| {
        tool.derivations
            .get(&name.digest)
            .or_else(|| inherited.get(&name.digest))
            .map(|d| &**d)
    };
    let section = |face: &SubShapeHandle| {
        let Derivation::Expression {
            tag: "generated",
            inputs,
            ..
        } = node(&tool.entities[face])?
        else {
            return None;
        };
        match node(inputs.first()?)? {
            Derivation::Boss(_, _, role) => Some(*role),
            _ => None,
        }
    };
    tool.topology
        .adjacent_faces
        .iter()
        .filter_map(|(boundary, faces)| {
            let mut roles = faces.iter().filter_map(section);
            (roles.clone().any(|s| s == BossSection::Foot)
                && roles.any(|s| matches!(s, BossSection::Outer | BossSection::Root)))
            .then_some(*boundary)
        })
        .collect()
}

fn derive(
    shape: ShapeHandle,
    owner: ObjectId,
    model: &ModelNaming,
    inputs: &[&FeatureNaming],
    kernel: &mut (impl GeometryKernel + ?Sized),
    history: ferritecad_kernel::NamingHistory,
) -> Result<FeatureNaming> {
    let topology = kernel.shape_topology(shape)?;
    let operation = history
        .operation
        .ok_or_else(|| CadError::topology("operation history has no operator identity"))?;
    let plane = model.planes.get(&owner).copied();
    let inherited = &model.derivations;
    validate_history(
        shape,
        &topology,
        &history,
        inputs,
        model.outer_curves.get(&owner),
        model.pattern_indices.get(&owner).map(|v| v.len() as u16),
    )?;
    if matches!(
        operation,
        NamingOperation::KeepSolids | NamingOperation::Move
    ) {
        let mut kept = retain_names(topology, &history, inputs)?;
        if operation == NamingOperation::Move && model.tool_sources.contains_key(&owner) {
            // A copy and its original can meet again in a Combine. Qualify each
            // surviving meaning, including ancestors of already divided faces.
            let mut qualify = |parent| {
                derivation::intern(
                    &mut kept.derivations,
                    &model.derivations,
                    Derivation::Instance(owner, 1, parent),
                )
            };
            for name in kept.entities.values_mut() {
                *name = qualify(*name)?;
            }
            for map in [&mut kept.bindings, &mut kept.ancestry] {
                for (name, members) in std::mem::take(map) {
                    map.insert(qualify(name)?, members);
                }
            }
        }
        return Ok(kept);
    }
    let instance = |index: u16| -> Result<u16> {
        model
            .pattern_indices
            .get(&owner)
            .and_then(|v| v.get(index as usize))
            .copied()
            .filter(|&k| k > 0)
            .ok_or_else(|| CadError::topology("unknown pattern instance"))
    };
    let mut derivations = Derivations::new();
    for source in inputs {
        for (digest, node) in &source.derivations {
            derivation::insert(&mut derivations, inherited, *digest, node.clone())?;
        }
    }
    let derived: BTreeMap<_, _> = inputs.iter().map(|f| (f.shape(), *f)).collect();
    // An entity modified into exactly one output keeps its name, so names born later do not
    // depend on how many unrelated features touched their neighbours.
    let mut modified = BTreeMap::<NamingInput, usize>::new();
    for (input, relation, _) in &history.relations {
        if *relation == NamingRelation::Modified {
            *modified.entry(*input).or_default() += 1;
        }
    }
    let mut ancestors = BTreeMap::<SubShapeHandle, BTreeSet<Name>>::new();
    for source in inputs {
        for (name, members) in &source.ancestry {
            for member in members {
                ancestors.entry(*member).or_default().insert(*name);
            }
        }
    }
    let mut ancestry: BTreeMap<Name, BTreeSet<SubShapeHandle>> = BTreeMap::new();
    let mut terms: BTreeMap<SubShapeHandle, BTreeSet<Name>> = BTreeMap::new();
    let mut kept = BTreeMap::new();
    let outer_contacts = match inputs {
        // A whole-body pattern uses the same shape twice and has no post tool.
        [target, tool]
            if operation == NamingOperation::Pattern
                && target.shape() != tool.shape()
                && !model.boss_points.is_empty() =>
        {
            outer_post_contacts(tool, inherited)
        }
        _ => BTreeSet::new(),
    };
    let mut contacts = BTreeSet::new();
    for (input, relation, output) in &history.relations {
        let Some(output) = output else { continue };
        if !topology.adjacent_faces.contains_key(output) {
            return Err(CadError::topology(
                "history points outside the result inventory",
            ));
        }
        let plane = match input {
            NamingInput::Section { plane, .. } => Some(*plane),
            _ => plane,
        };
        let (root, source) = match input {
            NamingInput::SubShape(sub) | NamingInput::Instance { source: sub, .. } => {
                let source = derived
                    .get(&Some(sub.shape()))
                    .ok_or_else(|| CadError::topology("history names an unknown input shape"))?;
                let root = *source
                    .entities
                    .get(sub)
                    .ok_or_else(|| CadError::topology("history names an unknown input entity"))?;
                if let NamingInput::Instance { index, .. } = input {
                    let node = Derivation::Instance(owner, instance(*index)?, root);
                    (derivation::intern(&mut derivations, inherited, node)?, None)
                } else {
                    (root, Some(sub))
                }
            }
            NamingInput::HoleInstance {
                source,
                point,
                section,
                index,
            } => {
                let root = derivation::intern(
                    &mut derivations,
                    inherited,
                    Derivation::Hole(*source, *point, *section),
                )?;
                let node = Derivation::Instance(owner, instance(*index)?, root);
                (derivation::intern(&mut derivations, inherited, node)?, None)
            }
            NamingInput::Thread(section) => (
                derivation::intern(
                    &mut derivations,
                    inherited,
                    Derivation::Thread(owner, *section),
                )?,
                None,
            ),
            NamingInput::Detail(section) => (
                derivation::intern(
                    &mut derivations,
                    inherited,
                    Derivation::Detail(owner, *section),
                )?,
                None,
            ),
            NamingInput::Boss { point, section } => (
                derivation::intern(
                    &mut derivations,
                    inherited,
                    Derivation::Boss(owner, *point, *section),
                )?,
                None,
            ),
            NamingInput::Hole { point, section } => (
                derivation::intern(
                    &mut derivations,
                    inherited,
                    Derivation::Hole(owner, *point, *section),
                )?,
                None,
            ),
            NamingInput::Curve(curve)
            | NamingInput::Section {
                curve, end: None, ..
            } => (
                derivation::intern(
                    &mut derivations,
                    inherited,
                    Derivation::Curve(owner, *curve, plane),
                )?,
                None,
            ),
            NamingInput::CurveEnd { curve, end }
            | NamingInput::Section {
                curve,
                end: Some(end),
                ..
            } => {
                let root = derivation::intern(
                    &mut derivations,
                    inherited,
                    Derivation::Curve(owner, *curve, plane),
                )?;
                (
                    derivation::expression(
                        &mut derivations,
                        inherited,
                        SubShapeKind::Vertex,
                        "curve-end",
                        None,
                        [root],
                        u8::from(*end),
                    )?,
                    None,
                )
            }
            NamingInput::Cap { end } => (
                derivation::intern(
                    &mut derivations,
                    inherited,
                    Derivation::Cap(owner, *end, model.cap_plane(owner, *end)),
                )?,
                None,
            ),
        };
        let term = match relation {
            NamingRelation::Modified if modified[input] > 1 => derivation::expression(
                &mut derivations,
                inherited,
                output.kind(),
                "modified",
                Some(owner),
                [root],
                operation.tag(),
            )?,
            NamingRelation::Kept | NamingRelation::Modified => {
                kept.entry(*output)
                    .or_insert_with(BTreeSet::new)
                    .insert(root);
                root
            }
            NamingRelation::Generated => derivation::expression(
                &mut derivations,
                inherited,
                output.kind(),
                "generated",
                Some(owner),
                [root],
                operation.tag(),
            )?,
            NamingRelation::Deleted => {
                return Err(CadError::topology("deleted history has an output"));
            }
        };
        if let NamingInput::Instance { source, .. } = input
            && outer_contacts.contains(source)
        {
            contacts.insert((*output, term));
        }
        terms.entry(*output).or_default().insert(term);
        if *relation == NamingRelation::Generated {
            ancestry.entry(term).or_default().insert(*output);
        } else if let Some(sub) = source {
            for ancestor in ancestors.get(sub).into_iter().flatten() {
                ancestry.entry(*ancestor).or_default().insert(*output);
            }
            ancestry.entry(root).or_default().insert(*output);
        }
    }
    let mut entities = BTreeMap::new();
    for kind in [SubShapeKind::Face, SubShapeKind::Edge, SubShapeKind::Vertex] {
        if kind == SubShapeKind::Edge {
            let mut groups: BTreeMap<Name, Vec<SubShapeHandle>> = BTreeMap::new();
            for (face, name) in &entities {
                groups.entry(*name).or_default().push(*face);
            }
            for (base, faces) in groups {
                if faces.len() < 2 {
                    continue;
                }
                for face in faces {
                    let witnesses: BTreeSet<_> =
                        if let Some(boundary) = history.cap_boundaries.get(&face) {
                            boundary
                                .iter()
                                .map(|curve| {
                                    derivation::intern(
                                        &mut derivations,
                                        inherited,
                                        Derivation::Curve(owner, *curve, plane),
                                    )
                                })
                                .collect::<Result<_>>()?
                        } else {
                            topology
                                .adjacent_faces
                                .iter()
                                .filter(|(_, adjacent)| adjacent.contains(&face))
                                .flat_map(|(boundary, _)| {
                                    terms
                                        .get(boundary)
                                        .into_iter()
                                        .flatten()
                                        .copied()
                                        .filter(|term| !contacts.contains(&(*boundary, *term)))
                                })
                                .collect()
                        };
                    let refined = derivation::expression(
                        &mut derivations,
                        inherited,
                        SubShapeKind::Face,
                        "split-boundary-history",
                        Some(owner),
                        witnesses.into_iter().chain([base]),
                        0,
                    )?;
                    entities.insert(face, refined);
                }
            }
        }
        for entity in topology.entities(kind) {
            let provenance = terms.get(&entity).cloned().unwrap_or_default();
            let name = if let Some(original) = kept.get(&entity).filter(|names| names.len() == 1) {
                *original.first().expect("one kept meaning")
            } else if kind == SubShapeKind::Face {
                if provenance.is_empty() {
                    return Err(CadError::topology(format!(
                        "face {entity} has no operation provenance"
                    )));
                }
                if provenance.len() == 1 {
                    *provenance.first().expect("one term")
                } else {
                    derivation::expression(
                        &mut derivations,
                        inherited,
                        kind,
                        "merge",
                        Some(owner),
                        provenance,
                        0,
                    )?
                }
            } else {
                boundary(
                    owner,
                    entity,
                    &topology,
                    &entities,
                    &mut derivations,
                    inherited,
                    provenance.into_iter(),
                )?
            };
            entities.insert(entity, name);
        }
    }
    bind(topology, entities, derivations, ancestry)
}

fn boundary(
    owner: ObjectId,
    entity: SubShapeHandle,
    topology: &ShapeTopology,
    entities: &BTreeMap<SubShapeHandle, Name>,
    derivations: &mut Derivations,
    inherited: &Derivations,
    provenance: impl Iterator<Item = Name>,
) -> Result<Name> {
    let kind = entity.kind();
    let adjacent = topology.adjacent_faces[&entity]
        .iter()
        .map(|face| {
            entities
                .get(face)
                .copied()
                .ok_or_else(|| CadError::topology("incident face is not named"))
        })
        .collect::<Result<BTreeSet<_>>>()?;
    if adjacent.is_empty() {
        return Err(CadError::topology("entity has no incident named faces"));
    }
    let incidence = derivation::expression(
        derivations,
        inherited,
        kind,
        "incident-faces",
        None,
        adjacent,
        0,
    )?;
    // Provenance is a witness, never a traversal ordinal or a coordinate.
    derivation::expression(
        derivations,
        inherited,
        kind,
        "boundary",
        Some(owner),
        provenance.chain([incidence]),
        0,
    )
}

fn bind(
    topology: ShapeTopology,
    entities: BTreeMap<SubShapeHandle, Name>,
    derivations: Derivations,
    mut ancestry: BTreeMap<Name, BTreeSet<SubShapeHandle>>,
) -> Result<FeatureNaming> {
    let mut bindings: BTreeMap<Name, BTreeSet<SubShapeHandle>> = BTreeMap::new();
    for (entity, name) in &entities {
        bindings.entry(*name).or_default().insert(*entity);
        ancestry.entry(*name).or_default().insert(*entity);
    }
    for (digest, node) in &derivations {
        if node.requires_ancestry() {
            ancestry
                .entry(Name {
                    kind: node.kind(),
                    digest: *digest,
                })
                .or_default();
        }
    }
    Ok(FeatureNaming {
        derivations,
        topology,
        entities,
        bindings,
        ancestry,
    })
}

pub fn curve_root(feature: ObjectId, curve: StableEntityId, plane: Option<ObjectId>) -> Name {
    let mut h = CanonicalHasher::new("naming.curve");
    h.bytes(&feature.to_bytes()).bytes(&curve.to_bytes());
    if let Some(plane) = plane {
        h.bytes(&plane.to_bytes());
    }
    Name {
        kind: SubShapeKind::Edge,
        digest: h.finish(),
    }
}

pub fn cap_root(feature: ObjectId, end: bool, plane: Option<ObjectId>) -> Name {
    let mut h = CanonicalHasher::new("naming.cap");
    h.bytes(&feature.to_bytes()).bytes(&[u8::from(end)]);
    if let Some(plane) = plane {
        h.bytes(&plane.to_bytes());
    }
    Name {
        kind: SubShapeKind::Face,
        digest: h.finish(),
    }
}

pub fn generated(
    feature: ObjectId,
    operation: NamingOperation,
    input: Name,
    kind: SubShapeKind,
) -> Name {
    hash_name(kind, "generated", Some(feature), [input], operation.tag())
}

pub(crate) fn hash_name(
    kind: SubShapeKind,
    tag: &str,
    feature: Option<ObjectId>,
    inputs: impl IntoIterator<Item = Name>,
    extra: u8,
) -> Name {
    let mut h = CanonicalHasher::new("naming.expression");
    h.bytes(tag.as_bytes())
        .bytes(kind.as_str().as_bytes())
        .bytes(&[extra]);
    if let Some(feature) = feature {
        h.bytes(&feature.to_bytes());
    }
    for input in inputs.into_iter().collect::<BTreeSet<_>>() {
        h.bytes(input.kind.as_str().as_bytes()).hash(&input.digest);
    }
    Name {
        kind,
        digest: h.finish(),
    }
}

fn validate_history(
    shape: ShapeHandle,
    topology: &ShapeTopology,
    history: &ferritecad_kernel::NamingHistory,
    inputs: &[&FeatureNaming],
    outer_curves: Option<&BTreeSet<StableEntityId>>,
    count: Option<u16>,
) -> Result<()> {
    let bad = || CadError::topology("incomplete or contradictory operation provenance");
    if topology.adjacent_faces.is_empty() {
        return Err(bad());
    }
    for (entity, faces) in &topology.adjacent_faces {
        if entity.shape() != shape
            || !matches!(
                entity.kind(),
                SubShapeKind::Face | SubShapeKind::Edge | SubShapeKind::Vertex
            )
            || (entity.kind() == SubShapeKind::Face) != faces.is_empty()
            || faces
                .iter()
                .any(|f| f.kind() != SubShapeKind::Face || !topology.adjacent_faces.contains_key(f))
        {
            return Err(bad());
        }
    }
    let caps: BTreeSet<_> = history
        .relations
        .iter()
        .filter_map(|(input, _, output)| {
            matches!(input, NamingInput::Cap { .. })
                .then_some(*output)
                .flatten()
        })
        .collect();
    if history.operation == Some(NamingOperation::Split) {
        if inputs.len() != 1 || caps.is_empty() || !history.cap_boundaries.is_empty() {
            return Err(bad());
        }
    } else if caps.len() > 2 || !history.cap_boundaries.is_empty() {
        let outer = outer_curves.ok_or_else(bad)?;
        if !inputs.is_empty() {
            return Err(bad());
        }
        let mut expected: BTreeMap<_, BTreeSet<_>> =
            caps.iter().map(|&face| (face, BTreeSet::new())).collect();
        for &(input, relation, output) in &history.relations {
            if let (NamingInput::Curve(curve), NamingRelation::Generated, Some(edge)) =
                (input, relation, output)
                && edge.kind() == SubShapeKind::Edge
                && outer.contains(&curve)
            {
                for face in topology.adjacent_faces.get(&edge).ok_or_else(bad)? {
                    if let Some(witnesses) = expected.get_mut(face) {
                        witnesses.insert(curve);
                    }
                }
            }
        }
        if expected != history.cap_boundaries {
            return Err(bad());
        }
    }
    let mut source = BTreeSet::new();
    if let Some(n) = count
        && inputs.len() != 1
    {
        let [target, tool] = inputs else {
            return Err(bad());
        };
        source.extend(target.entities.keys().copied().map(NamingInput::SubShape));
        for index in 1..n {
            source.extend(
                tool.entities
                    .keys()
                    .map(|&source| NamingInput::Instance { source, index }),
            );
        }
    } else {
        source.extend(
            inputs
                .iter()
                .flat_map(|f| f.entities.keys().copied())
                .map(NamingInput::SubShape),
        );
    }
    let mut survival = BTreeMap::<_, BTreeMap<NamingRelation, usize>>::new();
    for (input, relation, output) in &history.relations {
        if (*relation == NamingRelation::Deleted) != output.is_none() {
            return Err(bad());
        }
        if let Some(output) = output
            && !topology.adjacent_faces.contains_key(output)
        {
            return Err(bad());
        }
        if let NamingInput::SubShape(sub) | NamingInput::Instance { source: sub, .. } = input {
            if !source.contains(input) {
                return Err(bad());
            }
            if *relation != NamingRelation::Generated {
                if output.is_some_and(|o| o.kind() != sub.kind()) {
                    return Err(bad());
                }
                *survival
                    .entry(*input)
                    .or_default()
                    .entry(*relation)
                    .or_default() += 1;
            }
        } else if history.operation == Some(NamingOperation::Rib) {
            if inputs.len() != 1
                || !matches!(input, NamingInput::Curve(_) | NamingInput::Cap { .. })
                || *relation != NamingRelation::Generated
                || !output.is_some_and(|o| o.kind() == SubShapeKind::Face)
            {
                return Err(bad());
            }
        } else if history.operation == Some(NamingOperation::Split) {
            if !matches!(input, NamingInput::Cap { .. })
                || *relation != NamingRelation::Generated
                || !output.is_some_and(|o| o.kind() == SubShapeKind::Face)
            {
                return Err(bad());
            }
        } else if let NamingInput::HoleInstance { index, .. } = input {
            if history.operation != Some(NamingOperation::Pattern)
                || *relation != NamingRelation::Generated
                || inputs.len() != 1
                || !count.is_some_and(|n| (1..n).contains(index))
            {
                return Err(bad());
            }
        } else if matches!(input, NamingInput::Detail(_)) {
            if !matches!(
                history.operation,
                Some(
                    NamingOperation::Hook
                        | NamingOperation::Catch
                        | NamingOperation::Grid
                        | NamingOperation::Fingers
                        | NamingOperation::Sockets
                )
            ) || *relation != NamingRelation::Generated
                || !output.is_some_and(|o| o.kind() == SubShapeKind::Face)
            {
                return Err(bad());
            }
        } else if matches!(input, NamingInput::Thread(_)) {
            if history.operation != Some(NamingOperation::Thread)
                || *relation != NamingRelation::Generated
                || inputs.len() != 1
            {
                return Err(bad());
            }
        } else if matches!(input, NamingInput::Boss { .. }) {
            if history.operation != Some(NamingOperation::Boss)
                || *relation != NamingRelation::Generated
                || inputs.len() > 1
            {
                return Err(bad());
            }
        } else if matches!(input, NamingInput::Hole { .. }) {
            if history.operation != Some(NamingOperation::Hole)
                || *relation != NamingRelation::Generated
                || inputs.len() != 1
            {
                return Err(bad());
            }
        } else if !inputs.is_empty()
            || !matches!(
                relation,
                NamingRelation::Generated | NamingRelation::Deleted
            )
        {
            return Err(bad());
        }
    }
    for sub in source {
        let account = survival.get(&sub).ok_or_else(bad)?;
        if account.len() != 1
            || account
                .iter()
                .any(|(relation, n)| *relation != NamingRelation::Modified && *n != 1)
        {
            return Err(bad());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "provenance_tests.rs"]
mod tests;

fn is_boolean(operation: NamingOperation) -> bool {
    matches!(
        operation,
        NamingOperation::Cut | NamingOperation::Fuse | NamingOperation::Common
    )
}
fn boolean_operation(operation: ferritecad_document::SolidOperation) -> Result<NamingOperation> {
    use ferritecad_document::SolidOperation as S;
    match operation {
        S::Add => Ok(NamingOperation::Fuse),
        S::Cut => Ok(NamingOperation::Cut),
        S::Intersect => Ok(NamingOperation::Common),
        _ => Err(CadError::input("boolean operation needs a target")),
    }
}
