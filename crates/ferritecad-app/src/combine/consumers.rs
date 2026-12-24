// SPDX-License-Identifier: MIT
//! Keep the links behind the document's consumed-body set for tree navigation
//! and for exposing inputs in a private evaluation.
use ferritecad_document::{EditChange, ExtrudeEditSource, ObjectPayload as P};
use ferritecad_types::ObjectId;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Consumers(BTreeMap<ObjectId, Vec<(ObjectId, ObjectId)>>);

impl Consumers {
    pub(crate) fn read(source: &mut ExtrudeEditSource) -> Self {
        let mut uses = Self::default();
        if !source
            .objects
            .iter()
            .any(|o| matches!(&o.payload,P::Combine(c) if !c.keep_tools && !o.suppressed))
        {
            return uses;
        }
        let objects: BTreeMap<_, _> = source.objects.iter().map(|o| (o.id, o)).collect();
        let mut seen = BTreeSet::new();
        for owner in &source.objects {
            let P::Body(body) = &owner.payload else {
                continue;
            };
            let mut next = body.shown_feature();
            while let Some(id) = next {
                if !seen.insert(id) {
                    break;
                }
                let Some(o) = objects.get(&id) else { break };
                if !o.suppressed
                    && let P::Combine(c) = &o.payload
                    && !c.keep_tools
                {
                    for tool in &c.tools {
                        uses.0.entry(*tool).or_default().push((owner.id, id));
                    }
                }
                next = o.payload.previous_feature();
            }
        }
        let labels = &source.model_tree.labels;
        for row in &mut source.model_tree.rows {
            if let Some(links) = uses.0.get(&row.id.0) {
                let names = links
                    .iter()
                    .map(|&(_, id)| labels.get(id))
                    .collect::<Vec<_>>()
                    .join(", ");
                row.name.push_str(&format!(" · in {names}"));
                row.note = format!("Consumed by {names}. Select the body to go to Combine.");
            }
        }
        uses
    }

    pub(crate) fn links(&self, tool: ObjectId) -> &[(ObjectId, ObjectId)] {
        self.0.get(&tool).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn expose(
        &self,
        body: ObjectId,
        feature: ObjectId,
        source: &crate::sketch_facts::Source,
    ) -> (Vec<EditChange>, BTreeSet<ObjectId>) {
        let mut inputs = BTreeSet::from([body]);
        if let Some(P::Combine(c)) = source
            .objects
            .iter()
            .find(|o| o.id == feature)
            .map(|o| &o.payload)
        {
            inputs.extend(&c.tools);
        }
        let mut keep = BTreeSet::new();
        let mut hide = BTreeSet::new();
        for &input in &inputs {
            for &(owner, id) in self.links(input) {
                if id != feature {
                    keep.insert(id);
                    if !inputs.contains(&owner) {
                        hide.insert(owner);
                    }
                }
            }
        }
        (
            keep.into_iter()
                .map(|object| EditChange::SetKeepTools {
                    object,
                    keep_tools: true,
                })
                .collect(),
            hide,
        )
    }
}
