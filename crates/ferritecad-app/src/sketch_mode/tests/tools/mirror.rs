// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::SplinePoint;

fn reflected(mut curves: Vec<SketchCurve>, rules: Vec<R>) -> Draft {
    let mut axis = line([0., -30.], [0., 30.]);
    axis.construction = true;
    let ids = curves.iter().map(|c| c.id).collect();
    curves.push(axis.clone());
    let mut d = existing(curves);
    if ferritecad_eval::solver_available() {
        let fix = |at, y| R::Fixed {
            point: P::new(axis.id, at),
            x: size(0.),
            y: size(y),
        };
        d.state.constraints = rules
            .into_iter()
            .chain([fix(Start, -30.), fix(End, 30.)])
            .map(|rule| SketchConstraint {
                id: StableEntityId::new(),
                rule,
            })
            .collect();
        d.original
            .as_mut()
            .expect("original")
            .constraints
            .clone_from(&d.state.constraints);
        // As on opening a saved drawing, picks refer to the solved angles.
        let (drawing, report) =
            ferritecad_eval::solve_sketch(d.original.as_ref().expect("saved"), d.sketch)
                .expect("initial solve")
                .expect("constrained");
        d.state.curves = drawing.curves;
        d.state.report = Some(report);
    }
    let before = d.state.clone();
    d.apply_curve(EditChange::MirrorCurves {
        sketch: d.sketch,
        curves: ids,
        axis: axis.id,
    })
    .expect("mirror");
    d.changes().expect("Finish can reproduce the mirrored seed");
    let after = d.state.clone();
    if ferritecad_eval::solver_available() {
        let report = after.report.as_ref().expect("solved");
        assert!(report.redundant().is_empty(), "{report:?}");
    } else {
        assert!(after.constraints.is_empty());
    }
    d.history(true);
    assert_eq!(d.state, before);
    d.history(false);
    assert_eq!(d.state, after);
    d
}

fn near(p: Point2, q: Point2) {
    assert!((p.x - q.x).hypot(p.y - q.y) < 1e-7, "{p:?} vs {q:?}");
}

fn drag(d: &Draft, handle: P, target: Point2) -> Sketch {
    let mut gesture = ferritecad_eval::SketchDrag::begin(
        d.state.cut.as_deref().expect("mirrored sketch").clone(),
        d.sketch,
        handle,
    )
    .expect("press");
    gesture.move_to(target).expect("drag")
}

#[test]
fn mirror_links_the_two_sides_through_a_shared_seam() {
    let side = line([0., -10.], [15., -10.]);
    let d = reflected(vec![side.clone()], vec![]);
    let G::Line { start, end } = d.state.curves[2].geometry else {
        panic!()
    };
    near(start, point(0., -10.));
    near(end, point(-15., -10.));
    if ferritecad_eval::solver_available() {
        let moved = drag(&d, P::new(side.id, End), point(18., -9.));
        let G::Line { start, end } = moved.curves[2].geometry else {
            panic!()
        };
        near(end, point(-18., -9.));
        near(start, point(0., -10.));
        let seam = drag(&d, P::new(side.id, Start), point(3., -6.));
        let G::Line { start: a, .. } = seam.curves[0].geometry else {
            panic!()
        };
        let G::Line { start: b, .. } = seam.curves[2].geometry else {
            panic!()
        };
        near(a, b);
        assert!(a.x.abs() < 1e-7);
    }
}

#[test]
fn arc_radii_follow_the_source_through_a_semicircle() {
    for (x, a, b) in [
        (10., -FRAC_PI_2, FRAC_PI_2),
        (0., FRAC_PI_2, -FRAC_PI_2),
        (12., 0.7, -0.4),
    ] {
        let arc = curve(G::Arc {
            center: point(x, 0.),
            radius: 4.,
            start_angle: a,
            end_angle: b,
        });
        let d = reflected(vec![arc.clone()], vec![]);
        let G::Arc {
            center,
            start_angle,
            end_angle,
            ..
        } = d.state.curves[2].geometry
        else {
            panic!()
        };
        near(center, point(-x, 0.));
        assert!((end_angle - start_angle + b - a).abs() < 1e-7);
        if ferritecad_eval::solver_available() {
            let moved = drag(
                &d,
                P::new(arc.id, End),
                point(x + 4. * b.cos() + 1., 4. * b.sin() + 1.),
            );
            let G::Arc {
                center: p,
                radius: r,
                ..
            } = moved.curves[0].geometry
            else {
                panic!()
            };
            let G::Arc {
                center: q,
                radius: s,
                ..
            } = moved.curves[2].geometry
            else {
                panic!()
            };
            near(q, point(-p.x, p.y));
            assert!((r - s).abs() < 1e-7);
        }
    }
}

#[test]
fn holes_follow_the_centre_and_radius() {
    let circle = curve(G::Circle {
        center: point(9., 3.),
        radius: 2.,
    });
    let mut d = reflected(
        vec![circle.clone()],
        vec![R::Radius {
            curve: circle.id,
            radius: size(2.),
        }],
    );
    let G::Circle { center, .. } = d.state.curves[2].geometry else {
        panic!()
    };
    near(center, point(-9., 3.));
    if ferritecad_eval::solver_available() {
        let moved = drag(&d, P::new(circle.id, Center), point(12., 6.));
        let G::Circle { center, .. } = moved.curves[2].geometry else {
            panic!()
        };
        near(center, point(-12., 6.));
        d.set_value(d.state.constraints[0].id, "3.125");
        let G::Circle { radius, .. } = d.state.curves[2].geometry else {
            panic!()
        };
        assert!((radius - 3.125).abs() < 1e-7, "{}", d.message);
    }
}

#[test]
fn spline_points_have_new_ids_and_drag_in_pairs() {
    let mut source = curve(G::Spline {
        closed: false,
        points: [point(0., 0.), point(8., 4.), point(4., 8.), point(0., 10.)]
            .map(|at| SplinePoint {
                id: StableEntityId::new(),
                at,
            })
            .to_vec(),
    });
    source.construction = true;
    let d = reflected(vec![source.clone()], vec![]);
    let copy = &d.state.curves[2];
    assert!(copy.construction);
    let G::Spline { points: a, .. } = &source.geometry else {
        panic!()
    };
    let G::Spline { points: b, .. } = &copy.geometry else {
        panic!()
    };
    for (u, v) in a.iter().zip(b) {
        assert_ne!(u.id, v.id);
        near(v.at, point(-u.at.x, u.at.y));
    }
    if ferritecad_eval::solver_available() {
        let moved = drag(
            &d,
            P::new(source.id, SketchPointSelector::SplinePoint(a[1].id)),
            point(9., 5.),
        );
        let G::Spline { points, .. } = &moved.curves[2].geometry else {
            panic!()
        };
        near(points[1].at, point(-9., 5.));
    }
}

#[test]
fn half_flange_in_the_window_matches_the_cli_and_drag_moves_the_other_hole() {
    use super::super::{dragging, window::version};
    let mut axis = line([0., -18.], [0., 18.]);
    axis.construction = true;
    let sources = vec![
        line([0., -10.], [15., -10.]),
        line([15., -10.], [15., 10.]),
        line([15., 10.], [0., 10.]),
        curve(G::Circle {
            center: point(8., 0.),
            radius: 2.,
        }),
        axis.clone(),
    ];
    let hole = sources[3].id;
    let ids = sources[..4].iter().map(|c| c.id).collect();
    let mut f = fixtures::Drawing::new(sources, false);
    let solver = ferritecad_eval::solver_available();
    let kernel = ferritecad_occt::is_available();
    if solver {
        let mut changes: Vec<_> = [(Start, -18.), (End, 18.)]
            .into_iter()
            .map(|(at, y)| EditChange::AddConstraint {
                sketch: f.sketch,
                constraint: SketchConstraint {
                    id: StableEntityId::new(),
                    rule: R::Fixed {
                        point: P::new(axis.id, at),
                        x: size(0.),
                        y: size(y),
                    },
                },
            })
            .collect();
        changes.push(EditChange::AddConstraint {
            sketch: f.sketch,
            constraint: SketchConstraint {
                id: StableEntityId::new(),
                rule: R::Radius {
                    curve: hole,
                    radius: size(2.),
                },
            },
        });
        f.doc.write_changes(&changes).expect("axis");
    }
    let mut w = open(&f.path, if kernel { Drawn::Native } else { Drawn::Mock });
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    let mut ui = Ui::new(&mut w);
    let original = draft(&w).state.clone();
    ui.settle(&mut w);
    let rect = |s| ui.command_rect(s);
    assert!(
        (rect("Mirror").center().y - rect("Trim").center().y).abs() < 3.,
        "{:?}",
        rect("Mirror")
    );
    ui.press(&mut w, "Mirror", false);
    for (x, y) in [(8., -10.), (15., 0.), (8., 10.), (10., 0.)] {
        click(&mut w, point(x, y), false);
    }
    ui.press(&mut w, "Choose axis", false);
    click(&mut w, point(0., 0.), false);
    let d = draft(&w);
    assert_eq!(d.tool, Tool::Select, "{}", d.message);
    let result = d.state.clone();
    assert_eq!(result.curves.iter().filter(|c| !c.construction).count(), 8);
    if solver {
        assert!(
            result
                .report
                .as_ref()
                .expect("report")
                .redundant()
                .is_empty()
        );
    }
    ui.press(&mut w, "Undo", true);
    assert_eq!(draft(&w).state, original);
    ui.press(&mut w, "Redo", true);
    assert_eq!(draft(&w).state, result);
    if kernel {
        let other = f.root.path().join("reflected.fcad");
        cli::cli_edit(
            &f.path,
            &other,
            version(&w),
            &[EditChange::MirrorCurves {
                sketch: f.sketch,
                curves: ids,
                axis: axis.id,
            }],
        );
        let doc = Document::open_read_only(other).expect("CLI file");
        let ObjectPayload::Sketch(peer) =
            doc.object(f.sketch).expect("object").expect("row").payload
        else {
            panic!()
        };
        assert_eq!(peer.curves.len(), result.curves.len());
        for (a, b) in peer.curves.iter().zip(&result.curves) {
            assert_eq!((&a.geometry, a.construction), (&b.geometry, b.construction));
        }
    }
    if solver {
        w.creates.sketch.viewport.snapping.grid = crate::sketch::grid::Snap::Off;
        dragging::press(&mut w, point(8., 0.));
        let target = dragging::movement(&mut w, point(10., 3.));
        dragging::frame(&mut w);
        dragging::release(&mut w);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while w.creates.sketch.viewport.gesture.is_some() {
            assert!(std::time::Instant::now() < deadline, "drag timed out");
            dragging::frame(&mut w);
        }
        let d = draft(&w);
        let G::Circle { center, .. } = d.state.curves[8].geometry else {
            panic!()
        };
        near(center, point(-target.x, target.y));
    }
    if kernel {
        let request = finish(&mut w, &mut ui);
        parity(&mut w, request);
        extrude(&mut w, &mut ui, "4");
        volume(&w, 4. * (600. - 8. * PI));
    }
}

#[test]
fn clamped_spline_reflects_its_tangent_when_selected_alone() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    let points = [point(3., 0.), point(7., 3.), point(10., 1.)]
        .map(|at| SplinePoint {
            id: StableEntityId::new(),
            at,
        })
        .to_vec();
    let first = points[0].id;
    let spline = curve(G::Spline {
        closed: false,
        points,
    });
    let side = line([1., 0.], [3., 0.]);
    let mut axis = line([0., -15.], [0., 15.]);
    axis.construction = true;
    let mut d = existing(vec![spline.clone(), side.clone(), axis.clone()]);
    let joint = Contact::SplineEnd {
        spline: P::new(spline.id, SketchPointSelector::SplinePoint(first)),
        neighbour: P::new(side.id, End),
    };
    d.state.constraints.push(SketchConstraint {
        id: StableEntityId::new(),
        rule: R::Tangent(joint),
    });
    d.original
        .as_mut()
        .expect("base")
        .constraints
        .clone_from(&d.state.constraints);
    d.apply_curve(EditChange::MirrorCurves {
        sketch: d.sketch,
        curves: vec![spline.id],
        axis: axis.id,
    })
    .expect("mirror spline");
    assert!(d.state.curves[4].construction);
    let fit = |c: &SketchCurve| {
        c.fit_spline(&d.state.curves, &d.state.constraints, 1e-7)
            .expect("fit")
    };
    let orig = fit(&spline);
    let copy = fit(&d.state.curves[3]);
    for (p, q) in orig.spans.iter().flatten().zip(copy.spans.iter().flatten()) {
        near(*q, point(-p.x, p.y));
    }
    assert!(
        d.state
            .report
            .as_ref()
            .expect("solved")
            .redundant()
            .is_empty()
    );
}

#[test]
fn inclined_axis_reuses_points_and_never_mirrors_the_axis_or_a_repeated_pick() {
    let axis = line([2., 4.], [12., 14.]);
    let seam = curve(G::Point { at: point(5., 7.) });
    let free = curve(G::Point { at: point(6., 9.) });
    let mut d = existing(vec![seam.clone(), free.clone(), axis.clone()]);
    let before = d.state.clone();
    for curves in [vec![axis.id], vec![seam.id], vec![free.id, free.id], vec![]] {
        assert!(
            d.apply_curve(EditChange::MirrorCurves {
                sketch: d.sketch,
                curves,
                axis: axis.id
            })
            .is_err()
        );
        assert!(d.undo.is_empty());
        assert_eq!(d.state, before);
    }
    d.apply_curve(EditChange::MirrorCurves {
        sketch: d.sketch,
        curves: vec![seam.id, free.id],
        axis: axis.id,
    })
    .expect("reflect");
    assert_eq!(d.state.curves.len(), 4);
    let G::Point { at } = d.state.curves[3].geometry else {
        panic!()
    };
    near(at, point(7., 8.));
}
