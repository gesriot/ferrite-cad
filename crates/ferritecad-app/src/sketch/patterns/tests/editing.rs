// SPDX-License-Identifier: MIT
use super::*;

fn edit_count(w: &mut Window, ui: &mut Ui, from: &str, to: &str) -> Result<()> {
    ui.type_value(w, from, to);
    let req = request(w, ui, "Apply");
    assert_eq!(
        req.changes,
        [EditChange::constant(
            id(8),
            ExpressionSlot::PatternCount,
            3.
        )?]
    );
    assert!(apply(w, req), "{}", w.sessions.status);
    Ok(())
}

#[test]
fn native_edit_count_only_rebuilds_three_holes() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let (mut w, mut ui) = saved(&root.path().join("row.fcad"), &[row(5., 10.)?])?;
    let labels = text(&ui.settle(&mut w));
    assert!(labels.contains(&"Edit Pattern (Linear)".into()));
    assert!(!labels.contains(&"Circular".into()));
    ui.type_value(&mut w, "10", "10.00");
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.take_model_request().is_none());
    edit_count(&mut w, &mut ui, "5", "3")?;
    cold(&current(&w), id(8), 24000. - 270. * PI)?;
    Ok(())
}

#[test]
fn native_spacing_formula_is_shown_and_survives_editing_count() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let formula = Expression::new("pitch", 10.)?;
    let changes = [
        EditChange::AddParameter {
            object: id(21),
            name: "pitch".into(),
            dimension: Dimension::Length,
            expression: "10 mm".into(),
        },
        pattern(
            PatternTransform::Linear {
                second: None,
                direction: X,
                reversed: false,
                count: constant(5.),
                spacing_mm: formula.clone(),
            },
            hole(),
        ),
    ];
    let (mut w, mut ui) = saved(&root.path().join("formula.fcad"), &changes)?;
    let labels = text(&ui.settle(&mut w));
    assert!(labels.contains(&"pitch".into()));
    assert!(labels.contains(&"Spacing (mm)".into()));
    edit_count(&mut w, &mut ui, "5", "3")?;
    let PatternTransform::Linear { spacing_mm, .. } = payload(&current(&w), id(8))?.transform
    else {
        panic!("linear")
    };
    assert_eq!(spacing_mm, formula);
    Ok(())
}

#[test]
fn native_reverse_only_keeps_the_direction_and_the_count_formula() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let formula = Expression::new("1 + 1", 2.)?;
    let direction = PatternDirection::Vector {
        x: 0.,
        y: 1.,
        z: 0.,
    };
    let change = pattern(
        PatternTransform::Linear {
            second: None,
            direction,
            reversed: false,
            count: formula.clone(),
            spacing_mm: constant(10.),
        },
        hole(),
    );
    let (mut w, mut ui) = saved(&root.path().join("reverse.fcad"), &[change])?;
    let labels = text(&ui.settle(&mut w));
    assert!(labels.contains(&"1 + 1".into()));
    assert!(labels.contains(&"Count".into()));
    ui.press(&mut w, "Reversed", true);
    let req = request(&mut w, &mut ui, "Apply");
    assert_eq!(
        req.changes,
        [EditChange::SetPatternGeometry {
            object: id(8),
            geometry: PatternGeometry::Linear {
                direction,
                reversed: true
            },
        }]
    );
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    let PatternTransform::Linear { count, .. } = payload(&current(&w), id(8))?.transform else {
        panic!("linear")
    };
    assert_eq!(count, formula);
    Ok(())
}

#[test]
fn native_switch_to_body_changes_only_source() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let (mut w, mut ui) = saved(&root.path().join("body.fcad"), &[row(2., 10.)?])?;
    ui.press(&mut w, "Whole body", true);
    let req = request(&mut w, &mut ui, "Apply");
    assert_eq!(
        req.changes,
        [EditChange::SetPatternSource {
            object: id(8),
            source: PatternSource::Body,
        }]
    );
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    assert_eq!(payload(&current(&w), id(8))?.source, PatternSource::Body);
    Ok(())
}

#[test]
fn native_cli_diagonal_survives_a_count_edit() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("diagonal.fcad");
    plate(&path, 60.)?.close()?;
    let diagonal = PatternDirection::Vector {
        x: 1.,
        y: 1.,
        z: 0.,
    };
    cli(&path, &[pattern(linear(diagonal, 2.), hole())], 0)?;
    let (mut w, mut ui) = open_form(
        &path.with_extension("peer.fcad"),
        id(8),
        ModelEdit::EditPattern,
    );
    assert!(text(&ui.settle(&mut w)).contains(&"Saved: (1, 1, 0)".into()));
    edit_count(&mut w, &mut ui, "2", "3")?;
    assert_eq!(
        payload(&current(&w), id(8))?.transform,
        linear(diagonal, 3.)
    );
    Ok(())
}

#[test]
fn native_failed_direction_reopens_and_x_repairs_it() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let reference = EntityReference::new(ReferenceMeaning {
        producer: id(3),
        kind: EntityKind::Edge,
        digest: ContentHash::of_bytes(b"missing direction"),
        selection: Selection::One,
    });
    let input = pattern(linear(PatternDirection::Edge { reference }, 5.), hole());
    let (mut w, mut ui) = saved(&root.path().join("repair.fcad"), &[input])?;
    let source = w.scene.edit_source.as_ref().expect("catalogue");
    assert!(
        source
            .model_tree
            .rows
            .iter()
            .any(|row| row.id.0 == id(8) && row.note.starts_with("Failed: "))
    );
    ui.press(&mut w, "X", true);
    let req = request(&mut w, &mut ui, "Apply");
    assert_eq!(
        req.changes,
        [EditChange::SetPatternGeometry {
            object: id(8),
            geometry: PatternGeometry::Linear {
                direction: X,
                reversed: false
            },
        }]
    );
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    cold(&current(&w), id(8), 24000. - 450. * PI)?;
    Ok(())
}

#[test]
fn native_axis_point_and_custom_direction_survive_degree_text_and_angle_edits() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let axis = PatternAxis::Axis {
        origin: Point3::new(20.125, 20., 0.)?,
        direction: Vec3::new(0., 0., 2.)?,
    };
    let initial = PatternTransform::Circular {
        axis,
        reversed: false,
        count: constant(3.),
        angle: Expression::new("90 deg", PI / 2.)?,
    };
    let (mut w, mut ui) = saved(&root.path().join("axis.fcad"), &[pattern(initial, hole())])?;
    let labels = text(&ui.settle(&mut w));
    for label in [
        "Edit Pattern (Circular)",
        "Saved: (0, 0, 2)",
        "20.125",
        "Angle (deg)",
    ] {
        assert!(labels.contains(&label.to_string()), "{labels:?}");
    }
    ui.type_value(&mut w, "90", "90.0");
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.take_model_request().is_none());
    ui.type_value(&mut w, "90.0", "180");
    let req = request(&mut w, &mut ui, "Apply");
    assert_eq!(
        req.changes,
        [EditChange::constant(
            id(8),
            ExpressionSlot::PatternAngle,
            PI
        )?]
    );
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    assert_eq!(
        payload(&current(&w), id(8))?.transform,
        PatternTransform::Circular {
            axis,
            reversed: false,
            count: constant(3.),
            angle: constant(PI),
        }
    );
    Ok(())
}

#[test]
fn native_y_and_custom_point_are_submitted_in_document_coordinates() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("y.fcad");
    plate(&path, 60.)?.close()?;
    let (mut w, mut ui) = open_form(&path, id(2), ModelEdit::Pattern);
    add_source(&mut w, &mut ui, id(6));
    ui.press(&mut w, "Y", true);
    let req = request(&mut w, &mut ui, "Apply");
    let [EditChange::AddFeature { feature, .. }] = &req.changes[..] else {
        panic!("one row")
    };
    assert_eq!(
        *feature,
        FeatureAddition::Pattern {
            source: hole(),
            transform: linear(
                PatternDirection::Vector {
                    x: 0.,
                    y: 1.,
                    z: 0.
                },
                2.
            ),
        }
    );
    ui.press(&mut w, "Circular", true);
    ui.press(&mut w, "Y", true);
    ui.type_value(&mut w, "0", "4.75");
    ui.type_value(&mut w, "360", "120");
    let req = request(&mut w, &mut ui, "Apply");
    let [EditChange::AddFeature { feature, .. }] = &req.changes[..] else {
        panic!("one circle")
    };
    assert_eq!(
        *feature,
        FeatureAddition::Pattern {
            source: hole(),
            transform: PatternTransform::Circular {
                axis: PatternAxis::Axis {
                    origin: Point3::new(0., 0., 4.75)?,
                    direction: Vec3::Y
                },
                reversed: false,
                count: constant(2.),
                angle: constant(120f64.to_radians()),
            },
        }
    );
    Ok(())
}

#[test]
fn saved_angle_formula_and_unchanged_axis_stay_out_of_the_count_request() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("formula.fcad");
    let mut doc = plate(&path, 60.)?;
    doc.write_changes(&[pattern(
        PatternTransform::Circular {
            axis: PatternAxis::Axis {
                origin: Point3::new(20.125, 20., 0.)?,
                direction: Vec3::Z,
            },
            reversed: false,
            count: constant(2.),
            angle: Expression::new("45 deg + 45 deg", PI / 2.)?,
        },
        hole(),
    )])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Mock);
    enter(&mut w, id(8), ModelEdit::EditPattern);
    let mut ui = Ui::new(&mut w);
    let labels = text(&ui.settle(&mut w));
    assert!(labels.contains(&"45 deg + 45 deg".into()));
    assert!(labels.contains(&"Angle (deg)".into()));
    ui.type_value(&mut w, "2", "3");
    let edit = request(&mut w, &mut ui, "Apply");
    assert_eq!(
        edit.changes,
        [EditChange::constant(
            id(8),
            ExpressionSlot::PatternCount,
            3.
        )?]
    );
    Ok(())
}

#[test]
fn native_second_direction_can_be_added_and_removed_in_place() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let (mut w, mut ui) = saved(&root.path().join("grid.fcad"), &[row(4., 10.)?])?;
    ui.press(&mut w, "Second direction", true);
    let req = request(&mut w, &mut ui, "Apply");
    assert!(matches!(
        req.changes.as_slice(),
        [EditChange::SetPatternSecond {
            second: Some(_),
            ..
        }]
    ));
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    cold(&current(&w), id(8), 24000. - 8. * 90. * PI)?;
    enter(&mut w, id(8), ModelEdit::EditPattern);
    assert!(text(&ui.settle(&mut w)).contains(&"Row spacing (mm)".into()));
    ui.press(&mut w, "Second direction", true);
    let req = request(&mut w, &mut ui, "Apply");
    assert!(matches!(
        req.changes.as_slice(),
        [EditChange::SetPatternSecond { second: None, .. }]
    ));
    assert!(apply(&mut w, req));
    cold(&current(&w), id(8), 24000. - 4. * 90. * PI)?;
    Ok(())
}
