// SPDX-License-Identifier: MIT
#[path = "sweep_path/corners.rs"]
mod corners;
#[path = "support/document_edit.rs"]
mod document_edit;
#[path = "../../ferritecad-fixtures/tests/support/path_model.rs"]
mod path_model;

use SolidOperation::*;
use document_edit::{edit, inspect};
use ferritecad_document::*;
use ferritecad_eval::rebuild_cold;
use ferritecad_kernel::{OperationContext, TessellationParams};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, Transform};
use path_model::*;
use serde_json::json;
use std::{
    f64::consts::{FRAC_PI_2 as Q, PI},
    path::Path,
    process::Command,
};

fn available() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn check(path: &Path, v: f64) -> Result<Vec<String>> {
    let doc = Document::open_read_only(path)?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let volume = k.shape_stats(b.shape(id(7)).expect("body"))?.1;
    assert!((volume - v).abs() < 1e-7 * v, "{volume} vs {v}");
    let names = b.topology().features[&id(7)]
        .bindings
        .keys()
        .map(|n| n.digest.to_string())
        .collect();
    b.release_all(&mut k);
    doc.close()?;
    Ok(names)
}

#[test]
fn read_and_edit_both_sketches_and_direction() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = |x: &str| tmp.path().join(format!("{x}.fcad"));
    let mut doc = base(&path("base"), square(0.)?, bend(10.), Transform::IDENTITY)?;
    let mut section = square(-2.)?;
    for (i, c) in section.curves.iter_mut().enumerate() {
        c.id = curve(40 + i);
    }
    let mut path2 = ring();
    for (i, c) in path2.curves.iter_mut().enumerate() {
        c.id = curve(60 + i);
    }
    doc.write_changes(&[sketch(30, section), sketch(40, path2)])?;
    doc.close()?;
    edit(&path("base"), &path("rail"), &[sweep(NewBody, false)], 0);
    check(&path("rail"), 4. * (20. + 10. * Q))?;
    let row = json!([{
        "feature_id":id(7), "name":"Rail", "profile":id(10), "path":id(20),
        "operation":"new_body", "reversed":false, "previous_feature_id":null
    }]);
    assert_eq!(inspect(&path("rail"))["sweeps"], row);
    let result = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .args(["rebuild", "--cold", "--json"])
        .arg(path("rail"))
        .output()?;
    assert!(result.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&result.stdout).expect("json")["result"]["sweeps"],
        row
    );
    edit(
        &path("rail"),
        &path("seal"),
        &[
            EditChange::SetSweepProfile {
                object: id(7),
                profile: id(30),
            },
            EditChange::SetSweepPath {
                object: id(7),
                path: id(40),
            },
            EditChange::SetReversed {
                object: id(7),
                reversed: true,
            },
        ],
        0,
    );
    check(&path("seal"), 4. * (40. + 16. * PI))?;
    let row = &inspect(&path("seal"))["sweeps"][0];
    assert_eq!(row["profile"], json!(id(30)));
    assert_eq!(row["path"], json!(id(40)));
    assert_eq!(row["reversed"], true);
    let err = edit(
        &path("rail"),
        &path("bad"),
        &[EditChange::SetSweepPath {
            object: id(7),
            path: id(10),
        }],
        2,
    );
    assert!(
        err["error"].to_string().contains("2 different sketches"),
        "{err}"
    );
    Ok(())
}

#[test]
fn undo_restores_the_pair_names() -> Result<()> {
    use ferritecad_jobs::{DocumentSession, HistoryLimits, LiveDocument, StepCommit};
    if !available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("source.fcad");
    let mut doc = base(&path, square(0.)?, quarter(10.), Transform::IDENTITY)?;
    doc.write_changes(&[sweep(NewBody, false)])?;
    doc.close()?;
    let ctx = OperationContext::default();
    let mut live = LiveDocument::open(
        DocumentSession::open_in(dir.path(), &path, HistoryLimits::default())?,
        OcctKernel::new()?,
        |_, _| unreachable!("no imports"),
        TessellationParams::default(),
        &ctx,
    )?;
    let old = live.session().current().version();
    let names = check(live.session().current().path(), 4. * 10. * Q)?;
    let change = EditChange::SetCurveGeometry {
        sketch: id(20),
        curve: curve(11),
        geometry: quarter(15.).curves.remove(0).geometry,
    };
    assert_eq!(
        live.apply(old, vec![change], &ctx)?.commit_step()?,
        StepCommit::Accepted
    );
    assert_eq!(check(live.session().current().path(), 4. * 15. * Q)?, names);
    live.undo(&ctx)?.commit_step()?;
    assert_eq!(live.session().current().version(), old);
    assert_eq!(check(live.session().current().path(), 4. * 10. * Q)?, names);
    Ok(())
}

#[test]
fn slot_and_boss_on_a_plate() -> Result<()> {
    use ferritecad_fixtures::result_sets::{extrusion, rectangle};
    if !available() {
        return Ok(());
    }
    for (spine, half) in [
        (quarter(10.), 2. * 10. * Q),
        (polyline(&[[0., 0.], [0., 10.], [-10., 10.]]), 40.),
    ] {
        let tmp = tempfile::tempdir()?;
        let path = |x: &str| tmp.path().join(format!("{x}.fcad"));
        let mut doc = base(&path("base"), square(0.)?, spine, Transform::IDENTITY)?;
        let plate = rectangle(id(21), [-20., -5.], [5., 20.])?;
        doc.write_changes(&[
            sketch(50, plate),
            EditChange::AddBody {
                object: id(2),
                name: None,
                feature_object: id(3),
                feature_name: None,
                feature: extrusion(id(50), NewBody, 5.)?,
            },
        ])?;
        doc.close()?;
        // XZ plate occupies -5 <= y <= 0. Exactly half the section is inside.
        let block = 25. * 25. * 5.;
        edit(&path("base"), &path("cut"), &[sweep(Cut, false)], 0);
        check(&path("cut"), block - half)?;
        for (op, file, v) in [(Add, "add", block + half), (Intersect, "common", half)] {
            edit(
                &path("cut"),
                &path(file),
                &[EditChange::SetOperation {
                    object: id(7),
                    operation: op,
                }],
                0,
            );
            check(&path(file), v)?;
        }
    }
    Ok(())
}

#[test]
fn refuse_bad_paths_without_writing_an_output() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let a = line(10, [0., 0.], [0., 20.]);
    let hook = chain(vec![
        a.clone(),
        arc(11, -5., 20., 5., 0., PI),
        line(12, [-10., 20.], [-10., 14.]),
        arc(13, -5., 14., 5., PI, PI + Q),
        line(14, [-5., 9.], [-0.5, 9.]),
    ]);
    for (i, (section, spine, msg)) in [
        (square(0.)?, chain(vec![]), "0 path curves"),
        (
            square(0.)?,
            chain(vec![a.clone(), line(11, [0., 20.], [0., 10.])]),
            "180°",
        ),
        (
            square(0.)?,
            chain(vec![a.clone(), line(11, [0., 21.], [0., 25.])]),
            "gap",
        ),
        (
            square(0.)?,
            chain(vec![
                a.clone(),
                line(11, [0., 20.], [0., 25.]),
                line(12, [0., 20.], [3., 21.]),
            ]),
            "branch",
        ),
        (square(-2.)?, quarter(2.5), "radius"),
        (square(0.)?, hook, "overlap"),
        (square(0.)?, chain(vec![line(10, [0., 0.], [5., 5.])]), "45"),
        (
            square(0.)?,
            chain(vec![line(10, [0., 2.], [0., 5.])]),
            "2 mm",
        ),
        (
            square(0.)?,
            chain(vec![
                arc(10, -10., 5., 10., 0., PI),
                arc(11, -10., 5., 10., PI, 2. * PI),
            ]),
            "put a path joint",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let from = tmp.path().join(format!("input-{i}.fcad"));
        let out = tmp.path().join(format!("out-{i}.fcad"));
        base(&from, section, spine, Transform::IDENTITY)?.close()?;
        let r = edit(&from, &out, &[sweep(NewBody, false)], 2);
        let why = r["error"]["message"].as_str().expect("summary");
        assert!(why.contains(msg), "{i}: {why}");
        assert!(!out.exists());
    }
    Ok(())
}

#[path = "support/step_roundtrip.rs"]
mod step_roundtrip;

#[test]
fn step_round_trip_preserves_the_tube_and_both_openings() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let from = tmp.path().join("input.fcad");
    let path = tmp.path().join("tube.fcad");
    let mut hole = square(0.)?;
    hole.curves.push(SketchCurve {
        projection: None,
        id: curve(98),
        construction: false,
        geometry: SketchGeometry::Circle {
            center: Point2 { x: 0., y: 0. },
            radius: 0.5,
        },
    });
    base(&from, hole, quarter(10.), Transform::IDENTITY)?.close()?;
    edit(&from, &path, &[sweep(NewBody, false)], 0);
    let expected = (4. - PI * 0.25) * 10. * Q;
    check(&path, expected)?;
    step_roundtrip::check(&path, expected)?;
    Ok(())
}

#[test]
fn step_sweep_along_a_clamped_spline() -> Result<()> {
    if !available()
        || !ferritecad_fixtures::native_dependencies(&[(
            ferritecad_eval::solver_available(),
            "PLANEGCS",
        )])
    {
        return Ok(());
    }
    let mut rail = bend(10.);
    rail.curves.truncate(1);
    let points = [(0., 10.), (-1., 17.), (-5., 25.), (-6., 32.)]
        .into_iter()
        .enumerate()
        .map(|(i, (x, y))| SplinePoint {
            id: curve(200 + i),
            at: Point2 { x, y },
        })
        .collect();
    rail.curves.push(SketchCurve {
        projection: None,
        id: curve(11),
        construction: false,
        geometry: SketchGeometry::Spline {
            points,
            closed: false,
        },
    });
    rail.constraints.push(SketchConstraint {
        id: curve(50),
        rule: SketchConstraintRule::Tangent(SketchTangency::SplineEnd {
            spline: SketchPointRef::new(curve(11), SketchPointSelector::SplinePoint(curve(200))),
            neighbour: SketchPointRef::new(curve(10), SketchPointSelector::End),
        }),
    });
    let fit = rail.curves[1].fit_spline(&rail.curves, &rail.constraints, 1e-7)?;
    let ferritecad_kernel::SegmentGeometry::Spline(s) =
        ferritecad_eval::fitted_spline_geometry(&fit, false)?
    else {
        unreachable!()
    };
    // Integrate the speed of each cubic independently of the solid.
    let mut distance = 10.;
    for [a, b, c, d] in s.spans {
        for i in 0..16384 {
            let t = (f64::from(i) + 0.5) / 16384.;
            let u = 1. - t;
            let speed = |a: f64, b: f64, c: f64, d: f64| {
                3. * ((b - a) * u * u + 2. * t * u * (c - b) + t * t * (d - c))
            };
            distance += speed(a.x, b.x, c.x, d.x).hypot(speed(a.y, b.y, c.y, d.y)) / 16384.;
        }
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("spline.fcad");
    let mut doc = base(&path, square(0.)?, rail, Transform::IDENTITY)?;
    doc.write_changes(&[sweep(NewBody, false)])?;
    doc.close()?;
    step_roundtrip::check(&path, 4. * distance)?;
    Ok(())
}
