// SPDX-License-Identifier: MIT
use super::*;
use crate::{
    combine_model::{base, block, combine, id},
    feature_input::tests::{ready, renderer},
    sessions::tests::{
        add_fillet::form_picking::live_scene,
        tabs::{Drawn, Window},
    },
    sketch_mode::tests::{
        widgets::{Ui, text},
        window::{apply, enter, open, version},
    },
};
use ferritecad_document::{Document, SolidOperation::*};
use ferritecad_fixtures::edit_request_json;
use ferritecad_ui::ModelEdit;
use std::{fs, process::Command};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn parts(path: &Path, features: &[EditChange]) -> Result<()> {
    let mut doc = base(path)?;
    for (n, x, width) in [(10, 0., 10.), (20, -4., 6.), (30, 7., 6.)] {
        doc.write_changes(&block(n, x, width, 10.)?)?;
    }
    if !features.is_empty() {
        doc.write_changes(features)?;
    }
    doc.close()
}

fn request(w: &mut Window, ui: &mut Ui) -> EditRequest {
    ui.press(w, "Apply", true);
    w.creates.sketch.take_model_request().expect("one request")
}

fn bytes(changes: &[EditChange]) -> Vec<u8> {
    serde_json::to_vec(&edit_request_json(changes)).expect("request")
}

fn cli(source: &Path, dst: &Path, changes: &[EditChange]) -> Result<()> {
    crate::feature_parity::cli(source, dst, changes, 0)?;
    Ok(())
}

#[test]
fn ordered_tools_and_target_match_cli_and_undo_in_one_step() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for (label, operation, keep_tools) in [
        ("Add", Add, true),
        ("Cut", Cut, false),
        ("Intersect", Intersect, false),
    ] {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("parts.fcad");
        parts(&path, &[])?;
        let mut w = open(&path, Drawn::Native);
        let before = version(&w);
        let mut ui = Ui::new(&mut w);
        ui.press(&mut w, "Bodies", false);
        ui.press(&mut w, "Combine…", false);
        ui.press(&mut w, "Part 10 · body", false);
        ui.press(&mut w, "Part 30", true);
        ui.press(&mut w, "Part 20 · body", false);
        ui.press(&mut w, label, true);
        if keep_tools {
            ui.press(&mut w, "Keep tools", false);
        }
        let req = request(&mut w, &mut ui);
        assert_eq!(before, version(&w));
        let expected = [EditChange::AddFeature {
            object: req.changes[0].object(),
            body: id(10),
            name: Some("Combine 1".into()),
            feature: FeatureAddition::Combine {
                tools: vec![id(30), id(20)],
                operation,
                keep_tools,
            },
        }];
        assert_eq!(bytes(&req.changes), bytes(&expected));
        cli(&path, &tmp.path().join("peer.fcad"), &expected)?;
        assert!(apply(&mut w, req));
        assert_eq!(w.scene.catalogue.len(), if keep_tools { 3 } else { 1 });
        w.step(true);
        assert_eq!(version(&w), before);
    }
    Ok(())
}

#[test]
fn saved_inputs_survive_a_second_tab_and_only_changes_go_to_apply() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let Some(mut gpu) = renderer() else {
        return Ok(());
    };
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("parts.fcad");
    let saved = tmp.path().join("saved.fcad");
    parts(&path, &[])?;
    cli(&path, &saved, &[combine(10, &[20], Cut)])?;
    let mut w = open(&saved, Drawn::Native);
    let tab = w.sessions.tab();
    enter(&mut w, id(13), ModelEdit::EditCombine);
    let scene = live_scene(&mut gpu, &saved);
    let input = ready(&mut gpu, &mut w, &scene);
    assert_eq!(input.scene(&scene).catalogue.len(), 3);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.take_model_request().is_none());
    ui.press(&mut w, "Part 30", true);
    w.open(&path);
    assert!(!w.creates.sketch.active());
    w.switch(tab);
    ui.press(&mut w, "Intersect", false);
    ui.press(&mut w, "Keep tools", false);
    let req = request(&mut w, &mut ui);
    let object = id(13);
    let expected = [
        EditChange::SetCombineTools {
            object,
            tools: vec![id(20), id(30)],
        },
        EditChange::SetOperation {
            object,
            operation: Intersect,
        },
        EditChange::SetKeepTools {
            object,
            keep_tools: true,
        },
    ];
    assert_eq!(bytes(&req.changes), bytes(&expected));
    cli(&saved, &tmp.path().join("edited.fcad"), &expected)?;
    assert!(apply(&mut w, req));
    assert_eq!(w.scene.catalogue.len(), 3);
    Ok(())
}

#[test]
fn shared_tool_can_be_picked_even_while_a_second_target_consumes_it() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let Some(mut gpu) = renderer() else {
        return Ok(());
    };
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("shared.fcad");
    parts(&path, &[combine(20, &[10], Cut), combine(30, &[10], Cut)])?;
    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Part 10 · in Join 20, Join 30 · body", false);
    ui.press(&mut w, "Consumed by Join 20", false);
    assert_eq!(
        w.tabs.model_navigation(w.sessions.tab()).selected,
        Some((id(23), Some(id(20)), None))
    );
    for (target, visible) in [(20, 2), (30, 3)] {
        let path = w.sessions.export_source().expect("file").path().to_owned();
        let accepted = live_scene(&mut gpu, &path);
        enter(&mut w, id(target + 3), ModelEdit::EditCombine);
        let input = ready(&mut gpu, &mut w, &accepted);
        let scene = input.scene(&accepted);
        let picture = scene.prepared.snapshot();
        let mut camera = ferritecad_viewport::Camera::new();
        camera.resize(400, 400);
        camera.look_from(ferritecad_viewport::StandardView::Top);
        camera.frame(scene.visibility.bounds(picture).expect("parts"))?;
        let [x, y] = camera.project_point([5., 5., 10.]).expect("tool");
        let hit = gpu.pointer_hit(
            &scene.prepared,
            &camera,
            &scene.visibility,
            x as u32,
            y as u32,
            1.,
        )?;
        let picked = crate::selection_at(hit, picture, &scene.faces, &scene.edges, &scene.vertices);
        let index = picked.owning_definition(picture).expect("tool");
        let editor = &mut w.creates.sketch.combine;
        editor.click(index);
        assert!(editor.form.as_ref().expect("edit").tools.is_empty());
        editor.click(index);
        assert_eq!(editor.form.as_ref().expect("edit").tools, [id(10)]);
        ui.press(&mut w, "Keep tools", false);
        let req = request(&mut w, &mut ui);
        assert_eq!(
            bytes(&req.changes),
            bytes(&[EditChange::SetKeepTools {
                object: id(target + 3),
                keep_tools: true
            }])
        );
        assert!(apply(&mut w, req));
        assert_eq!(w.scene.catalogue.len(), visible);
    }
    Ok(())
}

#[test]
fn a_failed_cut_can_be_repaired_without_losing_the_form() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let Some(mut gpu) = renderer() else {
        return Ok(());
    };
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("failed.fcad");
    parts(&path, &[combine(20, &[30], Cut)])?;
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, id(23), ModelEdit::EditCombine);
    let scene = live_scene(&mut gpu, &path);
    let _input = ready(&mut gpu, &mut w, &scene);
    let mut ui = Ui::new(&mut w);
    w.creates.sketch.combine.choose(id(20));
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|s| s.contains("cannot use itself"))
    );
    ui.press(&mut w, "Part 30", true);
    ui.press(&mut w, "Part 10", true);
    let req = request(&mut w, &mut ui);
    assert!(apply(&mut w, req));
    Ok(())
}

/// Place a second solid over part of the tool so showing both would
/// leave the tool's own pick surface obstructed.
pub(crate) fn consume(doc: &mut Document, plane: ObjectId, tool: ObjectId) -> Result<()> {
    use ferritecad_fixtures::result_sets::{extrusion, rectangle};
    doc.write_changes(&crate::combine_model::body(
        80,
        rectangle(plane, [-2., -2.], [28., 30.])?,
        extrusion(id(81), NewBody, 14.)?,
    ))?;
    doc.write_changes(&[EditChange::AddFeature {
        body: id(80),
        object: id(83),
        name: None,
        feature: FeatureAddition::Combine {
            tools: vec![tool],
            operation: Add,
            keep_tools: false,
        },
    }])?;
    Ok(())
}

pub(crate) fn visible(scene: &crate::LiveScene<crate::PreparedSnapshot>) -> Vec<ObjectId> {
    scene
        .catalogue
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            if let ferritecad_scene::SceneItem::Body(id) = e.item
                && scene.visibility.shows(i, scene.prepared.snapshot())
            {
                Some(id)
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn nested_consumption_and_rollback_follow_the_shown_history() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let Some(mut gpu) = renderer() else {
        return Ok(());
    };
    let tmp = tempfile::tempdir()?;
    for (rollback, expected) in [
        (None, vec![id(10)]),
        (Some(10), vec![id(10), id(20)]),
        (Some(20), vec![id(10), id(30)]),
    ] {
        let path = tmp.path().join(format!("chain-{rollback:?}.fcad"));
        let mut changes = vec![combine(20, &[30], Add), combine(10, &[20], Add)];
        if let Some(n) = rollback {
            changes.push(EditChange::SetRollback {
                object: id(n),
                feature: Some(id(n + 2)),
            });
        }
        parts(&path, &changes)?;
        let mut w = open(&path, Drawn::Native);
        let accepted = live_scene(&mut gpu, &path);
        assert_eq!(visible(&accepted), expected);
        let source = w.scene.edit_source.as_ref().expect("tree");
        let hidden = ferritecad_document::consumed_bodies(&source.objects);
        for n in [10, 20, 30] {
            assert_eq!(
                hidden.contains(&id(n)),
                !source.consumers.links(id(n)).is_empty()
            );
        }
        enter(&mut w, id(23), ModelEdit::EditCombine);
        let input = ready(&mut gpu, &mut w, &accepted);
        let inputs = visible(input.scene(&accepted));
        assert!(inputs.contains(&id(20)) && inputs.contains(&id(30)));
        assert_eq!(visible(&accepted), expected);
    }
    Ok(())
}

#[test]
fn editing_the_first_tool_of_a_chain_hides_every_body_built_from_it() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let Some(mut gpu) = renderer() else {
        return Ok(());
    };
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("chain.fcad");
    parts(&path, &block(40, 10., 6., 10.)?)?;
    let mut doc = Document::open(&path)?;
    doc.write_changes(&[
        combine(30, &[40], Add),
        combine(20, &[30], Add),
        combine(10, &[20], Add),
    ])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let mut accepted = live_scene(&mut gpu, &path);
    assert_eq!(visible(&accepted), [id(10)]);
    enter(&mut w, id(33), ModelEdit::EditCombine);
    let mut input = ready(&mut gpu, &mut w, &accepted);
    assert_eq!(visible(input.scene(&accepted)), [id(30), id(40)]);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Cut", true);
    let (address, step) = crate::sessions::preview::tests::receive(
        &mut w.sessions,
        ui.preview.take().expect("preview"),
    );
    w.sessions
        .finish_preview(address, step, |loaded| {
            let shown = input.preview_visibility(loaded);
            let bodies: Vec<_> = loaded
                .catalogue
                .iter()
                .enumerate()
                .filter(|(i, _)| shown.shows(*i, &loaded.snapshot))
                .map(|(_, entry)| &entry.item)
                .collect();
            assert_eq!(bodies, [&ferritecad_scene::SceneItem::Body(id(30))]);
            // The preview has lost the tool, but its section is still a
            // valid input. Neither consumer may cover it in either picture.
            use ferritecad_viewport::{Camera, FacePickId, PickId, SectionPlane, StandardView};
            let plane = Some(SectionPlane {
                normal: [0., 0., 1.],
                offset: 5.,
            });
            let model = input.hover_scene(&mut accepted);
            let mut trial = gpu.prepare(loaded.snapshot.clone().into())?;
            gpu.set_section(&mut model.prepared, plane)?;
            gpu.set_section(&mut trial, plane)?;
            let pictures = model.pictures(Some(&trial));
            let mut camera = Camera::new();
            camera.resize(480, 480);
            camera.look_from(StandardView::Top);
            camera.frame(
                model
                    .visibility
                    .bounds(pictures.pick.snapshot())
                    .expect("tools"),
            )?;
            let display = gpu.render_for_picking(pictures.display, &camera, &shown)?;
            let [x, y] = camera
                .project_point([14., 5., 5.])
                .expect("tool")
                .map(|v| v as u32);
            assert_eq!(display.pick_at(x, y), PickId::NOTHING);
            let hit = gpu.pointer_hit(pictures.pick, &camera, &model.visibility, x, y, 1.)?;
            assert_eq!(hit.face(), FacePickId::NOTHING);
            let i = pictures
                .pick
                .snapshot()
                .definition(hit.definition())
                .expect("tool body");
            assert_eq!(
                model.catalogue[i].item,
                ferritecad_scene::SceneItem::Body(id(40))
            );
            Ok(())
        })
        .expect("preview of the first joint");
    Ok(())
}

#[test]
fn edit_the_punch_depth_and_keep_the_fillet_on_the_joint_rim() -> Result<()> {
    use crate::combine_model::body;
    use ferritecad_document::{
        DatumPlane, EntityKind, EntityReference, Expression, ReferenceMeaning, Selection,
    };
    use ferritecad_eval::rebuild_cold;
    use ferritecad_fixtures::{datum_planes::circle, result_sets::extrusion};
    use ferritecad_kernel::{OperationContext, SubShapeKind as Kind};
    use ferritecad_occt::OcctKernel;
    use ferritecad_types::{Transform, Vec3};
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("rim.fcad");
    let mut d = base(&path)?;
    d.write_changes(&block(10, 0., 10., 10.)?)?;
    // Start below the plate so the rim is born in Combine.
    d.write_changes(&[EditChange::AddDatumPlane {
        object: id(2),
        name: None,
        plane: DatumPlane::Fixed {
            placement: Transform::from_translation(Vec3::new(0., 0., -1.)?)?,
        },
    }])?;
    d.write_changes(&body(
        20,
        circle(id(2), [5., 5.], 2.)?,
        extrusion(id(21), NewBody, 4.)?,
    ))?;
    d.write_changes(&[combine(10, &[20], Cut)])?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    let names = &b.topology().features[&id(13)];
    let edge = names
        .topology
        .entities(Kind::Edge)
        .find(|edge| {
            let faces = &names.topology.adjacent_faces[edge];
            [12, 22].into_iter().all(|owner| {
                faces.iter().any(|face| {
                    b.topology().producer(&names.entities[face].digest) == Some(id(owner))
                })
            })
        })
        .expect("entry rim");
    let name = names.entities[&edge];
    assert_eq!(b.topology().producer(&name.digest), Some(id(13)));
    let rim = EntityReference::new(ReferenceMeaning {
        kind: EntityKind::Edge,
        producer: id(13),
        selection: Selection::One,
        digest: name.digest,
    });
    b.release_all(&mut k);
    d.write_changes(&[EditChange::AddFeature {
        body: id(10),
        object: id(14),
        name: None,
        feature: FeatureAddition::Fillet {
            edges: vec![rim],
            radius_mm: Expression::constant(0.5)?,
            variable: None,
        },
    }])?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let start = k.shape_stats(b.shape(id(14)).expect("fillet"))?.1;
    b.release_all(&mut k);
    d.close()?;
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, id(22), ModelEdit::EditExtrude);
    let mut ui = Ui::new(&mut w);
    ui.type_value(&mut w, "4", "7");
    ui.press(&mut w, "Apply", true);
    let req = w.creates.sketch.take_model_request().expect("depth");
    assert!(apply(&mut w, req));
    let doc = Document::open_read_only(w.sessions.export_source().expect("edit").path())?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let now = k.shape_stats(b.shape(id(14)).expect("fillet"))?.1;
    assert!((start - now - 12. * std::f64::consts::PI).abs() < 1e-6);
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn cycle_miss_and_empty_result_keep_the_draft_and_cli_details() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for (operation, tool, cycle) in [
        ("Cut", 30, false),
        ("Intersect", 30, false),
        ("Add", 10, true),
    ] {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("source.fcad");
        let ops = if cycle {
            vec![combine(10, &[20], Add)]
        } else {
            vec![]
        };
        parts(&path, &ops)?;
        let mut w = open(&path, Drawn::Native);
        let mut ui = Ui::new(&mut w);
        let before = version(&w);
        let initial = fs::read(&path)?;
        ui.press(&mut w, "Bodies", false);
        ui.press(&mut w, "Combine…", false);
        ui.press(&mut w, "Part 20", true);
        ui.press(&mut w, &format!("Part {tool}"), true);
        ui.press(&mut w, operation, true);
        let req = request(&mut w, &mut ui);
        let peer =
            crate::feature_parity::cli(&path, &tmp.path().join("peer.fcad"), &req.changes, 2)?;
        assert!(!apply(&mut w, req));
        assert_eq!(
            w.sessions.status,
            format!(
                "Could not apply the change: {}",
                peer["error"]["message"].as_str().expect("refusal")
            )
        );
        assert_eq!(
            w.sessions.outcome().details,
            peer["error"]["details"].as_str()
        );
        assert!(w.creates.sketch.combine.active());
        assert_eq!(before, version(&w));
        assert_eq!(initial, fs::read(&path)?);
        ui.press(&mut w, &format!("Part {tool}"), true);
        ui.press(&mut w, if cycle { "Part 30" } else { "Part 10" }, true);
        let req = request(&mut w, &mut ui);
        assert!(apply(&mut w, req));
    }
    Ok(())
}

#[test]
fn an_import_and_the_target_explain_the_cli_refusal_before_apply() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("import.fcad");
    let step = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step/canonical/01-single-part.step");
    assert!(
        Command::new(crate::creates::tests::ferritecad())
            .arg("import-step")
            .arg(step)
            .arg("-o")
            .arg(&path)
            .output()?
            .status
            .success()
    );
    let mut doc = Document::open(&path)?;
    let imported = doc.objects()?[0].id;
    doc.write_changes(&[EditChange::AddDatumPlane {
        object: id(1),
        name: None,
        plane: ferritecad_document::DatumPlane::Fixed {
            placement: ferritecad_types::Transform::IDENTITY,
        },
    }])?;
    doc.write_changes(&block(10, 0., 10., 10.)?)?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Bodies", false);
    ui.press(&mut w, "Combine…", false);
    let editor = &mut w.creates.sketch.combine;
    editor.choose(id(10));
    for tool in [imported, id(10)] {
        editor.choose(tool);
        let changes = [EditChange::AddFeature {
            body: id(10),
            object: id(13),
            name: None,
            feature: FeatureAddition::Combine {
                tools: vec![tool],
                keep_tools: false,
                operation: Add,
            },
        }];
        let peer =
            crate::feature_parity::cli(&path, &tmp.path().join("invalid.fcad"), &changes, 2)?;
        let form = editor.form.as_ref().expect("form");
        assert!(form.tools.is_empty());
        assert_eq!(form.problem.as_deref(), peer["error"]["message"].as_str());
    }
    Ok(())
}
