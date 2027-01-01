// SPDX-License-Identifier: MIT
use super::*;
use crate::{
    feature_parity::{cli, native},
    holes::hole_model::{self, id},
    sessions::tests::tabs::{Drawn, Window},
    sketch_mode::tests::{
        widgets::{Ui, text},
        window::{apply, open, version},
    },
};
use ferritecad_document::{
    DatumPlane, Document, Expression, FeatureAddition, ObjectPayload, Sketch,
};
use ferritecad_jobs::Snapshot;
use ferritecad_kernel::{GeometryKernel, OperationContext};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Transform, Vec3};
use std::{
    fs,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

fn file(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step")
        .join(relative)
}

fn current(w: &Window) -> Arc<Snapshot> {
    w.sessions.export_source().expect("accepted")
}

fn blank(dir: &Path) -> Result<Window> {
    let start = dir.join("empty.fcad");
    Document::create(&start)?.close()?;
    Ok(open(&start, Drawn::Native))
}

fn wait(w: &mut Window, ui: &Ui) {
    let step = &mut w.creates.sketch.step;
    let start = Instant::now();
    loop {
        step.inspect(&w.sessions, &ui.ctx);
        let f = step.form.as_ref().expect("active STEP command");
        if f.job.is_none() {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(120));
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn read(w: &mut Window, ui: &mut Ui, path: &Path) {
    ui.press(w, "Import STEP…", false);
    assert!(w.creates.sketch.step.active());
    w.creates
        .sketch
        .step
        .chosen(path.to_path_buf(), ferritecad_ui::Language::English);
    wait(w, ui);
}

fn request(w: &mut Window, ui: &mut Ui) -> EditRequest {
    ui.press(w, "Apply", true);
    w.creates.sketch.take_model_request().expect("one edit")
}

fn submit(w: &mut Window, ui: &mut Ui) -> EditRequest {
    let request = request(w, ui);
    let before = version(w);
    assert!(apply(w, request.clone()), "{}", w.sessions.status);
    assert_ne!(before, version(w));
    assert!(!w.creates.sketch.step.active());
    request
}

fn history(w: &mut Window, before: DocumentVersion) {
    let after = version(w);
    w.step(true);
    assert_eq!(version(w), before);
    w.step(false);
    assert_eq!(version(w), after);
}

fn first_part(w: &Window) -> (ObjectId, ferritecad_types::OccurrenceId) {
    let source = w.scene.edit_source.as_ref().expect("accepted");
    source
        .objects
        .iter()
        .find_map(|o| {
            let ObjectPayload::ImportedStep(step) = &o.payload else {
                return None;
            };
            Some((o.id, step.leaves().next()?.occurrence))
        })
        .expect("imported leaf")
}

fn select(w: &mut Window) {
    let (_, occ) = first_part(w);
    w.creates
        .sketch
        .step
        .tree
        .pick(w.scene.edit_source.as_ref().expect("source"), Some(occ));
}

fn measure(w: &Window, body: ObjectId) -> Result<(f64, [f64; 3])> {
    let mut k = OcctKernel::new()?;
    let d = Document::open_read_only(current(w).path())?;
    let built = ferritecad_eval::rebuild_cold(&d, &mut k, &OperationContext::default())?;
    let shape = built.shape(body).expect("built part");
    let v = k.shape_stats(shape)?.1;
    let center = |[min, max]: [f64; 2]| (min + max) / 2.;
    let x = center(k.projected_bounds(shape, Vec3::X)?);
    let y = center(k.projected_bounds(shape, Vec3::Y)?);
    let z = k.projected_bounds(shape, Vec3::Z)?[1];
    built.release_all(&mut k);
    Ok((v, [x, y, z]))
}

fn drill(w: &mut Window, body: ObjectId) -> Result<()> {
    let (before, [x, y, z]) = measure(w, body)?;
    let mut hole = hole_model::hole("through");
    if let FeatureAddition::Hole { diameter, .. } = &mut hole {
        *diameter = Expression::constant(2.)?;
    }
    let saved = current(w);
    let req = EditRequest {
        expected: saved.version(),
        source: saved.path().to_owned(),
        destination: PathBuf::new(),
        changes: vec![
            EditChange::AddDatumPlane {
                object: id(5),
                name: None,
                plane: DatumPlane::Fixed {
                    placement: Transform::from_translation(Vec3::new(0., 0., z + 1.)?)?,
                },
            },
            EditChange::AddSketch {
                object: id(6),
                name: None,
                sketch: Sketch {
                    plane: id(5),
                    curves: vec![hole_model::centre(0, x, y)?],
                    constraints: vec![],
                },
            },
            EditChange::AddFeature {
                object: id(7),
                body,
                name: None,
                feature: hole,
            },
        ],
    };
    assert!(apply(w, req), "{}", w.sessions.status);
    assert!(measure(w, body)?.0 < before);
    w.step(true);
    assert_eq!(version(w), saved.version());
    Ok(())
}

#[test]
fn native_supplier_corpus_reads_converts_drills_and_undoes() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for (path, parts, notes) in [
        ("canonical/01-single-part.step", 1, 0),
        ("canonical/02-flat-assembly.step", 2, 0),
        ("canonical/03-nested-assembly.step", 4, 0),
        ("canonical/04-instance-colours.step", 4, 0),
        ("canonical/05-inch-units.step", 1, 0),
        ("canonical/06-unicode-names.step", 2, 0),
        ("canonical/07-bare-geometry.step", 1, 0),
        ("damaged/02-broken-reference.step", 2, 3),
        ("damaged/04-corrupted-number.step", 4, 0),
        ("damaged/05-duplicate-entity-id.step", 1, 1),
    ] {
        eprintln!("STEP window: {path}");
        let dir = tempfile::tempdir()?;
        let mut w = blank(dir.path())?;
        let mut ui = Ui::new(&mut w);
        let empty = version(&w);
        read(&mut w, &mut ui, &file(path));
        if notes != 0 {
            let label = format!("Reader notes ({notes})");
            assert!(text(&ui.settle(&mut w)).contains(&label));
        }
        submit(&mut w, &mut ui);
        history(&mut w, empty);
        let imported = current(&w);
        select(&mut w);
        ui.press(&mut w, "Make body", false);
        let req = submit(&mut w, &mut ui);
        let [EditChange::AddBody { object, .. }] = req.changes[..] else {
            unreachable!()
        };
        let peer = dir.path().join("peer.fcad");
        cli(imported.path(), &peer, &req.changes, 0)?;
        assert_eq!(
            Document::open_read_only(current(&w).path())?.objects()?,
            Document::open_read_only(&peer)?.objects()?
        );
        assert_eq!(
            Document::open_read_only(&peer)?.model_version()?,
            Document::open_read_only(current(&w).path())?.model_version()?
        );
        let mut picture = w.picture(&peer)?;
        assert_eq!(picture.snapshot.draws().len(), parts);
        // Independently published files have their own content tokens. Keep the
        // document ID, all model facts, naming, mesh and presentation in the comparison.
        let src = picture.edit_source.as_mut().expect("source");
        assert_eq!(
            src.version.content,
            Document::open_read_only(&peer)?.content_version()?
        );
        src.version.content = version(&w).content;
        assert_eq!(picture, w.picture(current(&w).path())?);
        history(&mut w, imported.version());
        drill(&mut w, object)?;
        w.step(true);
        w.step(true);
        assert_eq!(version(&w), empty);
    }
    Ok(())
}

#[test]
fn native_rejections_leave_the_tab_and_undo_history_alone() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut w = blank(dir.path())?;
    let mut ui = Ui::new(&mut w);
    let empty = version(&w);
    let text = dir.path().join("bad.stp");
    fs::write(&text, b"not a STEP file")?;
    for file in [
        file("damaged/01-truncated.step"),
        file("damaged/03-missing-terminator.step"),
        file("damaged/06-duplicate-product-definition.step"),
        text,
    ] {
        read(&mut w, &mut ui, &file);
        let form = w.creates.sketch.step.form.as_ref().expect("failure stays");
        let problem = form.problem.as_ref().expect("reader failure");
        assert!(problem.contains("Cannot read STEP file"), "{problem}");
        ui.press(&mut w, "Cancel", true);
        assert!(!w.sessions.can_undo());
        assert_eq!(version(&w), empty);
    }
    Ok(())
}

#[test]
fn native_new_tab_has_one_undo_and_preserves_repeated_placements() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut kernel = OcctKernel::new()?;
    let context = OperationContext::default();
    let changes = worker::prepare(
        Operation::Import,
        None,
        file("canonical/03-nested-assembly.step"),
        true,
        &mut kernel,
        &context,
    )?
    .batch
    .changes;
    let candidate = worker::new_tab(changes, &context)?;
    assert_eq!(candidate.scene.snapshot.draws().len(), 4);
    let mut w = Window::new(Drawn::Native, None);
    let path = candidate.session.current().path().to_owned();
    w.present(
        &path,
        Ok(candidate.scene),
        crate::sessions::Bind::Open(Box::new(candidate.session)),
        Ok(()),
    )?;
    let after = version(&w);
    w.step(true);
    assert!(
        Document::open_read_only(current(&w).path())?
            .objects()?
            .is_empty()
    );
    assert!(!w.sessions.can_undo());
    w.step(false);
    assert_eq!(version(&w), after);
    Ok(())
}

fn make_plate(w: &mut Window, ui: &mut Ui) -> Result<(ObjectId, ObjectId)> {
    read(w, ui, &file("canonical/01-single-part.step"));
    submit(w, ui);
    select(w);
    ui.press(w, "Make body", false);
    let req = submit(w, ui);
    let [
        EditChange::AddBody {
            object,
            feature_object,
            ..
        },
    ] = req.changes[..]
    else {
        unreachable!()
    };
    Ok((object, feature_object))
}

fn replace(w: &mut Window, ui: &mut Ui, path: &Path) {
    select(w);
    ui.press(w, "Replace source…", false);
    w.creates
        .sketch
        .step
        .chosen(path.to_owned(), ferritecad_ui::Language::English);
    wait(w, ui);
}

#[test]
fn native_replacements_keep_history_and_a_stale_form_cannot_read_another_version() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut w = blank(dir.path())?;
    let mut ui = Ui::new(&mut w);
    let (body, _) = make_plate(&mut w, &mut ui)?;
    let original = version(&w);
    let step = dir.path().join("revision.step");
    let renumbered =
        fs::read_to_string(file("canonical/01-single-part.step"))?.replace("#338", "#9888");
    for (data, height) in [
        (renumbered.clone(), 10.),
        (renumbered.replace(",10.));", ",14.));"), 14.),
    ] {
        fs::write(&step, data)?;
        let before = version(&w);
        replace(&mut w, &mut ui, &step);
        fs::remove_file(&step)?;
        let req = submit(&mut w, &mut ui);
        assert_eq!(req.changes.len(), 1);
        assert!((measure(&w, body)?.0 - 2400. * height).abs() < 1e-6);
        history(&mut w, before);
    }
    let mut stale = Form::new(Operation::Replace(first_part(&w).0), Some(original));
    stale.file = file("canonical/01-single-part.step").display().to_string();
    let error = worker::read(&w.sessions, &stale).expect_err("do not submit on a new version");
    assert_eq!(
        error.to_string(),
        "invalid input: The model changed. Open the STEP command again."
    );
    fs::write(&step, b"not STEP")?;
    let before = version(&w);
    for bad in [&step, &file("canonical/03-nested-assembly.step")] {
        replace(&mut w, &mut ui, bad);
        let f = w.creates.sketch.step.form.as_ref().expect("stays open");
        assert!(f.problem.is_some() && f.reading.is_none());
        ui.press(&mut w, "Cancel", true);
        assert_eq!(version(&w), before);
    }
    Ok(())
}

fn round(body: ObjectId, edge: ferritecad_document::EntityReference, r: f64) -> Result<EditChange> {
    Ok(EditChange::AddFeature {
        object: id(9),
        body,
        name: Some("Outside round".into()),
        feature: FeatureAddition::Fillet {
            radius_mm: Expression::constant(r)?,
            edges: vec![edge],
            variable: None,
        },
    })
}

fn first_corner(path: &Path, root: ObjectId) -> Result<ferritecad_document::EntityReference> {
    use ferritecad_document::{EntityKind, EntityReference, ReferenceMeaning, Selection};
    let d = Document::open_read_only(path)?;
    let mut k = OcctKernel::new()?;
    let b = ferritecad_eval::rebuild_cold(&d, &mut k, &OperationContext::default())?;
    let naming = &b.topology().features[&root];
    let handle = naming
        .topology
        .entities(ferritecad_kernel::SubShapeKind::Edge)
        .find(|e| {
            k.analytic_edge(*e).expect("line").ends.iter().all(|v| {
                let p = k.vertex_point(*v).expect("endpoint");
                p.x.abs() < 1e-7 && p.y.abs() < 1e-7
            })
        })
        .expect("vertical edge at the origin");
    let digest = naming.entities[&handle].digest;
    b.release_all(&mut k);
    Ok(EntityReference::new(ReferenceMeaning {
        producer: root,
        digest,
        kind: EntityKind::Edge,
        selection: Selection::One,
    }))
}

#[test]
fn native_lost_round_chooses_a_new_input_edge_and_repairs_in_one_edit() -> Result<()> {
    repair_round(false)
}

#[test]
fn native_repair_round_by_clicking_a_revised_edge_and_reject_a_stale_pick() -> Result<()> {
    repair_round(true)
}

fn repair_round(click: bool) -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut w = blank(dir.path())?;
    let mut ui = Ui::new(&mut w);
    let (body, root) = make_plate(&mut w, &mut ui)?;
    let stock = current(&w);
    let edge = first_corner(stock.path(), root)?;
    let vendor = dir.path().join("vendor.fcad");
    let revision = dir.path().join("supplier.step");
    cli(stock.path(), &vendor, &[round(body, edge, 2.)?], 0)?;
    let output = std::process::Command::new(crate::creates::tests::ferritecad())
        .arg("export-step")
        .arg(&vendor)
        .arg("-o")
        .arg(&revision)
        .output()?;
    assert!(output.status.success(), "{output:?}");
    assert!(apply(
        &mut w,
        EditRequest {
            expected: stock.version(),
            source: stock.path().to_owned(),
            destination: PathBuf::new(),
            changes: vec![round(body, edge, 1.)?]
        }
    ));
    let before = version(&w);
    replace(&mut w, &mut ui, &revision);
    let labels = text(&ui.settle(&mut w));
    assert!(labels.contains(&"Lost references".into()), "{labels:?}");
    assert!(labels.contains(&"Outside round · edge 1".into()));
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.take_model_request().is_none());
    assert_eq!(version(&w), before);
    let f = w.creates.sketch.step.form.as_ref().expect("form");
    let lost = &f.reading.as_ref().expect("reading").repair.lost[0];
    assert_eq!(lost.missing, [(0, None)]);
    let label = lost
        .options
        .iter()
        .find(|(s, _)| s.contains("(60, 0, 0)") && s.contains("(60, 0, 10)"))
        .expect("opposite edge")
        .0
        .clone();
    if click {
        use crate::sessions::tests::add_fillet::form_picking::live_scene;
        use ferritecad_viewport::{Camera, Marked, StandardView};
        let Some(mut renderer) = crate::feature_input::tests::renderer() else {
            return Ok(());
        };
        let accepted = live_scene(&mut renderer, current(&w).path());
        let mut input = crate::feature_input::Input::default();
        input.prepare(
            &mut w.creates.sketch,
            &mut w.sessions,
            &accepted,
            &mut renderer,
            ferritecad_ui::Language::English,
            |_, _| unreachable!("the revised input has already been read"),
        );
        let scene = input.scene(&accepted);
        let snapshot = scene.prepared.snapshot();
        assert_ne!(snapshot, accepted.prepared.snapshot());
        crate::edge_selection::update(
            &mut w.creates.sketch,
            scene,
            &w.sessions,
            true,
            false,
            [true; 2],
            [true; 2],
        );
        let mut camera = Camera::new();
        camera.resize(640, 480);
        camera.look_from(StandardView::Front);
        camera.frame(snapshot.bounds().expect("revised part"))?;
        let [x, y] = camera.project_point([60., 0., 5.]).expect("in frame");
        let hit = renderer.pointer_hit(
            &scene.prepared,
            &camera,
            &scene.visibility,
            x.round() as u32,
            y.round() as u32,
            1.,
        )?;
        let mark = crate::selection_at(hit, snapshot, &scene.faces, &scene.edges, &scene.vertices)
            .marked();
        assert!(matches!(mark, Marked::Edge(_)), "{mark:?}");
        let mut stale = before;
        stale.content = ferritecad_types::ContentHash::of_bytes(b"other reading");
        w.creates
            .sketch
            .picker()
            .expect("picker")
            .click(scene, Some(stale), mark);
        ui.settle(&mut w);
        assert!(ui.preview.is_none());
        assert_eq!(version(&w), before);
        w.creates
            .sketch
            .picker()
            .expect("picker")
            .click(scene, Some(before), mark);
        ui.settle(&mut w);
        let lost = &w
            .creates
            .sketch
            .step
            .form
            .as_ref()
            .expect("form")
            .reading
            .as_ref()
            .expect("revision")
            .repair
            .lost[0];
        let choice = lost.missing[0]
            .1
            .expect("viewport selected the replacement");
        assert_eq!(lost.options[choice].0, label);
        assert_eq!(version(&w), before);
        assert!(ui.preview.is_some());
    } else {
        ui.type_value(&mut w, "Find edge…", "60, 0, 10");
        ui.press(&mut w, "Select edge…", true);
        ui.press(&mut w, &label, true);
    }
    let req = submit(&mut w, &mut ui);
    assert!(matches!(&req.changes[..],[EditChange::ReplaceStep{..},
        EditChange::SetEdges{object,..}] if *object==id(9)));
    let expected = 24000. - 50. * (1. - std::f64::consts::PI / 4.);
    assert!((measure(&w, body)?.0 - expected).abs() < 1e-6);
    history(&mut w, before);
    Ok(())
}

// Start the real read, then cancel before the next poll can accept its reply.
fn cancel_read(w: &mut Window, ui: &mut Ui) {
    let step = &mut w.creates.sketch.step;
    step.chosen(
        file("canonical/02-flat-assembly.step"),
        ferritecad_ui::Language::English,
    );
    step.inspect(&w.sessions, &ui.ctx);
    let token = step
        .form
        .as_ref()
        .expect("open")
        .job
        .as_ref()
        .expect("started")
        .cancel
        .clone();
    assert!(!token.is_cancelled());
    ui.press(w, "Cancel", true);
    assert!(token.is_cancelled());
    assert!(!w.creates.sketch.step.active());
}

#[test]
fn native_cancel_a_pending_revision_keeps_the_source_and_undo_level() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut w = blank(dir.path())?;
    let mut ui = Ui::new(&mut w);
    make_plate(&mut w, &mut ui)?;
    let before = version(&w);
    select(&mut w);
    ui.press(&mut w, "Replace source…", false);
    cancel_read(&mut w, &mut ui);
    assert_eq!(version(&w), before);
    w.step(true);
    let items = Document::open_read_only(current(&w).path())?.objects()?;
    assert_eq!(items.len(), 1);
    assert!(matches!(items[0].payload, ObjectPayload::ImportedStep(_)));
    w.step(false);
    assert_eq!(version(&w), before);
    Ok(())
}

#[test]
fn native_close_during_a_read_drops_its_reply_and_leaves_the_other_tab_alone() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut w = blank(dir.path())?;
    let previous = version(&w);
    let other = w.sessions.tab();
    let path = dir.path().join("second.fcad");
    Document::create(&path)?.close()?;
    w.open(&path);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Import STEP…", false);
    cancel_read(&mut w, &mut ui);
    let tab = w.sessions.tab();
    assert_eq!(w.close(tab)?, Some(other));
    w.switch(other);
    assert_eq!(version(&w), previous);
    assert!(!w.sessions.can_undo());
    Ok(())
}

#[test]
fn native_large_assembly_reveals_distant_rows_filters_and_drills_one_plate() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut w = Window::new(Drawn::Native, None);
    let source = file("interoperability/c3d-ap203-complex-assembly.stp");
    let context = OperationContext::default();
    let start = Instant::now();
    let read = worker::prepare(
        Operation::Import,
        None,
        source,
        false,
        &mut OcctKernel::new()?,
        &context,
    )?;
    let candidate = worker::new_tab(read.batch.changes, &context)?;
    let path = candidate.session.current().path().to_owned();
    w.present(
        &path,
        Ok(candidate.scene),
        crate::sessions::Bind::Open(Box::new(candidate.session)),
        Ok(()),
    )?;
    eprintln!(
        "STEP file to accepted assembly picture: {:.3} s",
        start.elapsed().as_secs_f64()
    );
    let mut ui = Ui::new(&mut w);
    let source = w.scene.edit_source.as_ref().expect("assembly");
    let ObjectPayload::ImportedStep(step) = &source.objects[0].payload else {
        unreachable!()
    };
    let warnings: Vec<_> = step
        .diagnostics_at_import
        .iter()
        .filter(|d| d.stage == ferritecad_exchange::Stage::Validation)
        .collect();
    assert_eq!(warnings.len(), 2);
    for item in warnings {
        assert_eq!(
            crate::language::messages::reader_note(ferritecad_ui::Language::English, item),
            item.to_string()
        );
        let shown = crate::language::messages::reader_note(ferritecad_ui::Language::Russian, item);
        assert!(
            shown.contains("Повреждено тел") && shown.contains(&item.entity),
            "{shown}"
        );
    }
    let leaves: Vec<_> = step.leaves().map(|p| p.occurrence).collect();
    assert_eq!(leaves.len(), 112);
    let name = step
        .part_name(step.leaves().last().expect("last"))
        .to_owned();
    w.creates.sketch.step.tree.pick(source, Some(leaves[111]));
    let frame = ui.settle(&mut w);
    let labels = text(&frame);
    let label = format!("112. {name}");
    // The row and the line below the list start at the same button margin.
    let left = |last| crate::sketch_mode::tests::widgets::rect(&frame, &label, last).left();
    assert!(
        (0. ..12.).contains(&(left(false) - left(true))),
        "{} against {}",
        left(false),
        left(true)
    );
    assert_eq!(
        labels.iter().filter(|s| **s == label).count(),
        2,
        "row and selected part"
    );
    assert!(!labels.contains(&"1. Корпус".into()));
    ui.type_value(&mut w, "Find part…", "балласта");
    let labels = text(&ui.settle(&mut w));
    assert!(
        labels.contains(&"Parts: 4 · Available: 4".into()),
        "{labels:?}"
    );
    ui.press(&mut w, "Make all bodies", false);
    wait(&mut w, &ui);
    let f = w.creates.sketch.step.form.as_ref().expect("conversion");
    let batch = &f.reading.as_ref().expect("checked all placements").batch;
    assert_eq!((batch.changes.len(), batch.remaining.len()), (104, 8));
    ui.press(&mut w, "Cancel", true);
    ui.press(&mut w, "6. Пластина балласта", false);
    ui.press(&mut w, "Make body", false);
    let request = submit(&mut w, &mut ui);
    let [
        EditChange::AddBody {
            object,
            feature: FeatureAddition::StepBody { occurrence, .. },
            ..
        },
    ] = request.changes[..]
    else {
        unreachable!()
    };
    assert_eq!(occurrence, leaves[5]);
    drill(&mut w, object)?;
    Ok(())
}

fn check_import(path: &Path, actual: &Path, step: &Path, request: &EditRequest) -> Result<()> {
    let mut edit = ferritecad_fixtures::edit_request_json(&request.changes);
    edit["changes"][0]["file"] = serde_json::json!(step);
    let temp = tempfile::tempdir()?;
    let peer = temp.path().join("cli.fcad");
    let input = temp.path().join("request.json");
    fs::write(&input, edit.to_string())?;
    let result = std::process::Command::new(crate::creates::tests::ferritecad())
        .arg("edit")
        .arg(path)
        .arg("--request")
        .arg(input)
        .arg("--expect-version")
        .arg(request.expected.content.to_string())
        .arg("-o")
        .arg(&peer)
        .output()?;
    assert!(result.status.success(), "{result:?}");
    let [EditChange::AddStep { object, .. }] = request.changes[..] else {
        unreachable!()
    };
    let read = |p: &Path| {
        Document::open_read_only(p)?
            .step_import(object)?
            .ok_or_else(|| CadError::input("missing import"))
    };
    let a = read(actual)?;
    let mut b = read(&peer)?;
    // Two independent transfers allocate fresh byte-store and occurrence IDs.
    // Pair only those IDs by stored path order. All other fields and bytes must agree.
    assert_ne!(a.imported.source, b.imported.source);
    b.imported.source = a.imported.source;
    for (x, y) in a
        .imported
        .scene
        .instances
        .iter()
        .zip(&mut b.imported.scene.instances)
    {
        assert_ne!(x.occurrence, y.occurrence);
        y.occurrence = x.occurrence;
    }
    assert_eq!(a, b);
    Ok(())
}

#[test]
fn native_existing_housing_accepts_a_supplier_tool_and_cuts_at_900_mm() -> Result<()> {
    use ferritecad_document::{DatumReference, Motion, SolidOperation};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("housing.fcad");
    let mut d = Document::create(&path)?;
    let housing = ferritecad_fixtures::result_sets::plate(&mut d)?.body;
    d.close()?;
    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    let supplier = file("canonical/07-bare-geometry.step");
    read(&mut w, &mut ui, &supplier);
    let req = submit(&mut w, &mut ui);
    check_import(&path, current(&w).path(), &supplier, &req)?;
    let labels = text(&ui.settle(&mut w));
    let title = labels
        .iter()
        .find(|s| s.ends_with("STEP · 07-bare-geometry"))
        .expect("collapsed");
    ui.press(&mut w, title, false);
    ui.press(&mut w, "Make all bodies", false);
    wait(&mut w, &ui);
    let req = submit(&mut w, &mut ui);
    let [EditChange::AddBody { object: tool, .. }] = req.changes[..] else {
        unreachable!()
    };
    let stock = current(&w);
    let plane = |index, placement| EditChange::AddDatumPlane {
        object: id(index),
        name: None,
        plane: DatumPlane::Fixed { placement },
    };
    let moved = |index, body, motion| EditChange::AddFeature {
        object: id(index),
        body,
        name: None,
        feature: FeatureAddition::MoveBody { motion },
    };
    let changes = vec![
        plane(1, Transform::IDENTITY),
        plane(
            2,
            Transform::from_rows([[0., -1., 0., 900.], [1., 0., 0., 0.], [0., 0., 1., 5.]])?,
        ),
        moved(
            3,
            tool,
            Motion::Align {
                from: DatumReference::Plane { object: id(1) },
                to: DatumReference::Plane { object: id(2) },
            },
        ),
        moved(
            4,
            housing,
            Motion::Translate {
                x: Expression::constant(870.)?,
                y: Expression::constant(-5.)?,
                z: Expression::constant(0.)?,
            },
        ),
        EditChange::AddFeature {
            object: id(8),
            body: housing,
            name: None,
            feature: FeatureAddition::Combine {
                operation: SolidOperation::Cut,
                tools: vec![tool],
                keep_tools: false,
            },
        },
    ];
    let peer = dir.path().join("cut.fcad");
    cli(stock.path(), &peer, &changes, 0)?;
    assert!(apply(
        &mut w,
        EditRequest {
            source: stock.path().to_owned(),
            expected: stock.version(),
            destination: PathBuf::new(),
            changes
        }
    ));
    let (volume, center) = measure(&w, housing)?;
    assert!((volume - (24000. - 15. * 15. * 5.)).abs() < 1e-8);
    assert!((center[0] - 900.).abs() < 1e-7);
    assert_eq!(
        Document::open_read_only(current(&w).path())?.objects()?,
        Document::open_read_only(&peer)?.objects()?
    );
    assert_eq!(
        Document::open_read_only(&peer)?.model_version()?,
        Document::open_read_only(current(&w).path())?.model_version()?
    );
    history(&mut w, stock.version());
    Ok(())
}

#[test]
fn clear_forms_05_make_body_and_continue_on_the_clicked_step_face() -> Result<()> {
    use crate::sessions::tests::add_fillet::form_picking::live_scene;
    use ferritecad_viewport::{Camera, FacePickId, StandardView};
    if !native() {
        return Ok(());
    }
    let Some(mut renderer) = crate::feature_input::tests::renderer() else {
        return Ok(());
    };
    for label in ["New sketch…", "Hole…"] {
        let root = tempfile::tempdir()?;
        let mut w = blank(root.path())?;
        let mut ui = Ui::new(&mut w);
        read(&mut w, &mut ui, &file("canonical/01-single-part.step"));
        submit(&mut w, &mut ui);
        let before = version(&w);
        let scene = live_scene(&mut renderer, current(&w).path());
        let snap = scene.prepared.snapshot();
        let mut camera = Camera::new();
        camera.resize(480, 480);
        camera.frame(snap.bounds().expect("part"))?;
        camera.look_from(StandardView::Front);
        let (hit, draw) =
            renderer.placed_hit(&scene.prepared, &camera, &scene.visibility, 240, 240, 1.)?;
        assert_ne!(hit.face(), FacePickId::NOTHING);
        let occurrence = scene.faces.occurrence(draw.expect("placed part"), snap);
        w.scene.selection =
            crate::selection_at(hit, snap, &scene.faces, &scene.edges, &scene.vertices);
        w.tabs.model_navigation(w.sessions.tab()).picture = true;
        ui.picture = Some(Arc::clone(snap));
        w.creates.sketch.step.pick(
            w.scene.edit_source.as_ref().expect("import facts"),
            occurrence,
            camera,
            [240, 240],
            1.,
        );
        let chosen = ui.press(&mut w, label, false);
        assert!(chosen.tool_refusal.is_none(), "{:?}", chosen.tool_refusal);
        assert!(
            !w.creates.sketch.viewport.active(),
            "must not fall back to XY"
        );
        assert!(w.creates.sketch.step.active());
        assert_eq!(version(&w), before);
        ui.press(&mut w, "Cancel", true);
        assert!(Resume::pending(&w.creates.sketch).is_none());
        assert_eq!(version(&w), before);
        ui.press(&mut w, label, false);
        wait(&mut w, &ui);
        let resume = Resume::pending(&w.creates.sketch).expect("continue after conversion");
        submit(&mut w, &mut ui);
        let mut converted = live_scene(&mut renderer, current(&w).path());
        resume
            .open(
                &mut renderer,
                &mut converted,
                &mut w.creates.sketch,
                ferritecad_ui::Language::English,
            )
            .expect("same face");
        assert!(w.creates.sketch.viewport.active());
        assert!(
            matches!(&converted.selection, ferritecad_scene::Selection::Face(face) if face.sketch_plane().is_some())
        );
        assert!(
            text(&ui.settle(&mut w))
                .iter()
                .any(|s| s.contains("Selected face"))
        );
        assert_eq!(
            matches!(
                Resume::pending(&w.creates.sketch),
                Some(Resume::Drawing {
                    next: Next::Hole,
                    ..
                })
            ),
            label == "Hole…"
        );
        if let Some(after) = Resume::pending(&w.creates.sketch) {
            use crate::sketch_mode::tests::window::{click, finish};
            w.creates.sketch.viewport.look(&mut w.input);
            click(&mut w, ferritecad_document::Point2::new(1., 1.)?, false);
            let request = finish(&mut w, &mut ui);
            assert!(apply(&mut w, request), "{}", w.sessions.status);
            let mut with_sketch = live_scene(&mut renderer, current(&w).path());
            after
                .open(
                    &mut renderer,
                    &mut with_sketch,
                    &mut w.creates.sketch,
                    ferritecad_ui::Language::English,
                )
                .expect("continue with Hole");
            assert!(w.creates.sketch.holes.active());
        }
    }
    Ok(())
}
