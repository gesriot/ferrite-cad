// SPDX-License-Identifier: MIT
use super::{draft_model::*, pick, request};
use crate::{
    feature_parity::{cli, compare, native},
    sessions::tests::tabs::Drawn,
    sketch_mode::tests::{
        widgets::{Ui, rect, text},
        window::{apply, enter, open, version},
    },
};
use ferritecad_document::*;
use ferritecad_types::{Result, Unit};
use ferritecad_ui::ModelEdit;

fn check_walls(faces: &[EntityReference], walls: &[EntityReference]) {
    assert_eq!(faces.len(), walls.len());
    for (picked, expected) in faces.iter().zip(walls) {
        assert_eq!(picked.meaning, expected.meaning);
    }
}

#[test]
fn native_four_picks_match_cli_at_both_neutral_sections() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for (plane, reversed, volume) in [
        (id(1), false, 23135.319053),
        (id(1), true, 24885.092324),
        (id(8), false, 24002.551422),
    ] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("plate.fcad");
        let Blank { mut doc, walls, .. } = stock(&path, Unit::Millimeter, false)?;
        doc.write_changes(&[EditChange::AddDatumPlane {
            object: id(8),
            name: Some("Middle".into()),
            plane: DatumPlane::Offset {
                from: id(1),
                distance_mm: number(5.),
            },
        }])?;
        doc.close()?;
        let mut w = open(&path, Drawn::Native);
        crate::commands::select_row(
            w.scene.edit_source.as_ref().expect("source"),
            w.tabs.model_navigation(w.sessions.tab()),
            (id(2), None, None),
        );
        let mut ui = Ui::new(&mut w);
        assert_eq!(ui.press(&mut w, "Draft…", false).tool_refusal, None);
        for face in &walls {
            pick(&mut w, &mut ui, *face);
        }
        if reversed {
            ui.press(&mut w, "Reversed", false);
        }
        if plane == id(8) {
            ui.press(&mut w, "Plane 1", true);
            ui.press(&mut w, "Middle", true);
        }
        let frame = ui.settle(&mut w);
        assert_eq!(
            text(&frame).iter().filter(|s| *s == "Remove face").count(),
            4
        );
        for label in [
            "Neutral plane",
            "Reversed",
            "Angle (deg)",
            "Apply",
            "Cancel",
        ] {
            let r = rect(&frame, label, true);
            assert!(r.bottom() < 768. && r.right() < 988., "{label}: {r:?}");
        }
        let req = request(&mut w, &mut ui, "Apply");
        let [
            EditChange::AddFeature {
                object,
                feature: FeatureAddition::Draft { faces, .. },
                ..
            },
        ] = &req.changes[..]
        else {
            panic!("one Draft")
        };
        let object = *object;
        check_walls(faces, &walls);
        let expected = EditChange::AddFeature {
            object,
            body: id(2),
            name: Some("Draft".into()),
            feature: FeatureAddition::Draft {
                faces: faces.clone(),
                plane,
                reversed,
                angle: five(),
            },
        };
        assert!(apply(&mut w, req), "{}", w.sessions.status);
        compare(&mut w, &path, &[expected], object, 6, volume)?;
    }
    Ok(())
}

#[test]
fn native_saved_angle_refusal_and_direction_edit_preserve_the_transaction() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("draft.fcad");
    let Blank { mut doc, walls, .. } = stock(&path, Unit::Millimeter, false)?;
    doc.write_changes(&[draft(walls, id(1), false, five())])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let old = version(&w);
    let file = super::path(&w);
    let bytes = std::fs::read(&file)?;
    w.open_from_tree(id(7), ModelEdit::EditDraft);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.take_model_request().is_none());
    assert_eq!(bytes, std::fs::read(&file)?);
    let angle = |v: f64| EditChange::constant(id(7), ExpressionSlot::DraftAngle, v.to_radians());
    ui.type_value(&mut w, "5", "90");
    let req = request(&mut w, &mut ui, "Apply");
    let peer = cli(&path, &dir.path().join("failed.fcad"), &[angle(90.)?], 2)?;
    assert!(!apply(&mut w, req));
    let reason = "invalid input: draft angle must be greater than 0 and less than 90 degrees";
    assert_eq!(
        peer["error"]["message"],
        format!("Draft {}: {reason}", id(7))
    );
    let shown = format!("Could not apply the change: Draft: {reason}");
    assert_eq!(w.sessions.status, shown);
    assert!(text(&ui.settle(&mut w)).contains(&shown));
    assert_eq!(version(&w), old);
    ui.type_value(&mut w, "90", "3");
    assert!(!text(&ui.settle(&mut w)).contains(&shown));
    ui.press(&mut w, "Reversed", false);
    ui.press(&mut w, "Plane 1", true);
    ui.press(&mut w, "Plane 2", true);
    let req = request(&mut w, &mut ui, "Apply");
    let expected = [
        EditChange::SetDraftPlane {
            object: id(7),
            plane: id(5),
        },
        EditChange::SetDraftDirection {
            object: id(7),
            reversed: true,
        },
        angle(3.)?,
    ];
    assert_eq!(req.changes, expected);
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    compare(&mut w, &path, &expected, id(7), 6, volume_at(-3.))
}

#[test]
fn native_repair_failed_face_list_keeps_angle_formula() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("broken.fcad");
    let Blank {
        mut doc,
        walls,
        top,
    } = stock(&path, Unit::Millimeter, false)?;
    let formula = Expression::new("2 deg + 3 deg", 5f64.to_radians())?;
    doc.write_changes(&[draft(vec![top], id(1), false, formula)])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, id(7), ModelEdit::EditDraft);
    let mut ui = Ui::new(&mut w);
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|s| s.contains("2 deg + 3 deg"))
    );
    ui.press(&mut w, "Remove face", false);
    for face in &walls {
        pick(&mut w, &mut ui, *face);
    }
    let req = request(&mut w, &mut ui, "Apply");
    let [EditChange::SetFaces { faces, .. }] = &req.changes[..] else {
        panic!("only faces")
    };
    check_walls(faces, &walls);
    let expected = EditChange::SetFaces {
        object: id(7),
        faces: faces.clone(),
    };
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    compare(&mut w, &path, &[expected], id(7), 6, 23135.319053)
}

#[test]
fn native_adding_a_face_clears_the_refusal_of_an_empty_draft() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let Blank { doc, walls, .. } = stock(&path, Unit::Millimeter, false)?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, id(2), ModelEdit::Draft);
    let mut ui = Ui::new(&mut w);
    let refused = |ui: &mut Ui, w: &mut _| {
        text(&ui.settle(w))
            .iter()
            .any(|s| s.starts_with("Could not apply the change:"))
    };
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.take_model_request().is_none());
    assert!(refused(&mut ui, &mut w));
    pick(&mut w, &mut ui, walls[0]);
    assert!(!refused(&mut ui, &mut w));
    Ok(())
}

#[test]
fn preview_draft_cancel() -> ferritecad_types::Result<()> {
    if !crate::feature_parity::native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("stock.fcad");
    let Blank { doc, walls, .. } = stock(&path, Unit::Millimeter, false)?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, id(2), ModelEdit::Draft);
    let mut ui = Ui::new(&mut w);
    pick(&mut w, &mut ui, walls[0]);
    ui.type_value(&mut w, "5", "3");
    crate::sessions::preview::tests::cancel_changed(&mut w, &mut ui);
    Ok(())
}

#[test]
fn saved_draft_picks_walls_before_the_taper() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let Some(mut renderer) = crate::feature_input::tests::renderer() else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("walls.fcad");
    let Blank { mut doc, walls, .. } = stock(&path, Unit::Millimeter, false)?;
    doc.write_changes(&[draft(vec![walls[0]], id(1), false, five())])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    w.open_from_tree(id(7), ModelEdit::EditDraft);
    let accepted =
        crate::sessions::tests::add_fillet::form_picking::live_scene(&mut renderer, &path);
    let input = crate::feature_input::tests::ready(&mut renderer, &mut w, &accepted);
    let scene = input.scene(&accepted);
    let picture = scene.prepared.snapshot();
    let v = version(&w);
    let mut ui = Ui::new(&mut w);
    ui.settle(&mut w);
    for wall in &walls[..2] {
        let face = (0..picture.face_count())
            .filter_map(|i| picture.face_of(0, i))
            .find(|&id| matches!(scene.faces.of(id,picture),[m] if m.digest==wall.meaning.digest))
            .expect("wall");
        w.creates.sketch.picker().expect("picker").click(
            scene,
            Some(v),
            ferritecad_viewport::Marked::Face(face),
        );
    }
    ui.settle(&mut w);
    let req = request(&mut w, &mut ui, "Apply");
    let [EditChange::SetFaces { faces, .. }] = &req.changes[..] else {
        panic!("only walls")
    };
    assert_eq!(faces.len(), 1);
    assert_eq!(faces[0].meaning, walls[1].meaning);
    assert!(apply(&mut w, req));
    Ok(())
}
