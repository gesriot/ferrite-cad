// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::Combine;
use ferritecad_kernel::KernelIdentity;
use ferritecad_types::CanonicalHasher;

pub(super) struct Inputs {
    pub key: ContentHash,
    sources: Vec<ObjectId>,
}

impl Inputs {
    pub fn resolve(
        id: ObjectId,
        c: &Combine,
        objects: &BTreeMap<ObjectId, ObjectRecord>,
        state: &RebuildResult,
        kernel: &KernelIdentity,
        context: &OperationContext,
    ) -> Result<Self> {
        let mut h = CanonicalHasher::new("eval.combine.named");
        h.algorithm_version(1);
        kernel.feed(&mut h);
        context.tolerance().feed(&mut h);
        h.str(match boolean_kind(c.operation)? {
            ferritecad_kernel::BooleanKind::Cut => "cut",
            ferritecad_kernel::BooleanKind::Fuse => "add",
            ferritecad_kernel::BooleanKind::Common => "intersect",
        })
        .bytes(&c.previous.to_bytes())
        .hash(&state.keys[&c.previous]);
        let mut tools = c.tools.clone();
        tools.sort_unstable();
        let mut sources = vec![c.previous];
        for tool in tools {
            let ObjectPayload::Body(b) = &objects[&tool].payload else {
                return Err(CadError::input("Combine requires a native Body"));
            };
            let Some(shown) = b.shown_feature().filter(|f| state.shape(*f).is_some()) else {
                return Err(CadError::input(format!(
                    "{} has an empty tool Body",
                    label(id, c, objects)
                )));
            };
            h.bytes(&tool.to_bytes())
                .bytes(&shown.to_bytes())
                .hash(&state.keys[&shown]);
            sources.push(shown);
        }
        Ok(Self {
            key: state.topology.cache_key(id, h.finish()),
            sources,
        })
    }
    pub fn apply(
        &self,
        id: ObjectId,
        c: &Combine,
        objects: &BTreeMap<ObjectId, ObjectRecord>,
        state: &mut RebuildResult,
        kernel: &mut (impl GeometryKernel + ?Sized),
        context: &OperationContext,
    ) -> Result<()> {
        let inputs = self
            .sources
            .iter()
            .map(|f| &state.topology.features[f])
            .collect::<Vec<_>>();
        let tools = self.sources[1..]
            .iter()
            .map(|f| state.shapes[f])
            .collect::<Vec<_>>();
        let result = kernel
            .combine_bodies(
                boolean_kind(c.operation)?,
                state.shapes[&c.previous],
                &tools,
                context,
            )
            .map_err(|error| {
                if error.kind() == ferritecad_types::ErrorKind::Cancellation {
                    return error;
                }
                CadError::Context {
                    kind: error.kind(),
                    message: format!("{} failed because {error}", label(id, c, objects)).into(),
                    source: Box::new(error),
                }
            })?;
        state.owned.push(result.shape);
        let names = state
            .topology
            .name_operation(id, result.shape, &inputs, kernel)?;
        state.topology.insert_feature(id, names)?;
        state.shapes.insert(id, result.shape);
        Ok(())
    }
}

pub(super) fn label(
    id: ObjectId,
    c: &Combine,
    objects: &BTreeMap<ObjectId, ObjectRecord>,
) -> String {
    let mut ordered = objects.values().collect::<Vec<_>>();
    ordered.sort_by_key(|o| (o.parent, o.ordinal, o.id));
    let labels = ferritecad_document::ObjectLabels::from_rows(
        ordered
            .into_iter()
            .map(|o| (o.id, o.name.as_deref(), &o.payload)),
    );
    let name = |id| format!("‘{}’", labels.get(id));
    let target = objects
        .values()
        .find_map(|o| {
            let ObjectPayload::Body(b) = &o.payload else {
                return None;
            };
            let mut next = b.tip_feature;
            while let Some(f) = next {
                if f == id {
                    return Some(o.id);
                }
                next = objects[&f].payload.previous_feature();
            }
            None
        })
        .unwrap_or(c.previous);
    format!(
        "Combine {:?} on {} with {}",
        c.operation,
        name(target),
        c.tools
            .iter()
            .copied()
            .map(name)
            .collect::<Vec<_>>()
            .join(", ")
    )
}
