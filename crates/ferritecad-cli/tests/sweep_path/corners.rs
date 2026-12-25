// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_kernel::{GeometryKernel, NamingInput, SubShapeKind};
use ferritecad_types::{Unit, Vec3};

fn refuse(spine: Sketch, reversed: bool, sentence: &str) -> Result<()> {
    refuse_with(spine, reversed, square(0.)?, sentence)
}

fn refuse_with(spine: Sketch, reversed: bool, profile: Sketch, sentence: &str) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let from = dir.path().join("sketches.fcad");
    let output = dir.path().join("rail.fcad");
    base(&from, profile, spine, Transform::IDENTITY)?.close()?;
    let mut change = sweep(NewBody, reversed);
    let EditChange::AddBody { name, .. } = &mut change else {
        unreachable!()
    };
    *name = Some("Frame".into());
    let result = edit(&from, &output, &[change], 2);
    assert_eq!(
        result["error"]["message"],
        format!("Sweep ‘Rail’: {sentence}.\nAlso not built: Frame.")
    );
    Ok(())
}

#[test]
fn both_ends_consume_the_same_offset_and_opposite_turns_cancel() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let u = |d: f64| polyline(&[[0., 0.], [0., 20.], [-d, 20.], [-d, 0.]]);
    refuse(
        u(1.999),
        false,
        "Line 2 is 1.999 mm long, its corners need more than 2 mm",
    )?;
    refuse_with(
        u(5.999),
        false,
        square(-2.)?,
        "Line 2 is 5.999 mm long, its corners need more than 6 mm",
    )?;
    let dir = tempfile::tempdir()?;
    // The bridge of the second rail is shorter than either cut by itself.
    for (i, spine, v) in [
        (0, u(2.001), 4. * 42.001),
        (
            1,
            polyline(&[[0., 0.], [0., 20.], [-0.8, 20.], [-0.8, 40.]]),
            4. * 40.8,
        ),
        (2, frame(2.001, 20.), 8. * 22.001),
    ] {
        let from = dir.path().join(format!("base{i}.fcad"));
        let to = dir.path().join(format!("rail{i}.fcad"));
        base(&from, square(0.)?, spine, Transform::IDENTITY)?.close()?;
        edit(&from, &to, &[sweep(NewBody, false)], 0);
        check(&to, v)?;
    }
    Ok(())
}

#[test]
fn refuse_a_fold_a_curved_corner_and_the_oblique_reverse_at_the_seam() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let up = line(10, [0., 0.], [0., 20.]);
    refuse(
        chain(vec![up.clone(), line(11, [0., 20.], [0., 10.])]),
        false,
        "Line 1 and Line 2 turn back through 180°, change the path direction",
    )?;
    refuse(
        chain(vec![up.clone(), arc(11, 0., 10., 10., Q, PI)]),
        false,
        "Line 1 and Arc 1 meet at a 90° turn, insert a short tangent line or round the joint",
    )?;
    let mut cubic = up.clone();
    cubic.id = curve(11);
    cubic.geometry = SketchGeometry::Spline {
        closed: false,
        points: (0..4)
            .map(|i| SplinePoint {
                id: curve(20 + i),
                at: Point2 {
                    x: i as f64 * 4.,
                    y: 20.,
                },
            })
            .collect(),
    };
    refuse(
        chain(vec![up, cubic]),
        false,
        "Line 1 and Spline 1 meet at a 90° turn, insert a short tangent line or round the joint",
    )?;
    refuse(
        frame(60., 40.),
        true,
        "Only Line 1 leaves the joint at 90° to the section, Reverse needs both sides \
         perpendicular to the section",
    )
}

#[test]
fn tip_of_the_outer_mitre_hits_a_distant_wall() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let route = |h| {
        polyline(&[
            [0., 0.],
            [0., 20.],
            [4., 10.],
            [16., 10.],
            [16., h],
            [-6., h],
        ])
    };
    refuse(
        route(23.),
        false,
        "Line 5 and Line 2 overlap within 0.0000001 mm along the swept profile, \
         separate the path sections",
    )?;
    let dir = tempfile::tempdir()?;
    let from = dir.path().join("clear.fcad");
    let mut doc = base(&from, square(0.)?, route(27.), Transform::IDENTITY)?;
    doc.write_changes(&[sweep(NewBody, false)])?;
    doc.close()?;
    check(&from, 4. * (71. + 4_f64.hypot(10.)))?;
    Ok(())
}

#[test]
fn tilted_frame_in_inches_and_open_reverse() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = |name: &str| dir.path().join(format!("{name}.fcad"));
    let tilt = Transform::from_rotation(Vec3::new(1., 1., 2.)?, 0.72)?;
    let source = path("inch");
    let mut doc = base_with_unit(&source, square(-2.)?, frame(60., 40.), tilt, Unit::Inch)?;
    doc.write_changes(&[sweep(NewBody, false)])?;
    doc.close()?;
    check(&source, 4. * (200. - 8. * 2.))?;
    let output = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .args(["rebuild", "--cold", "--json"])
        .arg(&source)
        .output()?;
    assert!(output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect("report");
    let m = &report["result"]["measurements"];
    assert_eq!(m["length_unit"], "in");
    let v = m["bodies"][0]["properties"]["volume"]
        .as_f64()
        .expect("volume");
    assert!((v * 25.4_f64.powi(3) - 736.).abs() < 1e-7);
    let spine = polyline(&[
        [0., 0.],
        [0., 12.],
        [20., 12.],
        [20., -18.],
        [10., -18.],
        [10., 0.],
    ]);
    let mut doc = base(&path("forward"), square(0.)?, spine, Transform::IDENTITY)?;
    doc.write_changes(&[sweep(NewBody, false)])?;
    doc.close()?;
    check(&path("forward"), 4. * 90.)?;
    edit(
        &path("forward"),
        &path("back"),
        &[EditChange::SetReversed {
            object: id(7),
            reversed: true,
        }],
        0,
    );
    check(&path("back"), 4. * (90. + 80.))?;
    Ok(())
}

fn elbow(h: f64) -> Sketch {
    polyline(&[[0., 0.], [0., h], [-30., h]])
}

fn resize(sketch: Sketch) -> Vec<EditChange> {
    sketch
        .curves
        .into_iter()
        .map(|c| EditChange::SetCurveGeometry {
            sketch: id(20),
            curve: c.id,
            geometry: c.geometry,
        })
        .collect()
}

#[test]
fn rounding_then_restoring_the_path_corner_and_undo_recover_the_names() -> Result<()> {
    use ferritecad_jobs::{DocumentSession, HistoryLimits, LiveDocument, StepCommit};
    if !available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("base.fcad");
    let mut doc = base(&file, square(0.)?, elbow(20.), Transform::IDENTITY)?;
    doc.write_changes(&[sweep(NewBody, false)])?;
    doc.close()?;
    let ctx = OperationContext::default();
    let mut live = LiveDocument::open(
        DocumentSession::open_in(dir.path(), &file, HistoryLimits::default())?,
        OcctKernel::new()?,
        |_, _| unreachable!(),
        TessellationParams::default(),
        &ctx,
    )?;
    let original = check(&file, 200.)?;
    // The same two lines now end at the tangency points of a 5 mm arc.
    let mut round = resize(chain(vec![
        line(10, [0., 0.], [0., 15.]),
        line(11, [-5., 20.], [-30., 20.]),
    ]));
    round.push(EditChange::AddCurve {
        sketch: id(20),
        curve: arc(12, -5., 15., 5., 0., Q),
    });
    let before = live.session().current().version();
    assert_eq!(
        live.apply(before, round, &ctx)?.commit_step()?,
        StepCommit::Accepted
    );
    let volume = 4. * (40. + 5. * Q);
    let rounded = check(live.session().current().path(), volume)?;
    let after = live.session().current().version();
    let mut sharp = resize(elbow(20.));
    sharp.push(EditChange::RemoveCurve {
        sketch: id(20),
        curve: curve(12),
    });
    assert_eq!(
        live.apply(after, sharp, &ctx)?.commit_step()?,
        StepCommit::Accepted
    );
    assert_eq!(check(live.session().current().path(), 200.)?, original);
    live.undo(&ctx)?.commit_step()?;
    assert_eq!(live.session().current().version(), after);
    assert_eq!(check(live.session().current().path(), volume)?, rounded);
    live.undo(&ctx)?.commit_step()?;
    assert_eq!(live.session().current().version(), before);
    assert_eq!(check(live.session().current().path(), 200.)?, original);
    Ok(())
}

fn joint_and_cap(path: &Path) -> Result<(ReferenceMeaning, ReferenceMeaning)> {
    let doc = Document::open_read_only(path)?;
    let mut k = OcctKernel::new()?;
    let built = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let n = &built.topology().features[&id(7)];
    let h = k.naming_history(built.shape(id(7)).expect("sweep"))?;
    let faces = |input| {
        h.relations
            .iter()
            .filter_map(move |(root, _, face)| (*root == input).then_some(*face).flatten())
            .collect::<Vec<_>>()
    };
    // The section line at x = 1 generates the two outer walls of the elbow.
    let outer = faces(NamingInput::Section {
        plane: id(11),
        curve: curve(1),
        end: None,
    });
    assert_eq!(outer.len(), 2);
    let edges = n
        .topology
        .entities(SubShapeKind::Edge)
        .filter(|e| {
            outer
                .iter()
                .all(|f| n.topology.adjacent_faces[e].contains(f))
        })
        .collect::<Vec<_>>();
    assert_eq!(edges.len(), 1);
    let cap = faces(NamingInput::Cap { end: false });
    assert_eq!(cap.len(), 1);
    let reference = |handle, kind| ReferenceMeaning {
        producer: id(7),
        kind,
        digest: n.entities[&handle].digest,
        selection: Selection::One,
    };
    let pair = (
        reference(edges[0], EntityKind::Edge),
        reference(cap[0], EntityKind::Face),
    );
    built.release_all(&mut k);
    doc.close()?;
    Ok(pair)
}

fn on_rail(feature: FeatureAddition) -> EditChange {
    EditChange::AddFeature {
        object: id(8),
        body: id(2),
        name: None,
        feature,
    }
}

fn body_volume(path: &Path, expected: f64) -> Result<()> {
    let doc = Document::open_read_only(path)?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let h = b.shape(id(2)).expect("body");
    assert!(k.is_valid(h)?);
    let v = k.shape_stats(h)?.1;
    assert!((v - expected).abs() < 1e-7 * expected, "{v} vs {expected}");
    b.release_all(&mut k);
    doc.close()
}

#[test]
fn fillet_tracks_the_outer_joint_and_shell_opens_the_start_cap() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let file = |s: &str| dir.path().join(format!("{s}.fcad"));
    let mut doc = base(&file("rail"), square(0.)?, elbow(20.), Transform::IDENTITY)?;
    doc.write_changes(&[sweep(NewBody, false)])?;
    doc.close()?;
    let names = check(&file("rail"), 200.)?;
    let (edge, cap) = joint_and_cap(&file("rail"))?;
    let mut profile = square(0.)?;
    profile.curves.rotate_left(1);
    let mut spine = elbow(25.);
    spine.curves.reverse();
    let mut doc = base(&file("reordered"), profile, spine, Transform::IDENTITY)?;
    doc.write_changes(&[sweep(NewBody, false)])?;
    doc.close()?;
    assert_eq!(check(&file("reordered"), 220.)?, names);
    assert_eq!(joint_and_cap(&file("reordered"))?, (edge, cap));
    let fillet = on_rail(FeatureAddition::Fillet {
        edges: vec![EntityReference::new(edge)],
        radius_mm: Expression::constant(0.25)?,
        variable: None,
    });
    edit(&file("rail"), &file("rounded"), &[fillet], 0);
    let loss = 2. * 0.25_f64.powi(2) * (1. - PI / 4.);
    body_volume(&file("rounded"), 200. - loss)?;
    edit(&file("rounded"), &file("taller"), &resize(elbow(25.)), 0);
    body_volume(&file("taller"), 220. - loss)?;
    assert_eq!(joint_and_cap(&file("taller"))?, (edge, cap));
    edit(
        &file("taller"),
        &file("rollback"),
        &[EditChange::SetRollback {
            object: id(2),
            feature: Some(id(7)),
        }],
        0,
    );
    body_volume(&file("rollback"), 220.)?;
    let shell = on_rail(FeatureAddition::Shell {
        direction: ShellDirection::Inward,
        faces: vec![EntityReference::new(cap)],
        thickness_mm: Expression::constant(0.25)?,
    });
    edit(&file("rail"), &file("open"), &[shell], 0);
    // The inward offset rounds the concave corner of the cavity.
    let round = 1.5 * 0.25_f64.powi(2) * (1. - PI / 4.);
    body_volume(&file("open"), 200. - 1.5 * 1.5 * 49.75 - round)?;
    Ok(())
}

#[test]
fn mitred_tool_combines_with_a_second_body_and_exports_stl() -> Result<()> {
    use ferritecad_fixtures::result_sets::{extrusion, rectangle};
    if !available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = |s: &str| dir.path().join(format!("{s}.fcad"));
    let mut doc = base(&path("base"), square(0.)?, elbow(20.), Transform::IDENTITY)?;
    let plate = rectangle(id(21), [-40., -5.], [5., 30.])?;
    doc.write_changes(&[
        sketch(50, plate),
        EditChange::AddBody {
            object: id(4),
            feature_object: id(3),
            name: None,
            feature_name: None,
            feature: extrusion(id(50), NewBody, 5.)?,
        },
        sweep(NewBody, false),
    ])?;
    doc.close()?;
    let combine = on_rail(FeatureAddition::Combine {
        tools: vec![id(4)],
        operation: Add,
        keep_tools: false,
    });
    edit(&path("base"), &path("joined"), &[combine], 0);
    body_volume(&path("joined"), 45. * 35. * 5. + 100.)?;
    let stl = dir.path().join("rail.stl");
    let result = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("export-stl")
        .arg(path("joined"))
        .arg("-o")
        .arg(&stl)
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(stl.metadata()?.len() > 84);
    Ok(())
}
