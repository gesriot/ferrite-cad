// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-occt/tests/support/direct.rs"]
pub mod direct;
#[path = "support/document_edit.rs"]
mod document_edit;
use direct::{stock::id, *};
use document_edit::{edit, inspect};
use ferritecad_document::*;
use ferritecad_kernel::{OperationContext, SubShapeKind as Kind, TessellationParams};
use ferritecad_occt::OcctKernel;
use ferritecad_types::Result;
use std::path::Path;

fn bore(path: &Path) -> Result<Vec<EntityReference>> {
    let mut k = OcctKernel::new()?;
    let (doc, at) = part(path, &mut k, "through")?;
    let b = build(&doc, &mut k)?;
    let mut refs = detail(&b, at);
    let cap = b.topology().features[&at]
        .topology
        .entities(Kind::Face)
        .find(|f| k.face_plane(*f).is_ok_and(|(_, n, _)| n[2] > 0.99))
        .expect("top");
    refs.push(reference(&b, at, cap));
    b.release_all(&mut k);
    doc.close()?;
    Ok(refs)
}

fn deletion(faces: Vec<EntityReference>) -> EditChange {
    append(20, FeatureAddition::DeleteFaces { faces })
}

fn volume(path: &Path, expected: f64) -> Result<()> {
    let doc = Document::open_read_only(path)?;
    let mut k = OcctKernel::new()?;
    let b = build(&doc, &mut k)?;
    let shape = b.shape(id(20)).or_else(|| b.shape(id(7))).expect("tip");
    assert!((k.shape_stats(shape)?.1 - expected).abs() < 1e-7);
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn the_bore_wall_survives_an_earlier_diameter_change_and_deletion_is_one_step() -> Result<()> {
    use ferritecad_jobs::{DocumentSession, HistoryLimits, LiveDocument, StepCommit};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bore.fcad");
    let new = dir.path().join("filled.fcad");
    let wall = bore(&path)?[0];
    edit(&path, &new, &[deletion(vec![wall])], 0);
    assert_eq!(
        inspect(&new)["delete_faces"][0]["previous_feature_id"],
        id(7).to_string()
    );
    volume(&new, 24000.)?;
    let ctx = OperationContext::default();
    let mut live = LiveDocument::open(
        DocumentSession::open_in(dir.path(), &new, HistoryLimits::default())?,
        OcctKernel::new()?,
        |_, _| unreachable!("no imports"),
        TessellationParams::default(),
        &ctx,
    )?;
    let drilled = 24000. - 160. * std::f64::consts::PI;
    for (change, expected) in [
        (
            EditChange::constant(id(7), ExpressionSlot::HoleDiameter, 8.)?,
            24000.,
        ),
        (
            EditChange::SetFaces {
                object: id(20),
                faces: vec![EntityReference::new(wall.meaning)],
            },
            24000.,
        ),
        (
            EditChange::SetSuppressed {
                object: id(20),
                suppressed: true,
            },
            drilled,
        ),
        (
            EditChange::SetSuppressed {
                object: id(20),
                suppressed: false,
            },
            24000.,
        ),
        (EditChange::RemoveObject { object: id(20) }, drilled),
    ] {
        let old = live.session().current().version();
        assert_eq!(
            live.apply(old, vec![change], &ctx)?.commit_step()?,
            StepCommit::Accepted
        );
        let new = live.session().current().version();
        assert_ne!(old, new);
        volume(live.session().current().path(), expected)?;
        live.undo(&ctx)?.commit_step()?;
        assert_eq!(live.session().current().version(), old);
        live.redo(&ctx)?.commit_step()?;
        assert_eq!(live.session().current().version(), new);
    }
    Ok(())
}

#[test]
fn failed_and_partial_deletions_are_atomic_and_name_the_faces() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bore.fcad");
    let out = dir.path().join("failed.fcad");
    let refs = bore(&path)?;
    for (faces, names) in [
        (vec![refs[1]], "Top of Extrude"),
        (refs, "Wall of Hole at Point 1, Top of Extrude"),
    ] {
        let err = &edit(&path, &out, &[deletion(faces)], 2)["error"];
        assert_eq!(
            err["message"],
            format!("Delete faces: cannot close the gap left by {names}.")
        );
        assert_eq!(err["kind"], "kernel");
    }
    Ok(())
}

#[test]
fn the_face_set_must_be_nonempty_unique_and_of_the_right_kind() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bore.fcad");
    let out = dir.path().join("failed.fcad");
    let face = bore(&path)?[0];
    let mut edge = face;
    edge.meaning.kind = EntityKind::Edge;
    for (faces, reason) in [
        (vec![], "Delete faces needs 1 to 1000 faces, found 0".into()),
        (
            vec![face; 1001],
            "Delete faces needs 1 to 1000 faces, found 1001".into(),
        ),
        (
            vec![face, face],
            format!("reference {} repeats a face meaning", face.id),
        ),
        (
            vec![edge],
            format!("reference {} must name a face", edge.id),
        ),
    ] {
        let err = &edit(&path, &out, &[deletion(faces)], 2)["error"];
        assert_eq!(
            err["message"],
            format!("Delete faces {}: invalid input: {reason}", id(20))
        );
        assert_eq!(err["kind"], "input");
    }
    Ok(())
}

#[test]
fn remove_a_drilled_wall_after_step_has_discarded_the_history() -> Result<()> {
    use ferritecad_kernel::FaceSurface;
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bore.fcad");
    let step = path.with_extension("step");
    let target = dir.path().join("supplier.fcad");
    let output = dir.path().join("closed.fcad");
    bore(&path)?;
    assert!(
        std::process::Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .arg("export-step")
            .arg(&path)
            .arg("-o")
            .arg(&step)
            .output()?
            .status
            .success()
    );
    let mut k = OcctKernel::new()?;
    let plan = ferritecad_jobs::add_step(
        id(1),
        None,
        &step,
        true,
        &mut k,
        &OperationContext::default(),
    )?;
    let EditChange::AddBody {
        object: body,
        feature_object: at,
        ..
    } = plan.changes[1]
    else {
        unreachable!()
    };
    let mut d = Document::create(&target)?;
    d.write_changes(&plan.changes)?;
    let b = build(&d, &mut k)?;
    let h = b.topology().features[&at]
        .topology
        .entities(Kind::Face)
        .find(|f| matches!(k.face_surface(*f), Ok(FaceSurface::Cylinder { .. })))
        .expect("STEP bore");
    let wall = reference(&b, at, h);
    b.release_all(&mut k);
    d.close()?;
    edit(
        &target,
        &output,
        &[EditChange::AddFeature {
            object: id(20),
            body,
            name: None,
            feature: FeatureAddition::DeleteFaces { faces: vec![wall] },
        }],
        0,
    );
    volume(&output, 24000.)
}

#[test]
fn suppressing_the_drill_identifies_the_lost_wall() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bore.fcad");
    let new = dir.path().join("filled.fcad");
    let wall = bore(&path)?[0];
    edit(&path, &new, &[deletion(vec![wall])], 0);
    let suppress = EditChange::SetSuppressed {
        object: id(7),
        suppressed: true,
    };
    let failed = edit(&new, &dir.path().join("lost.fcad"), &[suppress], 2);
    assert_eq!(
        failed["error"]["message"],
        "Delete faces: Face of Hole – missing – pick a replacement."
    );
    Ok(())
}
