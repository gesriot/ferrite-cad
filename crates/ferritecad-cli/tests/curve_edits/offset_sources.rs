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
fn profile(rounded: bool, dimensioned: bool) -> Drawing {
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
    if dimensioned {
        rules.extend((1..n).step_by(2).map(|i| Rule::Radius {
            curve: id(i),
            radius: mm(10.),
        }));
    }
    drawing(curves, rules, false)
}

#[test]
fn native_source_dimensions_drive_slot_and_rounded_rectangle() -> TestResult {
    if !native() {
        return Ok(());
    }
    for rounded in [false, true] {
        let f = profile(rounded, true);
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
            let (solved, _) = solve_sketch(&saved(&f, &changed), f.sketch)?.expect("solve");
            for i in (1..n).step_by(2) {
                assert!((radius(&solved.curves[i]) - r).abs() < 1e-7);
            }
            check(&solved, n, -3.);
        }
    }
    Ok(())
}
