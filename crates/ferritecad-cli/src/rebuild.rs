// SPDX-License-Identifier: MIT
//! Rebuilding a document and saying what came of it.
//!
//! The command that answers "does this file still build, and into what?"
//! without producing anything. It is the thing to reach for when an export
//! fails or a reference stops resolving, so its report has to be worth reading
//! and worth comparing: two runs over an unchanged document print the same
//! text, which makes a difference between them evidence rather than noise.
//!
//! Nothing here writes. Not the document, not the cache sidecar — a diagnostic
//! that changes what it is diagnosing is worse than none.

mod measurements;

use std::process::ExitCode;

use ferritecad_document::{Document, ObjectPayload, ObjectRecord};
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_kernel::{GeometryKernel, OperationContext};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{CadError, ObjectId, Result};

use crate::RebuildArgs;

pub(crate) fn evaluate(args: &RebuildArgs) -> Result<(Document, OcctKernel, RebuildResult)> {
    if !args.cold {
        return Err(CadError::input(
            "rebuild needs --cold; a rebuild that consults the cache is not implemented yet, and \
             defaulting to one would make this command's answer depend on a sidecar",
        ));
    }

    let document = Document::open_read_only(&args.path)?;
    let mut kernel = OcctKernel::new()?;

    // `rebuild_cold` takes no cache and has no way to reach one, so the
    // sidecar is untouched by construction rather than by promise.
    let built = rebuild_cold(&document, &mut kernel, &OperationContext::default())?;
    Ok((document, kernel, built))
}

pub fn json(args: RebuildArgs) -> Result<serde_json::Value> {
    crate::json::require_utf8_path(&args.path)?;
    let (document, mut kernel, built) = evaluate(&args)?;
    // Use the standard typed refusal and preserve its full report and source chain.
    let built = built
        .require_no_new_failures(&document, &Default::default(), &mut kernel)
        .map_err(|error| match error {
            CadError::Context { kind, source, .. } => CadError::Context {
                kind,
                message: format!("cold rebuild failed:\n{source}").into(),
                source,
            },
            other => other,
        })?;
    let result = (|| {
        let mut results = Vec::new();
        for (id, names) in &built.topology().features {
            if let Some(shape) = names.shape() {
                results.push(
                    serde_json::json!({"feature_id":id,"solid_count":kernel.solid_count(shape)?}),
                );
            }
        }
        // Keep all feature histories, but report only independent Body instances.
        let mut objects = document.objects()?;
        let mass = built.mass_properties(&objects, &mut kernel);
        let consumed = ferritecad_document::consumed_bodies(&objects);
        objects.retain(|o| !consumed.contains(&o.id));
        let mut response = serde_json::json!({
            "rebuild":built.report(),"feature_results":results, "mass":mass,
            "measurements":measurements::bodies(&document,&objects,&built,&mut kernel),
            "fillets":crate::json::fillet_rows(&document,&objects),
            "holes":crate::json::hole_rows(&document,&objects),
            "splits":crate::json::split_rows(&objects),
            "motions":crate::json::motion_rows(&objects),
            "combines":crate::json::combine_rows(&objects),
            "sweeps":crate::json::sweep_rows(&objects),
            "helices":crate::json::helix_rows(&document,&objects),
            "lofts":crate::json::loft_rows(&objects),
            "shells":crate::json::shell_rows(&document,&objects),
            "move_faces":crate::json::offset_face_rows(&objects),
            "delete_faces":crate::json::deletion_rows(&objects),
            "drafts":crate::json::draft_rows(&document,&objects),
        });
        let pipes = crate::json::pipe_rows(&objects, Some(&built));
        if !pipes.is_empty() {
            response["pipes"] = serde_json::json!(pipes);
        }
        let rims = crate::json::rim_rows(&objects);
        if !rims.is_empty() {
            response["rims"] = serde_json::json!(rims);
        }
        let snaps = crate::json::snap_rows(&objects);
        if !snaps.is_empty() {
            response["snaps"] = serde_json::json!(snaps);
        }
        let joints = crate::json::joint_rows(&objects);
        if !joints.is_empty() {
            response["joints"] = serde_json::json!(joints);
        }
        let grids = crate::json::grid_rows(&objects);
        if !grids.is_empty() {
            response["grids"] = serde_json::json!(grids);
        }
        let threads = crate::json::thread_rows(&objects);
        if !threads.is_empty() {
            response["threads"] = serde_json::json!(threads);
        }
        if let Some(asm) = document.assembly()? {
            response["assembly"] =
                crate::json::assembly_json(&document, &asm, built.assembly(), Some(&mut kernel))?;
        }
        Ok(response)
    })();
    built.release_all(&mut kernel);
    result
}

pub fn rebuild(args: RebuildArgs) -> Result<ExitCode> {
    let (document, mut kernel, built) = evaluate(&args)?;
    let complete = built.all_built();
    let outcome = report(&document, &built, &mut kernel);
    built.release_all(&mut kernel);

    print!("{}", outcome?);
    Ok(if complete {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(crate::EXIT_FAILED)
    })
}

/// The whole report as text, built before anything is printed.
///
/// Assembled rather than streamed so a failure halfway through cannot leave
/// half a report on the terminal, and so the result can be compared in a test
/// without capturing a process's output.
fn report(
    document: &Document,
    built: &RebuildResult,
    kernel: &mut impl GeometryKernel,
) -> Result<String> {
    use std::fmt::Write as _;

    let objects: Vec<ObjectRecord> = document.objects()?;
    let named = |id: ObjectId| -> String {
        objects
            .iter()
            .find(|object| object.id == id)
            .and_then(|object| object.name.clone())
            .unwrap_or_else(|| "(unnamed)".to_owned())
    };

    let mut out = String::new();
    if !built.all_built() {
        let summary = built.report().summary_with_labels(
            &objects,
            document.meta().into(),
            built.reference_labels(&objects, document.meta().into()),
        );
        writeln!(out, "{summary}\nDetails:").expect("String write");
    }
    writeln!(
        out,
        "rebuilt {} ({})",
        document.path().display(),
        document.meta().document_id
    )
    .expect("writing to a String cannot fail");
    writeln!(out, "  kernel {}", kernel.identity()).expect("writing to a String cannot fail");

    let mass = built.mass_properties(&objects, kernel);
    for item in &mass.bodies {
        if let Some(material) = &item.material {
            writeln!(
                out,
                "  {} · {}",
                item.name,
                material.description(document.meta().display_length_unit)
            )
            .expect("String");
            if let Some(properties) = item.properties {
                writeln!(
                    out,
                    "{}",
                    properties.description(document.meta().display_length_unit)
                )
                .expect("String");
            } else {
                out.push_str("  Mass unavailable\n");
            }
        }
    }
    if mass.bodies.len() > 1 && mass.bodies.iter().any(|b| b.material.is_some()) {
        out.push_str("  Total\n");
        if let Some(properties) = mass.total {
            writeln!(
                out,
                "{}",
                properties.description(document.meta().display_length_unit)
            )
            .expect("String");
        } else {
            out.push_str("  Mass unavailable. Each body needs a material and a valid result.\n");
        }
    }

    // Deliberately no elapsed time. It would be the only line that changed
    // between two runs of the same document, and it would change every one.
    let shapes = built.shape_count();
    writeln!(
        out,
        "  {} objects evaluated, {shapes} shape{} built",
        built.order().len(),
        if shapes == 1 { "" } else { "s" }
    )
    .expect("writing to a String cannot fail");

    // Said out loud rather than left to be inferred from a smaller count: this
    // document holds geometry that a rebuild has nothing to recompute, and a
    // report that mentioned only what it built would read as if that were
    // everything the file contains.
    let imports = built.imports().len();
    if objects
        .iter()
        .any(|o| matches!(o.payload, ObjectPayload::StepBody(_)))
    {
        writeln!(
            out,
            "  {imports} imported source{} with stored geometry for STEP parts",
            if imports == 1 { "" } else { "s" }
        )
        .expect("String write");
    } else if imports > 0 {
        writeln!(
            out,
            "  {imports} imported object{} carrying stored geometry, which a rebuild does not \
             recompute",
            if imports == 1 { "" } else { "s" }
        )
        .expect("writing to a String cannot fail");
    }
    out.push('\n');

    for id in built.order() {
        let Some(object) = objects.iter().find(|object| object.id == *id) else {
            continue;
        };
        let mut line = format!(
            "  {id}  {:<12}  {:<16}",
            named(*id),
            object.payload.type_name()
        );

        if matches!(object.payload, ObjectPayload::StepBody(_)) {
            line.push(' ');
        }
        match built.status(*id) {
            Some(ferritecad_eval::RebuildStatus::Built) => line.push_str("Built; "),
            Some(ferritecad_eval::RebuildStatus::Suppressed) => line.push_str("Suppressed; "),
            Some(ferritecad_eval::RebuildStatus::Failed { error }) => {
                writeln!(out, "{line}Failed: {error}").expect("String write");
                continue;
            }
            Some(ferritecad_eval::RebuildStatus::Skipped { cause }) => {
                writeln!(out, "{line}Skipped: depends on {} ({cause})", named(*cause))
                    .expect("String write");
                continue;
            }
            None => {}
        }
        match &object.payload {
            ObjectPayload::DatumPlane(datum) => {
                write!(line, "{} plane", datum.kind_name()).expect("String write");
                if let Some(plane) = built.plane(*id) {
                    let n = plane.normal();
                    write!(line, "; normal X {} Y {} Z {}", n.x, n.y, n.z).expect("String write");
                }
            }
            ObjectPayload::Sketch(sketch) => {
                if let Some(profile) = built.profile(*id) {
                    // Every loop of every region. A profile with a hole has
                    // segments its boundary does not, and reporting only the
                    // boundary's would understate the drawing that was swept.
                    write!(line, "{} segments", profile.segments().count())
                        .expect("writing to a String cannot fail");
                    let regions = profile.regions();
                    if regions.len() > 1 {
                        write!(line, ", {} regions", regions.len())
                            .expect("writing to a String cannot fail");
                    }
                    let holes: usize = regions.iter().map(|r| r.inner.len()).sum();
                    if holes > 0 {
                        write!(line, ", {holes} hole(s)").expect("writing to a String cannot fail");
                    }
                } else if let Some(reason) = built.profile_failure(*id) {
                    let reason = ferritecad_eval::ProfileIssue::of(reason).map_or_else(
                        || reason.to_string(),
                        |issue| issue.message(sketch, document.meta().into()),
                    );
                    write!(line, "no profile: {reason}").expect("String write");
                }
            }
            ObjectPayload::Extrude(extrude) => {
                if let Some(names) = built.topology().feature(*id) {
                    // Every face this feature named, its own and the ones it
                    // carried forward, counted where the names live.
                    write!(line, "{} named faces", names.named_face_count())
                        .expect("writing to a String cannot fail");
                    if extrude.end_condition.support().is_some()
                        || matches!(
                            extrude.end_condition,
                            ferritecad_document::EndCondition::UpToNext
                        )
                    {
                        write!(line, "; {}", extrude.end_condition)
                            .expect("writing to a String cannot fail");
                    }
                }
            }
            ObjectPayload::Fillet(fillet) => {
                if let Some(names) = built.topology().feature(*id) {
                    let edge_count = built
                        .topology()
                        .resolve(
                            ferritecad_document::EntityKind::Edge,
                            *id,
                            fillet.previous,
                            &fillet.edges,
                        )?
                        .len();
                    write!(
                        line,
                        "{} named faces; radius {} mm",
                        names.named_face_count(),
                        fillet.radius_mm.value()
                    )
                    .expect("writing to a String cannot fail");
                    if let Some(variable) = &fillet.variable {
                        write!(line, " to {} mm", variable.end_radius_mm.value())
                            .expect("writing to a String cannot fail");
                    }
                    write!(
                        line,
                        " on {} edge{} from {} edge reference{}",
                        edge_count,
                        if edge_count == 1 { "" } else { "s" },
                        fillet.edges.len(),
                        if fillet.edges.len() == 1 { "" } else { "s" }
                    )
                    .expect("writing to a String cannot fail");
                }
            }
            ObjectPayload::Chamfer(chamfer) => {
                if let Some(names) = built.topology().feature(*id) {
                    let edge_count = built
                        .topology()
                        .resolve(
                            ferritecad_document::EntityKind::Edge,
                            *id,
                            chamfer.previous,
                            &chamfer.edges,
                        )?
                        .len();
                    write!(
                        line,
                        "{} named faces; distance {} mm on {} edge{} \
                         from {} edge reference{}",
                        names.named_face_count(),
                        chamfer.distance_mm.value(),
                        edge_count,
                        if edge_count == 1 { "" } else { "s" },
                        chamfer.edges.len(),
                        if chamfer.edges.len() == 1 { "" } else { "s" }
                    )
                    .expect("writing to a String cannot fail");
                }
            }
            ObjectPayload::StepBody(s) => line.push_str(&format!(
                "STEP import {}, occurrence {}",
                s.import, s.occurrence
            )),
            ObjectPayload::SplitBody(s) => line.push_str(crate::json::split_label(s.side)),
            ObjectPayload::MoveBody(ferritecad_document::MoveBody {
                motion: ferritecad_document::Motion::Scale { factors, .. },
                ..
            }) => {
                let [x, y, z] = factors.each_ref().map(|e| e.value());
                line.push_str(&format!("scale {x} × {y} × {z}"));
                if x != y || y != z {
                    line.push_str(" – circles can become ellipses");
                }
            }
            ObjectPayload::MoveBody(m) => {
                line.push_str(&format!("move result of {}", named(m.previous)))
            }
            ObjectPayload::CopyBody(c) => {
                line.push_str(&format!("copy of {}", named(c.source.id())))
            }
            ObjectPayload::Combine(c) => line.push_str(&crate::render::combine_detail(c)),
            ObjectPayload::Pipe(p) => {
                line.push_str(&crate::render::pipe_detail(p));
                if let Some(axis) = built.pipe_axis(*id) {
                    line.push_str(&format!(", axis length {} mm", axis.length()));
                    if axis.diameter.is_some() {
                        line.push_str(&format!(", developed length {} mm", axis.length()));
                    }
                }
            }
            ObjectPayload::Sweep(s) => line.push_str(&crate::render::sweep_detail(s)),
            ObjectPayload::Helix(h) => {
                line.push_str(&crate::render::helix_detail(h, document.meta()));
            }
            ObjectPayload::Loft(loft) => line.push_str(&crate::render::loft_detail(loft)),
            ObjectPayload::Hook(h) => line.push_str(&crate::render::hook_detail(h, &objects)),
            ObjectPayload::Catch(c) => line.push_str(&format!("matching hook {}", c.hook)),
            ObjectPayload::Grid(g) => line.push_str(&crate::render::grid_detail(g)),
            ObjectPayload::Fingers(h) => line.push_str(&crate::render::fingers_detail(h)),
            ObjectPayload::Sockets(c) => line.push_str(&format!("matching fingers {}", c.fingers)),
            ObjectPayload::Lip(l) => line.push_str(&crate::render::lip_detail(l, document.meta())),
            ObjectPayload::Groove(g) => line.push_str(&format!("matching lip {}", g.lip)),
            ObjectPayload::Thread(t) => line.push_str(&t.spec.to_string()),
            ObjectPayload::DeleteFaces(d) => {
                line.push_str(&crate::render::face_count(d.faces.len()))
            }
            ObjectPayload::MoveFaces(d) => {
                line.push_str(&crate::render::motion_detail(d, document.meta()))
            }
            ObjectPayload::Draft(d) => {
                line.push_str(&crate::render::draft_detail(d, document.meta()));
            }
            ObjectPayload::Rib(h) => line.push_str(&crate::render::rib_detail(h, document.meta())),
            ObjectPayload::Boss(h) => {
                line.push_str(&crate::render::boss_detail(h, document.meta()))
            }
            ObjectPayload::Hole(h) => {
                line.push_str(&crate::render::hole_detail(h, &objects, document.meta()))
            }
            ObjectPayload::Pattern(p) => {
                if let Some(stations) = built.curve_stations(*id) {
                    line.push_str(&format!(
                        "{} instances along curve",
                        stations.iter().filter(|s| !s.skipped).count()
                    ));
                } else {
                    line.push_str(&crate::render::pattern_detail(p, document.meta()));
                }
            }
            ObjectPayload::Shell(shell) => {
                if let Some(names) = built.topology().feature(*id) {
                    let unit = document.meta().display_length_unit;
                    write!(
                        line,
                        "{} named faces; {} wall thickness {} {}",
                        names.named_face_count(),
                        shell.direction.as_str(),
                        crate::json::display_value(shell.thickness_mm.value(), unit),
                        unit.symbol(),
                    )
                    .expect("writing to a String cannot fail");
                    if shell.faces.is_empty() {
                        line.push_str(", closed");
                    } else {
                        let count = built
                            .topology()
                            .resolve(
                                ferritecad_document::EntityKind::Face,
                                *id,
                                shell.previous,
                                &shell.faces,
                            )?
                            .len();
                        write!(
                            line,
                            " on {} face{} from {} face reference{}",
                            count,
                            if count == 1 { "" } else { "s" },
                            shell.faces.len(),
                            if shell.faces.len() == 1 { "" } else { "s" }
                        )
                        .expect("writing to a String cannot fail");
                    }
                }
            }
            ObjectPayload::KeepSolids(keep) => {
                write!(line, "KeepSolids: {}", keep.selection).expect("String write");
            }
            ObjectPayload::Body(body) => {
                if let Some(tip) = body.tip_feature {
                    write!(line, "tip {}", named(tip)).expect("writing to a String cannot fail");
                }
                if let Some(marker) = body.rollback {
                    write!(line, "; shows {}", named(marker))
                        .expect("writing to a String cannot fail");
                }
            }
            _ => {}
        }
        if let Some(shape) = built.shape(*id) {
            let count = kernel.solid_count(shape)?;
            let noun = if count == 1 { "solid" } else { "solids" };
            write!(line, "; {count} {noun}").expect("String write");
        }
        writeln!(out, "{}", line.trim_end()).expect("writing to a String cannot fail");
    }

    if let Some(eval_asm) = built.assembly() {
        writeln!(out, "\nassembly {} ({})", eval_asm.name, eval_asm.id).expect("String write");
        for inst_id in &eval_asm.instance_order {
            let Some(inst) = eval_asm.instances.get(inst_id) else {
                continue;
            };
            let r = inst.world.rows();
            writeln!(
                out,
                "  {}  {}  origin=({:.6}, {:.6}, {:.6}) mm  {} DOF{}",
                inst.id,
                inst.name,
                r[0][3],
                r[1][3],
                r[2][3],
                inst.remaining_dof,
                if inst.grounded { " (grounded)" } else { "" },
            )
            .expect("String write");
        }
        for mate in eval_asm.mates.values() {
            if let Some(err) = &mate.error {
                writeln!(out, "  mate {} ({}) failed: {err}", mate.name, mate.id)
                    .expect("String write");
            }
        }
    }

    out.push_str(&crate::topology::report(built, kernel, false, &objects)?);
    Ok(out)
}
