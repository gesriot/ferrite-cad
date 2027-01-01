// SPDX-License-Identifier: MIT
use super::model::{Stock, add, id, native, removed, stock, variable};
use super::*;
use crate::sessions::tests::tabs::{Drawn, Window};
use crate::sketch_mode::tests::window::{apply, open, version};
use ferritecad_document::EntityReference;
use ferritecad_kernel::{GeometryKernel, OperationContext, SubShapeKind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::Unit;
use std::{fs, process::Command};

fn current(w: &Window) -> PathBuf {
    w.sessions
        .export_source()
        .expect("document")
        .path()
        .to_owned()
}

fn edit(w: &mut Window, object: ObjectId) -> egui::Context {
    let path = current(w);
    let editor = &mut w.creates.sketch.fillets;
    assert!(editor.begin_radius(
        &path,
        w.scene.edit_source.as_ref().expect("accepted source"),
        object
    ));
    editor.set_session(true, true);
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, editor, false);
    }
    let bytes = fs::read(&path).expect("accepted bytes");
    click(&ctx, editor, "Apply");
    assert!(editor.take_apply_request().is_none());
    assert_eq!(fs::read(path).expect("untouched document"), bytes);
    ctx
}

fn choose(w: &mut Window, ctx: &egui::Context, endpoint: EntityReference) -> Result<()> {
    let scene = w.picture(&current(w))?;
    let picture = &scene.snapshot;
    let vertex = (0..picture.vertex_count()).filter_map(|i| picture.vertex_of(0, i))
        .find(|v| matches!(scene.vertices.of(*v, picture), [m] if m.digest == endpoint.meaning.digest && m.producer == endpoint.meaning.producer))
        .expect("visible endpoint of the original edge");
    let v = Some(version(w));
    let editor = &mut w.creates.sketch.fillets;
    let kind = crate::edge_selection::Kind::Vertex;
    editor.picker().expect("vertex picker").receive(
        kind,
        kind.pick(
            v,
            v,
            Some(scene.vertices.of(vertex, picture)),
            ferritecad_ui::Language::English,
        ),
    );
    frame(ctx, editor, false);
    Ok(())
}

fn peer(src: &Path, dst: &Path, changes: &[EditChange], code: i32) -> Result<serde_json::Value> {
    let input = dst.with_extension("json");
    fs::write(
        &input,
        ferritecad_fixtures::edit_request_json(changes).to_string(),
    )?;
    let version = Document::open_read_only(src)?.content_version()?;
    let answer = Command::new(crate::creates::tests::ferritecad())
        .arg("edit")
        .arg(src)
        .arg("--expect-version")
        .arg(version.to_string())
        .arg("--request")
        .arg(input)
        .arg("-o")
        .arg(dst)
        .arg("--json")
        .output()?;
    assert_eq!(answer.status.code(), Some(code), "{answer:?}");
    assert_eq!(dst.exists(), code == 0);
    Ok(serde_json::from_slice(&answer.stdout).expect("CLI result"))
}

// The B edge runs along Y at x = 0, z = 10. Its two contacts on
// the x = 0 face distinguish the directions even at equal volume.
fn cold(
    path: &Path,
    object: ObjectId,
    radii: [f64; 2],
) -> Result<(
    ferritecad_document::Fillet,
    Vec<ferritecad_topology::generative::Name>,
)> {
    let doc = Document::open_read_only(path)?;
    let ObjectPayload::Fillet(fillet) = doc.object(object)?.expect("saved feature").payload else {
        panic!("expected Fillet")
    };
    let mut kernel = OcctKernel::new()?;
    let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &OperationContext::default())?;
    assert!(built.all_built(), "{:?}", built.report());
    let shape = built.shape(object).expect("built fillet");
    let loss = 24000. - kernel.shape_stats(shape)?.1;
    let expected = removed(40., radii[0], radii[1]);
    assert!(
        (loss - expected).abs() <= 1e-6 * expected,
        "{loss} vs {expected}"
    );
    let mut points = Vec::new();
    for vertex in kernel.shape_topology(shape)?.entities(SubShapeKind::Vertex) {
        points.push(kernel.vertex_point(vertex)?);
    }
    for (y, radius) in [0., 40.].into_iter().zip(radii) {
        assert!(
            points.iter().any(|p| p.x.abs() < 1e-7
                && (p.y - y).abs() < 1e-7
                && (p.z - 10. + radius).abs() < 1e-7),
            "{points:?}"
        );
    }
    let names = built.topology().features[&object]
        .bindings
        .keys()
        .copied()
        .collect();
    built.release_all(&mut kernel);
    Ok((fillet, names))
}

fn compare(
    w: &mut Window,
    dst: &Path,
    request: EditRequest,
    expected: EditChange,
    radii: [f64; 2],
) -> Result<()> {
    let object = expected.object();
    peer(&current(w), dst, &[expected], 0)?;
    assert!(apply(w, request));
    let (window, names) = cold(&current(w), object, radii)?;
    let (cli, cli_names) = cold(dst, object, radii)?;
    assert_eq!(window.previous, cli.previous);
    assert_eq!(window.radius_mm, cli.radius_mm);
    assert_eq!(window.edges.len(), 1);
    assert_eq!(window.edges[0].meaning, cli.edges[0].meaning);
    let endpoints =
        |f: ferritecad_document::Fillet| f.variable.map(|v| (v.start.meaning, v.end_radius_mm));
    assert_eq!(endpoints(window), endpoints(cli));
    assert_eq!(names, cli_names);
    Ok(())
}

#[test]
fn native_add_variable_fillet_and_refuse_two_edges_like_cli() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("box.fcad");
    let Stock {
        doc, edge, start, ..
    } = stock(&path, Unit::Millimeter, "B")?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let scene = w.picture(&path)?;
    let picture = &scene.snapshot;
    let mut edges = (0..picture.edge_count())
        .filter_map(|i| picture.edge_of(0, i))
        .filter_map(|e| {
            crate::edge_selection::Kind::Edge
                .pick(
                    Some(version(&w)),
                    Some(version(&w)),
                    Some(scene.edges.of(e, picture)),
                    ferritecad_ui::Language::English,
                )
                .ok()
        })
        .collect::<Vec<_>>();
    let first = edges.remove(
        edges
            .iter()
            .position(|e| e.reference.meaning == edge.meaning)
            .expect("box edge"),
    );
    let editor = &mut w.creates.sketch.fillets;
    assert!(editor.begin_selected(
        &path,
        w.scene.edit_source.as_ref().expect("source"),
        id(2),
        Some(first)
    ));
    editor.set_add(true);
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, editor, false);
    }
    radius(&ctx, editor, "1");
    click(&ctx, editor, "Variable radius");
    choose(&mut w, &ctx, start)?;
    let editor = &mut w.creates.sketch.fillets;
    enter(&ctx, editor, "End radius (mm):", "4");
    editor
        .picker()
        .expect("picker")
        .receive(crate::edge_selection::Kind::Edge, Ok(edges[0].clone()));
    frame(&ctx, editor, false);
    click(&ctx, editor, "Apply");
    let request = editor.take_add_request().expect("owner judges two edges");
    let mut invalid = add(edge, 1., Some(variable(start, 4.)));
    if let EditChange::AddFeature {
        feature: FeatureAddition::Fillet { edges: list, .. },
        ..
    } = &mut invalid
    {
        list.push(edges[0].reference);
    }
    let before = version(&w);
    let refusal = peer(&path, &dir.path().join("refused.fcad"), &[invalid], 2)?;
    assert!(!apply(&mut w, request));
    assert_eq!(version(&w), before);
    let shown = format!(
        "Could not apply the change: {}",
        refusal["error"]["message"].as_str().expect("refusal")
    );
    assert_eq!(w.sessions.status, shown);
    let editor = &mut w.creates.sketch.fillets;
    editor.set_outcome(w.sessions.outcome(ferritecad_ui::Language::English));
    assert!(painted(&frame(&ctx, editor, false), &shown));
    click(&ctx, editor, "Remove edge");
    click(&ctx, editor, "Remove edge");
    editor.picker().expect("picker").receive(
        crate::edge_selection::Kind::Edge,
        Ok(crate::feature_facts::PickedEntity {
            reference: edge,
            description: String::new(),
        }),
    );
    frame(&ctx, editor, false);
    click(&ctx, editor, "Apply");
    let req = editor.take_add_request().expect("corrected request");
    let mut expected = add(edge, 1., Some(variable(start, 4.)));
    if let EditChange::AddFeature { object, name, .. } = &mut expected {
        *object = req.changes[0].object();
        *name = Some("Fillet".into());
    }
    compare(
        &mut w,
        &dir.path().join("rounded.fcad"),
        req,
        expected,
        [1., 4.],
    )
}

#[test]
fn native_saved_fillet_switches_ends_and_modes_like_cli() -> Result<()> {
    check_saved(false)
}

#[test]
fn consumed_fillet_picks_original_vertices_and_matches_cli() -> Result<()> {
    check_saved(true)
}

fn check_saved(consumed: bool) -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("saved.fcad");
    let Stock {
        mut doc,
        edge,
        start,
        end,
    } = stock(&path, Unit::Millimeter, "B")?;
    let Some(mut renderer) = crate::feature_input::tests::renderer() else {
        return Ok(());
    };
    doc.write_changes(&[add(edge, 1., None)])?;
    if consumed {
        crate::combine::tests::consume(&mut doc, id(1), id(2))?;
    }
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    for (i, endpoint, radii) in [
        (0, Some(start), [1., 4.]),
        (1, Some(end), [4., 1.]),
        (2, None, [1., 1.]),
    ] {
        let ctx = edit(&mut w, id(7));
        if i != 1 {
            click(&ctx, &mut w.creates.sketch.fillets, "Variable radius");
        }
        if let Some(vertex) = endpoint {
            let accepted = crate::sessions::tests::add_fillet::form_picking::live_scene(
                &mut renderer,
                &current(&w),
            );
            let input = crate::feature_input::tests::ready(&mut renderer, &mut w, &accepted);
            let scene = input.scene(&accepted);
            if consumed {
                assert_eq!(crate::combine::tests::visible(scene), [id(2)]);
            }
            let picture = scene.prepared.snapshot();
            let corner=(0..picture.vertex_count()).filter_map(|n|picture.vertex_of(0,n)).find(|&v|
                matches!(scene.vertices.of(v,picture),[m] if m.digest==vertex.meaning.digest)
            ).expect("original endpoint");
            let v = version(&w);
            w.creates.sketch.picker().expect("picker").click(
                scene,
                Some(v),
                ferritecad_viewport::Marked::Vertex(corner),
            );
            frame(&ctx, &mut w.creates.sketch.fillets, false);
        }
        let editor = &mut w.creates.sketch.fillets;
        if i == 0 {
            enter(&ctx, editor, "End radius (mm):", "4");
        }
        click(&ctx, editor, "Apply");
        let request = editor.take_apply_request().expect("changed radius");
        let expected = EditChange::SetFilletVariable {
            object: id(7),
            variable: endpoint.map(|v| variable(v, 4.)),
        };
        compare(
            &mut w,
            &dir.path().join(format!("peer-{i}.fcad")),
            request,
            expected,
            radii,
        )?;
    }
    Ok(())
}

#[test]
fn native_edit_end_only_keeps_both_the_start_formula_and_reference() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("formula.fcad");
    let Stock {
        mut doc,
        edge,
        start,
        ..
    } = stock(&path, Unit::Millimeter, "B")?;
    let mut initial = add(edge, 1., Some(variable(start, 3.)));
    let formula = Expression::new("0.5 mm + 0.5 mm", 1.)?;
    if let EditChange::AddFeature {
        feature: FeatureAddition::Fillet { radius_mm, .. },
        ..
    } = &mut initial
    {
        *radius_mm = formula.clone();
    }
    doc.write_changes(&[initial])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let ctx = edit(&mut w, id(7));
    let editor = &mut w.creates.sketch.fillets;
    assert!(painted(&frame(&ctx, editor, false), "0.5 mm + 0.5 mm"));
    enter(&ctx, editor, "End radius (mm):", "3.000");
    click(&ctx, editor, "Apply");
    assert!(editor.take_apply_request().is_none());
    enter(&ctx, editor, "End radius (mm):", "4");
    click(&ctx, editor, "Apply");
    let req = editor.take_apply_request().expect("new end radius");
    let expected = EditChange::constant(id(7), ExpressionSlot::FilletEndRadius, 4.)?;
    assert_eq!(req.changes, std::slice::from_ref(&expected));
    compare(
        &mut w,
        &dir.path().join("peer.fcad"),
        req,
        expected,
        [1., 4.],
    )?;
    let (saved, _) = cold(&current(&w), id(7), [1., 4.])?;
    assert_eq!(saved.radius_mm, formula);
    assert_eq!(saved.variable.expect("variable radius").start, start);
    Ok(())
}

#[test]
fn toggling_back_preserves_the_stored_start_and_end_expression() -> Result<()> {
    let (_dir, path, source) = session_apply::fixture(1);
    let selected = session_apply::selected(&source, 0);
    let edge = crate::feature_tests::fixture_corner(&source, [33., 3.25]).reference;
    let start = EntityReference::new(ferritecad_document::ReferenceMeaning {
        kind: ferritecad_document::EntityKind::Vertex,
        ..edge.meaning
    });
    let end = Expression::new("2 mm + 2 mm", 4.)?;
    let mut document = Document::open(&path)?;
    document.write_changes(&[EditChange::SetFilletVariable {
        object: selected.feature,
        variable: Some(VariableFillet {
            start,
            end_radius_mm: end.clone(),
        }),
    }])?;
    let source = ExtrudeEditSource::read(&document)?;
    document.close()?;
    let original = fs::read(&path)?;
    let ctx = egui::Context::default();
    let e = &mut Editor::default();
    assert!(e.begin_radius(&path, &source, selected.feature));
    e.set_session(true, true);
    for _ in 0..3 {
        frame(&ctx, e, false);
    }
    e.set_outcome("Saved the document.".into());
    let before = frame(&ctx, e, false);
    assert!(painted(&before, "2 mm + 2 mm"));
    let toggle = find(&before, "Variable radius").expect("checkbox");
    click(&ctx, e, "Variable radius");
    let after = frame(&ctx, e, false);
    assert!(!painted(&after, "Saved the document."));
    assert_eq!(find(&after, "Variable radius"), Some(toggle));
    click(&ctx, e, "Variable radius");
    e.picker().expect("picker").receive(
        crate::edge_selection::Kind::Vertex,
        Ok(crate::feature_facts::PickedEntity {
            reference: EntityReference::new(start.meaning),
            description: String::new(),
        }),
    );
    frame(&ctx, e, false);
    click(&ctx, e, "Apply");
    assert!(e.take_apply_request().is_none());
    assert_eq!(fs::read(&path)?, original);
    let other = EntityReference::new(ferritecad_document::ReferenceMeaning {
        digest: ferritecad_types::ContentHash::of_bytes(b"other end"),
        ..start.meaning
    });
    e.picker().expect("picker").receive(
        crate::edge_selection::Kind::Vertex,
        Ok(crate::feature_facts::PickedEntity {
            reference: other,
            description: String::new(),
        }),
    );
    frame(&ctx, e, false);
    click(&ctx, e, "Apply");
    let expected = EditChange::SetFilletVariable {
        object: selected.feature,
        variable: Some(VariableFillet {
            start: other,
            end_radius_mm: end,
        }),
    };
    assert_eq!(
        e.take_apply_request().expect("new start only").changes,
        std::slice::from_ref(&expected)
    );
    Ok(())
}

#[test]
fn preview_fillet_refusal_recovers_then_cancel_and_apply() -> ferritecad_types::Result<()> {
    if !crate::feature_parity::native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("stock.fcad");
    use crate::sessions::preview::tests::{cancel_using, compute};
    use crate::sketch_mode::tests::widgets::Ui;
    let Stock { doc, edge, .. } = stock(&path, Unit::Millimeter, "B")?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let first = PickedEdge {
        reference: edge,
        description: "Top".into(),
    };
    let start = |w: &mut Window| {
        assert!(w.creates.sketch.fillets.begin_selected(
            &path,
            w.scene.edit_source.as_ref().expect("source"),
            id(2),
            Some(first.clone())
        ));
        w.creates.sketch.fillets.set_add(true);
    };
    start(&mut w);
    let mut ui = Ui::new(&mut w);
    ui.type_beside(&mut w, "Radius (mm):", "2");
    let two = compute(&mut w, &mut ui).expect("2 mm");
    ui.type_value(&mut w, "2", "4");
    let mut picture = compute(&mut w, &mut ui);
    assert_ne!(&two, picture.as_ref().expect("4 mm"));
    ui.type_value(&mut w, "4", "12");
    assert!(compute(&mut w, &mut ui).is_none());
    let feedback = w.sessions.preview_feedback();
    let crate::sessions::preview::Feedback::Failed(input, refusal) = &feedback else {
        panic!("expected a fillet refusal")
    };
    feedback.retain_picture(&mut picture, Some(input));
    assert!(
        picture.is_none(),
        "a refusal must clear the previous picture"
    );
    assert!(!refusal.text.contains(&id(2).to_string()), "{refusal:?}");
    assert!(refusal.details.is_some());
    let mut plain = open(&path, Drawn::Native);
    assert!(!apply(
        &mut plain,
        EditRequest {
            source: path.clone(),
            destination: Default::default(),
            expected: input.expected,
            changes: input.changes.clone(),
        }
    ));
    assert_eq!(
        plain
            .sessions
            .outcome(ferritecad_ui::Language::English)
            .saved(),
        refusal.shown(ferritecad_ui::Language::English).saved()
    );
    assert!(w.sessions.shown_preview().is_none());
    ui.type_value(&mut w, "12", "3");
    cancel_using(&mut w, &mut ui, "Cancel");
    start(&mut w);
    ui.type_beside(&mut w, "Radius (mm):", "3");
    let three = compute(&mut w, &mut ui).expect("3 mm");
    ui.press(&mut w, "Apply", true);
    let req = w.creates.sketch.fillets.take_add_request().expect("add");
    assert_eq!(
        w.sessions.shown_preview().expect("shown").changes,
        req.changes
    );
    let feature = req.changes[0].object();
    let changes = req.changes.clone();
    assert!(apply(&mut w, req));
    assert_eq!(w.picture(&current(&w))?.snapshot, three);
    crate::feature_parity::compare(
        &mut w,
        &path,
        &changes,
        feature,
        7,
        24000. - removed(40., 3., 3.),
    )?;
    Ok(())
}

#[test]
fn preview_chamfer_cancel() -> ferritecad_types::Result<()> {
    if !crate::feature_parity::native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("stock.fcad");
    let Stock { doc, edge, .. } = stock(&path, Unit::Millimeter, "B")?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let pick = PickedEdge {
        reference: edge,
        description: "Top".into(),
    };
    assert!(w.creates.sketch.chamfers.begin_selected(
        &path,
        w.scene.edit_source.as_ref().expect("source"),
        id(2),
        Some(pick)
    ));
    let mut ui = crate::sketch_mode::tests::widgets::Ui::new(&mut w);
    ui.type_beside(&mut w, "Distance (mm):", "2");
    crate::sessions::preview::tests::cancel_using(&mut w, &mut ui, "Cancel");
    Ok(())
}

#[test]
fn preview_variable_end_radius_cancel() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("taper.fcad");
    let Stock {
        mut doc,
        edge,
        start,
        ..
    } = stock(&path, Unit::Millimeter, "B")?;
    doc.write_changes(&[add(edge, 1., Some(variable(start, 3.)))])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    assert!(w.creates.sketch.fillets.begin_radius(
        &path,
        w.scene.edit_source.as_ref().expect("source"),
        id(7)
    ));
    let mut ui = crate::sketch_mode::tests::widgets::Ui::new(&mut w);
    ui.type_value(&mut w, "3", "4");
    crate::sessions::preview::tests::cancel_using(&mut w, &mut ui, "Cancel");
    Ok(())
}
