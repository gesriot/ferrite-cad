// SPDX-License-Identifier: MIT
use std::collections::{BTreeMap, BTreeSet};

use ferritecad_types::{CadError, ObjectId, Result};

use crate::{DatumPlane, DependencyRole, Document, EndCondition, KeepSelection, ObjectPayload};

impl Document {
    /// Explicit removal set, ordered by object identity. History links are spliced except
    /// when removing a root leaves the entire remaining chain without a predecessor.
    pub fn dependent_closure(&self, object: ObjectId) -> Result<Vec<ObjectId>> {
        let objects: BTreeMap<_, _> = self.objects()?.into_iter().map(|o| (o.id, o)).collect();
        if !objects.contains_key(&object) {
            return Err(CadError::input(format!("unknown object {object}")));
        }
        let mut users = BTreeMap::<ObjectId, BTreeSet<ObjectId>>::new();
        for edge in self.dependencies()? {
            match edge.role {
                DependencyRole::Profile
                | DependencyRole::Plane
                | DependencyRole::ToolBody
                | DependencyRole::Support
                | DependencyRole::Parameter => {
                    users
                        .entry(edge.dependency)
                        .or_default()
                        .insert(edge.dependent);
                }
                DependencyRole::Predecessor | DependencyRole::BodyTip => {}
            }
        }
        for row in objects.values() {
            if let Some(parent) = row.parent {
                users.entry(parent).or_default().insert(row.id);
            }
            let mut root = row.id;
            let mut seen = BTreeSet::new();
            while let Some(previous) = objects[&root].payload.previous_feature() {
                if !seen.insert(root) || !objects.contains_key(&previous) {
                    return Err(CadError::input(
                        "the stored history is incomplete or cyclic",
                    ));
                }
                root = previous;
            }
            if root != row.id {
                users.entry(root).or_default().insert(row.id);
            }
            for (_, reference) in row.payload.model_inputs() {
                users
                    .entry(reference.meaning.producer)
                    .or_default()
                    .insert(row.id);
            }
            if let ObjectPayload::Body(body) = &row.payload {
                let mut next = body.tip_feature;
                let mut chain = BTreeSet::new();
                while let Some(id) = next {
                    if !chain.insert(id) {
                        break;
                    }
                    let feature = objects
                        .get(&id)
                        .ok_or_else(|| CadError::input(format!("missing history feature {id}")))?;
                    next = feature.payload.previous_feature();
                    if next.is_none() {
                        // Removing the root empties the Body even if its row survives.
                        let copies: Vec<_> = users
                            .get(&row.id)
                            .into_iter()
                            .flatten()
                            .copied()
                            .filter(|d| {
                                let payload = &objects[d].payload;
                                matches!(payload, ObjectPayload::CopyBody(c)
                                        if c.source == crate::CopySource::Body(row.id))
                            })
                            .collect();
                        users.entry(id).or_default().extend(copies);
                    }
                }
                users.entry(row.id).or_default().extend(chain);
            }
        }
        let mut removed = BTreeSet::new();
        let mut pending = BTreeSet::from([object]);
        while let Some(id) = pending.pop_first() {
            if !removed.insert(id) {
                continue;
            }
            pending.extend(users.get(&id).into_iter().flatten().copied());
        }
        Ok(removed.into_iter().collect())
    }
}

impl ObjectPayload {
    /// References paired with the result they consume, including uses outside Body history.
    pub fn model_inputs(&self) -> Vec<(ObjectId, crate::EntityReference)> {
        use crate::DatumReference::Model;
        let mut items = Vec::new();
        let mut datum = |input| {
            if let Model { result, entity } = input {
                items.push((result, entity));
            }
        };
        match self {
            Self::Sketch(s) => items.extend(
                s.curves
                    .iter()
                    .filter_map(|c| c.projection.as_ref().map(|p| (p.result, p.entity))),
            ),
            Self::DatumPlane(DatumPlane::Face { result, face, .. }) => items.push((*result, *face)),
            Self::DatumAxis(_) | Self::DatumPoint(_) => self
                .construction_inputs()
                .into_iter()
                .for_each(|(r, _)| datum(r)),
            Self::DatumPlane(p) => p.inputs().into_iter().for_each(|(r, _)| datum(r)),
            Self::Boss(h) => {
                if let crate::BossExtent::UpToFace { result, face } = h.extent {
                    items.push((result, face))
                }
            }
            Self::Extrude(e) => match e.end_condition {
                EndCondition::UpToFace { result, face, .. } => items.push((result, face)),
                EndCondition::UpToVertex { result, vertex } => items.push((result, vertex)),
                _ => {}
            },
            Self::Fillet(f) => {
                items.extend(f.edges.iter().map(|r| (f.previous, *r)));
                if let Some(v) = &f.variable {
                    items.push((f.previous, v.start));
                }
            }
            Self::Chamfer(f) => items.extend(f.edges.iter().map(|r| (f.previous, *r))),
            Self::Pattern(p) => {
                if let Some(input) = p.guide() {
                    datum(input);
                }
                items.extend(p.edge().map(|r| (p.previous, *r)));
            }
            Self::MoveBody(crate::MoveBody { motion, .. })
            | Self::CopyBody(crate::CopyBody { motion, .. }) => {
                motion.inputs().into_iter().for_each(|(r, _)| datum(r))
            }
            Self::Pipe(p) => p.references().into_iter().for_each(datum),
            Self::SplitBody(s) => datum(s.plane),
            Self::MoveFaces(f) => items.extend(f.faces.iter().map(|r| (f.previous, *r))),
            Self::Thread(f) => items.extend(f.faces.iter().map(|r| (f.previous, *r))),
            Self::Lip(f) => items.extend(f.faces.iter().map(|r| (f.previous, *r))),
            Self::Hook(f) => items.extend(f.faces.iter().map(|r| (f.previous, *r))),
            Self::Fingers(f) => items.extend(f.faces.iter().map(|r| (f.previous, *r))),
            Self::Grid(f) => items.extend(f.faces.iter().map(|r| (f.previous, *r))),
            Self::Groove(f) => items.extend(f.faces.iter().map(|r| (f.previous, *r))),
            Self::Catch(f) => items.extend(f.faces.iter().map(|r| (f.previous, *r))),
            Self::Sockets(f) => items.extend(f.faces.iter().map(|r| (f.previous, *r))),
            Self::DeleteFaces(f) => items.extend(f.faces.iter().map(|r| (f.previous, *r))),
            Self::Draft(f) => items.extend(f.faces.iter().map(|r| (f.previous, *r))),
            Self::Shell(f) => items.extend(f.faces.iter().map(|r| (f.previous, *r))),
            Self::KeepSolids(f) => {
                if let KeepSelection::ContainingFaces(faces) = &f.selection {
                    items.extend(faces.iter().map(|r| (f.previous, *r)));
                }
            }
            Self::Body(_)
            | ObjectPayload::Parameter(_)
            | ObjectPayload::Combine(_)
            | ObjectPayload::Rib(_)
            | ObjectPayload::Hole(_)
            | ObjectPayload::Revolve(_)
            | ObjectPayload::Loft(_)
            | ObjectPayload::Sweep(_)
            | ObjectPayload::Helix(_)
            | ObjectPayload::StepBody(_)
            | ObjectPayload::ImportedStep(_) => {}
        }
        items
    }
}
