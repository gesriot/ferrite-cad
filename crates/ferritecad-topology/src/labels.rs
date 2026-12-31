// SPDX-License-Identifier: MIT
//! Short words for the same graph as the lossless diagnostic description.
//! Keep the two projections separate: neither one is input to the other.
use crate::{ModelNaming, derivation::Derivation as Node, generative::Name};
use ferritecad_document::{
    EntityKind, ObjectLabels, ObjectPayload, ObjectRecord, ReferenceLabels, SketchLabels,
};
use ferritecad_kernel::{NamingOperation, SubShapeKind};
use ferritecad_types::StableEntityId;
use std::collections::{BTreeMap, BTreeSet};

struct Words<'a> {
    graph: &'a ModelNaming,
    objects: &'a ObjectLabels,
    curves: BTreeMap<StableEntityId, String>,
}

fn kind(k: SubShapeKind) -> Option<EntityKind> {
    Some(match k {
        SubShapeKind::Face => EntityKind::Face,
        SubShapeKind::Edge => EntityKind::Edge,
        SubShapeKind::Vertex => EntityKind::Vertex,
        _ => return None,
    })
}

impl ModelNaming {
    /// Build once per document version, on the rebuild side of the window boundary.
    pub fn labels(&self, objects: &[ObjectRecord]) -> ObjectLabels {
        let mut labels = ObjectLabels::new(objects);
        let mut curves = BTreeMap::new();
        let sections: BTreeSet<_> = objects
            .iter()
            .filter_map(|o| match &o.payload {
                ObjectPayload::Loft(l) => Some(&l.profiles),
                _ => None,
            })
            .flatten()
            .copied()
            .collect();
        for o in objects {
            if let ObjectPayload::Sketch(s) = &o.payload {
                let names = SketchLabels::from_parts(&s.curves, &[], Default::default());
                for c in &s.curves {
                    curves.insert(
                        c.id,
                        if sections.contains(&o.id) {
                            format!("{} · {}", labels.get(o.id), names.curve(c.id))
                        } else {
                            names.curve(c.id).to_owned()
                        },
                    );
                }
            }
        }
        let words = Words {
            graph: self,
            objects: &labels,
            curves,
        };
        let mut outputs = BTreeMap::new();
        for result in self.features.values() {
            for &name in result.bindings.keys() {
                if let Some(owner) = self.producer(&name.digest)
                    && let Some(entity) = kind(name.kind)
                {
                    outputs
                        .entry((owner, entity, name.digest))
                        .or_insert_with(|| words.describe(name, 4));
                }
            }
        }
        let mut refs = ReferenceLabels::default();
        for o in objects {
            for (result, r) in o.payload.model_inputs() {
                let m = r.meaning;
                if self.resolve(m.kind, o.id, result, &[r]).is_err() {
                    refs.missing.insert(r.id);
                }
                // A cut can delete its own cap. It has no binding in any
                // result, but the operation may still have its derivation.
                outputs
                    .entry((m.producer, m.kind, m.digest))
                    .or_insert_with(|| {
                        if self.producer(&m.digest) == Some(m.producer)
                            && let Some(node) = self.derivations().get(&m.digest)
                            && kind(node.kind()) == Some(m.kind)
                        {
                            return words.describe(
                                Name {
                                    kind: node.kind(),
                                    digest: m.digest,
                                },
                                4,
                            );
                        }
                        format!("{:?} of {}", m.kind, labels.get(m.producer))
                    });
            }
        }
        // Qualify repeated boundaries by the operation that minted them.
        // Where even that is identical, rank distinct durable names, never
        // handles or tessellation indices. Reused names keep the same label.
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for (key, text) in outputs {
            groups.entry(text).or_default().push(key);
        }
        for (text, keys) in groups {
            let mut qualified = BTreeMap::<_, Vec<_>>::new();
            for &key in &keys {
                let value = if keys.len() > 1 {
                    format!("{text} · {}", labels.get(key.0))
                } else {
                    text.clone()
                };
                qualified.entry(value).or_default().push(key);
            }
            for (label, group) in qualified {
                for (index, &key) in group.iter().enumerate() {
                    let value = if group.len() == 1 {
                        label.clone()
                    } else {
                        format!("{label} · part {}", index + 1)
                    };
                    refs.names.insert(key, value);
                }
            }
        }
        labels.bind(refs);
        labels
    }
}

impl Words<'_> {
    fn node(&self, name: Name) -> &Node {
        &self.graph.derivations()[&name.digest]
    }

    fn curve(&self, id: &StableEntityId) -> &str {
        self.curves.get(id).map_or("missing curve", String::as_str)
    }

    // Bound expansion even for a long chain of operations on earlier results.
    fn describe(&self, name: Name, depth: usize) -> String {
        let object = |id| self.objects.get(id);
        let Some(noun) = kind(name.kind) else {
            return "Geometry".into();
        };
        let child = |n| self.describe(n, depth.saturating_sub(1));
        let join = |names: &BTreeSet<Name>| {
            let mut parts: Vec<_> = names.iter().take(4).copied().map(child).collect();
            parts.sort();
            if names.len() > 4 {
                parts.push(format!("{} more", names.len() - 4));
            }
            parts.join(" and ")
        };
        match self.node(name) {
            Node::Step(id, _, n) => format!("STEP face {n} of {}", object(*id)),
            Node::Curve(id, c, _) => format!("Side of {} from {}", object(*id), self.curve(c)),
            Node::Cap(id, end, _) => {
                format!("{} of {}", if *end { "Top" } else { "Bottom" }, object(*id))
            }
            Node::Thread(id, part) => format!("{part:?} of {}", object(*id)),
            Node::Detail(id, part) => format!("Section {part} of {}", object(*id)),
            Node::Boss(id, point, part) => {
                format!("{part:?} of {} at {}", object(*id), self.curve(point))
            }
            Node::Hole(id, point, part) => {
                format!("{part:?} of {} at {}", object(*id), self.curve(point))
            }
            Node::Instance(id, index, parent) if depth > 0 => {
                format!("{} · instance {index} · {}", object(*id), child(*parent))
            }
            Node::Instance(id, index, _) => {
                format!("{noun:?} of {} · instance {index}", object(*id))
            }
            Node::Expression {
                tag,
                feature,
                inputs,
                extra,
                ..
            } => {
                let owner = feature.map_or("input", object);
                if depth == 0 || inputs.is_empty() {
                    return format!("{noun:?} of {owner}");
                }
                let first = *inputs.first().expect("non-empty inputs");
                match *tag {
                    "boundary" => {
                        if let Some(faces) = inputs.iter().find_map(|n| match self.node(*n) {
                            Node::Expression {
                                tag: "incident-faces",
                                inputs,
                                ..
                            } => Some(inputs),
                            _ => None,
                        }) {
                            if noun == EntityKind::Edge && faces.len() == 2 {
                                let roots = faces
                                    .iter()
                                    .map(|n| match self.node(*n) {
                                        Node::Expression {
                                            tag: "generated",
                                            inputs,
                                            ..
                                        } if inputs.len() == 1 => {
                                            self.node(*inputs.first().expect("one input"))
                                        }
                                        root => root,
                                    })
                                    .collect::<Vec<_>>();
                                match roots.as_slice() {
                                    [Node::Cap(id, end, _), Node::Curve(other, c, _)]
                                    | [Node::Curve(other, c, _), Node::Cap(id, end, _)]
                                        if id == other =>
                                    {
                                        return format!(
                                            "{} edge of {} · {}",
                                            if *end { "Top" } else { "Bottom" },
                                            object(*id),
                                            self.curve(c)
                                        );
                                    }
                                    [Node::Curve(id, a, _), Node::Curve(other, b, _)]
                                        if id == other =>
                                    {
                                        let mut pair = [self.curve(a), self.curve(b)];
                                        pair.sort();
                                        return format!(
                                            "Edge of {} · {} and {}",
                                            object(*id),
                                            pair[0],
                                            pair[1]
                                        );
                                    }
                                    _ => {}
                                }
                            }
                            let at = if faces.len() == 1 { "on" } else { "between" };
                            return format!("{noun:?} {at} {}", join(faces));
                        }
                        format!("{noun:?} of {owner}")
                    }
                    "generated"
                        if matches!(
                            self.node(first),
                            Node::Cap(..)
                                | Node::Curve(..)
                                | Node::Hole(..)
                                | Node::Thread(..)
                                | Node::Detail(..)
                                | Node::Boss(..)
                        ) =>
                    {
                        child(first)
                    }
                    "generated"
                        if NamingOperation::from_tag(*extra) == Some(NamingOperation::Split) =>
                    {
                        format!("Cut face of {owner}")
                    }
                    "curve-end" => format!(
                        "{} {}",
                        child(first),
                        if *extra == 0 { "start" } else { "end" }
                    ),
                    "merge" => format!("{noun:?} of {owner} from {}", join(inputs)),
                    "split-boundary-history" => {
                        format!("Split {noun:?} of {owner} at {}", join(inputs))
                    }
                    "modified" => format!("{} modified by {owner}", child(first)),
                    _ => format!("{noun:?} of {owner} from {}", join(inputs)),
                }
            }
        }
    }
}
