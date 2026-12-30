// SPDX-License-Identifier: MIT
use super::*;

fn accepted(w: &Window) -> (DocumentVersion, Vec<u8>) {
    (version(w), fs::read(current(w)).expect("accepted document"))
}

fn refused(path: &Path, w: &mut Window, ui: &mut Ui, button: &str) -> Result<()> {
    let req = request(w, ui, button);
    let original = accepted(w);
    let input = fs::read(path)?;
    let peer = cli(path, &req.changes, 2)?;
    let message = peer["error"]["message"].as_str().expect("CLI refusal");
    assert!(!apply(w, req));
    // The library text appears unchanged inside the frame every form shares.
    let framed = format!("Could not apply the change: {message}");
    assert_eq!(w.sessions.status, framed);
    assert!(text(&ui.settle(w)).contains(&framed));
    assert!(w.creates.sketch.patterns.active());
    assert_eq!(accepted(w), original);
    assert_eq!(fs::read(path)?, input);
    assert!(!w.sessions.can_undo());
    println!("Window and CLI refusal: {message}");
    Ok(())
}

#[test]
fn native_fillet_source_is_refused_before_apply() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("fillet.fcad");
    let mut doc = plate(&path, 60.)?;
    let mut k = OcctKernel::new()?;
    let b = ferritecad_eval::rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let base = &b.topology().features[&id(3)];
    let straight = base
        .topology
        .entities(SubShapeKind::Edge)
        .find(|edge| k.pattern_axis(*edge, false).is_ok())
        .expect("outside edge");
    let edge = EntityReference::new(ReferenceMeaning {
        producer: id(3),
        digest: base.entities[&straight].digest,
        kind: EntityKind::Edge,
        selection: Selection::One,
    });
    b.release_all(&mut k);
    doc.write_changes(&[add(
        7,
        FeatureAddition::Fillet {
            variable: None,
            edges: vec![edge],
            radius_mm: constant(0.5),
        },
    )])?;
    doc.close()?;
    let (mut w, mut ui) = open_form(&path, id(2), ModelEdit::Pattern);
    assert_eq!(
        w.scene
            .edit_source
            .as_ref()
            .expect("facts")
            .model_tree
            .unbuilt_features,
        0
    );
    add_source(&mut w, &mut ui, id(6));
    add_source(&mut w, &mut ui, id(7));
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|s| s.contains("need result edges"))
    );
    assert_eq!(
        w.creates
            .sketch
            .patterns
            .form
            .as_ref()
            .expect("form")
            .source(),
        hole()
    );
    Ok(())
}

#[test]
fn native_count_one_keeps_the_form_with_the_cli_message() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("count.fcad");
    let (mut w, mut ui) = saved(&path, &[row(5., 10.)?])?;
    ui.type_value(&mut w, "5", "1");
    refused(&path, &mut w, &mut ui, "Apply")?;
    ui.type_value(&mut w, "1", "3");
    let req = request(&mut w, &mut ui, "Apply");
    assert_eq!(
        req.changes,
        [EditChange::constant(
            id(8),
            ExpressionSlot::PatternCount,
            3.
        )?]
    );
    assert!(apply(&mut w, req));
    Ok(())
}

#[test]
fn native_copies_outside_the_plate_keep_the_cli_instance_indices() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("outside.fcad");
    let (mut w, mut ui) = saved(&path, &[row(5., 10.)?])?;
    ui.press(&mut w, "Reversed", true);
    refused(&path, &mut w, &mut ui, "Apply")
}

#[test]
fn native_model_selection_checks_sources_and_preserves_the_list_while_copying_the_body()
-> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("sources.fcad");
    plate(&path, 60.)?.close()?;
    let (mut w, mut ui) = open_form(&path, id(2), ModelEdit::Pattern);
    w.tabs.model_navigation(w.sessions.tab()).selected = None;
    ui.press(&mut w, "Add selected feature", true);
    assert!(text(&ui.settle(&mut w)).contains(&"select a feature in Model first".into()));
    ui.press(&mut w, "Extrude", false);
    assert_eq!(
        w.tabs.model_navigation(w.sessions.tab()).selected,
        Some((id(3), Some(id(2)), None))
    );
    ui.press(&mut w, "Add selected feature", true);
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|s| s.contains("cannot use NewBody"))
    );
    add_source(&mut w, &mut ui, id(6));
    ui.press(&mut w, "Add selected feature", true);
    assert!(text(&ui.settle(&mut w)).contains(&"this feature is already a source".into()));
    let draft = |w: &Window| {
        w.creates
            .sketch
            .patterns
            .form
            .as_ref()
            .expect("draft")
            .source()
    };
    let ordered = PatternSource::Features {
        features: vec![id(6)],
    };
    assert_eq!(draft(&w), ordered);
    assert!(text(&ui.settle(&mut w)).contains(&"Cut".into()));
    ui.press(&mut w, "Whole body", true);
    add_source(&mut w, &mut ui, id(4));
    ui.press(&mut w, "Remove feature", false);
    assert_eq!(draft(&w), PatternSource::Body);
    ui.press(&mut w, "Whole body", true);
    assert_eq!(draft(&w), ordered);
    ui.press(&mut w, "Remove feature", false);
    assert_eq!(draft(&w), PatternSource::Features { features: vec![] });
    Ok(())
}

#[test]
fn native_cancel_after_build_discards_the_candidate_and_all_new_shapes() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("cancel.fcad");
    plate(&path, 60.)?.close()?;
    let mut w = Window::new(Drawn::Native, None);
    let (scene, tab, probe) = crate::sessions::test_open::native_counted(w.private.path(), &path)?;
    let shown = tab.current().path().to_owned();
    w.present(
        &shown,
        Ok(scene),
        crate::sessions::Bind::Open(Box::new(tab)),
        Ok(()),
    )?;
    enter(&mut w, id(2), ModelEdit::Pattern);
    let mut ui = Ui::new(&mut w);
    let req = add_row(&mut w, &mut ui);
    let live = || probe.lock().expect("observed kernel").live;
    let before = (accepted(&w), live());
    let (tx, rx) = std::sync::mpsc::channel();
    let address = w
        .sessions
        .apply(req.expected, req.changes, move |_, answer| {
            tx.send(answer).expect("deliver candidate")
        })
        .expect("owner accepted request");
    let candidate = rx
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("reply")?;
    assert_eq!(probe.lock().expect("kernel probe").calls.pattern, 1);
    assert!(live() > before.1);
    assert!(w.sessions.cancel());
    assert_eq!(
        w.sessions.finish_apply(address, Ok(candidate)),
        crate::sessions::Edited::Failed
    );
    assert_eq!((accepted(&w), live()), before);
    assert!(!w.sessions.can_undo());
    Ok(())
}

fn round_trip(w: &mut Window, req: EditRequest) {
    let old = accepted(w);
    assert!(apply(w, req));
    let new = accepted(w);
    assert_ne!(old, new);
    w.step(true);
    assert_eq!(accepted(w), old);
    w.step(false);
    assert_eq!(accepted(w), new);
}

#[test]
fn native_add_then_apply_each_undo_and_redo_exact_version_bytes() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("history.fcad");
    plate(&path, 60.)?.close()?;
    let (mut w, mut ui) = open_form(&path, id(2), ModelEdit::Pattern);
    let add = add_row(&mut w, &mut ui);
    let feature = add.changes[0].object();
    round_trip(&mut w, add);
    enter(&mut w, feature, ModelEdit::EditPattern);
    ui.type_value(&mut w, "5", "3");
    let edit = request(&mut w, &mut ui, "Apply");
    round_trip(&mut w, edit);
    Ok(())
}

#[test]
fn native_body_offers_both_additions_and_inserts_at_rollback() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("rollback.fcad");
    let mut doc = plate(&path, 60.)?;
    doc.write_changes(&[
        row(2., 10.)?,
        EditChange::SetRollback {
            object: id(2),
            feature: Some(id(6)),
        },
    ])?;
    doc.close()?;
    let (mut w, mut ui) = open_form(&path, id(2), ModelEdit::Pattern);
    let facts = w.scene.edit_source.as_ref().expect("facts");
    for row in &facts.model_tree.rows {
        let offered = crate::commands::actions(facts, row.id);
        for edit in [ModelEdit::Shell, ModelEdit::Pattern, ModelEdit::Mirror] {
            assert_eq!(offered.contains(&edit), row.id.0 == id(2));
        }
    }
    let req = add_row(&mut w, &mut ui);
    let feature = req.changes[0].object();
    let mut doc = Document::open(&path)?;
    doc.write_changes(&req.changes)?;
    doc.close()?;
    assert_eq!(payload(&path, feature)?.previous, id(6));
    assert_eq!(payload(&path, id(8))?.previous, feature);
    Ok(())
}

#[test]
fn native_long_source_list_keeps_the_actions_visible_at_768_points() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("height.fcad");
    let mut doc = plate(&path, 60.)?;
    let names = (20..60)
        .map(|n| EditChange::AddDatumPlane {
            object: id(n),
            name: Some(format!("Datum {n}")),
            plane: DatumPlane::Fixed {
                placement: ferritecad_types::Transform::IDENTITY,
            },
        })
        .collect::<Vec<_>>();
    doc.write_changes(&names)?;
    doc.close()?;
    let (mut w, mut ui) = open_form(&path, id(2), ModelEdit::Pattern);
    ui.press(&mut w, "Circular", true);
    // Populate the draft directly to stress scrolling independently of eligibility.
    w.creates
        .sketch
        .patterns
        .form
        .as_mut()
        .expect("draft")
        .features = (20..60).map(id).collect();
    let form = w.creates.sketch.patterns.form.as_ref().expect("draft");
    assert_eq!(form.features, (20..60).map(id).collect::<Vec<_>>());
    let frame = ui.settle(&mut w);
    for label in ["Apply", "Cancel"] {
        let rect = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect()),
                _ => None,
            })
            .expect("action on screen");
        println!(
            "40 sources at 988 × 768 pt: {label} bottom = {} pt",
            rect.bottom()
        );
        assert!(rect.top() >= 0. && rect.bottom() < 768.);
    }
    ui.press(&mut w, "Cancel", true);
    assert!(!w.creates.sketch.active());
    assert!(!w.sessions.can_undo());
    Ok(())
}
