// SPDX-License-Identifier: MIT
use super::pattern_model::*;
use super::*;
use crate::{
    sessions::tests::tabs::{Drawn, Window},
    sketch_mode::tests::{
        widgets::{Ui, text},
        window::{apply, enter, open, version},
    },
};
use ferritecad_document::{DatumPlane, Document, EntityKind, Pattern, ReferenceMeaning, Selection};
use ferritecad_fixtures::datum_planes::{circle, sweep_face};
use ferritecad_kernel::{GeometryKernel, NamingInput, OperationContext, SubShapeKind};
use ferritecad_occt::OcctKernel;
use ferritecad_topology::generative::Name;
use ferritecad_types::{ContentHash, Dimension, StableEntityId};
use std::{
    collections::BTreeSet,
    f64::consts::{PI, TAU},
    fs,
    process::Command,
};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn constant(n: f64) -> Expression {
    Expression::constant(n).expect("finite dimension")
}

fn hole() -> PatternSource {
    PatternSource::Features {
        features: vec![id(6)],
    }
}

const X: PatternDirection = PatternDirection::Vector {
    x: 1.,
    y: 0.,
    z: 0.,
};

fn linear(direction: PatternDirection, count: f64) -> PatternTransform {
    PatternTransform::Linear {
        second: None,
        direction,
        reversed: false,
        count: constant(count),
        spacing_mm: constant(10.),
    }
}

fn current(w: &Window) -> PathBuf {
    w.sessions.export_source().expect("owner").path().into()
}

fn select(w: &mut Window, object: ObjectId) {
    let source = w.scene.edit_source.as_ref().expect("catalogue");
    let row = source
        .model_tree
        .rows
        .iter()
        .find(|r| r.id.0 == object)
        .expect("row");
    crate::commands::select_row(source, w.tabs.model_navigation(w.sessions.tab()), row.id);
}

fn add_source(w: &mut Window, ui: &mut Ui, object: ObjectId) {
    select(w, object);
    ui.press(w, "Add selected feature", true);
}

fn request(w: &mut Window, ui: &mut Ui, button: &str) -> EditRequest {
    ui.press(w, button, true);
    w.creates
        .sketch
        .take_model_request()
        .unwrap_or_else(|| panic!("no request from {button}: {:?}", text(&ui.settle(w))))
}

fn open_form(path: &Path, object: ObjectId, edit: ModelEdit) -> (Window, Ui) {
    let mut w = open(path, Drawn::Native);
    let ui = Ui::new(&mut w);
    if edit == ModelEdit::EditPattern {
        w.open_from_tree(object, edit);
    } else {
        enter(&mut w, object, edit);
    }
    (w, ui)
}

fn saved(path: &Path, changes: &[EditChange]) -> Result<(Window, Ui)> {
    let mut doc = plate(path, 60.)?;
    doc.write_changes(changes)?;
    doc.close()?;
    Ok(open_form(path, id(8), ModelEdit::EditPattern))
}

fn payload(path: &Path, object: ObjectId) -> Result<Pattern> {
    let record = Document::open_read_only(path)?
        .object(object)?
        .expect("saved pattern");
    let ObjectPayload::Pattern(p) = record.payload else {
        panic!("pattern")
    };
    Ok(p)
}

fn cli(path: &Path, changes: &[EditChange], code: i32) -> Result<serde_json::Value> {
    let input = path.with_extension("json");
    let peer = path.with_extension("peer.fcad");
    fs::write(
        &input,
        ferritecad_fixtures::edit_request_json(changes).to_string(),
    )?;
    let version = Document::open_read_only(path)?.content_version()?;
    let output = Command::new(crate::creates::tests::ferritecad())
        .arg("edit")
        .arg(path)
        .arg("--expect-version")
        .arg(version.to_string())
        .arg("--request")
        .arg(input)
        .arg("-o")
        .arg(&peer)
        .arg("--json")
        .output()?;
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert_eq!(peer.exists(), code == 0);
    Ok(serde_json::from_slice(&output.stdout).expect("CLI reply"))
}

fn cold(path: &Path, feature: ObjectId, volume: f64) -> Result<(usize, BTreeSet<Name>)> {
    let doc = Document::open_read_only(path)?;
    let mut k = OcctKernel::new()?;
    let b = ferritecad_eval::rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let shape = b.shape(feature).expect("built pattern");
    assert!(k.is_valid(shape)?);
    let actual = k.shape_stats(shape)?.1;
    assert!((actual - volume).abs() < 1e-7, "{actual} vs {volume}");
    let named = &b.topology().features[&feature];
    let result = (
        named.entities.len(),
        named.bindings.keys().copied().collect(),
    );
    println!(
        "Cold pattern: {actual} mm³, {} entities, {} names",
        result.0,
        named.bindings.len()
    );
    b.release_all(&mut k);
    Ok(result)
}

fn compare(
    path: &Path,
    w: &mut Window,
    request: EditRequest,
    source: PatternSource,
    transform: PatternTransform,
    volume: f64,
    entities: usize,
) -> Result<()> {
    let [EditChange::AddFeature { object, .. }] = request.changes[..] else {
        panic!("one addition")
    };
    let name = if matches!(transform, PatternTransform::Mirror { .. }) {
        "Mirror"
    } else {
        "Pattern"
    };
    // Share the feature identity so the two independent rebuilds have comparable names.
    let expected = EditChange::AddFeature {
        object,
        body: id(2),
        name: Some(name.into()),
        feature: FeatureAddition::Pattern { source, transform },
    };
    assert_eq!(request.changes, std::slice::from_ref(&expected));
    cli(path, &[expected], 0)?;
    let before = fs::read(path)?;
    assert!(apply(w, request), "{}", w.sessions.status);
    let window = path.with_extension("saved.fcad");
    assert!(
        w.save(ferritecad_jobs::SaveTarget::As(window.clone()))
            .published
    );
    assert_eq!(fs::read(path)?, before);
    let peer = path.with_extension("peer.fcad");
    let mut from_cli = payload(&peer, object)?;
    let shown = payload(&window, object)?;
    // The CLI allocates its own diagnostic reference UUID. Compare the complete meaning.
    if let PatternTransform::Circular {
        axis: PatternAxis::Edge { reference },
        ..
    } = &mut from_cli.transform
    {
        reference.id = shown.edge().expect("picked axis").id;
    }
    assert_eq!(shown, from_cli);
    assert_eq!(shown.previous, id(6));
    let (count, names) = cold(&window, object, volume)?;
    assert_eq!((count, names.len()), (entities, entities));
    assert_eq!(cold(&peer, object, volume)?, (count, names));
    Ok(())
}

fn add_row(w: &mut Window, ui: &mut Ui) -> EditRequest {
    add_source(w, ui, id(6));
    ui.press(w, "X", true);
    ui.type_value(w, "2", "5");
    request(w, ui, "Apply")
}

#[test]
fn native_row_matches_cli_after_cold_reopen() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("plate.fcad");
    plate(&path, 60.)?.close()?;
    let (mut w, mut ui) = open_form(&path, id(2), ModelEdit::Pattern);
    let req = add_row(&mut w, &mut ui);
    compare(
        &path,
        &mut w,
        req,
        hole(),
        linear(X, 5.),
        24000. - 450. * PI,
        56,
    )
}

#[test]
fn native_whole_mirror_in_a_face_datum_matches_cli_and_reopens_for_edit() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("half.fcad");
    let mut doc = plate(&path, 30.)?;
    let mut k = OcctKernel::new()?;
    let b = ferritecad_eval::rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let face = sweep_face(
        &b,
        &mut k,
        id(3),
        NamingInput::Curve(StableEntityId::from_bytes(id(401).to_bytes())?),
    )?;
    b.release_all(&mut k);
    doc.write_changes(&[EditChange::AddDatumPlane {
        object: id(7),
        name: Some("Centre plane".into()),
        plane: DatumPlane::Face {
            result: id(6),
            face,
            offset_mm: constant(0.),
        },
    }])?;
    doc.close()?;
    let mirror = || {
        let (mut w, mut ui) = open_form(&path, id(2), ModelEdit::Mirror);
        ui.press(&mut w, "Whole body", true);
        ui.press(&mut w, "Select plane", true);
        ui.press(&mut w, "Centre plane", true);
        (w, ui)
    };
    let (mut w, mut ui) = mirror();
    crate::sessions::preview::tests::cancel_changed(&mut w, &mut ui);
    let (mut w, mut ui) = mirror();
    let req = request(&mut w, &mut ui, "Apply");
    let object = req.changes[0].object();
    compare(
        &path,
        &mut w,
        req,
        PatternSource::Body,
        PatternTransform::Mirror {
            plane: PatternPlane::Datum { object: id(7) },
        },
        24000. - 180. * PI,
        54,
    )?;
    w.open_from_tree(object, ModelEdit::EditMirror);
    let labels = text(&ui.settle(&mut w));
    assert!(labels.contains(&"Edit Mirror".into()));
    assert!(!labels.contains(&"Linear".into()));
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.take_model_request().is_none());
    ui.press(&mut w, "Centre plane", true);
    ui.press(&mut w, "Plane 1", true);
    let edit = request(&mut w, &mut ui, "Apply");
    assert_eq!(
        edit.changes,
        [EditChange::SetPatternGeometry {
            object,
            geometry: PatternGeometry::Mirror {
                plane: PatternPlane::Datum { object: id(1) }
            },
        }]
    );
    Ok(())
}

mod editing;
mod picking;
mod transaction;

#[test]
fn preview_pattern_cancel() -> ferritecad_types::Result<()> {
    if !crate::feature_parity::native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("stock.fcad");
    plate(&path, 60.)?.close()?;
    let (mut w, mut ui) = open_form(&path, id(2), ModelEdit::Pattern);
    add_source(&mut w, &mut ui, id(6));
    ui.press(&mut w, "X", true);
    ui.type_value(&mut w, "2", "5");
    crate::sessions::preview::tests::cancel_changed(&mut w, &mut ui);
    Ok(())
}

#[test]
fn rib_picker_adds_a_row_and_undo_restores_the_single_web() -> Result<()> {
    use crate::rib::rib_model::{bracket, id};
    use crate::sketch_mode::tests::tools::{parity, volume};
    use ferritecad_document::RibSide;
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("bracket.fcad");
    bracket(&path, 0., &[[7., 13.], [13., 7.]], false)?;
    let mut doc = Document::open(&path)?;
    doc.write_changes(&[
        EditChange::constant(id(4), ExpressionSlot::ExtrudeDistance, 40.)?,
        EditChange::AddFeature {
            object: id(7),
            body: id(3),
            name: None,
            feature: FeatureAddition::Rib {
                sketch: id(6),
                thickness: constant(3.),
                side: RibSide::Both,
                draft: constant(0.),
            },
        },
    ])?;
    doc.close()?;
    let (mut w, mut ui) = open_form(&path, id(3), ModelEdit::Pattern);
    add_source(&mut w, &mut ui, id(7));
    ui.press(&mut w, "Z", true);
    ui.type_value(&mut w, "2", "3");
    let edit = request(&mut w, &mut ui, "Apply");
    parity(&mut w, edit);
    volume(&w, 16800.);
    w.step(true);
    volume(&w, 15600.);
    Ok(())
}

#[test]
fn along_curve_skips_one_copy_and_reopens_with_cli_parity() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("along.fcad");
    let mut doc = plate(&path, 60.)?;
    let mut profile = circle(id(1), [25., 20.], 15.)?;
    profile.curves[0].construction = true;
    doc.write_changes(&[sketch(7, profile)?])?;
    doc.close()?;
    let (mut w, mut ui) = open_form(&path, id(2), ModelEdit::Pattern);
    add_source(&mut w, &mut ui, id(6));
    ui.press(&mut w, "Along curve", true);
    let path_ref = Ref::Curve {
        sketch: id(7),
        curve: StableEntityId::from_bytes(id(700).to_bytes())?,
    };
    w.creates.sketch.patterns.sketch_curve(path_ref);
    ui.type_value(&mut w, "2", "6");
    ui.press(&mut w, "Follow tangent", true);
    w.creates.sketch.patterns.toggle(2);
    let req = request(&mut w, &mut ui, "Apply");
    let [EditChange::AddFeature { object, .. }] = req.changes[..] else {
        panic!("one pattern")
    };
    cli(&path, &req.changes, 0)?;
    assert!(apply(&mut w, req));
    let p = payload(&current(&w), object)?;
    let PatternTransform::AlongCurve(c) = p.transform else {
        panic!("curve")
    };
    assert_eq!(c.path, path_ref);
    assert_eq!(c.skipped, [2]);
    assert!(c.tangent);
    cold(&current(&w), object, 24000. - 450. * PI)?;
    w.open_from_tree(object, ModelEdit::EditPattern);
    let editor = &mut w.creates.sketch.patterns;
    assert!(
        editor
            .form
            .as_ref()
            .expect("edit")
            .changes(ferritecad_ui::Language::English)?
            .is_empty()
    );
    editor.toggle(2);
    assert_eq!(
        editor
            .form
            .as_ref()
            .expect("edit")
            .changes(ferritecad_ui::Language::English)?
            .len(),
        1
    );
    Ok(())
}

#[test]
fn a_selected_hole_or_body_is_already_the_source() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("plate.fcad");
    plate(&path, 60.)?.close()?;
    let body = open_source_body(&path)?;
    for command in ["Pattern…", "Mirror…"] {
        for (row, whole, features) in [
            (id(6), false, vec![id(6)]),
            (body, true, vec![]),
            // The base has nothing to add to or to cut from.
            (id(3), false, vec![]),
        ] {
            let mut w = open(&path, Drawn::Mock);
            let mut ui = Ui::new(&mut w);
            select(&mut w, row);
            assert_eq!(ui.press(&mut w, command, false).tool_refusal, None);
            let form = w.creates.sketch.patterns.form.as_ref().expect("form");
            assert_eq!(
                (form.whole, &form.features),
                (whole, &features),
                "{command}"
            );
        }
    }
    Ok(())
}

fn open_source_body(path: &Path) -> Result<ObjectId> {
    let doc = Document::open_read_only(path)?;
    let body = doc
        .objects()?
        .into_iter()
        .find(|o| matches!(o.payload, ObjectPayload::Body(_)));
    Ok(body.expect("body").id)
}
