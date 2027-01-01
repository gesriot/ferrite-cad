// SPDX-License-Identifier: MIT
use crate::{ImportedStep, ObjectPayload};
use ferritecad_exchange::PersistedInstance;
use ferritecad_types::{CadError, ContentHash, ObjectId, OccurrenceId, Result, Transform};
use std::collections::{BTreeMap, BTreeSet};

/// One occurrence of the immutable source, placed at the root of a Body.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepBody {
    /// The imported scene object in this document.
    pub import: ObjectId,
    /// The saved place in the assembly, independent of traversal order.
    pub occurrence: OccurrenceId,
    /// Current face number to original source digest and file number after replacement.
    pub retained: BTreeMap<u32, (ContentHash, u32)>,
}

impl StepBody {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.retained.keys().any(|k| *k == 0)
            || self.retained.values().any(|(_, n)| *n == 0)
            || self.retained.values().collect::<BTreeSet<_>>().len() != self.retained.len()
        {
            return Err(CadError::input("invalid STEP face correspondence"));
        }
        Ok(())
    }

    /// Root of a transferred face, carried through any earlier source revisions.
    pub fn root(&self, hash: ContentHash, number: u32) -> (ContentHash, u32) {
        self.retained
            .get(&number)
            .copied()
            .unwrap_or((hash, number))
    }
}

impl ImportedStep {
    /// Leaf occurrences in presentation order, including repeated definitions.
    pub fn leaves(&self) -> impl Iterator<Item = &PersistedInstance> {
        let parents: BTreeSet<_> = self
            .scene
            .instances
            .iter()
            .filter_map(|n| n.parent)
            .collect();
        self.scene
            .instances
            .iter()
            .enumerate()
            .filter_map(move |(i, n)| (!parents.contains(&(i as u32))).then_some(n))
    }

    /// Use the part name when an assembly supplies only an instance counter.
    pub fn part_name<'a>(&'a self, leaf: &'a PersistedInstance) -> &'a str {
        self.scene
            .definitions
            .iter()
            .find(|d| d.key == leaf.definition)
            .map(|d| d.name.as_str())
            .filter(|n| !n.is_empty())
            .unwrap_or(if leaf.name.is_empty() {
                &leaf.definition
            } else {
                &leaf.name
            })
    }

    /// Resolve a saved part and compose all ancestor placements, inner to outer.
    pub fn part(&self, id: OccurrenceId) -> Result<(&PersistedInstance, Transform)> {
        let nodes = &self.scene.instances;
        let (index, leaf) = nodes
            .iter()
            .enumerate()
            .find(|(_, n)| n.occurrence == id)
            .ok_or_else(|| CadError::input(format!("no STEP occurrence {id}")))?;
        if nodes.iter().any(|n| n.parent == Some(index as u32)) {
            return Err(CadError::input(format!(
                "‘{}’ is an assembly, choose a part",
                leaf.name
            )));
        }
        let mut current = leaf;
        let mut world = Transform::IDENTITY;
        loop {
            let rows = current.placement.as_chunks::<4>().0;
            world = world.then(&Transform::from_rows([rows[0], rows[1], rows[2]])?)?;
            let Some(parent) = current.parent else { break };
            current = &nodes[parent as usize];
        }
        Ok((leaf, world))
    }

    /// Colour recorded on any instance of `definition_key`, if present.
    pub fn definition_colour(&self, definition_key: &str) -> Option<[f64; 3]> {
        self.scene
            .instances
            .iter()
            .find(|i| {
                i.definition == definition_key
                    && i.colour_source != ferritecad_exchange::ColourSource::None
            })
            .map(|i| i.colour)
    }
}

pub(crate) fn check<'a>(
    rows: impl Iterator<Item = (ObjectId, &'a ObjectPayload)> + Clone,
) -> Result<()> {
    let mut seen = BTreeSet::new();
    for (_, row) in rows.clone() {
        if let ObjectPayload::StepBody(part) = row {
            let Some((_, ObjectPayload::ImportedStep(import))) =
                rows.clone().find(|(id, _)| *id == part.import)
            else {
                return Err(CadError::input("a STEP part needs its imported source"));
            };
            let (instance, _) = import.part(part.occurrence)?;
            if !seen.insert((part.import, part.occurrence)) {
                return Err(CadError::input(format!(
                    "STEP part ‘{}’ already has a Body",
                    instance.name
                )));
            }
        }
    }
    Ok(())
}

/// Which imported occurrences have an active Body in this revision.
#[derive(Default, Debug)]
pub struct StepUse<'a> {
    taken: BTreeMap<ObjectId, BTreeSet<OccurrenceId>>,
    parts: BTreeMap<ObjectId, &'a PersistedInstance>,
}

impl<'a> StepUse<'a> {
    /// Count a root even when its Body was consumed by a later boolean.
    pub fn of(
        objects: &'a [crate::ObjectRecord],
        built: impl Fn(ObjectId) -> bool,
    ) -> Result<Self> {
        let mut usage = Self::default();
        if !objects
            .iter()
            .any(|r| matches!(r.payload, ObjectPayload::StepBody(_)))
        {
            return Ok(usage);
        }
        let rows: BTreeMap<_, _> = objects.iter().map(|o| (o.id, &o.payload)).collect();
        for body in objects {
            let ObjectPayload::Body(history) = &body.payload else {
                continue;
            };
            let Some(mut id) = history.shown_feature() else {
                continue;
            };
            while let Some(previous) = rows[&id].previous_feature() {
                id = previous;
            }
            if let ObjectPayload::StepBody(p) = rows[&id]
                && built(id)
                && let ObjectPayload::ImportedStep(step) = rows[&p.import]
            {
                usage
                    .taken
                    .entry(p.import)
                    .or_default()
                    .insert(p.occurrence);
                usage.parts.insert(body.id, step.part(p.occurrence)?.0);
            }
        }
        Ok(usage)
    }

    /// Colour of the source instance, including a definition colour if inherited.
    pub fn colour(&self, body: ObjectId) -> Option<[f64; 3]> {
        self.parts
            .get(&body)
            .filter(|i| i.colour_source != ferritecad_exchange::ColourSource::None)
            .map(|i| i.colour)
    }

    /// For an affected source, keep the unclaimed leaves and their ancestor paths.
    pub fn remaining(
        &self,
        id: ObjectId,
        import: &ImportedStep,
    ) -> Option<ferritecad_exchange::PersistedScene> {
        let taken = self.taken.get(&id)?;
        let mut scene = import.scene.clone();
        let parents: BTreeSet<_> = scene.instances.iter().filter_map(|n| n.parent).collect();
        let mut keep = BTreeSet::new();
        for (index, node) in scene.instances.iter().enumerate().rev() {
            let index = index as u32;
            if !parents.contains(&index) && !taken.contains(&node.occurrence) {
                keep.insert(index);
            }
            if keep.contains(&index)
                && let Some(parent) = node.parent
            {
                keep.insert(parent);
            }
        }
        let indices: BTreeMap<_, _> = keep
            .iter()
            .enumerate()
            .map(|(new, old)| (*old, new as u32))
            .collect();
        scene.instances = scene
            .instances
            .into_iter()
            .enumerate()
            .filter_map(|(i, mut n)| {
                keep.contains(&(i as u32)).then(|| {
                    n.parent = n.parent.map(|p| indices[&p]);
                    n
                })
            })
            .collect();
        Some(scene)
    }
}

/// One validated, in-memory reading and its unambiguous root transfers.
/// The external file is never consulted during publication, Undo or rebuild.
#[derive(Clone, Debug, PartialEq)]
pub struct StepReplacement {
    /// Digest the mapping was prepared against.
    pub previous: ContentHash,
    /// Exact bytes of the replacement.
    pub bytes: Vec<u8>,
    /// Source metadata. The writer allocates the source row in the transaction.
    pub reading: ImportedStep,
    /// Updated references for each existing root of this source.
    pub roots: BTreeMap<ObjectId, StepBody>,
}
