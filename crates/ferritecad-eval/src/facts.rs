// SPDX-License-Identifier: MIT
use std::collections::BTreeSet;

use ferritecad_document::Document;
use ferritecad_types::{ContentHash, ObjectId, Result};

use crate::RebuildResult;

/// Kernel-free facts of one immutable model, including unbuilt features.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebuildFacts {
    pub model: ContentHash,
    pub unbuilt: BTreeSet<ObjectId>,
    pub cut_exterior: std::collections::BTreeMap<ObjectId, bool>,
    pub closed_cuts: BTreeSet<ObjectId>,
}

impl RebuildFacts {
    /// Opening a file establishes a baseline. Only an edit can introduce a warning.
    pub fn compare_cuts(&mut self, baseline: &Self) {
        self.closed_cuts = self
            .cut_exterior
            .iter()
            .filter_map(|(&id, &open)| {
                (!open
                    && (baseline.cut_exterior.get(&id) == Some(&true)
                        || baseline.closed_cuts.contains(&id)))
                .then_some(id)
            })
            .collect();
    }

    pub fn of(document: &Document, built: &RebuildResult) -> Result<Self> {
        Ok(Self {
            model: document.model_without_checkpoints()?,
            unbuilt: built.report().unbuilt(),
            cut_exterior: built.cut_exterior.clone(),
            closed_cuts: BTreeSet::new(),
        })
    }
}
