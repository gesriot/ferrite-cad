// SPDX-License-Identifier: MIT
use super::*;
use DatumReference as R;
use serde_json::Value;

fn plane(n: usize) -> R {
    R::Plane { object: id(n) }
}
fn line(i: usize) -> R {
    R::Curve {
        sketch: id(11),
        curve: cid(1000 + i),
    }
}
fn through(i: usize) -> R {
    R::Point {
        sketch: id(11),
        point: SketchPointRef {
            curve: cid(1000 + i),
            at: SketchPointSelector::Start,
        },
    }
}
fn angle(base: R, line: R) -> Result<DatumPlane> {
    Ok(DatumPlane::Angle {
        base,
        line,
        angle: Expression::new("30 deg", 0.)?,
    })
}
fn guide(n: usize, plane: DatumPlane) -> EditChange {
    AddDatumPlane {
        object: id(n),
        name: Some(format!("Support {n}")),
        plane,
    }
}
fn datum(path: &std::path::Path, n: usize) -> Value {
    inspect(path)["datum_planes"]
        .as_array()
        .expect("planes")
        .iter()
        .find(|p| p["object"] == json!(id(n)))
        .expect("named plane")
        .clone()
}
fn normal(result: usize, edge: Projection) -> DatumPlane {
    DatumPlane::Normal {
        curve: R::Model {
            result: id(result),
            entity: edge.entity,
        },
        end: DatumEnd::Start,
    }
}

#[test]
fn edit_and_inspect_round_trip_four_definitions_and_replace_references() -> Result<()> {
    if !ready() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let file = |n| tmp.path().join(format!("{n}.fcad"));
    let [top, bottom, ..] = source(&file(0))?;
    edit(
        &file(0),
        &file(1),
        &[
            guide(41, angle(plane(1), line(0))?),
            guide(
                42,
                DatumPlane::Points {
                    points: Box::new([through(0), through(1), through(2)]),
                },
            ),
            guide(
                43,
                DatumPlane::Midplane {
                    first: plane(41),
                    second: plane(42),
                },
            ),
            guide(44, normal(12, top)),
        ],
        0,
    );
    for (n, kind) in [
        (41, "angle"),
        (42, "points"),
        (43, "midplane"),
        (44, "normal"),
    ] {
        let p = datum(&file(1), n);
        assert_eq!(p["definition"]["kind"], kind);
        assert!(p["computed"]["origin"].is_object());
    }
    assert_eq!(datum(&file(1), 44)["computed"]["origin"]["z"], 10.);
    edit(
        &file(1),
        &file(2),
        &[
            EditChange::constant(
                id(41),
                ExpressionSlot::DatumAngle,
                std::f64::consts::FRAC_PI_2,
            )?,
            SetDatumPlane {
                object: id(44),
                plane: normal(12, bottom),
            },
        ],
        0,
    );
    let tilted = datum(&file(2), 41);
    assert_eq!(tilted["computed"]["normal"]["y"], -1.);
    assert_eq!(datum(&file(2), 44)["computed"]["origin"]["z"], 0.);
    assert_eq!(
        datum(&file(2), 44)["definition"]["curve"]["entity"]["digest"],
        bottom.entity.meaning.digest.to_string()
    );
    Ok(())
}

#[test]
fn refusals_name_the_plane_and_the_measured_cause() -> Result<()> {
    if !ready() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("box.fcad");
    let [top, ..] = source(&path)?;
    let expected = [
        "datum plane ‘Support 41’: the axis is 10 mm from the base plane – choose a line in it.",
        "datum plane ‘Support 41’: the axis is 90° out of parallel with the base plane.",
        concat!(
            "datum plane ‘Support 41’: the three points are collinear ",
            "(third point 0 mm from the line)."
        ),
        "invalid input: Datum plane ‘Support 41’ would create a cycle through ‘Support 41’",
    ];
    for (definition, message) in [
        angle(
            plane(1),
            R::Model {
                result: top.result,
                entity: top.entity,
            },
        )?,
        angle(plane(2), line(1))?,
        DatumPlane::Points {
            points: Box::new([through(0), through(1), through(0)]),
        },
        DatumPlane::Midplane {
            first: plane(1),
            second: plane(41),
        },
    ]
    .into_iter()
    .zip(expected)
    {
        let denied = edit(
            &path,
            &tmp.path().join("failed.fcad"),
            &[guide(41, definition)],
            2,
        );
        assert_eq!(denied["error"]["message"], message);
    }
    Ok(())
}

#[test]
fn a_fillet_consumes_one_edge_and_the_other_still_drives_a_plane_through_rollback() -> Result<()> {
    if !ready() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let file = |n| tmp.path().join(format!("{n}.fcad"));
    let [top, bottom, ..] = source(&file(0))?;
    edit(
        &file(0),
        &file(1),
        &[
            AddFeature {
                object: id(13),
                body: id(10),
                name: Some("Round".into()),
                feature: FeatureAddition::Fillet {
                    edges: vec![top.entity],
                    radius_mm: Expression::constant(1.35)?,
                    variable: None,
                },
            },
            guide(41, normal(13, bottom)),
        ],
        0,
    );
    edit(
        &file(1),
        &file(2),
        &[SetRollback {
            object: id(10),
            feature: Some(id(12)),
        }],
        0,
    );
    assert_eq!(datum(&file(1), 41), datum(&file(2), 41));
    let removed = format!(
        "invalid input: Fillet 'Round' ({}) is referenced by datum plane 'Support 41' ({})",
        id(13),
        id(41)
    );
    let expected = [
        "datum plane ‘Support 41’: the selected edge is missing – replace the reference.",
        "datum plane ‘Support 41’: the supporting operation is suppressed.",
        &removed,
    ];
    for (change, message) in [
        SetDatumPlane {
            object: id(41),
            plane: normal(13, top),
        },
        SetSuppressed {
            object: id(13),
            suppressed: true,
        },
        RemoveObject { object: id(13) },
    ]
    .into_iter()
    .zip(expected)
    {
        let denied = edit(&file(1), &file(3), &[change], 2);
        assert_eq!(denied["error"]["message"], message);
    }
    edit(
        &file(1),
        &file(4),
        &[
            SetDatumPlane {
                object: id(41),
                plane: normal(12, top),
            },
            RemoveObject { object: id(13) },
        ],
        0,
    );
    assert_eq!(datum(&file(4), 41)["computed"]["origin"]["z"], 10.);
    Ok(())
}

#[test]
fn live_depth_edit_and_undo_restore_the_named_plane_and_its_drawing() -> Result<()> {
    if !ready() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("plate.fcad");
    let out = tmp.path().join("placed.fcad");
    let [top, ..] = source(&path)?;
    edit(
        &path,
        &out,
        &[guide(41, normal(12, top)), sketch(42, 41)],
        0,
    );
    let ctx = OperationContext::default();
    let mut live = LiveDocument::open(
        DocumentSession::open_in(tmp.path(), &out, HistoryLimits::default())?,
        OcctKernel::new()?,
        |_, _| unreachable!("no imports"),
        TessellationParams::default(),
        &ctx,
    )?;
    let old = live.session().current().version();
    assert_eq!(
        live.apply(old, vec![depth(12, 22.5)?], &ctx)?
            .commit_step()?,
        StepCommit::Accepted
    );
    for height in [22.5, 10.] {
        if height == 10. {
            live.undo(&ctx)?.commit_step()?;
        }
        let current = live.session().current();
        assert_eq!(datum(current.path(), 41)["computed"]["origin"]["z"], height);
        let scene = live.scene();
        assert_eq!(
            scene.edit_source.as_ref().expect("source").version,
            current.version()
        );
        let drawing = scene
            .sketch_presentations
            .iter()
            .find(|p| p.sketch() == id(42))
            .expect("dependent sketch");
        let (_, f) = scene
            .datum_planes
            .iter()
            .find(|(obj, _)| *obj == id(41))
            .expect("live frame");
        assert_eq!(f.origin().z, height);
        assert_eq!(drawing.plane(), *f);
    }
    assert_eq!(live.session().current().version(), old);
    Ok(())
}
