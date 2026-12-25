// SPDX-License-Identifier: MIT
//! Resolve picks against the part of each Body independent of the edited object.
use crate::sketch_facts::Source;
use ferritecad_scene::EntityMeaning;
use ferritecad_types::ObjectId;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Default)]
pub(crate) struct History {
    blocked: HashSet<ObjectId>,
    previous: HashMap<ObjectId, ObjectId>,
}

impl History {
    pub(crate) fn before(source: &Source, edited: ObjectId) -> Self {
        let mut history = Self::default();
        let mut consumers = HashMap::<_, Vec<_>>::new();
        for obj in &source.objects {
            if let Some(previous) = obj.payload.previous_feature() {
                history.previous.insert(obj.id, previous);
            }
            for edge in obj.payload.dependencies(obj.id) {
                consumers.entry(edge.dependency).or_default().push(obj.id);
            }
        }
        let mut stack = vec![edited];
        while let Some(id) = stack.pop() {
            if history.blocked.insert(id)
                && let Some(next) = consumers.remove(&id)
            {
                stack.extend(next);
            }
        }
        history
    }

    pub(crate) fn blocked(&self, id: ObjectId) -> bool {
        self.blocked.contains(&id)
    }

    /// The picture shows each Body after its last feature. When that one is
    /// built from this object, read the entity from the last result that is
    /// not. A tool Body joined later is outside that history, so its entity
    /// comes from the feature that made it.
    pub(crate) fn result(&self, name: &EntityMeaning) -> Option<ObjectId> {
        if self.blocked.contains(&name.producer) {
            return None;
        }
        let history = |from| std::iter::successors(Some(from), |id| self.previous.get(id).copied());
        history(name.feature)
            .find(|id| !self.blocked.contains(id))
            .filter(|&id| history(id).any(|id| id == name.producer))
            .or(Some(name.producer))
    }
}
