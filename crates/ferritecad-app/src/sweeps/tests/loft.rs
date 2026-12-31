// SPDX-License-Identifier: MIT
use super::*;
use crate::sketch_mode::tests::{
    tools::parity,
    window::{click, finish, start_new},
};
use ferritecad_types::Result;

fn squares(root: &Path) -> Result<(Window, Ui, Vec<ObjectId>)> {
    let path = root.join("sections.fcad");
    Document::create(&path)?.close()?;
    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    let mut ids = Vec::new();
    for (z, half) in [("0", 10.), ("10", 5.), ("20", 10.)] {
        start_new(&mut w, &mut ui);
        if z != "0" {
            ui.type_value(&mut w, "0", z);
        }
        ui.press(&mut w, "Rectangle", false);
        click(&mut w, point(-half, -half), false);
        let size = (half * 2.).to_string();
        ui.settle(&mut w);
        ui.frame(&mut w, vec![egui::Event::Text(size.clone())]);
        ui.key(&mut w, egui::Key::Tab);
        ui.settle(&mut w);
        ui.frame(&mut w, vec![egui::Event::Text(size)]);
        ui.key(&mut w, egui::Key::Enter);
        let change = finish(&mut w, &mut ui);
        let Some(EditChange::AddSketch { object, .. }) = change.changes.last() else {
            panic!("one new square")
        };
        ids.push(*object);
        parity(&mut w, change);
    }
    ui.press(&mut w, "Sketch 1", false);
    assert_eq!(ui.press(&mut w, "Loft…", false).tool_refusal, None);
    Ok((w, ui, ids))
}

fn solid(w: &mut Window, change: EditRequest, id: ObjectId, faces: u64, volume: f64) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let before = dir.path().join("source.fcad");
    std::fs::copy(&change.source, &before)?;
    let expected = change.changes.clone();
    assert!(apply(w, change), "{}", w.sessions.status);
    crate::feature_parity::compare(w, &before, &expected, id, faces, volume)
}

fn new_loft(change: &EditRequest, sections: &[ObjectId], ruled: bool) {
    let [
        EditChange::AddBody {
            feature,
            feature_name,
            ..
        },
    ] = &change.changes[..]
    else {
        panic!("one Loft body")
    };
    assert_eq!(feature_name.as_deref(), Some("Loft 1"));
    assert_eq!(
        *feature,
        FeatureAddition::Loft {
            profiles: sections.to_vec(),
            ruled,
            operation: SolidOperation::NewBody,
        }
    );
}

#[test]
fn native_loft_tree_and_list_preserve_order_and_edit_only_changed_fields() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let (mut w, mut ui, ids) = squares(dir.path())?;
    let one = request(&mut w, &mut ui);
    new_loft(&one, &ids[..1], false);
    let reason = "invalid input: expected 2 to 100 profile sketches";
    let cli = format!("Loft {}: {reason}", feature_id(&one));
    super::refused_as(
        &mut w,
        &mut ui,
        one,
        Some((&cli, &format!("Loft 1: {reason}"))),
    );
    ui.press(&mut w, "Sketch 2", false);
    let pair = request(&mut w, &mut ui);
    new_loft(&pair, &ids[..2], false);
    let id = feature_id(&pair);
    solid(&mut w, pair, id, 6, 7000. / 3.)?;
    w.open_from_tree(id, ModelEdit::EditLoft);
    untouched(&mut w, &mut ui);
    choose(&mut ui, &mut w, "Add section…", "Sketch 3");
    ui.press(&mut w, "Ruled", true);
    let ruled = request(&mut w, &mut ui);
    assert_eq!(
        ruled.changes,
        [
            EditChange::SetLoftProfiles {
                object: id,
                profiles: ids
            },
            EditChange::SetLoftRuled {
                object: id,
                ruled: true
            },
        ]
    );
    solid(&mut w, ruled, id, 10, 14000. / 3.)?;
    enter(&mut w, id, ModelEdit::EditLoft);
    ui.press(&mut w, "Remove", true);
    choose(&mut ui, &mut w, "Add section…", "Sketch 3");
    untouched(&mut w, &mut ui);
    ui.press(&mut w, "Ruled", true);
    let smooth = request(&mut w, &mut ui);
    assert_eq!(
        smooth.changes,
        [EditChange::SetLoftRuled {
            object: id,
            ruled: false
        }]
    );
    solid(&mut w, smooth, id, 6, 11200. / 3.)
}

#[test]
fn native_turn_back_refusal_and_saved_failure_are_repaired_by_up_and_down() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let (mut w, mut ui, ids) = squares(dir.path())?;
    ui.press(&mut w, "Sketch 3", false);
    ui.press(&mut w, "Sketch 2", false);
    let bad = request(&mut w, &mut ui);
    new_loft(&bad, &[ids[0], ids[2], ids[1]], false);
    let broken = dir.path().join("broken.fcad");
    std::fs::copy(&bad.source, &broken)?;
    let mut doc = Document::open(&broken)?;
    doc.write_changes(&bad.changes)?;
    doc.close()?;
    let failed = feature_id(&bad);
    refused(&mut w, &mut ui, bad);
    assert!(
        w.sessions
            .outcome(ferritecad_ui::Language::English)
            .details
            .is_some()
    );
    ui.press(&mut w, "Up", true);
    let fixed = request(&mut w, &mut ui);
    new_loft(&fixed, &ids, false);
    let id = feature_id(&fixed);
    solid(&mut w, fixed, id, 6, 11200. / 3.)?;
    assert_eq!(
        w.sessions.outcome(ferritecad_ui::Language::English).details,
        None
    );

    let mut w = open(&broken, Drawn::Native);
    enter(&mut w, failed, ModelEdit::EditLoft);
    let mut ui = Ui::new(&mut w);
    untouched(&mut w, &mut ui);
    // Move the middle row down, leaving the same order as the first repair.
    let labels = ui.settle(&mut w);
    let middle = crate::sketch_mode::tests::widgets::rect(&labels, "2. Sketch 3", false);
    let down = crate::sketch_mode::tests::widgets::rect(&labels, "Down", false);
    let at = egui::pos2(down.center().x, middle.center().y);
    ui.frame(&mut w, crate::sketch_mode::tests::widgets::clicks(at));
    let fix = request(&mut w, &mut ui);
    assert_eq!(
        fix.changes,
        [EditChange::SetLoftProfiles {
            object: failed,
            profiles: ids
        }]
    );
    solid(&mut w, fix, failed, 6, 11200. / 3.)
}

#[test]
fn preview_loft_cancel() -> ferritecad_types::Result<()> {
    if native() {
        let dir = tempfile::tempdir()?;
        let (mut w, mut ui, _) = squares(dir.path())?;
        ui.press(&mut w, "Sketch 2", false);
        ui.press(&mut w, "Ruled", true);
        crate::sessions::preview::tests::cancel_changed(&mut w, &mut ui);
    }
    Ok(())
}
