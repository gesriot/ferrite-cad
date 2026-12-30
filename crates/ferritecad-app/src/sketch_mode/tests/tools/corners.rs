// SPDX-License-Identifier: MIT
use super::*;

#[test]
fn four_corners_keep_dimensions_and_solve_without_redundancy() {
    let mut d = empty();
    d.tool = Tool::Rectangle;
    d.sized_rectangle(point(0., 0.), &["60".into(), "40".into()]);
    let sides = d.state.curves.clone();
    for i in 0..4 {
        let before = d.state.clone();
        d.apply_curve(EditChange::FilletCorner {
            sketch: d.sketch,
            a: P::new(sides[i].id, End),
            b: P::new(sides[(i + 1) % 4].id, Start),
            radius: 5.,
            parameter: Some("Round1".into()),
        })
        .expect("fillet");
        super::super::background::drain(&mut d);
        let after = d.state.clone();
        assert_eq!(
            &after.curves[..4].iter().map(|c| c.id).collect::<Vec<_>>(),
            &sides.iter().map(|c| c.id).collect::<Vec<_>>()
        );
        if ferritecad_eval::solver_available() {
            let report = after.report.as_ref().expect("report");
            assert!(report.redundant().is_empty(), "{report:?}");
            assert_eq!(report.degrees_of_freedom(), 2);
            assert_eq!(
                after
                    .constraints
                    .iter()
                    .filter(|c| matches!(c.rule, R::Distance { .. }))
                    .count(),
                2
            );
        } else {
            assert!(after.constraints.is_empty());
        }
        d.history(true);
        assert_eq!(d.state, before);
        d.history(false);
        assert_eq!(d.state, after);
    }
    if ferritecad_eval::solver_available() {
        let width = d
            .state
            .constraints
            .iter()
            .find(|c| matches!(c.rule, R::Distance { .. }))
            .expect("width")
            .id;
        d.set_value(width, "72.5");
        super::super::background::drain(&mut d);
        let actual = &d.state.curves;
        let G::Line { start, end } = actual[0].geometry else {
            panic!()
        };
        assert!(((end.x - start.x) - 62.5).abs() < 1e-7, "{}", d.message);
        let mut larger = d.state.clone();
        for c in &mut larger.constraints {
            if let R::Radius { radius, .. } = &mut c.rule {
                *radius = size(7.25);
            }
        }
        assert!(d.accept(larger, true), "{}", d.message);
        super::super::background::drain(&mut d);
        assert!(d.message.is_empty(), "{}", d.message);
        let G::Line { start, end } = d.state.curves[0].geometry else {
            panic!()
        };
        assert!(((end.x - start.x) - 58.).abs() < 1e-7);
    }
}

fn rounded(sides: Vec<SketchCurve>, radius: f64) -> Draft {
    let mut d = existing(sides);
    let change = EditChange::FilletCorner {
        sketch: d.sketch,
        a: P::new(d.state.curves[0].id, Start),
        b: P::new(d.state.curves[1].id, Start),
        radius,
        parameter: None,
    };
    d.apply_curve(change)
        .unwrap_or_else(|e| panic!("{e} for {radius} {:?}", d.state.curves));
    if ferritecad_eval::solver_available() {
        let report = d.state.report.as_ref().expect("solver ran");
        assert!(report.redundant().is_empty(), "{report:?}");
    }
    d
}

#[test]
fn rotated_fractional_corners_keep_the_far_ends_and_choose_the_interior_bisector() {
    let mut seed = 42u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(seed) / f64::from(u32::MAX)
    };
    for i in 0..132 {
        let opening = match i {
            0 => 1.,
            1 => 179.,
            2 => -90.,
            _ => next() * 176. + 2.,
        };
        let theta = opening.to_radians();
        let rot = next() * 2. * PI;
        let r = 0.5 + next() * 4.;
        let polar = |a: f64, n: f64| [13.75 + n * a.cos(), -2.35 + n * a.sin()];
        let ray = |a| line(polar(a, 0.), polar(a, 800.125));
        let sides = vec![ray(rot), ray(rot + theta)];
        let d = rounded(sides.clone(), r);
        for (i, c) in sides.iter().enumerate() {
            let G::Line { end: p, .. } = c.geometry else {
                panic!()
            };
            let G::Line { end: q, .. } = d.state.curves[i].geometry else {
                panic!()
            };
            assert!((p.x - q.x).hypot(p.y - q.y) < 1e-7);
        }
        let G::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } = d.state.curves[2].geometry
        else {
            panic!()
        };
        let [x, y] = polar(rot + theta / 2., r / (theta / 2.).sin().abs());
        assert!(
            (x - center.x).hypot(y - center.y) < 1e-7,
            "{opening} {center:?} vs {x} {y}"
        );
        assert!((radius - r).abs() < 1e-7);
        assert!((end_angle - start_angle - theta + PI * theta.signum()).abs() * r < 1e-7);
    }
}

#[test]
fn tangent_contacts_follow_the_near_branch_for_lines_and_arcs_on_either_side() {
    for i in [-1., 0., 1.] {
        for j in [-1., 1.] {
            let a = if i == 0. {
                line([0., 0.], [40., 0.])
            } else {
                curve(G::Arc {
                    center: point(0., 40. * i),
                    radius: 40.,
                    start_angle: -i * FRAC_PI_2,
                    end_angle: 0.,
                })
            };
            let b = curve(G::Arc {
                center: point(40. * j, 0.),
                radius: 40.,
                start_angle: if j > 0. { PI } else { 0. },
                end_angle: FRAC_PI_2,
            });
            for sides in [vec![a.clone(), b.clone()], vec![b.clone(), a.clone()]] {
                let d = rounded(sides, 3.);
                let G::Arc { center, .. } = d.state.curves[2].geometry else {
                    panic!()
                };
                assert!((2.5..3.5).contains(&center.x) && (2.5..3.5).contains(&center.y));
                for c in &d.state.curves[..2] {
                    if let G::Arc { center: o, .. } = c.geometry {
                        let expected = if o.x + o.y > 0. { 37. } else { 43. };
                        assert!(((center.x - o.x).hypot(center.y - o.y) - expected).abs() < 1e-7);
                    }
                }
            }
        }
    }
}

#[test]
fn exhausting_a_side_refuses_atomically_and_names_the_limit() {
    let mut d = existing(vec![line([0., 0.], [30., 0.]), line([0., 0.], [0., 10.])]);
    let before = d.state.clone();
    for radius in [10., 10.00001, 200.] {
        let error = d
            .apply_curve(EditChange::FilletCorner {
                sketch: d.sketch,
                a: P::new(before.curves[0].id, Start),
                b: P::new(before.curves[1].id, Start),
                radius,
                parameter: None,
            })
            .expect_err("no surviving side");
        assert!(error.contains("less than 10 mm"), "{error}");
        assert_eq!(d.state, before);
        assert!(d.undo.is_empty());
    }
    rounded(before.curves, 9.99);
}

#[test]
fn tool_strip_preview_and_clicks_survive_finish() {
    let dir = tempfile::tempdir().expect("form");
    let path = dir.path().join("sheet.fcad");
    Document::create(&path).expect("new").close().expect("save");
    let mut w = open(
        &path,
        if ferritecad_occt::is_available() {
            Drawn::Native
        } else {
            Drawn::Mock
        },
    );
    let mut ui = Ui::new(&mut w);
    start_new(&mut w, &mut ui);
    w.input.frame(([-45.; 3], [45.; 3])).expect("frame");
    w.creates.sketch.viewport.snapping.grid = crate::sketch::grid::Snap::One;
    ui.settle(&mut w);
    let rect = |s| ui.command_rect(s);
    let mut right = 0.;
    for label in [
        "Select",
        "Project",
        "Point",
        "Line",
        "Rectangle",
        "Circle",
        "3-point arc",
        "Center arc",
        "Spline",
        "Slot",
        "Polygon",
        "Trim",
        "Extend",
        "Offset",
        "Fillet",
        "Chamfer",
        "Mirror",
    ] {
        let r = rect(label);
        assert!(
            (r.center().y - rect("Select").center().y).abs() < 3.
                && r.left() >= right
                && r.right() <= 988.
                && r.height() >= 20.
                && r.bottom() < 95.,
            "{label}: {r:?}"
        );
        right = r.right();
    }
    ui.press(&mut w, "Rectangle", false);
    click(&mut w, point(-30., -20.), false);
    click(&mut w, point(30., 20.), false);
    let initial = draft(&w).state.clone();
    ui.press(&mut w, "Chamfer", false);
    ui.press(&mut w, "Two distances", false);
    click(&mut w, point(0., -20.), false);
    click(&mut w, point(30., 0.), false);
    let d = draft(&w);
    assert_eq!(
        d.state.curves[4].geometry,
        G::Line {
            start: point(28., -20.),
            end: point(30., -19.)
        },
        "{}",
        d.message
    );
    ui.press(&mut w, "Undo", true);
    assert_eq!(draft(&w).state, initial);
    ui.press(&mut w, "Fillet", false);
    ui.type_value(&mut w, "5", "4.5");
    for (i, (x, y)) in [(30., -20.), (30., 20.), (-30., 20.), (-30., -20.)]
        .into_iter()
        .enumerate()
    {
        let p = point(x, y);
        let camera = w.input.camera();
        let screen = geometry::screen(camera, SketchPlane::world_xy(), p).expect("screen");
        let editor = &mut w.creates.sketch.viewport;
        editor.pointer(camera, screen, false, false);
        assert!(
            matches!(editor.highlight, Some(G::Arc { radius: 4.5, .. })),
            "{:?} {}",
            editor.highlight,
            editor.status
        );
        click(&mut w, p, false);
        ui.wait_for_solve(&mut w);
        let d = draft(&w);
        assert_eq!(
            d.state
                .curves
                .iter()
                .filter(|c| matches!(c.geometry, G::Arc { .. }))
                .count(),
            i + 1,
            "{}",
            d.message
        );
    }
    assert_eq!(
        draft(&w).state.lengths.len(),
        usize::from(ferritecad_eval::solver_available())
    );
    let request = finish(&mut w, &mut ui);
    if ferritecad_occt::is_available() {
        parity(&mut w, request);
        extrude(&mut w, &mut ui, "3");
        volume(&w, 3. * (2400. - (4. - PI) * 4.5 * 4.5));
    }
}

#[test]
fn third_side_dimension_and_projection_follow_the_virtual_vertex() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    use ferritecad_document::{EntityKind, EntityReference, Projection as Link, ReferenceMeaning};
    let mut guide = line([0., 0.], [-10., 0.]);
    let result = ObjectId::new();
    guide.construction = true;
    guide.projection = Some(Box::new(Link {
        result,
        entity: EntityReference::new(ReferenceMeaning {
            producer: result,
            digest: ferritecad_types::ContentHash::of_bytes(b"reference"),
            kind: EntityKind::Edge,
            selection: ferritecad_document::Selection::One,
        }),
    }));
    let side = line([0., 0.], [-8., -3.]);
    let mut d = existing(vec![
        line([0., 0.], [15., 0.]),
        line([0., 0.], [0., 12.]),
        side.clone(),
        guide.clone(),
    ]);
    let a = P::new(d.state.curves[0].id, Start);
    let b = P::new(d.state.curves[1].id, Start);
    let on_guide = P::new(guide.id, Start);
    d.state.constraints = vec![
        R::Coincident { a, b },
        R::Coincident {
            a,
            b: P::new(side.id, Start),
        },
        R::Coincident { a: b, b: on_guide },
        R::Distance {
            a,
            b: P::new(a.curve, End),
            distance: size(15.),
        },
    ]
    .into_iter()
    .map(|rule| SketchConstraint {
        id: StableEntityId::new(),
        rule,
    })
    .collect();
    d.original
        .as_mut()
        .expect("base")
        .constraints
        .clone_from(&d.state.constraints);
    let sketch = d.sketch;
    let cut = |b| EditChange::FilletCorner {
        sketch,
        a,
        b,
        radius: 3.,
        parameter: None,
    };
    let before = d.state.clone();
    assert!(
        d.apply_curve(cut(on_guide))
            .expect_err("linked")
            .contains("Detach")
    );
    assert_eq!(d.state, before);
    d.apply_curve(cut(b)).expect("corner");
    let s = &d.state;
    assert_eq!(s.curves[2], side);
    assert_eq!(s.curves[3], guide);
    assert!(s.report.as_ref().expect("solve").redundant().is_empty());
    assert!(matches!(s.constraints[2].rule,R::Distance{a,..} if a.curve==s.curves[5].id));
    assert!(matches!(s.curves[5].geometry,G::Point{at} if at.x.hypot(at.y)<1e-7));
}

#[test]
fn a_curve_tangent_at_the_corner_refuses_before_cutting() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    let mut d = existing(vec![
        line([0., 0.], [10., 0.]),
        line([0., 0.], [0., 10.]),
        line([0., 0.], [-6., 0.]),
    ]);
    let [a, b, c] = [0, 1, 2].map(|i| P::new(d.state.curves[i].id, Start));
    d.state.constraints = [
        R::Coincident { a, b },
        R::Tangent(ferritecad_document::SketchTangency::Ends { a, b: c }),
    ]
    .map(|rule| SketchConstraint {
        id: StableEntityId::new(),
        rule,
    })
    .to_vec();
    d.original
        .as_mut()
        .expect("base")
        .constraints
        .clone_from(&d.state.constraints);
    let before = d.state.clone();
    let error = d
        .apply_curve(EditChange::FilletCorner {
            sketch: d.sketch,
            a,
            b,
            radius: 2.,
            parameter: None,
        })
        .expect_err("tangent continuation");
    assert!(
        error.contains("Replace that Tangent with Coincident first"),
        "{error}"
    );
    assert_eq!(d.state, before);
}

#[test]
fn indirect_joint_to_a_third_side_keeps_one_link() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    let mut d = existing(vec![
        line([0., 0.], [10., 0.]),
        line([0., 0.], [0., 10.]),
        line([0., 0.], [-6., -3.]),
    ]);
    let [a, b, c] = [0, 1, 2].map(|i| P::new(d.state.curves[i].id, Start));
    d.state.constraints = [a, b]
        .into_iter()
        .map(|p| SketchConstraint {
            id: StableEntityId::new(),
            rule: R::Coincident { a: p, b: c },
        })
        .collect();
    d.original
        .as_mut()
        .expect("base")
        .constraints
        .clone_from(&d.state.constraints);
    d.apply_curve(EditChange::ChamferCorner {
        sketch: d.sketch,
        a,
        b,
        distance: 2.,
        second: Some(3.),
    })
    .expect("corner");
    assert!(
        d.state
            .report
            .as_ref()
            .expect("solve")
            .redundant()
            .is_empty()
    );
    assert_eq!(
        d.state
            .constraints
            .iter()
            .filter(|r| r.rule.points().contains(&c))
            .count(),
        1
    );
}
