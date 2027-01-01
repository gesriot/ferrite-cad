// SPDX-License-Identifier: MIT
//! One cold read and rebuild, atomic publication per binary STL.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ferritecad_document::{Document, ObjectPayload};
use ferritecad_eval::rebuild_cold;
use ferritecad_export::binary_stl;
use ferritecad_kernel::{GeometryKernel, Mesh, OperationContext, ProgressSink, TessellationParams};
use ferritecad_types::{CadError, ObjectId, OccurrenceId, Point3, Result, Transform, Vec3};

use crate::Existing;

pub const STL_SOURCE_IS_DESTINATION: &str = "the native document cannot also be the STL output";

/// Names and IDs are distinct: a UI supplies Id, never a row or a displayed name.
#[derive(Debug, Clone, Copy)]
pub enum BodySelection<'a> {
    /// Accept the only Body. The caller supplies its own instructions if ambiguous.
    Only {
        advice: &'a str,
    },
    Id(ObjectId),
    /// CLI spelling: a parseable UUID has priority over an identical body name.
    NameOrId(&'a str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StlBody {
    pub id: ObjectId,
    pub name: Option<String>,
}

impl StlBody {
    pub fn label(&self) -> String {
        match &self.name {
            Some(name) => format!("{name} ({})", self.id),
            None => self.id.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct StlExportRequest<'a> {
    pub document: &'a Path,
    pub destination: &'a Path,
    pub body: BodySelection<'a>,
    pub params: TessellationParams,
    pub existing: Existing<'a>,
}

/// Facts about a completed publication, never a started worker or a GPU mesh.
#[derive(Debug)]
pub struct StlExport {
    pub complete: bool,
    pub omissions: Vec<StlBody>,
    pub rebuild: ferritecad_eval::RebuildReport,
    pub destination: PathBuf,
    /// First selected body, retained for the single-body API.
    pub body: StlBody,
    pub bodies: Vec<StlBody>,
    pub files: Vec<PathBuf>,
    pub triangles: usize,
    pub bytes: usize,
}

/// The caller's worker creates and owns the kernel session. Its factory is
/// called only after read-only open and body selection, preserving CLI refusals
/// even on a build without a native kernel. No source is reopened for geometry.
pub fn export_document_as_stl<K: GeometryKernel>(
    request: StlExportRequest<'_>,
    open_kernel: impl FnOnce() -> Result<K>,
    context: &OperationContext,
) -> Result<StlExport> {
    export_selected_stl(request, &[], false, open_kernel, context)
}

/// The first selection is in the request. Separate files go in an existing
/// directory. Resolve every name and check every output before rebuilding.
pub fn export_selected_stl<K: GeometryKernel>(
    request: StlExportRequest<'_>,
    additional: &[BodySelection<'_>],
    separate: bool,
    open_kernel: impl FnOnce() -> Result<K>,
    context: &OperationContext,
) -> Result<StlExport> {
    context.check_cancelled()?;
    if separate {
        if !request.destination.is_dir() {
            return Err(CadError::input(
                "Choose an existing folder for separate STL files.",
            ));
        }
    } else {
        crate::publish::check_export_paths(
            request.document,
            request.destination,
            request.existing,
            STL_SOURCE_IS_DESTINATION,
        )?;
    }
    let document = Document::open_read_only(request.document)?;
    let assembly = document.assembly()?;
    let available = stl_bodies(&document)?;
    let mut bodies = Vec::new();
    if assembly.is_some()
        && additional.is_empty()
        && matches!(request.body, BodySelection::Only { .. })
    {
        if available.is_empty() {
            return Err(CadError::input(format!(
                "{} contains no bodies to export",
                document.path().display()
            )));
        }
        bodies = available.clone();
    } else {
        for selection in std::iter::once(request.body).chain(additional.iter().copied()) {
            let body = choose(&document, &available, selection)?;
            if bodies.contains(&body) {
                return Err(CadError::input("Select each body only once."));
            }
            bodies.push(body);
        }
    }
    let files = if separate {
        let files = body_paths(request.destination, &available, &bodies);
        for path in &files {
            crate::publish::check_export_paths(
                request.document,
                path,
                request.existing,
                STL_SOURCE_IS_DESTINATION,
            )?;
        }
        files
    } else {
        vec![request.destination.to_owned()]
    };
    let body = bodies[0].clone();
    context.check_cancelled()?;
    let mut kernel = open_kernel()?;
    // The outer 0.95/1.0 boundaries mean scratch closed / published. A rebuild's
    // own completion cannot be mistaken for publication by a progress consumer.
    let progress = context.progress().clone();
    let building = context
        .clone()
        .with_progress(ProgressSink::new(move |fraction| {
            progress.report(fraction * 0.8);
        }));
    let built = rebuild_cold(&document, &mut kernel, &building)?;
    let rebuild = built.report();
    let eval_asm = built.assembly();
    let asm_instance_of = |id: ObjectId| -> Option<&ferritecad_eval::EvaluatedInstance> {
        let occ = OccurrenceId::from_bytes(id.to_bytes()).ok()?;
        eval_asm?.instance(occ)
    };
    let omissions: Vec<_> = bodies
        .iter()
        .filter(|body| {
            if let Some(inst) = asm_instance_of(body.id) {
                let comp = eval_asm.and_then(|a| a.component(inst.component));
                comp.is_none_or(|c| c.error.is_some() || c.shape.is_none())
            } else {
                rebuild.degraded_bodies.iter().any(|b| b.id == body.id)
                    || built.shape(body.id).is_none()
            }
        })
        .cloned()
        .collect();
    if !omissions.is_empty() {
        built.release_all(&mut kernel);
        context.check_cancelled()?;
        return Ok(StlExport {
            destination: request.destination.to_path_buf(),
            omissions,
            bodies,
            files: Vec::new(),
            body,
            complete: false,
            rebuild,
            triangles: 0,
            bytes: 0,
        });
    }
    let serialized: Result<_> = (|| {
        let mut payloads: Vec<Vec<u8>> = Vec::new();
        let mut triangles = 0usize;
        let mut comp_meshes: BTreeMap<ObjectId, Mesh> = BTreeMap::new();
        for body in &bodies {
            context.check_cancelled()?;
            let mesh = if let Some(inst) = asm_instance_of(body.id) {
                let base = match comp_meshes.entry(inst.component) {
                    std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::btree_map::Entry::Vacant(e) => {
                        let shape = eval_asm
                            .expect("evaluated assembly")
                            .component(inst.component)
                            .and_then(|c| c.shape)
                            .expect("checked above");
                        let m = kernel.tessellate(shape, &request.params, &building)?;
                        e.insert(m)
                    }
                };
                transform_mesh(base, &inst.world)?
            } else {
                kernel.tessellate(
                    built.shape(body.id).expect("checked above"),
                    &request.params,
                    &building,
                )?
            };
            let bytes = binary_stl(&mesh)?;
            triangles = triangles
                .checked_add(mesh.triangle_count())
                .ok_or_else(|| CadError::input("Too many STL triangles."))?;
            if !separate && let Some(combined) = payloads.first_mut() {
                // Binary STL has an 80-byte header and a little-endian count.
                let count = u32::try_from(triangles)
                    .map_err(|_| CadError::input("Too many triangles for one STL file."))?;
                combined[80..84].copy_from_slice(&count.to_le_bytes());
                combined.extend_from_slice(&bytes[84..]);
            } else {
                payloads.push(bytes);
            }
        }
        Ok((triangles, payloads))
    })();
    // Includes tessellation, serialization and cancellation failures. A failed
    // rebuild releases its partial results itself; after success we own them.
    built.release_all(&mut kernel);
    let (triangles, payloads) = serialized?;
    document.close()?;
    let bytes = payloads.iter().map(Vec::len).sum();
    for (i, (path, data)) in files.iter().zip(payloads).enumerate() {
        let progress = context.progress().clone();
        let total = files.len() as f64;
        let writing = if files.len() == 1 {
            context.clone()
        } else {
            context
                .clone()
                .with_progress(ProgressSink::new(move |fraction| {
                    progress.report(0.8 + 0.2 * (i as f64 + fraction) / total);
                }))
        };
        if let Err(error) = write_and_publish(
            &StlExportRequest {
                destination: path,
                ..request
            },
            &data,
            &writing,
        ) {
            if i == 0 {
                return Err(error);
            }
            return Err(CadError::io(
                format!(
                    "Published {i} STL files before stopping at {}",
                    path.display()
                ),
                error,
            ));
        }
    }
    Ok(StlExport {
        complete: true,
        omissions: Vec::new(),
        rebuild,
        destination: request.destination.to_path_buf(),
        body,
        triangles,
        bytes,
        bodies,
        files,
    })
}

fn write_and_publish(
    request: &StlExportRequest<'_>,
    bytes: &[u8],
    context: &OperationContext,
) -> Result<()> {
    crate::publish::publish_bytes(
        request.document,
        request.destination,
        request.existing,
        STL_SOURCE_IS_DESTINATION,
        bytes,
        context,
    )
}

fn transform_mesh(mesh: &Mesh, world: &Transform) -> Result<Mesh> {
    if *world == Transform::IDENTITY {
        return Ok(mesh.clone());
    }
    let mut positions = Vec::with_capacity(mesh.positions.len());
    for chunk in mesh.positions.as_chunks::<3>().0 {
        let p = world.apply_to_point(Point3 {
            x: f64::from(chunk[0]),
            y: f64::from(chunk[1]),
            z: f64::from(chunk[2]),
        })?;
        positions.push(p.x as f32);
        positions.push(p.y as f32);
        positions.push(p.z as f32);
    }
    let mut normals = Vec::with_capacity(mesh.normals.len());
    for chunk in mesh.normals.as_chunks::<3>().0 {
        let v = world.apply_to_vector(Vec3 {
            x: f64::from(chunk[0]),
            y: f64::from(chunk[1]),
            z: f64::from(chunk[2]),
        })?;
        let n = v.normalized().unwrap_or(v);
        normals.push(n.x as f32);
        normals.push(n.y as f32);
        normals.push(n.z as f32);
    }
    Ok(Mesh {
        positions,
        normals,
        indices: mesh.indices.clone(),
        faces: mesh.faces.clone(),
        edges: None,
        topological_vertices: None,
    })
}

/// Saved native Body facts in `Document::objects()` order, including bodies
/// without a tip or name. Presence promises neither geometry nor kernel support.
/// Reads the caller's pinned document; never opens a path or builds geometry.
///
/// When the document carries an assembly, returns unclaimed native bodies
/// followed by visible assembly instances.
pub fn stl_bodies(document: &Document) -> Result<Vec<StlBody>> {
    let objects = document.objects()?;
    let consumed = ferritecad_document::consumed_bodies(&objects);
    let assembly = document.assembly()?;
    let claimed = assembly
        .as_ref()
        .map(ferritecad_document::Assembly::claimed_bodies)
        .unwrap_or_default();
    let mut out: Vec<StlBody> = objects
        .into_iter()
        .filter(|object| {
            !consumed.contains(&object.id)
                && !claimed.contains(&object.id)
                && matches!(object.payload, ObjectPayload::Body(_))
        })
        .map(|object| StlBody {
            id: object.id,
            name: object.name,
        })
        .collect();
    if let Some(asm) = assembly {
        for inst in &asm.instances {
            if inst.visible {
                out.push(StlBody {
                    id: ObjectId::from_bytes(inst.id.to_bytes())?,
                    name: Some(inst.name.clone()),
                });
            }
        }
    }
    Ok(out)
}

fn body_paths(folder: &Path, available: &[StlBody], selected: &[StlBody]) -> Vec<PathBuf> {
    let mut used = std::collections::HashSet::new();
    selected
        .iter()
        .map(|body| {
            let index = available
                .iter()
                .position(|b| b.id == body.id)
                .expect("selected body")
                + 1;
            let raw: String = body
                .name
                .as_deref()
                .unwrap_or("")
                .chars()
                .take(55)
                .map(|c| {
                    if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                        '_'
                    } else {
                        c
                    }
                })
                .collect();
            let stem = raw.trim_matches([' ', '.']);
            let reserved = stem.split('.').next().unwrap_or("").to_ascii_uppercase();
            let stem = if stem.is_empty() {
                format!("Body {index}")
            } else if matches!(reserved.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                || ((reserved.starts_with("COM") || reserved.starts_with("LPT"))
                    && reserved.len() == 4)
            {
                format!("_{stem}")
            } else {
                stem.to_owned()
            };
            let mut unique = stem.clone();
            let mut n = 1;
            while !used.insert(unique.to_lowercase()) {
                n += 1;
                unique = format!("{stem} ({n})");
            }
            folder.join(format!("{unique}.stl"))
        })
        .collect()
}

/// Which solid to export, and what to call it in messages.
///
/// With one body in the document the choice is obvious and is made. With
/// several it is not made: picking the first would be picking whichever
/// happened to sort first, and the user would have no way of knowing that a
/// different part was meant.
fn choose(
    document: &Document,
    bodies: &[StlBody],
    selection: BodySelection<'_>,
) -> Result<StlBody> {
    if bodies.is_empty() {
        return Err(CadError::input(format!(
            "{} contains no bodies to export",
            document.path().display()
        )));
    }

    let wanted = match selection {
        BodySelection::Only { advice } => {
            if bodies.len() == 1 {
                return Ok(bodies[0].clone());
            }
            return Err(CadError::input(format!(
                "{} contains {} bodies; {advice}:\n{}",
                document.path().display(),
                bodies.len(),
                list(bodies)
            )));
        }
        BodySelection::Id(id) => {
            return bodies
                .iter()
                .find(|object| object.id == id)
                .cloned()
                .ok_or_else(|| {
                    CadError::input(format!(
                        "no body with identifier {id} in {}; this document holds:\n{}",
                        document.path().display(),
                        list(bodies)
                    ))
                });
        }
        BodySelection::NameOrId(wanted) => wanted,
    };

    // A canonical UUID is an identifier first, even if another body's name
    // happens to contain the same text. Otherwise the very identifier offered
    // as the escape hatch for duplicate names could itself become ambiguous.
    if let Ok(id) = wanted.parse::<ObjectId>() {
        return bodies
            .iter()
            .find(|object| object.id == id)
            .cloned()
            .ok_or_else(|| {
                CadError::input(format!(
                    "no body with identifier {wanted} in {}; this document holds:\n{}",
                    document.path().display(),
                    list(bodies)
                ))
            });
    }

    let matched: Vec<&StlBody> = bodies
        .iter()
        .filter(|object| object.name.as_deref() == Some(wanted))
        .collect();

    match matched.as_slice() {
        [one] => Ok((*one).clone()),
        [] => Err(CadError::input(format!(
            "no body called {wanted} in {}; this document holds:\n{}",
            document.path().display(),
            list(bodies)
        ))),
        several => Err(CadError::input(format!(
            "{} bodies are called {wanted}; name one by its identifier instead:\n{}",
            several.len(),
            list(bodies)
        ))),
    }
}

fn list(bodies: &[StlBody]) -> String {
    bodies
        .iter()
        .map(|object| match &object.name {
            Some(name) => format!("  {name}  {}", object.id),
            None => format!("  (unnamed)  {}", object.id),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests;
