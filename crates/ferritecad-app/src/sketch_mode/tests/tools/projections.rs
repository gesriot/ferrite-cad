// SPDX-License-Identifier: MIT
use super::*;
use crate::Hovered;
use ferritecad_document::{
    DatumPlane, EntityKind, FeatureAddition, Projection as Link, SolidOperation,
};
use ferritecad_fixtures::result_sets::extrusion;
use ferritecad_kernel::{GeometryKernel, SubShapeKind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, Transform};
use ferritecad_ui::ModelEdit;
use ferritecad_viewport::RenderSnapshot;
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use crate::projection_model::{add, base, block, cid, depth, id, link, sketch};

fn editor(w: &mut Window) -> &mut Editor {
    &mut w.creates.sketch.viewport
}

fn settle(w: &mut Window, ui: &Ui) {
    let start = Instant::now();
    loop {
        w.creates.sketch.viewport.check_links(&w.sessions, &ui.ctx);
        if !editor(w).links.busy() {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "owner did not reply"
        );
        std::thread::yield_now();
    }
}

fn shown(file: &Path) -> (Window, Ui, RenderSnapshot) {
    let mut w = open(file, Drawn::Native);
    let picture = w.picture(file).expect("picture").snapshot;
    enter(&mut w, id(31), ModelEdit::Sketch);
    let ui = Ui::new(&mut w);
    settle(&mut w, &ui);
    (w, ui, picture)
}

fn edge(snapshot: &RenderSnapshot, test: impl Fn([f32; 3], [f32; 3]) -> bool) -> Hovered {
    for ordinal in 0..snapshot.edge_count() {
        let e = snapshot.edge_of(0, ordinal).expect("one body");
        let (a, b) = snapshot.bounds_of_edge(e).expect("edge bounds");
        if test(a, b) {
            return Hovered::Edge(e);
        }
    }
    panic!("missing edge")
}

fn front(snapshot: &RenderSnapshot, z: f32) -> Hovered {
    edge(snapshot, |a, b| {
        a[1] == 10. && a[2] == z && b[2] == z && a[0] < b[0]
    })
}

fn send(w: &mut Window, ui: &Ui, picture: &RenderSnapshot, hit: Hovered) {
    assert!(editor(w).projecting());
    assert_eq!(
        w.creates
            .sketch
            .viewport
            .project_hover(&w.sessions, &ui.ctx, &w.scene, picture, hit),
        hit
    );
    w.creates
        .sketch
        .viewport
        .project_click(&w.sessions, &w.scene, picture, Ok(hit), &ui.ctx);
}

fn step(w: &mut Window, ui: &mut Ui) {
    let next = draft(w).state.clone();
    let prev = draft(w).undo.last().expect("one step").clone();
    ui.press(w, "Undo", true);
    assert_eq!(draft(w).state, prev);
    ui.press(w, "Redo", true);
    assert_eq!(draft(w).state, next);
}

fn project(w: &mut Window, ui: &mut Ui, picture: &RenderSnapshot, hit: Hovered) -> SketchCurve {
    let count = draft(w).undo.len();
    send(w, ui, picture, hit);
    settle(w, ui);
    assert_eq!(draft(w).undo.len(), count + 1, "{}", draft(w).message);
    step(w, ui);
    let curve = draft(w).state.curves.last().expect("added").clone();
    assert!(curve.construction && curve.projection.is_some());
    send(w, ui, picture, hit);
    settle(w, ui);
    assert_eq!(draft(w).undo.len(), count + 1, "no second curve");
    assert_eq!(draft(w).state.selected, [Selection::Curve(curve.id)]);
    curve
}

fn plate(file: &Path, rounded: bool) -> Result<()> {
    let mut doc = base(file)?;
    doc.write_changes(&block(10, 0., 23.625, 14.125)?)?;
    let mut kernel = OcctKernel::new()?;
    let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &Default::default())?;
    let top = built.topology().features[&id(12)]
        .topology
        .entities(SubShapeKind::Edge)
        .find_map(|e| {
            let [a, b] = kernel.analytic_edge(e).ok()?.ends;
            [kernel.vertex_point(a).ok()?, kernel.vertex_point(b).ok()?]
                .iter()
                .all(|p| p.y == 10. && p.z == 14.125)
                .then(|| link(&built, 12, e))
        })
        .expect("front");
    built.release_all(&mut kernel);
    let edges = vec![top.entity];
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(2),
            name: Some("Front".into()),
            plane: DatumPlane::Fixed {
                placement: Transform::from_rows([
                    [1., 0., 0., 0.],
                    [0., 0., -1., 10.],
                    [0., 1., 0., 0.],
                ])?,
            },
        },
        sketch(31, 2),
        EditChange::AddFeature {
            object: id(13),
            body: id(10),
            name: Some(if rounded { "Round" } else { "Bevel" }.into()),
            feature: if rounded {
                FeatureAddition::Fillet {
                    edges,
                    radius_mm: size(1.375),
                    variable: None,
                }
            } else {
                FeatureAddition::Chamfer {
                    edges,
                    distance_mm: size(0.875),
                }
            },
        },
    ])?;
    if rounded {
        // The saved edge disappeared at the round. A second solid uses the
        // sketch so recovery must rebuild more than the drawing.
        let missing = Link {
            result: id(13),
            ..top
        };
        let mut circle = curve(G::Circle {
            center: point(6.25, 8.25),
            radius: 1.375,
        });
        circle.id = cid(400);
        doc.write_changes(&[
            add(
                31,
                300,
                missing,
                line([0., 14.125], [23.625, 14.125]).geometry,
                true,
            ),
            EditChange::AddCurve {
                sketch: id(31),
                curve: circle,
            },
            EditChange::AddBody {
                object: id(40),
                name: None,
                feature_object: id(42),
                feature_name: None,
                feature: extrusion(id(31), SolidOperation::NewBody, 4.)?,
            },
        ])?;
    }
    doc.close()
}

#[test]
fn tab_local_read_cannot_outlive_cancel_history_or_close() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let a = tmp.path().join("a.fcad");
    let b = tmp.path().join("b.fcad");
    plate(&a, false)?;
    plate(&b, false)?;
    let (mut w, mut ui, picture) = shown(&a);
    let tab = w.sessions.tab();
    let hit = front(&picture, 13.25);
    ui.press(&mut w, "Project", false);
    // Hold the owner before it can start reading. Cancel must not wait for it.
    let (release, wait) = std::sync::mpsc::channel();
    let (owner, snapshot) = w.sessions.switch_picture().expect("owner");
    owner.inspect(
        snapshot.version(),
        move |_, _| {
            wait.recv_timeout(Duration::from_secs(10)).expect("release");
            Ok(())
        },
        |_| {},
    );
    send(&mut w, &ui, &picture, hit);
    let pending = Arc::downgrade(editor(&mut w).links.pending.as_ref().expect("reading"));
    ui.press(&mut w, "Cancel", false);
    assert!(pending.upgrade().is_none());
    release.send(()).expect("responsive");
    enter(&mut w, id(31), ModelEdit::Sketch);
    ui.press(&mut w, "Project", false);
    send(&mut w, &ui, &picture, hit);
    editor(&mut w).history(true);
    settle(&mut w, &ui);
    assert!(draft(&w).state.curves.is_empty());
    send(&mut w, &ui, &picture, hit);
    w.open(&b);
    assert!(!editor(&mut w).active());
    let other = w.sessions.tab();
    w.switch(tab);
    settle(&mut w, &ui);
    assert_eq!(draft(&w).state.curves.len(), 1);
    send(&mut w, &ui, &picture, front(&picture, 0.));
    let pending = Arc::downgrade(editor(&mut w).links.pending.as_ref().expect("reading"));
    w.switch(other);
    w.close(tab)?;
    assert!(pending.upgrade().is_none());
    Ok(())
}

#[test]
fn lost_round_can_be_replaced_detached_or_deleted() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("round.fcad");
    plate(&path, true)?;
    for action in ["Replace…", "Detach", "Delete"] {
        let (mut w, mut ui, picture) = shown(&path);
        let words = text(&ui.settle(&mut w));
        for expected in [
            "Lost projections (1)",
            "Top edge of Extrude #1 · Line 3 – missing",
            "did not rebuild",
            "Finish",
        ] {
            assert!(
                words.iter().any(|s| s.contains(expected)),
                "{expected} in {words:?}"
            );
        }
        ui.press(&mut w, action, false);
        if action == "Replace…" {
            send(&mut w, &ui, &picture, front(&picture, 12.75));
            settle(&mut w, &ui);
        }
        step(&mut w, &mut ui);
        let request = finish(&mut w, &mut ui);
        assert!(
            matches!(&request.changes[..],
          [EditChange::ReplaceProjection{curve,..}|EditChange::DetachProjection{curve,..}|EditChange::RemoveCurve{curve,..}]
          if *curve == cid(300)),
            "{:?}",
            request.changes
        );
        parity(&mut w, request);
        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(
            source.unbuilt_statuses.is_empty(),
            "{:?}",
            source.unbuilt_statuses
        );
    }
    Ok(())
}

fn cut(w: &mut Window, profile: ObjectId, distance: f64) -> Result<()> {
    let snapshot = w.sessions.export_source().expect("model");
    parity(
        w,
        EditRequest {
            source: snapshot.path().to_owned(),
            expected: snapshot.version(),
            destination: Default::default(),
            changes: vec![EditChange::AddFeature {
                object: id(14),
                body: id(10),
                name: Some("Pocket".into()),
                feature: extrusion(profile, SolidOperation::Cut, distance)?,
            }],
        },
    );
    Ok(())
}

#[test]
fn bevel_drives_five_mm_hole_after_finish() -> Result<()> {
    if !solver() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("plate.fcad");
    plate(&path, false)?;
    let (mut w, mut ui, picture) = shown(&path);
    w.creates.sketch.viewport.snapping.grid = crate::sketch::grid::Snap::Off;
    ui.press(&mut w, "Project", false);
    let top = project(&mut w, &mut ui, &picture, front(&picture, 13.25));
    let words = text(&ui.settle(&mut w));
    let entity = top.projection.as_ref().expect("projection").entity;
    let name = w
        .scene
        .edit_source
        .as_ref()
        .expect("source")
        .model_tree
        .labels
        .reference(entity);
    assert!(
        name.contains("Bevel") && !name.contains("missing"),
        "{name}"
    );
    assert!(
        words.iter().any(|s| s == &name
            || s.split_once('…')
                .is_some_and(|(start, end)| !start.is_empty()
                    && !end.is_empty()
                    && name.starts_with(start)
                    && name.ends_with(end))),
        "{name} in {words:?}"
    );
    w.input
        .frame(([0., 8., 4.], [16., 12., 16.]))
        .expect("frame the hole");
    ui.press(&mut w, "Circle", false);
    click(&mut w, point(6.25, 9.25), false);
    click(&mut w, point(7.625, 9.25), false);
    ui.press(&mut w, "Select", false);
    click(&mut w, point(6.25, 9.25), false);
    click(&mut w, point(11., 13.25), true);
    press_rule(&mut ui, &mut w, "Distance");
    step(&mut w, &mut ui);
    let c = draft(&w)
        .state
        .constraints
        .last()
        .expect("distance")
        .clone();
    assert!(
        matches!(c.rule, R::PointLineDistance{line,..} if line==top.id),
        "{:?}",
        draft(&w).state
    );
    ui.replace_dimension_text(&mut w, "5");
    ui.press(&mut w, "Set", false);
    step(&mut w, &mut ui);
    let G::Circle { center, radius } = draft(&w).state.curves[1].geometry else {
        panic!("hole")
    };
    assert!((center.y - 8.25).abs() < 1e-7);
    ui.press(&mut w, "Project", false);
    let left = edge(&picture, |a, b| {
        a[0] == 0. && b[0] == 0. && a[1] == 10. && b[1] == 10. && b[2] > a[2]
    });
    project(&mut w, &mut ui, &picture, left);
    ui.press(&mut w, "Select", false);
    click(&mut w, center, false);
    click(&mut w, point(0., 9.), true);
    press_rule(&mut ui, &mut w, "Distance");
    ui.replace_dimension_text(&mut w, "6.25");
    ui.press(&mut w, "Set", false);
    click(&mut w, point(6.25 + radius, 8.25), false);
    press_rule(&mut ui, &mut w, "Radius");
    click(&mut w, point(10., 13.25), false);
    let before = draft(&w).state.clone();
    ui.press(&mut w, "Replace…", false);
    send(
        &mut w,
        &ui,
        &picture,
        edge(&picture, |a, b| {
            a[2] == 14.125 && b[2] == 14.125 && a[0] < b[0] && a[1] > 0.
        }),
    );
    settle(&mut w, &ui);
    assert_eq!(draft(&w).state.constraints, before.constraints);
    assert_eq!(draft(&w).state.curves[0].id, top.id);
    assert_ne!(
        draft(&w).state.curves[0].projection,
        top.projection,
        "{}",
        draft(&w).message
    );
    step(&mut w, &mut ui);
    ui.press(&mut w, "Undo", true);
    assert_eq!(draft(&w).state, before);
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
    cut(&mut w, id(31), 10.)?;
    let mut previous = None;
    for i in 1..=6 {
        let height = 14.125 + 2.71 * (i as f64 * 0.811).sin();
        let snapshot = w.sessions.export_source().expect("model");
        let changes = vec![depth(12, height)?];
        let peer = tmp.path().join(format!("peer{i}.fcad"));
        cli::cli_edit(snapshot.path(), &peer, snapshot.version(), &changes);
        let request = EditRequest {
            source: snapshot.path().into(),
            expected: snapshot.version(),
            destination: Default::default(),
            changes,
        };
        assert!(apply(&mut w, request), "{}", w.sessions.status);
        let published = w.sessions.export_path().expect("saved");
        for file in [published, peer] {
            let doc = Document::open_read_only(&file)?;
            let mut kernel = OcctKernel::new()?;
            let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &Default::default())?;
            assert!(built.all_built(), "{:?}", built.report());
            let curves = built.sketch_presentation(id(31)).expect("rebuilt").curves();
            let G::Circle { center: new, .. } = curves[1].geometry() else {
                panic!("hole")
            };
            assert!(
                (new.y - (height - 0.875 - 5.)).abs() < 1e-7 && (new.x - 6.25).abs() < 1e-7,
                "height {height}, centre {new:?}"
            );
            let expected =
                23.625 * (height * 10. - 0.875 * 0.875 / 2.) - PI * radius * radius * 10.;
            let actual = kernel.shape_stats(built.shape(id(14)).expect("cut"))?.1;
            assert!((actual - expected).abs() < expected * 1e-7);
            let names = built.topology().features[&id(14)]
                .bindings
                .keys()
                .copied()
                .collect::<Vec<_>>();
            if let Some(old) = &previous {
                assert_eq!(&names, old);
            }
            previous = Some(names);
            built.release_all(&mut kernel);
        }
    }
    Ok(())
}

#[test]
fn pocket_perimeter_as_four_profile_edges_and_a_deeper_cut() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("stock.fcad");
    let mut doc = base(&path)?;
    doc.write_changes(&block(10, 0., 20.25, 9.125)?)?;
    doc.write_changes(&[
        EditChange::AddSketch {
            object: id(21),
            name: None,
            sketch: ferritecad_fixtures::result_sets::rectangle(id(1), [2., 2.], [17., 8.])?,
        },
        EditChange::AddFeature {
            object: id(13),
            body: id(10),
            name: None,
            feature: extrusion(id(21), SolidOperation::Cut, 1.25)?,
        },
    ])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let picture = w.picture(&path)?.snapshot;
    let mut ui = Ui::new(&mut w);
    start_new(&mut w, &mut ui);
    let profile = draft(&w).sketch;
    ui.press(&mut w, "Project", false);
    let vertex = project(
        &mut w,
        &mut ui,
        &picture,
        Hovered::Vertex(picture.vertex_of(0, 0).expect("vertex")),
    );
    assert!(matches!(vertex.geometry, G::Point { .. }));
    assert_eq!(
        vertex.projection.expect("projected").entity.meaning.kind,
        EntityKind::Vertex
    );
    ui.press(&mut w, "Delete", false);
    step(&mut w, &mut ui);
    for (start, vertical) in [
        ((2., 2.), false),
        ((17., 2.), true),
        ((2., 8.), false),
        ((2., 2.), true),
    ] {
        let hit = edge(&picture, |a, b| {
            a[2] == 0. && b[2] == 0. && (a[0], a[1]) == start && (a[0] == b[0]) == vertical
        });
        project(&mut w, &mut ui, &picture, hit);
        // Change the projection checkbox in the fields, not the selection tool.
        ui.press(&mut w, "Construction", false);
        step(&mut w, &mut ui);
    }
    assert!(draft(&w).state.curves.iter().all(|c| !c.construction));
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
    cut(&mut w, profile, 3.5)?;
    volume(&w, 20.25 * 10. * 9.125 - 15. * 6. * 3.5);
    Ok(())
}

#[test]
fn projected_boundary_guides_trim_extend_and_offset() -> Result<()> {
    if !solver() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("tools.fcad");
    plate(&path, false)?;
    let (mut w, mut ui, picture) = shown(&path);
    w.creates.sketch.viewport.snapping.grid = crate::sketch::grid::Snap::Off;
    ui.press(&mut w, "Project", false);
    let top = project(&mut w, &mut ui, &picture, front(&picture, 13.25));
    for (tool, end, at) in [("Extend", 9., 8.), ("Trim", 17., 16.)] {
        ui.press(&mut w, "Line", false);
        click(&mut w, point(6., 2.), false);
        click(&mut w, point(6., end), false);
        ui.press(&mut w, tool, false);
        click(&mut w, point(6., at), false);
        assert_eq!(draft(&w).message, "Removed: Vertical on Line 2");
        step(&mut w, &mut ui);
        let G::Line { end, .. } = draft(&w).state.curves[1].geometry else {
            panic!("line")
        };
        assert!((end.y - 13.25).abs() < 1e-7);
        assert_eq!(draft(&w).state.curves[0], top);
        ui.press(&mut w, "Undo", true);
        ui.press(&mut w, "Undo", true);
    }
    ui.press(&mut w, "Offset", false);
    click(&mut w, point(8., 13.25), false);
    click(&mut w, point(8., 10.), false);
    step(&mut w, &mut ui);
    let curves = &draft(&w).state.curves;
    assert_eq!(curves.len(), 2, "{}", draft(&w).message);
    assert_eq!(curves[0], top);
    assert!(curves[1].projection.is_none());
    let G::Line { start, end } = curves[1].geometry else {
        panic!("offset")
    };
    assert_eq!((start.y, end.y), (12.25, 12.25));
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
    Ok(())
}

#[test]
fn cyclic_source_and_perpendicular_edges_do_not_edit_the_drawing() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("source.fcad");
    plate(&path, false)?;
    let (mut w, mut ui, picture) = shown(&path);
    ui.press(&mut w, "Project", false);
    send(
        &mut w,
        &ui,
        &picture,
        edge(&picture, |a, b| a[0] == b[0] && a[2] == b[2] && a[1] < b[1]),
    );
    settle(&mut w, &ui);
    assert!(
        draft(&w).message.contains("perpendicular"),
        "{}",
        draft(&w).message
    );
    assert!(draft(&w).undo.is_empty());
    ui.press(&mut w, "Cancel", false);
    enter(&mut w, id(11), ModelEdit::Sketch);
    ui.press(&mut w, "Project", false);
    let hit = front(&picture, 13.25);
    assert_eq!(
        w.creates
            .sketch
            .viewport
            .project_hover(&w.sessions, &ui.ctx, &w.scene, &picture, hit),
        Hovered::Nothing
    );
    w.creates
        .sketch
        .viewport
        .project_click(&w.sessions, &w.scene, &picture, Ok(hit), &ui.ctx);
    assert!(draft(&w).message.contains("depends on this sketch"));
    assert!(draft(&w).undo.is_empty());
    Ok(())
}

#[test]
fn fractional_links_support_tangent_ends_concentric_circles_and_point_rules() {
    use SketchPointSelector::At;
    use ferritecad_document::{EntityReference, ReferenceMeaning};
    if !solver() {
        return;
    }
    let mut seed = 13871_u32;
    let mut fraction = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(seed) / f64::from(u32::MAX)
    };
    for i in 0..20 {
        let center = point(14. + fraction(), -8. + fraction());
        let radius = 3. + fraction();
        let start_angle = fraction();
        let end_angle = start_angle + if i % 2 == 0 { 1.7 } else { -4.3 };
        let end = geometry::polar(center, radius, end_angle);
        let free = point(center.x + 0.1, center.y - 0.2);
        for (fixed, at, mobile, which, button, target) in [
            (
                G::Point { at: center },
                At,
                G::Point { at: free },
                At,
                rules::Button::Coincident,
                center,
            ),
            (
                G::Line { start: center, end },
                Start,
                G::Point { at: free },
                At,
                rules::Button::Coincident,
                center,
            ),
            (
                G::Circle { center, radius },
                Center,
                G::Circle {
                    center: free,
                    radius: 1.,
                },
                Center,
                rules::Button::Coincident,
                center,
            ),
            (
                G::Arc {
                    center,
                    radius,
                    start_angle,
                    end_angle,
                },
                End,
                G::Line {
                    start: point(end.x + 0.1, end.y - 0.2),
                    end: point(
                        2. * end.x - center.x + end.y - center.y,
                        2. * end.y - center.y - end.x + center.x,
                    ),
                },
                Start,
                rules::Button::Tangent,
                end,
            ),
        ] {
            let mut reference = curve(fixed);
            reference.projection = Some(Box::new(Link {
                result: id(12),
                entity: EntityReference::new(ReferenceMeaning {
                    producer: id(12),
                    digest: ferritecad_types::ContentHash::of_bytes(b"source"),
                    kind: if at == At {
                        EntityKind::Vertex
                    } else {
                        EntityKind::Edge
                    },
                    selection: ferritecad_document::Selection::One,
                }),
            }));
            let moving = curve(mobile);
            let handle = P::new(moving.id, which);
            let mut d = existing(vec![reference.clone(), moving]);
            d.select(Some(Selection::Point(P::new(reference.id, at))), false);
            d.select(Some(Selection::Point(handle)), true);
            let before = d.state.clone();
            let rule = button
                .rule(
                    &d.state.curves,
                    &d.state.selected,
                    true,
                    ferritecad_ui::Language::English,
                )
                .expect("offered");
            d.add_rule(rule, button);
            assert_eq!(d.state.constraints.len(), 1, "{i} {}", d.message);
            assert_eq!(d.state.curves[0], reference);
            let pos = rules::position(&d.state.curves, handle).expect("solved");
            assert!((pos.x - target.x).hypot(pos.y - target.y) < 1e-7);
            if let G::Line { start, end: tip } = d.state.curves[1].geometry {
                let dot = (tip.x - start.x) * (start.x - center.x)
                    + (tip.y - start.y) * (start.y - center.y);
                assert!(dot.abs() < 1e-6 * radius);
            }
            d.history(true);
            assert_eq!(d.state, before);
        }
    }
}

#[test]
fn a_used_sketch_links_to_the_body_as_it_was_before_it() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("pocket.fcad");
    let mut doc = base(&path)?;
    doc.write_changes(&block(10, 0., 20.25, 9.125)?)?;
    doc.write_changes(&[
        EditChange::AddSketch {
            object: id(31),
            name: None,
            sketch: ferritecad_fixtures::result_sets::rectangle(id(1), [2., 2.], [17., 8.])?,
        },
        EditChange::AddFeature {
            object: id(13),
            body: id(10),
            name: None,
            feature: extrusion(id(31), SolidOperation::Cut, 1.25)?,
        },
    ])?;
    doc.close()?;
    // The picture shows the plate with the pocket of this very sketch.
    let (mut w, mut ui, picture) = shown(&path);
    ui.press(&mut w, "Project", false);
    let rim = edge(&picture, |a, b| {
        a[2] == 0. && b[2] == 0. && a[1] == 2. && b[1] == 2.
    });
    assert_eq!(
        w.creates
            .sketch
            .viewport
            .project_hover(&w.sessions, &ui.ctx, &w.scene, &picture, rim),
        Hovered::Nothing
    );
    let side = edge(&picture, |a, b| {
        a[2] == 0. && b[2] == 0. && a[1] == 0. && b[1] == 0.
    });
    let link = project(&mut w, &mut ui, &picture, side);
    assert_eq!(link.projection.expect("projected").result, id(12));
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
    volume(&w, 20.25 * 10. * 9.125 - 15. * 6. * 1.25);
    Ok(())
}

#[test]
fn a_later_feature_does_not_make_a_projected_edge_new() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("later.fcad");
    plate(&path, false)?;
    let mut doc = Document::open(&path)?;
    let mut kernel = OcctKernel::new()?;
    let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &Default::default())?;
    // The lower front edge, linked before the bevel and kept by it.
    let lower = built.topology().features[&id(12)]
        .topology
        .entities(SubShapeKind::Edge)
        .find_map(|e| {
            let [a, b] = kernel.analytic_edge(e).ok()?.ends;
            [kernel.vertex_point(a).ok()?, kernel.vertex_point(b).ok()?]
                .iter()
                .all(|p| p.y == 10. && p.z == 0.)
                .then(|| link(&built, 12, e))
        })
        .expect("lower edge");
    built.release_all(&mut kernel);
    let geometry = line([0., 0.], [23.625, 0.]).geometry;
    doc.write_changes(&[add(31, 300, lower, geometry, true)])?;
    doc.close()?;
    let (mut w, mut ui, picture) = shown(&path);
    ui.press(&mut w, "Project", false);
    let hit = front(&picture, 0.);
    send(&mut w, &ui, &picture, hit);
    settle(&mut w, &ui);
    assert!(draft(&w).undo.is_empty());
    assert_eq!(draft(&w).state.curves.len(), 1);
    assert_eq!(draft(&w).state.selected, [Selection::Curve(cid(300))]);
    Ok(())
}

#[test]
fn shell_rim_projects_trimmed_arcs_as_a_closed_lid_in_one_step() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("lid.fcad");
    let mut doc = base(&file)?;
    doc.write_changes(&crate::projection_model::body(
        10,
        ferritecad_fixtures::result_sets::rectangle(id(1), [0., 0.], [60., 40.])?,
        extrusion(id(11), SolidOperation::NewBody, 20.)?,
    ))?;
    let mut kernel = OcctKernel::new()?;
    let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &Default::default())?;
    let edges = built.topology().features[&id(12)]
        .topology
        .entities(SubShapeKind::Edge)
        .filter_map(|edge| {
            let [a, b] = kernel.analytic_edge(edge).ok()?.ends;
            let (a, b) = (kernel.vertex_point(a).ok()?, kernel.vertex_point(b).ok()?);
            (a.z != b.z && (a.x != 0. || a.y != 0.)).then(|| link(&built, 12, edge).entity)
        })
        .collect::<Vec<_>>();
    assert_eq!(edges.len(), 3);
    built.release_all(&mut kernel);
    doc.write_changes(&[EditChange::AddFeature {
        object: id(13),
        body: id(10),
        name: None,
        feature: FeatureAddition::Fillet {
            edges,
            radius_mm: size(5.),
            variable: None,
        },
    }])?;
    for result in [13, 14] {
        let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &Default::default())?;
        assert!(built.all_built(), "{:?}", built.report());
        let top = built.topology().features[&id(result)]
            .topology
            .entities(SubShapeKind::Face)
            .find(|f| {
                kernel
                    .support_plane(&[*f], &Default::default())
                    .is_ok_and(|p| p.normal().z > 0.999 && (p.point().z - 20.).abs() < 1e-7)
            })
            .expect("top");
        let face = link(&built, result, top).entity;
        built.release_all(&mut kernel);
        if result == 13 {
            doc.write_changes(&[EditChange::AddFeature {
                object: id(14),
                body: id(10),
                name: None,
                feature: FeatureAddition::Shell {
                    faces: vec![face],
                    direction: ferritecad_document::ShellDirection::Inward,
                    thickness_mm: size(2.),
                },
            }])?;
        } else {
            doc.write_changes(&[
                EditChange::AddDatumPlane {
                    object: id(2),
                    name: None,
                    plane: DatumPlane::Face {
                        result: id(14),
                        face,
                        offset_mm: size(0.),
                    },
                },
                sketch(31, 2),
            ])?;
        }
    }
    doc.close()?;
    let (mut w, mut ui, picture) = shown(&file);
    let rim = (0..picture.face_count())
        .filter_map(|i| picture.face_of(0, i))
        .find(|&f| {
            picture
                .bounds_of_face(f)
                .is_some_and(|(lo, hi)| (lo[2] - 20.).abs() < 1e-5 && (hi[2] - 20.).abs() < 1e-5)
        })
        .expect("rim");
    ui.press(&mut w, "Project", false);
    for (choice, n) in [("All loops", 14), ("Holes", 7), ("Outer rim", 7)] {
        ui.press(&mut w, choice, false);
        send(&mut w, &ui, &picture, Hovered::Face(rim));
        settle(&mut w, &ui);
        let d = draft(&w);
        assert_eq!(d.state.curves.len(), n, "{choice} {}", d.message);
        assert_eq!(d.undo.len(), 1);
        assert!(
            d.state
                .curves
                .iter()
                .all(|c| !c.construction
                    && c.projection.as_ref().is_some_and(|p| p.result == id(14)))
        );
        assert_eq!(
            d.state
                .curves
                .iter()
                .filter(|c| matches!(c.geometry, G::Arc { .. }))
                .count(),
            3 * n / 7
        );
        if choice != "Outer rim" {
            ui.press(&mut w, "Undo", true);
        }
    }
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
    let body = EditChange::AddBody {
        object: id(40),
        feature_object: id(42),
        name: None,
        feature_name: None,
        feature: extrusion(id(31), SolidOperation::NewBody, 3.)?,
    };
    let request = EditRequest {
        source: w.sessions.export_path().expect("profile"),
        destination: Default::default(),
        expected: super::super::window::version(&w),
        changes: vec![body],
    };
    parity(&mut w, request);
    let doc = Document::open_read_only(w.sessions.export_path().expect("lid"))?;
    let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &Default::default())?;
    assert!(built.all_built(), "{:?}", built.report());
    let volume = kernel.shape_stats(built.shape(id(40)).expect("lid"))?.1;
    built.release_all(&mut kernel);
    let expected = (60. * 40. - 3. * 5. * 5. * (1. - PI / 4.)) * 3.;
    assert!(
        (volume - expected).abs() <= 1e-7 * expected,
        "{volume} vs {expected}"
    );
    Ok(())
}
