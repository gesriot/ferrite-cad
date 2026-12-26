// SPDX-License-Identifier: MIT
use crate::{ObjectPayload as P, ObjectRecord, SolidOperation};
use ferritecad_types::{CadError, ObjectId, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The target is the owning history. Tools follow the other Bodies' shown results.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Combine {
    pub previous: ObjectId,
    pub tools: Vec<ObjectId>,
    pub operation: SolidOperation,
    pub keep_tools: bool,
}

impl Combine {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.operation == SolidOperation::NewBody {
            return Err(CadError::input("Combine requires Add, Cut or Intersect"));
        }
        if self.tools.is_empty()
            || self.tools.iter().collect::<BTreeSet<_>>().len() != self.tools.len()
        {
            return Err(CadError::input(
                "Combine needs one or more distinct tool Bodies",
            ));
        }
        Ok(())
    }
}

/// An active consuming use hides the tool even if a different use keeps it.
/// Walk the displayed prefixes, including those of nested tools.
pub fn consumed_bodies(objects: &[ObjectRecord]) -> BTreeSet<ObjectId> {
    let mut hidden = BTreeSet::new();
    if !objects
        .iter()
        .any(|o| matches!(&o.payload, P::Combine(c) if !c.keep_tools && !o.suppressed))
    {
        return hidden;
    }
    let rows: BTreeMap<_, _> = objects.iter().map(|o| (o.id, o)).collect();
    let mut seen = BTreeSet::new();
    for row in objects {
        let P::Body(body) = &row.payload else {
            continue;
        };
        let mut next = body.shown_feature();
        while let Some(id) = next {
            if !seen.insert(id) {
                break;
            }
            let Some(o) = rows.get(&id) else { break };
            if !o.suppressed
                && let P::Combine(c) = &o.payload
                && !c.keep_tools
            {
                hidden.extend(&c.tools);
            }
            next = o.payload.previous_feature();
        }
    }
    hidden
}

// Validate the candidate before publishing any rows. Include face supports
// and complete (possibly rolled back) histories in the cycle check.
pub(crate) fn check<'a>(
    rows: impl Iterator<Item = (ObjectId, Option<&'a str>, &'a P)> + Clone,
) -> Result<()> {
    if !rows
        .clone()
        .any(|(_, _, p)| matches!(p, P::Combine(_) | P::CopyBody(_)))
    {
        return Ok(());
    }
    let labels = crate::ObjectLabels::from_rows(rows.clone());
    let rows: BTreeMap<_, _> = rows.map(|(id, _, p)| (id, p)).collect();
    let label = |id| format!("‘{}’", labels.get(id));
    let mut owner = BTreeMap::new();
    for (&id, p) in &rows {
        if let P::Body(b) = p {
            let mut next = b.tip_feature;
            while let Some(f) = next {
                if owner.insert(f, id).is_some() {
                    break;
                }
                next = rows.get(&f).and_then(|p| p.previous_feature());
            }
        }
    }
    for (&id, p) in &rows {
        let P::Combine(c) = p else { continue };
        let target = owner.get(&id).copied().unwrap_or(c.previous);
        let name = label(target);
        if c.tools.is_empty() {
            return Err(CadError::input(format!(
                "Combine on {name} needs at least one tool Body"
            )));
        }
        let mut seen = BTreeSet::new();
        for &tool in &c.tools {
            let t = label(tool);
            let reason = match rows.get(&tool) {
                _ if tool == target => "cannot use itself as a tool",
                _ if !seen.insert(tool) => "lists the same tool twice",
                Some(P::Body(b)) if b.shown_feature().is_none() => "cannot use an empty Body",
                Some(P::Body(_)) => continue,
                Some(P::ImportedStep(_)) => {
                    "cannot use an imported STEP object directly, select a native Body"
                }
                _ => "requires a Body as its tool",
            };
            return Err(CadError::input(format!(
                "Combine on {name} with {t} {reason}"
            )));
        }
    }
    let nodes = rows.keys().copied().collect::<Vec<_>>();
    let deps = rows
        .iter()
        .flat_map(|(&id, p)| p.dependencies(id))
        .collect::<Vec<_>>();
    crate::graph::order_with_cycle(&nodes, &deps, |remaining| {
        let mut next = *remaining.keys().next().expect("unresolved dependency");
        let mut path = vec![];
        let mut seen = BTreeMap::new();
        loop {
            if let Some(start) = seen.insert(next, path.len()) {
                let mut bodies = BTreeSet::new();
                let labels = path[start..]
                    .iter()
                    .copied()
                    .filter_map(|id| {
                        if matches!(rows[&id], P::Body(_)) {
                            Some(id)
                        } else {
                            owner.get(&id).copied()
                        }
                    })
                    .filter(|&body| bodies.insert(body))
                    .map(label)
                    .collect::<Vec<_>>();
                if labels.is_empty() {
                    return "The feature graph contains a cycle".into();
                }
                let kind = if path[start..]
                    .iter()
                    .any(|id| matches!(rows[id], P::CopyBody(_)))
                {
                    "Copy"
                } else {
                    "Combine"
                };
                return format!(
                    "{kind} would create a dependency cycle through {}",
                    labels.join(" → ")
                );
            }
            path.push(next);
            next = *remaining[&next].iter().next().expect("pending dependency");
        }
    })?;
    Ok(())
}
