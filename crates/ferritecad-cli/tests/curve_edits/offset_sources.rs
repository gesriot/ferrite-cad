// SPDX-License-Identifier: MIT
use super::*;
use trimming::saved;

fn radius(c: &SketchCurve) -> f64 {
    match c.geometry {
        SketchGeometry::Circle { radius, .. } | SketchGeometry::Arc { radius, .. } => radius,
        _ => panic!("round curve"),
    }
}

fn check(s: &Sketch, n: usize, gap: f64) {
    for (a, b) in s.curves[..n].iter().zip(&s.curves[n..]) {
        match (&a.geometry, &b.geometry) {
            (SketchGeometry::Line { start: p, end: q }, SketchGeometry::Line { start, end }) => {
                let (x, y) = (q.x - p.x, q.y - p.y);
                for v in [start, end] {
                    let d = (x * (v.y - p.y) - y * (v.x - p.x)) / x.hypot(y);
                    assert!((d + gap).abs() < 1e-7, "{d}, {gap}");
                }
            }
            (SketchGeometry::Arc { center: a, .. }, SketchGeometry::Arc { center: b, .. })
            | (
                SketchGeometry::Circle { center: a, .. },
                SketchGeometry::Circle { center: b, .. },
            ) => {
                assert!((a.x - b.x).hypot(a.y - b.y) < 1e-7);
            }
            _ => panic!("copy kind"),
        }
        if !matches!(a.geometry, SketchGeometry::Line { .. }) {
            assert!(
                (radius(b) - radius(a) - gap).abs() < 1e-7,
                "{:?}, {:?}",
                a.geometry,
                b.geometry
            );
        }
    }
}

fn wall(f: &Drawing, n: usize, side: OffsetSide, distance: f64) -> std::path::PathBuf {
    let path = f.root.path().join("wall.fcad");
    accepted(
        &f.path,
        &path,
        &[EditChange::OffsetCurves {
            sketch: f.sketch,
            curves: (0..n).map(id).collect(),
            side,
            distance,
            keep_distance: Some("Wall".into()),
        }],
    );
    path
}

#[test]
fn native_radius_difference_accepts_units_and_rejects_invalid_operands() -> TestResult {
    if !native() {
        return Ok(());
    }
    let f = drawing(
        vec![
            curve(SketchGeometry::Circle {
                center: point(0., 0.),
                radius: 10.,
            }),
            arc(0., 0., 8., 0., PI),
            line([1., 2.], [3., 4.]),
        ],
        vec![Rule::Radius {
            curve: id(0),
            radius: mm(10.),
        }],
        false,
    );
    let rule = Rule::RadiusDifference {
        source: id(0),
        copy: id(1),
        side: RadiusSide::Smaller,
        distance: mm(2.),
    };
    let mut req = ferritecad_fixtures::edit_request_json(&[EditChange::AddConstraint {
        sketch: f.sketch,
        constraint: SketchConstraint { id: id(41), rule },
    }]);
    let path = f.root.path().join("difference.fcad");
    req["changes"][0]["constraint"]["rule"]["distance"] =
        serde_json::json!({"value":0.125,"unit":"in"});
    response(edit(&f.path, &path, &req), 0);
    let (s, report) = solve_sketch(&saved(&f, &path), f.sketch)?.expect("solve");
    assert!(report.redundant().is_empty());
    assert!((radius(&s.curves[1]) - (10. - 3.175)).abs() < 1e-7);
    let changed = f.root.path().join("literal.fcad");
    accepted(
        &path,
        &changed,
        &[set(&f, ExpressionSlot::Distance { constraint: id(41) }, 4.)],
    );
    let (s, _) = solve_sketch(&saved(&f, &changed), f.sketch)?.expect("solve");
    assert!((radius(&s.curves[1]) - 6.).abs() < 1e-7);
    for (key, value) in [
        ("distance", serde_json::json!({"value":0.,"unit":"mm"})),
        ("distance", serde_json::json!({"value":-1.,"unit":"mm"})),
        ("copy", serde_json::json!(id(0))),
        ("source", serde_json::json!(id(2))),
        ("side", serde_json::json!("left")),
    ] {
        let mut invalid = req.clone();
        invalid["changes"][0]["constraint"]["rule"][key] = value;
        let out = f.root.path().join("rejected.fcad");
        let failure = edit(&f.path, &out, &invalid);
        assert!(!failure.status.success() && !out.exists(), "{failure:?}");
    }
    Ok(())
}

#[test]
fn native_source_circle_changes_preserve_the_signed_difference() -> TestResult {
    if !native() {
        return Ok(());
    }
    for (side, gap) in [(Inward, -2.), (Outward, 2.)] {
        let f = drawing(
            vec![curve(SketchGeometry::Circle {
                center: point(0., 0.),
                radius: 10.,
            })],
            vec![Rule::Radius {
                curve: id(0),
                radius: mm(10.),
            }],
            false,
        );
        let path = wall(&f, 1, side, 2.);
        let s = saved(&f, &path);
        let difference = s.constraints.last().expect("difference");
        assert!(
            matches!(&difference.rule,Rule::RadiusDifference {distance,..} if distance.source=="Wall")
        );
        let info = response(
            crate::cli()
                .arg("inspect")
                .arg(&path)
                .arg("--json")
                .output()?,
            0,
        );
        let row = &info["result"]["sketches"][0]["constraints"][2];
        assert_eq!(row["rule"]["kind"], "radius_difference");
        assert_eq!(row["rule"]["source"], serde_json::json!(id(0)));
        assert_eq!(row["rule"]["copy"], serde_json::json!(s.curves[1].id));
        assert_eq!(
            row["rule"]["side"],
            if gap < 0. { "smaller" } else { "larger" }
        );
        assert_eq!(
            row["label"],
            format!(
                "Radius of Circle 2 is 2 mm {} than Circle 1",
                if gap < 0. { "smaller" } else { "larger" }
            )
        );
        let changed = f.root.path().join("source.fcad");
        accepted(
            &path,
            &changed,
            &[set(&f, ExpressionSlot::Radius { constraint: id(10) }, 12.)],
        );
        let (solved, _) = solve_sketch(&saved(&f, &changed), f.sketch)?.expect("solve");
        assert!((radius(&solved.curves[0]) - 12.).abs() < 1e-7);
        check(&solved, 1, gap);
        let expression = f.root.path().join("expression.fcad");
        accepted(
            &changed,
            &expression,
            &[EditChange::SetExpressionText {
                object: f.sketch,
                slot: ExpressionSlot::Distance {
                    constraint: difference.id,
                },
                source: "Wall * 1.5".into(),
            }],
        );
        let (solved, _) = solve_sketch(&saved(&f, &expression), f.sketch)?.expect("solve");
        check(&solved, 1, 1.5 * gap);
    }
    Ok(())
}

// Alternate a straight edge with a tangent arc. The centres are fixed,
// leaving a radius free for each corner until it gets a dimension.
fn profile(rounded: bool, dimensions: usize) -> Drawing {
    let mut curves = vec![line([0., -10.], [40., -10.])];
    let mut centers = vec![(40., 0.)];
    if rounded {
        curves.extend([
            arc(40., 0., 10., -FRAC_PI_2, 0.),
            line([50., 0.], [50., 20.]),
            arc(40., 20., 10., 0., FRAC_PI_2),
            line([40., 30.], [0., 30.]),
            arc(0., 20., 10., FRAC_PI_2, PI),
            line([-10., 20.], [-10., 0.]),
            arc(0., 0., 10., PI, 3. * FRAC_PI_2),
        ]);
        centers.extend([(40., 20.), (0., 20.), (0., 0.)]);
    } else {
        curves.extend([
            arc(40., 0., 10., -FRAC_PI_2, FRAC_PI_2),
            line([40., 10.], [0., 10.]),
            arc(0., 0., 10., FRAC_PI_2, 3. * FRAC_PI_2),
        ]);
        centers.push((0., 0.));
    }
    let n = curves.len();
    let mut rules: Vec<_> = (0..n)
        .map(|i| {
            Rule::Tangent(SketchTangency::Ends {
                a: at(i, End),
                b: at((i + 1) % n, Start),
            })
        })
        .collect();
    for (i, (x, y)) in centers.into_iter().enumerate() {
        rules.push(fixed(at(2 * i + 1, Center), x, y));
    }
    rules.extend((1..n).step_by(2).take(dimensions).map(|i| Rule::Radius {
        curve: id(i),
        radius: mm(10.),
    }));
    drawing(curves, rules, false)
}

#[test]
fn native_source_dimensions_drive_slot_and_rounded_rectangle() -> TestResult {
    if !native() {
        return Ok(());
    }
    for rounded in [false, true] {
        let f = profile(rounded, 4);
        let original = f.saved();
        let n = original.curves.len();
        let path = wall(&f, n, Inward, 3.);
        for r in [12., 9.] {
            let edits: Vec<_> = original
                .constraints
                .iter()
                .filter(|c| matches!(c.rule, Rule::Radius { .. }))
                .map(|c| set(&f, ExpressionSlot::Radius { constraint: c.id }, r))
                .collect();
            let changed = f.root.path().join(format!("radius-{r}.fcad"));
            accepted(&path, &changed, &edits);
            let (solved, report) = solve_sketch(&saved(&f, &changed), f.sketch)?.expect("solve");
            assert!(report.redundant().is_empty());
            for i in (1..n).step_by(2) {
                assert!((radius(&solved.curves[i]) - r).abs() < 1e-7);
            }
            check(&solved, n, -3.);
        }
    }
    Ok(())
}

#[test]
fn native_source_drag_preserves_slot_and_rounded_rectangle_thickness() -> TestResult {
    if !native() {
        return Ok(());
    }
    for rounded in [false, true] {
        let f = profile(rounded, 0);
        let n = f.saved().curves.len();
        let path = wall(&f, n, Inward, 3.);
        let s = saved(&f, &path);
        let (_, report) = solve_sketch(&s, f.sketch)?.expect("solve");
        assert!(report.redundant().is_empty(), "{report:?}");
        assert_eq!(report.degrees_of_freedom(), n / 2);
        let mut drag = ferritecad_eval::SketchDrag::begin(s, f.sketch, at(0, End))?;
        for y in [-10.2, -11., -12., -9.] {
            let moved = drag.move_to(point(40., y))?;
            assert!((radius(&moved.curves[1]) + y).abs() < 1e-7);
            let SketchGeometry::Line { end, .. } = moved.curves[0].geometry else {
                panic!()
            };
            assert!((end.y - y).abs() < 1e-7);
            check(&moved, n, -3.);
        }
    }
    Ok(())
}

fn resize(path: &Path, value: f64) -> Result<EditChange, Box<dyn std::error::Error>> {
    let parameter = Document::open_read_only(path)?
        .objects()?
        .into_iter()
        .find(|o| matches!(&o.payload, ObjectPayload::Parameter(p) if p.name == "Wall"))
        .expect("Wall");
    Ok(EditChange::SetParameter {
        object: parameter.id,
        expression: format!("{value} mm"),
    })
}

#[test]
fn native_one_source_radius_drives_tangent_profiles() -> TestResult {
    if !native() {
        return Ok(());
    }
    for rounded in [false, true] {
        let f = profile(rounded, 1);
        let original = f.saved();
        let n = original.curves.len();
        let path = wall(&f, n, Inward, 3.);
        let constraint = original.constraints.last().expect("source radius").id;
        for r in [10.5, 12., 9., 20.] {
            let changed = f.root.path().join(format!("radius-{r}.fcad"));
            accepted(
                &path,
                &changed,
                &[set(&f, ExpressionSlot::Radius { constraint }, r)],
            );
            let (s, report) = solve_sketch(&saved(&f, &changed), f.sketch)?.expect("solve");
            assert!(report.redundant().is_empty());
            assert!((radius(&s.curves[1]) - r).abs() < 1e-7);
            check(&s, n, -3.);
        }
        let changed = f.root.path().join("wall-2.fcad");
        accepted(&path, &changed, &[resize(&path, 2.)?]);
        let (s, report) = solve_sketch(&saved(&f, &changed), f.sketch)?.expect("solve");
        assert!(report.redundant().is_empty());
        assert_eq!(&saved(&f, &changed).curves[..n], &original.curves);
        for i in (1..n).step_by(2) {
            assert!((radius(&s.curves[i]) - 10.).abs() < 1e-7);
        }
        check(&s, n, -2.);
    }
    Ok(())
}

#[test]
fn native_a_collapsed_seed_does_not_veto_a_valid_ring() -> TestResult {
    if !native() {
        return Ok(());
    }
    let f = drawing(
        vec![curve(SketchGeometry::Circle {
            center: point(0., 0.),
            radius: 10.,
        })],
        vec![Rule::Radius {
            curve: id(0),
            radius: mm(10.),
        }],
        false,
    );
    let path = wall(&f, 1, Inward, 8.);
    let changed = f.root.path().join("ring.fcad");
    accepted(
        &path,
        &changed,
        &[
            set(&f, ExpressionSlot::Radius { constraint: id(10) }, 20.),
            resize(&path, 15.)?,
        ],
    );
    let (s, _) = solve_sketch(&saved(&f, &changed), f.sketch)?.expect("solve");
    assert!((radius(&s.curves[1]) - 5.).abs() < 1e-7);
    check(&s, 1, -15.);
    Ok(())
}

pub(super) fn tangent(a: SketchPointRef, b: SketchPointRef) -> Rule {
    Rule::Tangent(SketchTangency::Ends { a, b })
}

#[test]
fn native_open_and_mixed_corners_use_independent_line_rules() -> TestResult {
    if !native() {
        return Ok(());
    }
    for closed in [false, true] {
        let mut curves = vec![
            line([0., -10.], [40., -10.]),
            arc(40., 0., 10., -FRAC_PI_2, 0.),
        ];
        let mut rules = vec![
            tangent(at(1, Start), at(0, End)),
            fixed(at(1, Center), 40., 0.),
        ];
        if closed {
            curves.extend([
                line([50., 0.], [50., 20.]),
                line([50., 20.], [0., 20.]),
                line([0., 20.], [0., -10.]),
            ]);
            rules.extend([
                tangent(at(1, End), at(2, Start)),
                join(2, End, 3, Start),
                join(3, End, 4, Start),
                join(4, End, 0, Start),
            ]);
        }
        let n = curves.len();
        let k = rules.len();
        let f = drawing(curves, rules, false);
        let path = wall(&f, n, if closed { Inward } else { Left }, 3.);
        let stored = saved(&f, &path);
        let copied = &stored.constraints[k..];
        assert_eq!(
            copied
                .iter()
                .filter(|c| matches!(c.rule, Rule::Parallel { .. }))
                .count(),
            n - 1
        );
        assert_eq!(
            copied
                .iter()
                .filter(|c| matches!(c.rule, Rule::PointLineDistance { .. }))
                .count(),
            if closed { 2 } else { 0 }
        );
        let changed = f.root.path().join("thin.fcad");
        accepted(&path, &changed, &[resize(&path, 2.)?]);
        for (file, gap) in [(&path, -3.), (&changed, -2.)] {
            let (s, report) = solve_sketch(&saved(&f, file), f.sketch)?.expect("solve");
            assert!(report.redundant().is_empty());
            check(&s, n, gap);
        }
    }
    Ok(())
}

#[test]
fn native_tangent_arcs_share_one_radius_difference() -> TestResult {
    if !native() {
        return Ok(());
    }
    for (x, start, sign) in [(16., PI, 1.), (4., 0., -1.)] {
        let f = drawing(
            vec![
                arc(0., 0., 10., -FRAC_PI_2, 0.),
                arc(x, 0., 6., start, FRAC_PI_2),
            ],
            vec![
                tangent(at(0, End), at(1, Start)),
                fixed(at(0, Center), 0., 0.),
                fixed(at(1, Center), x, 0.),
                Rule::Radius {
                    curve: id(0),
                    radius: mm(10.),
                },
            ],
            false,
        );
        let path = wall(&f, 2, Left, 2.);
        let stored = saved(&f, &path);
        assert_eq!(
            stored
                .constraints
                .iter()
                .filter(|c| matches!(c.rule, Rule::RadiusDifference { .. }))
                .count(),
            1
        );
        let changed = f.root.path().join("new.fcad");
        accepted(
            &path,
            &changed,
            &[
                set(&f, ExpressionSlot::Radius { constraint: id(13) }, 11.),
                resize(&path, 3.)?,
            ],
        );
        for (file, wall) in [(&path, 2.), (&changed, 3.)] {
            let (s, report) = solve_sketch(&saved(&f, file), f.sketch)?.expect("solve");
            assert!(report.redundant().is_empty(), "{report:?}");
            assert!((radius(&s.curves[2]) - radius(&s.curves[0]) + wall).abs() < 1e-7);
            assert!((radius(&s.curves[3]) - radius(&s.curves[1]) - sign * wall).abs() < 1e-7);
        }
    }
    Ok(())
}

#[test]
fn native_smooth_joint_without_tangent_needs_an_explicit_rule() {
    if !native() {
        return;
    }
    let f = drawing(
        vec![
            line([0., -10.], [40., -10.]),
            arc(40., 0., 10., -FRAC_PI_2, 0.),
        ],
        vec![
            join(0, End, 1, Start),
            fixed(at(1, Center), 40., 0.),
            fixed(at(0, Start), 0., -10.),
        ],
        false,
    );
    let path = f.root.path().join("refused.fcad");
    let change = EditChange::OffsetCurves {
        sketch: f.sketch,
        curves: vec![id(0), id(1)],
        side: Left,
        distance: 3.,
        keep_distance: Some("Wall".into()),
    };
    let failure = edit(
        &f.path,
        &path,
        &ferritecad_fixtures::edit_request_json(&[change]),
    );
    assert!(!failure.status.success() && !path.exists());
    assert!(
        String::from_utf8_lossy(&failure.stdout).contains("Add Tangent between Line 1 and Arc 1")
    );
    accepted(&f.path, &path, &[offset(&f, 2, 3., Left)]);
    assert_eq!(&saved(&f, &path).constraints[..3], &f.saved().constraints);
}
