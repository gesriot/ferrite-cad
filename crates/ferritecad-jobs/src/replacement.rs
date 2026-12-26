// SPDX-License-Identifier: MIT
//! Match old roots once, in local part coordinates, before writing a candidate.

use ferritecad_document::{
    Document, EditChange, ImportedStep, ImporterIdentity, ObjectPayload, StepReplacement,
};
use ferritecad_kernel::{GeometryKernel, Measurement, OperationContext, ShapeHandle, SubShapeKind};
use ferritecad_types::{CadError, ContentHash, ObjectId, Result, Tolerance, Vec3};
use std::{collections::BTreeMap, path::Path};

/// Read a supplier revision now. The resulting transaction is self-contained.
pub fn replace_step(
    document: &Document,
    object: ObjectId,
    file: &Path,
    kernel: &mut impl GeometryKernel,
    context: &OperationContext,
) -> Result<EditChange> {
    context.check_cancelled()?;
    let old = document
        .step_import(object)?
        .ok_or_else(|| CadError::input("missing STEP import"))?;
    let bytes =
        std::fs::read(file).map_err(|e| CadError::io(format!("reading {}", file.display()), e))?;
    let (wire, session) = kernel.transfer_step(&bytes)?;
    let ferritecad_exchange::Import::Imported { scene, diagnostics } =
        ferritecad_exchange::decode(&wire, session)?
    else {
        return Err(CadError::input("the STEP reader refused the replacement"));
    };
    let mut owned: Vec<_> = scene.shapes().collect();
    let result = (|| {
        let reading = ImportedStep {
            source: old.imported.source,
            source_hash: ContentHash::of_bytes(&bytes),
            source_byte_len: bytes.len() as u64,
            source_name: file.file_name().map(|s| s.to_string_lossy().into_owned()),
            scene: scene.persist()?,
            imported_by: ImporterIdentity::of(kernel.identity()),
            diagnostics_at_import: diagnostics,
        };
        let mut roots = BTreeMap::new();
        let originals = old.imported.scene.read_parts(kernel, &old.source)?;
        owned.extend(originals.values().copied());
        for row in document.objects()? {
            let ObjectPayload::StepBody(mut part) = row.payload else {
                continue;
            };
            if part.import != object {
                continue;
            }
            let (before, world) = old.imported.part(part.occurrence)?;
            let single = old.imported.leaves().count() == 1 && reading.leaves().count() == 1;
            let matches: Vec<_> = reading
                .leaves()
                .filter(|leaf| {
                    single
                        || (reading.part_name(leaf) == old.imported.part_name(before)
                            && reading.part(leaf.occurrence).is_ok_and(|(_, p)| p == world))
                })
                .collect();
            let [after] = matches.as_slice() else {
                return Err(CadError::input(format!(
                    "no unique replacement for STEP part ‘{}’",
                    old.imported.part_name(before)
                )));
            };
            part.occurrence = after.occurrence;
            if old.imported.source_hash != reading.source_hash {
                let local = scene
                    .definitions
                    .iter()
                    .find(|d| d.key == after.definition)
                    .ok_or_else(|| CadError::input("replacement has no part definition"))?
                    .shape;
                let left = faces(kernel, originals[&before.definition], context)?;
                let right = faces(kernel, local, context)?;
                let mut retained = BTreeMap::new();
                // Only reciprocal singletons survive. No nearest face or ordinal tie-break.
                for face in &left {
                    let mut candidates = right
                        .iter()
                        .filter(|b| face.matches(b, context.tolerance()));
                    if let Some(other) = candidates.next()
                        && candidates.next().is_none()
                        && left
                            .iter()
                            .filter(|a| a.matches(other, context.tolerance()))
                            .count()
                            == 1
                    {
                        retained.insert(
                            other.number,
                            part.root(old.imported.source_hash, face.number),
                        );
                    }
                }
                part.retained = retained;
            }
            roots.insert(row.id, part);
        }
        Ok(EditChange::ReplaceStep {
            object,
            replacement: Box::new(StepReplacement {
                previous: old.imported.source_hash,
                bytes,
                reading,
                roots,
            }),
        })
    })();
    for shape in owned {
        kernel.release(shape);
    }
    result
}

struct Face {
    number: u32,
    normal: Option<Vec3>,
    surface: String,
    area: f64,
    radius: Option<f64>,
    vertices: Vec<[f64; 3]>,
}

impl Face {
    fn matches(&self, other: &Self, tol: Tolerance) -> bool {
        if self.surface != other.surface || self.vertices.is_empty() {
            return false;
        }
        let eps = tol.linear();
        let common = |normal: Option<Vec3>| {
            self.vertices
                .iter()
                .filter(|a| {
                    other.vertices.iter().any(|b| {
                        let d = Vec3 {
                            x: a[0] - b[0],
                            y: a[1] - b[1],
                            z: a[2] - b[2],
                        };
                        match normal {
                            None => d.length() <= eps,
                            Some(n) => d.cross(n).is_ok_and(|c| c.length() <= eps),
                        }
                    })
                })
                .count()
        };
        if let (Some(a), Some(b)) = (self.normal, other.normal) {
            // A new hole may change area. A thickness edit can translate a
            // support along its normal, retaining its projected outline.
            return a.dot(b) > 0.
                && a.cross(b).is_ok_and(|c| c.length() <= tol.angular())
                && (common(None) >= 2
                    || (common(Some(a)) >= 3
                        && common(Some(a)) == self.vertices.len().min(other.vertices.len())));
        }
        self.radius == other.radius
            && (self.area - other.area).abs() <= eps * eps.max(self.area.sqrt())
            && self.vertices.len() == other.vertices.len()
            && common(None) == self.vertices.len()
    }
}

fn faces(
    kernel: &mut impl GeometryKernel,
    shape: ShapeHandle,
    context: &OperationContext,
) -> Result<Vec<Face>> {
    let labels = kernel.step_faces(shape)?;
    let topology = kernel.shape_topology(shape)?;
    let mut vertices = BTreeMap::<_, Vec<_>>::new();
    for vertex in topology.entities(SubShapeKind::Vertex) {
        let Measurement::Vertex { point } = kernel.measure(shape, Some(vertex))? else {
            return Err(CadError::kernel("missing STEP vertex measurement"));
        };
        for face in &topology.adjacent_faces[&vertex] {
            vertices.entry(*face).or_default().push(point);
        }
    }
    topology
        .entities(SubShapeKind::Face)
        .map(|face| {
            context.check_cancelled()?;
            let Measurement::Face {
                surface,
                area,
                radius,
            } = kernel.measure(shape, Some(face))?
            else {
                return Err(CadError::kernel("missing STEP face measurement"));
            };
            let normal = if surface == "plane" {
                Some(kernel.support_plane(&[face], context)?.normal())
            } else {
                None
            };
            Ok(Face {
                number: labels[face.index() as usize],
                normal,
                surface,
                area,
                radius,
                vertices: vertices.remove(&face).unwrap_or_default(),
            })
        })
        .collect()
}
