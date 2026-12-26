// SPDX-License-Identifier: MIT
//! Read the same placed definition as the picture, without keeping import
//! handles in a snapshot or turning a transient partition into a durable name.
use super::*;
use ferritecad_kernel::{Between, LocatedElement, SubShapeHandle, SubShapeKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementRef {
    Native(ferritecad_eval::MeasureTarget),
    /// Index within one kind of partition of this immutable source, zero based.
    Step {
        occurrence: OccurrenceId,
        part: Option<(SubShapeKind, usize)>,
    },
}

fn binding(mesh: &Mesh, kind: SubShapeKind, index: usize) -> Option<SubShapeHandle> {
    match kind {
        SubShapeKind::Face => Some(mesh.faces.get(index)?.face),
        SubShapeKind::Edge => Some(mesh.edges.as_ref()?.ranges.get(index)?.edge),
        SubShapeKind::Vertex => Some(
            mesh.topological_vertices
                .as_ref()?
                .ranges
                .get(index)?
                .vertex,
        ),
        _ => None,
    }
}

/// Use the accepted rebuild for native elements. Reopen a requested STEP source
/// just once, even for two occurrences. Mesh partitions only identify handles:
/// the distance calculation receives no triangles or vertex coordinates.
pub fn measure_between<K: GeometryKernel>(
    document: &Document,
    built: &RebuildResult,
    kernel: &mut K,
    mut read_step: impl FnMut(&mut K, &[u8]) -> Result<Import>,
    targets: [ElementRef; 2],
    params: &TessellationParams,
    context: &OperationContext,
) -> Result<Between> {
    inspect_elements(
        Some(document),
        built,
        kernel,
        &mut read_step,
        targets,
        params,
        context,
        |k, p| k.measure_between(p, context),
    )
}

/// Resolve references for the duration of a synchronous read on the owner.
#[allow(
    clippy::too_many_arguments,
    reason = "same inputs as measure_between and a scoped reader"
)]
pub fn inspect_elements<K: GeometryKernel, T, const N: usize>(
    document: Option<&Document>,
    built: &RebuildResult,
    kernel: &mut K,
    mut read_step: impl FnMut(&mut K, &[u8]) -> Result<Import>,
    targets: [ElementRef; N],
    params: &TessellationParams,
    context: &OperationContext,
    read: impl FnOnce(&mut K, [LocatedElement; N]) -> Result<T>,
) -> Result<T> {
    context.check_cancelled()?;
    let mut imported = Vec::new();
    let result = (|| {
        let mut elements = [None; N];
        for (slot, target) in targets.iter().enumerate() {
            if let ElementRef::Native(target) = target {
                elements[slot] = Some(built.locate(*target)?);
            }
        }
        if elements.iter().any(Option::is_none) {
            let document =
                document.ok_or_else(|| CadError::input("missing STEP source document"))?;
            for object in document.objects()? {
                let ObjectPayload::ImportedStep(step) = object.payload else {
                    continue;
                };
                let indices = targets.map(|target| match target {
                    ElementRef::Step { occurrence, .. } => step
                        .scene
                        .instances
                        .iter()
                        .position(|i| i.occurrence == occurrence),
                    _ => None,
                });
                if indices == [None; N] {
                    continue;
                }
                context.check_cancelled()?;
                let placements = world_placements(&step.scene)?;
                let mut reader = Reader {
                    kernel: &mut *kernel,
                    read: &mut read_step,
                };
                let reading = document.reopen_step_import(object.id, &mut reader)?;
                imported.extend(reading.scene.shapes());
                let mut meshes = BTreeMap::new();
                for (slot, index) in indices.into_iter().enumerate() {
                    let Some(index) = index else { continue };
                    let ElementRef::Step { part, .. } = targets[slot] else {
                        unreachable!()
                    };
                    let key = &step.scene.instances[index].definition;
                    let shape = reading
                        .scene
                        .definitions
                        .iter()
                        .find(|d| &d.key == key)
                        .ok_or_else(|| CadError::input("missing STEP definition"))?
                        .shape;
                    let part = if let Some((kind, n)) = part {
                        let mesh = match meshes.entry(shape) {
                            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                            std::collections::btree_map::Entry::Vacant(e) => {
                                e.insert(kernel.tessellate(shape, params, context)?)
                            }
                        };
                        Some(binding(mesh, kind, n).ok_or_else(|| {
                            CadError::input("no such element in this STEP definition")
                        })?)
                    } else {
                        None
                    };
                    elements[slot] = Some(LocatedElement {
                        shape,
                        part,
                        world: placements[index],
                    });
                }
            }
        }
        if elements.iter().any(Option::is_none) {
            return Err(CadError::input("the STEP occurrence is missing"));
        };
        context.check_cancelled()?;
        read(kernel, elements.map(|e| e.expect("all slots resolved")))
    })();
    for shape in imported.into_iter().rev() {
        kernel.release(shape);
    }
    result
}
