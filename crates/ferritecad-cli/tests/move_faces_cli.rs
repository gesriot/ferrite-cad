// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-occt/tests/support/direct.rs"]
pub mod direct;
#[path = "support/document_edit.rs"]
mod document_edit;
use direct::{
    stock::{id, number},
    *,
};
use document_edit::{edit, inspect};
use ferritecad_document::*;
use ferritecad_kernel::{OperationContext, SubShapeKind as Kind, TessellationParams};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Dimension, Result};
use std::path::Path;

fn plate(path: &Path, case: &str) -> Result<EntityReference> {
    let mut k = OcctKernel::new()?;
    let (doc, at) = part(path, &mut k, case)?;
    let b = build(&doc, &mut k)?;
    let h = b.topology().features[&at]
        .topology
        .entities(Kind::Face)
        .find(|f| k.face_plane(*f).is_ok_and(|(_, n, _)| n[0] > 0.99))
        .expect("end");
    let side = reference(&b, at, h);
    b.release_all(&mut k);
    doc.close()?;
    Ok(side)
}

fn check(path: &Path, expected: f64) -> Result<()> {
    let doc = Document::open_read_only(path)?;
    let mut k = OcctKernel::new()?;
    let b = build(&doc, &mut k)?;
    let (_, v) = k.shape_stats(b.shape(id(20)).expect("offset"))?;
    assert!((v - expected).abs() < 1e-7, "{v} expected {expected}");
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn normal_offset_tracks_parameters_and_can_be_reversed_in_one_step() -> Result<()> {
    use ferritecad_jobs::{DocumentSession, HistoryLimits, LiveDocument, StepCommit};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let base = dir.path().join("plate.fcad");
    let to = dir.path().join("wider.fcad");
    let wall = plate(&base, "plate")?;
    edit(
        &base,
        &to,
        &[
            EditChange::AddParameter {
                object: id(30),
                name: "allowance".into(),
                dimension: Dimension::Length,
                expression: "1 mm".into(),
            },
            append(
                20,
                FeatureAddition::MoveFaces {
                    faces: vec![wall],
                    distance_mm: Expression::new("2 * allowance", 2.)?,
                },
            ),
        ],
        0,
    );
    check(&to, 24800.)?;
    assert_eq!(
        inspect(&to)["move_faces"][0]["distance"]["source"],
        "2 * allowance"
    );
    let ctx = OperationContext::default();
    let mut live = LiveDocument::open(
        DocumentSession::open_in(dir.path(), &to, HistoryLimits::default())?,
        OcctKernel::new()?,
        |_, _| unreachable!("no imports"),
        TessellationParams::default(),
        &ctx,
    )?;
    for (change, expected) in [
        (
            EditChange::SetParameter {
                object: id(30),
                expression: "1.5 mm".into(),
            },
            25200.,
        ),
        (
            EditChange::SetExpressionText {
                object: id(20),
                slot: ExpressionSlot::MoveFacesDistance,
                source: "-2 mm".into(),
            },
            23200.,
        ),
        (
            EditChange::constant(id(3), ExpressionSlot::ExtrudeDistance, 5.)?,
            11600.,
        ),
    ] {
        let old = live.session().current().version();
        assert_eq!(
            live.apply(old, vec![change], &ctx)?.commit_step()?,
            StepCommit::Accepted
        );
        check(live.session().current().path(), expected)?;
        live.undo(&ctx)?.commit_step()?;
        assert_eq!(live.session().current().version(), old);
        live.redo(&ctx)?.commit_step()?;
        check(live.session().current().path(), expected)?;
    }
    Ok(())
}

#[test]
fn a_tangent_neighbour_cannot_silently_change_radius() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("round.fcad");
    let out = dir.path().join("moved.fcad");
    let wall = plate(&path, "round")?;
    edit(
        &path,
        &out,
        &[append(
            20,
            FeatureAddition::MoveFaces {
                faces: vec![wall],
                distance_mm: number(2.),
            },
        )],
        0,
    );
    check(&out, 24800. - (4. - std::f64::consts::PI) * 10.)?;
    let error = edit(
        &out,
        &dir.path().join("bad.fcad"),
        &[EditChange::constant(
            id(20),
            ExpressionSlot::MoveFacesDistance,
            -59.,
        )?],
        2,
    );
    assert_eq!(
        error["error"]["message"],
        concat!(
            "Move faces (offset -59 mm): cannot move past Face of Fillet from Edge of ",
            "Extrude · Line 1 and Line 2: cannot keep the radius and both tangencies."
        )
    );
    Ok(())
}

#[test]
fn positive_material_offset_shrinks_a_step_bore() -> Result<()> {
    step_offset("through", 1., 24000. - 40. * std::f64::consts::PI)
}

#[test]
fn the_same_round_rolls_after_step_has_discarded_the_fillet_operation() -> Result<()> {
    step_offset("round", 2., 24800. - (4. - std::f64::consts::PI) * 10.)
}

fn step_offset(case: &str, distance: f64, expected: f64) -> Result<()> {
    use ferritecad_kernel::FaceSurface;
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bore.fcad");
    let step = path.with_extension("step");
    let target = dir.path().join("supplier.fcad");
    let output = dir.path().join("offset.fcad");
    plate(&path, case)?;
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
        .find(|f| {
            if case == "through" {
                matches!(k.face_surface(*f), Ok(FaceSurface::Cylinder { .. }))
            } else {
                k.face_plane(*f).is_ok_and(|(_, n, _)| n[0] > 0.99)
            }
        })
        .expect("STEP wall");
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
            feature: FeatureAddition::MoveFaces {
                faces: vec![wall],
                distance_mm: number(distance),
            },
        }],
        0,
    );

    check(&output, expected)
}

#[test]
fn a_zero_move_cannot_replace_the_saved_distance() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let out = dir.path().join("moved.fcad");
    let wall = plate(&path, "plate")?;
    edit(
        &path,
        &out,
        &[append(
            20,
            FeatureAddition::MoveFaces {
                faces: vec![wall],
                distance_mm: number(2.),
            },
        )],
        0,
    );
    let response = edit(
        &out,
        &dir.path().join("bad.fcad"),
        &[EditChange::constant(
            id(20),
            ExpressionSlot::MoveFacesDistance,
            0.,
        )?],
        2,
    );
    assert_eq!(
        response["error"]["message"],
        format!(
            "Move faces {}: invalid input: Move faces needs a finite, nonzero distance",
            id(20)
        )
    );
    check(&out, 24800.)
}

#[test]
fn a_semicircular_slot_end_is_not_a_round_between_intersecting_planes() -> Result<()> {
    use ferritecad_types::StableEntityId;
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("slot.fcad");
    let mut k = OcctKernel::new()?;
    let (mut doc, at) = part(&path, &mut k, "plate")?;
    let arc = StableEntityId::from_bytes(id(51).to_bytes())?;
    doc.write_changes(&[
        EditChange::RemoveCurve {
            sketch: id(4),
            curve: arc,
        },
        EditChange::AddCurve {
            sketch: id(4),
            curve: SketchCurve {
                projection: None,
                id: arc,
                construction: false,
                geometry: SketchGeometry::Arc {
                    center: Point2::new(60., 20.)?,
                    radius: 20.,
                    start_angle: -std::f64::consts::FRAC_PI_2,
                    end_angle: std::f64::consts::FRAC_PI_2,
                },
            },
        },
    ])?;
    let b = build(&doc, &mut k)?;
    let h = b.topology().features[&at]
        .topology
        .entities(Kind::Face)
        .find(|f| k.face_plane(*f).is_ok_and(|(_, n, _)| n[1] > 0.99))
        .expect("side");
    let wall = reference(&b, at, h);
    b.release_all(&mut k);
    doc.close()?;
    let err = edit(
        &path,
        &dir.path().join("bad.fcad"),
        &[append(
            20,
            FeatureAddition::MoveFaces {
                faces: vec![wall],
                distance_mm: number(2.),
            },
        )],
        2,
    );
    assert_eq!(
        err["error"]["message"],
        concat!(
            "Move faces (offset 2 mm): cannot move past Side of Extrude from Arc 1: ",
            "the parallel walls cannot meet at an edge."
        )
    );
    Ok(())
}
