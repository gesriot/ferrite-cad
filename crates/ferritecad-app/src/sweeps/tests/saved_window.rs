// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{Body as StoredBody, Extrude, Revolve};
use ferritecad_ui::ModelKey;

fn constant(n: f64) -> Expression {
    Expression::constant(n).expect("finite value")
}

fn blind(n: f64) -> EndCondition {
    EndCondition::Blind {
        distance: constant(n),
    }
}

fn row(w: &Window, feature: ObjectId) -> ModelKey {
    w.scene
        .edit_source
        .as_ref()
        .expect("catalogue")
        .model_tree
        .rows
        .iter()
        .find(|r| r.id.0 == feature)
        .expect("feature row")
        .id
}

fn editors(w: &Window, feature: ObjectId) -> Vec<ModelEdit> {
    commands::actions(
        w.scene.edit_source.as_ref().expect("facts"),
        row(w, feature),
    )
}

fn later(f: &mut Drawing, sketch: ObjectId, end_condition: EndCondition) -> ObjectId {
    let id = ObjectId::new();
    fixtures::put(
        &mut f.doc,
        id,
        "Boss",
        ObjectPayload::Extrude(Extrude {
            profile: sketch,
            regions: vec![],
            end_condition,
            reversed: false,
            operation: SolidOperation::Add,
            previous: Some(f.feature),
        }),
    );
    f.doc
        .write(|writer| {
            let tip = ferritecad_document::DependencyRole::BodyTip;
            writer.remove_dependency(ferritecad_document::Dependency {
                dependent: f.body,
                dependency: f.feature,
                role: tip,
            })?;
            let body = ObjectPayload::Body(StoredBody {
                material: None,
                tip_feature: Some(id),
                rollback: None,
            });
            writer.put_object(f.body, None, 0, Some("Part"), &body)?;
            for edge in body.dependencies(f.body) {
                writer.add_dependency(edge)?;
            }
            Ok(())
        })
        .expect("new tip");
    id
}

#[test]
fn native_created_extrude_reopens_at_blind_ten_and_one_undo_restores_it() {
    if !native() {
        return;
    }
    let f = Drawing::new(rectangle(), false);
    let mut w = open(&f.path, Drawn::Native);
    enter(&mut w, f.sketch, ModelEdit::Extrude);
    let mut ui = Ui::new(&mut w);
    let added = request(&mut w, &mut ui);
    let feature = feature_id(&added);
    assert!(apply(&mut w, added));
    let before = version(&w);
    assert_eq!(editors(&w, feature), [ModelEdit::EditExtrude]);
    enter(&mut w, feature, ModelEdit::EditExtrude);
    let labels = text(&ui.settle(&mut w));
    for label in [
        "Edit Extrude 'Extrude 1'",
        "Profile: sketch 'Drawing'",
        "Body: body 'Body 1'",
        "Operation: New body",
        "Blind",
        "10",
        "Flip direction",
        "The form matches the saved Extrude: there is nothing to apply.",
    ] {
        assert!(labels.iter().any(|s| s == label), "{label}: {labels:?}");
    }
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.sweeps.take_request().is_none());
    assert!(
        !w.creates
            .sketch
            .sweeps
            .form
            .as_ref()
            .expect("form")
            .draft
            .reversed
    );
    choose(&mut ui, &mut w, "Blind", "Symmetric");
    ui.type_value(&mut w, "10", "4");
    let change = request(&mut w, &mut ui);
    let end = EndCondition::Symmetric {
        distance: constant(4.),
    };
    assert_eq!(
        change.changes,
        [EditChange::SetEndCondition {
            object: feature,
            end_condition: end.clone()
        }]
    );
    assert!(apply(&mut w, change));
    assert!(!w.creates.sketch.saved_object_open());
    assert_eq!(saved_extrude(&w, feature).end_condition, end);
    w.step(true);
    assert_eq!(version(&w), before);
    assert_eq!(saved_extrude(&w, feature).end_condition, blind(10.));
}

#[test]
fn native_late_add_offers_three_body_operations_and_changes_to_cut() {
    if !native() {
        return;
    }
    let mut f = Drawing::new(rectangle(), true);
    let profile = tool(&mut f, offset_rectangle());
    let id = later(&mut f, profile, blind(5.));
    let mut w = open(&f.path, Drawn::Native);
    enter(&mut w, id, ModelEdit::EditExtrude);
    let mut ui = Ui::new(&mut w);
    let output = ui.settle(&mut w);
    // The command strip also has a Cut button. Read the operation controls
    // inside the form's clip rectangle only.
    let panel = output
        .shapes
        .iter()
        .find(|shape| matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text()=="Intersect"))
        .expect("operation panel")
        .clip_rect;
    let operations: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if shape.clip_rect == panel => Some(t.galley.text()),
            _ => None,
        })
        .filter(|s| ["New body", "Add", "Cut", "Intersect"].contains(s))
        .collect();
    assert_eq!(operations, ["Add", "Cut", "Intersect"]);
    ui.press(&mut w, "Cut", true);
    let change = request(&mut w, &mut ui);
    assert_eq!(
        change.changes,
        [EditChange::SetOperation {
            object: id,
            operation: SolidOperation::Cut
        }]
    );
    assert!(apply(&mut w, change));
    assert_eq!(saved_extrude(&w, id).operation, SolidOperation::Cut);
    assert!(faces(&w) > 0);
}

#[test]
fn native_failed_late_end_opens_and_blind_five_repairs_the_body() {
    if !native() {
        return;
    }
    let mut f = Drawing::new(rectangle(), true);
    let profile = tool(
        &mut f,
        vec![
            line([20., 0.], [25., 0.]),
            line([25., 0.], [25., 4.]),
            line([25., 4.], [20., 4.]),
            line([20., 4.], [20., 0.]),
        ],
    );
    let id = later(&mut f, profile, EndCondition::UpToNext);
    let mut w = open(&f.path, Drawn::Native);
    assert!(
        w.scene
            .edit_source
            .as_ref()
            .expect("failed scene")
            .unbuilt_statuses
            .iter()
            .any(|(object, _)| *object == id)
    );
    enter(&mut w, id, ModelEdit::EditExtrude);
    let mut ui = Ui::new(&mut w);
    choose(&mut ui, &mut w, "Up to next", "Blind");
    ui.type_value(&mut w, "10", "5");
    let change = request(&mut w, &mut ui);
    assert!(apply(&mut w, change));
    assert_eq!(saved_extrude(&w, id).end_condition, blind(5.));
    assert_eq!(
        w.scene
            .edit_source
            .as_ref()
            .expect("repaired")
            .unbuilt_statuses,
        []
    );
    assert!(faces(&w) > 0);
}

#[test]
fn native_saved_revolve_turn_and_axis_are_editable_and_saved_line_reopens() {
    if !native() {
        return;
    }
    let mut curves = offset_rectangle();
    let mut axis = line([0., -5.], [0., 10.]);
    axis.construction = true;
    let axis_id = axis.id;
    curves.push(axis);
    let f = Drawing::new(curves, false);
    let mut w = open(&f.path, Drawn::Native);
    enter(&mut w, f.sketch, ModelEdit::Revolve);
    let mut ui = Ui::new(&mut w);
    let added = request(&mut w, &mut ui);
    let feature = feature_id(&added);
    assert!(apply(&mut w, added));
    enter(&mut w, feature, ModelEdit::EditRevolve);
    ui.press(&mut w, "Angle (deg)", true);
    let change = request(&mut w, &mut ui);
    let extent = RevolveExtent::Partial {
        angle: constant(std::f64::consts::FRAC_PI_2),
    };
    assert_eq!(
        change.changes,
        [EditChange::SetRevolveExtent {
            object: feature,
            extent: extent.clone()
        }]
    );
    assert!(apply(&mut w, change));
    assert_eq!(editors(&w, feature), [ModelEdit::EditRevolve]);
    let label = "Line 5: (0, -5) → (0, 10) mm";
    let saved = |w: &Window| {
        let saved = objects(w)
            .into_iter()
            .find(|o| o.id == feature)
            .expect("feature");
        let ObjectPayload::Revolve(revolved) = saved.payload else {
            panic!("saved revolve")
        };
        assert_eq!(revolved.extent, extent);
        revolved.axis
    };
    // The only construction line of the sketch is taken as the axis at once.
    assert_eq!(saved(&w), RevolveAxis::Line(axis_id));
    for (from, to, axis) in [
        (label, "Sketch Y", RevolveAxis::SketchY),
        ("Sketch Y", label, RevolveAxis::Line(axis_id)),
    ] {
        enter(&mut w, feature, ModelEdit::EditRevolve);
        choose(&mut ui, &mut w, from, to);
        let change = request(&mut w, &mut ui);
        assert!(apply(&mut w, change));
        assert_eq!(saved(&w), axis);
    }
    enter(&mut w, feature, ModelEdit::EditRevolve);
    assert!(text(&ui.settle(&mut w)).iter().any(|s| s == label));
}

#[test]
fn native_cli_face_end_can_be_left_and_restored_before_changing_direction_alone() {
    if !native() {
        return;
    }
    let root = tempfile::tempdir().expect("directory");
    let mut doc = ferritecad_fixtures::open_plate(root.path()).expect("plate");
    let mut kernel = ferritecad_occt::OcctKernel::new().expect("OCCT");
    let ceiling = ferritecad_fixtures::up_to_end::ceiling(&mut doc, &mut kernel).expect("ceiling");
    let version = Source::read(&doc).expect("version").version;
    let source = doc.path().to_owned();
    doc.close().expect("close");
    let path = root.path().join("face-end.fcad");
    let id = ceiling.boss.feature;
    crate::sketch_mode::tests::cli::cli_edit(
        &source,
        &path,
        version,
        &[EditChange::SetEndCondition {
            object: id,
            end_condition: ceiling.face_end(0.25).expect("offset"),
        }],
    );
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, id, ModelEdit::EditExtrude);
    let mut ui = Ui::new(&mut w);
    let label = "Up to face (saved)";
    let labels = text(&ui.settle(&mut w));
    assert!(labels.iter().any(|s| s == label));
    assert!(
        labels
            .iter()
            .any(|s| s == "This end is kept as saved; the form cannot choose a face or vertex.")
    );
    choose(&mut ui, &mut w, label, "Blind");
    choose(&mut ui, &mut w, "Blind", label);
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.sweeps.take_request().is_none());
    ui.press(&mut w, "Flip direction", true);
    assert_eq!(
        request(&mut w, &mut ui).changes,
        [EditChange::SetReversed {
            object: id,
            reversed: true
        }]
    );
}

#[test]
fn a_missing_drawing_keeps_the_command_and_names_the_sketch_to_repair() {
    let f = Drawing::new(rectangle(), true);
    let mut w = open(&f.path, Drawn::Mock);
    let key = row(&w, f.feature);
    let source = w.scene.edit_source.as_mut().expect("accepted facts");
    source.built_sketches.clear();
    w.scene.sketches = Accepted::new(Some(source.version), vec![]);
    assert!(w.scene.sketches.presentation(source, f.sketch).is_none());
    for edit in [ModelEdit::EditExtrude, ModelEdit::EditRevolve] {
        if edit == ModelEdit::EditRevolve {
            source
                .objects
                .iter_mut()
                .find(|o| o.id == f.feature)
                .expect("feature")
                .payload = ObjectPayload::Revolve(Revolve {
                profile: f.sketch,
                regions: vec![],
                operation: SolidOperation::NewBody,
                previous: None,
                axis: RevolveAxis::SketchY,
                extent: RevolveExtent::FullTurn,
            });
        }
        let offer = commands::offers(
            source,
            key,
            Ok(commands::Access::Idle),
            ferritecad_ui::Language::English,
        )
        .into_iter()
        .find(|o| o.command == commands::Command::Edit(edit))
        .expect("visible command");
        assert_eq!(
            offer.available,
            Err(
                "Repair sketch 'Drawing' with Edit sketch first: it has no accepted drawing."
                    .into()
            )
        );
    }
}

#[test]
fn round_cut_keeps_its_existing_commands_after_edit_extrude() {
    let (_root, _path, source) = crate::cuts::tests::session_apply::fixture(1);
    let cut = crate::cuts::tests::session_apply::selected(&source, 0);
    assert_eq!(
        commands::actions(&source, (cut.feature, Some(cut.body), None)),
        [ModelEdit::EditExtrude, ModelEdit::Cut]
    );
}

#[test]
fn native_refused_axis_edit_keeps_the_draft_and_cancel_keeps_both_files() {
    if !native() {
        return;
    }
    let curves = vec![
        line([5., -4.], [10., -4.]),
        line([10., -4.], [10., 4.]),
        line([10., 4.], [5., 4.]),
        line([5., 4.], [5., -4.]),
    ];
    let f = Drawing::new(curves, false);
    let original = std::fs::read(&f.path).expect("original");
    let mut w = open(&f.path, Drawn::Native);
    enter(&mut w, f.sketch, ModelEdit::Revolve);
    let mut ui = Ui::new(&mut w);
    let new = request(&mut w, &mut ui);
    let [
        EditChange::AddBody {
            object: body,
            feature_object: feature,
            ..
        },
    ] = new.changes[..]
    else {
        panic!("new body")
    };
    assert!(apply(&mut w, new));
    let before = version(&w);
    let path = w.sessions.export_path().expect("working file");
    let bytes = std::fs::read(&path).expect("saved version");
    enter(&mut w, feature, ModelEdit::EditRevolve);
    choose(&mut ui, &mut w, "Sketch Y", "Sketch X");
    let change = request(&mut w, &mut ui);
    assert!(!apply(&mut w, change));
    let reason = "geometry kernel failure: revolving a profile: the revolution did not produce \
                a shape: the profile may cross the axis of revolution";
    let expected = "Could not apply the change: Revolve 1 (full turn): \
                    the revolution failed – check whether the profile crosses the axis.\n\
                    Also not built: Body 1."
        .to_owned();
    assert_eq!(
        w.sessions.outcome(ferritecad_ui::Language::English).details,
        Some(format!("{feature}: {reason}\n{body}: depends on {feature}").as_str())
    );
    assert_eq!(w.sessions.status, expected);
    assert!(w.creates.sketch.saved_object_open());
    assert!(text(&ui.settle(&mut w)).iter().any(|s| s == &expected));
    assert_eq!(version(&w), before);
    ui.press(&mut w, "Cancel", true);
    assert!(!w.creates.sketch.saved_object_open());
    assert_eq!(version(&w), before);
    assert_eq!(std::fs::read(path).expect("working bytes"), bytes);
    assert_eq!(std::fs::read(&f.path).expect("original bytes"), original);
}

#[test]
fn native_cli_radian_angle_stays_bit_exact_when_changing_the_axis() {
    if !native() {
        return;
    }
    let f = Drawing::new(offset_rectangle(), false);
    let path = f.root.path().join("radians.fcad");
    let version = Source::read(&f.doc).expect("facts").version;
    let extent = RevolveExtent::Partial {
        angle: constant(2.4),
    };
    crate::sketch_mode::tests::cli::cli_edit(
        &f.path,
        &path,
        version,
        &[EditChange::AddBody {
            object: f.body,
            name: Some("Part".into()),
            feature_object: f.feature,
            feature_name: Some("Turn".into()),
            feature: FeatureAddition::Revolve {
                profile: f.sketch,
                regions: vec![],
                operation: SolidOperation::NewBody,
                axis: RevolveAxis::SketchY,
                extent: extent.clone(),
            },
        }],
    );
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, f.feature, ModelEdit::EditRevolve);
    let mut ui = Ui::new(&mut w);
    let labels = text(&ui.settle(&mut w));
    assert!(labels.contains(&ferritecad_types::display_degrees(2.4).to_string()));
    choose(&mut ui, &mut w, "Sketch Y", "Sketch X");
    let asked = request(&mut w, &mut ui);
    assert_eq!(
        asked.changes,
        [EditChange::SetRevolveAxis {
            object: f.feature,
            axis: RevolveAxis::SketchX
        }]
    );
    assert!(apply(&mut w, asked));
    let feature = objects(&w)
        .into_iter()
        .find(|o| o.id == f.feature)
        .expect("turn");
    let ObjectPayload::Revolve(r) = feature.payload else {
        panic!("saved turn")
    };
    assert_eq!(r.extent, extent);
}

#[test]
fn saved_region_counts_and_angle_formulas_are_displayed_in_the_same_form() {
    let f = Drawing::new(offset_rectangle(), true);
    let mut w = open(&f.path, Drawn::Mock);
    let key = row(&w, f.feature);
    let mut ui = Ui::new(&mut w);
    for (count, sentence) in [
        (1, "The saved choice of 1 region is kept."),
        (2, "The saved choice of 2 regions is kept."),
    ] {
        let source = w.scene.edit_source.as_mut().expect("catalogue");
        let feature = source
            .objects
            .iter_mut()
            .find(|o| o.id == f.feature)
            .expect("feature");
        feature.payload = ObjectPayload::Revolve(Revolve {
            profile: f.sketch,
            regions: (0..count).map(|_| StableEntityId::new()).collect(),
            operation: SolidOperation::NewBody,
            previous: None,
            axis: RevolveAxis::SketchX,
            extent: RevolveExtent::ByAngle {
                angle: Expression::new("swing * 2", 2.4).expect("angle"),
            },
        });
        assert!(w.creates.sketch.sweeps.begin_edit(
            &f.path,
            source,
            &w.scene.sketches,
            key,
            ferritecad_ui::Language::English
        ));
        let labels = text(&ui.settle(&mut w));
        assert!(labels.iter().any(|s| s == sentence));
        assert!(labels.iter().any(|s| s == "swing * 2"));
        assert!(!labels.contains(&ferritecad_types::display_degrees(2.4).to_string()));
        ui.press(&mut w, "Cancel", true);
    }
}

#[test]
fn an_open_sketch_editor_holds_the_saved_sweep_command() {
    let f = Drawing::new(rectangle(), true);
    let mut w = open(&f.path, Drawn::Mock);
    enter(&mut w, f.sketch, ModelEdit::Sketch);
    let idle = commands::availability(
        &w.creates,
        &w.sessions,
        &w.tabs,
        &crate::Loads::default(),
        &crate::exports::Exports::default(),
        &w.input,
        false,
        ferritecad_ui::Language::English,
    );
    let source = w.scene.edit_source.as_ref().expect("catalogue");
    let offer = commands::offers(
        source,
        row(&w, f.feature),
        idle,
        ferritecad_ui::Language::English,
    )
    .into_iter()
    .find(|o| o.command == commands::Command::Edit(ModelEdit::EditExtrude))
    .expect("command");
    assert_eq!(
        offer.available,
        Err("Apply or Cancel the open form before opening another editor.".into())
    );
}

#[test]
fn invalid_saved_sweep_numbers_show_the_full_refusal_after_apply_and_keep_the_draft() {
    use ferritecad_document::ExpressionSlot;
    let (root, plate, reading) = crate::fillets::tests::plate();
    let distance = ferritecad_fixtures::expression_slot(&reading, ExpressionSlot::ExtrudeDistance);
    let sector = root.path().join("sector.fcad");
    let radial = [[2.75, -3.25], [7.5, -3.25], [7.5, 9.5], [2.75, 9.5]];
    let turn = crate::feature_tests::write_sector(&sector, &radial, 137.5);
    let distance_reason =
        "Could not apply the change: invalid input: extrude distance must be positive, found -3 mm";
    let angle_reason = "invalid input: the revolve angle is a full turn, which has no end faces: \
                        state a full turn instead of a partial angle";
    for (path, id, edit, old, typed, reason) in [
        (
            plate,
            distance.object,
            ModelEdit::EditExtrude,
            distance.expression.value().to_string(),
            "-3",
            distance_reason,
        ),
        (
            sector,
            turn,
            ModelEdit::EditRevolve,
            "137.5".into(),
            "360",
            angle_reason,
        ),
    ] {
        let original = std::fs::read(&path).expect("original bytes");
        let mut w = open(&path, Drawn::Mock);
        let before = version(&w);
        let working = w.sessions.export_path().expect("accepted file");
        let accepted = std::fs::read(&working).expect("accepted bytes");
        enter(&mut w, id, edit);
        let mut ui = Ui::new(&mut w);
        ui.type_value(&mut w, &old, typed);
        let labels = text(&ui.settle(&mut w));
        assert!(labels.iter().any(|s| s == typed));
        assert!(!labels.iter().any(|s| s == reason));
        ui.press(&mut w, "Apply", true);
        let request = w.creates.sketch.sweeps.take_request();
        if edit == ModelEdit::EditExtrude {
            let request = request.expect("submitted distance");
            assert_eq!(
                request.changes,
                [EditChange::SetEndCondition {
                    object: id,
                    end_condition: blind(-3.),
                }]
            );
            assert!(!apply(&mut w, request));
            assert_eq!(w.sessions.status, reason);
        } else {
            assert!(request.is_none());
        }
        let labels = text(&ui.settle(&mut w));
        assert!(labels.iter().any(|s| s == reason), "{labels:?}");
        assert!(labels.iter().any(|s| s == typed));
        assert!(w.creates.sketch.sweeps.active());
        assert_eq!(version(&w), before);
        assert!(!w.sessions.can_undo());
        assert_eq!(std::fs::read(&working).expect("accepted bytes"), accepted);
        assert_eq!(std::fs::read(&path).expect("original bytes"), original);
    }
}

#[test]
fn native_retyping_the_same_by_angle_value_disables_apply_and_keeps_the_file() {
    if !native() {
        return;
    }
    let root = tempfile::tempdir().expect("directory");
    let sector = root.path().join("sector.fcad");
    let radial = [[2.75, -3.25], [7.5, -3.25], [7.5, 9.5], [2.75, 9.5]];
    let id = crate::feature_tests::write_sector(&sector, &radial, 137.5);
    let mut seed = open(&sector, Drawn::Native);
    let change = EditRequest {
        source: sector,
        expected: version(&seed),
        changes: vec![EditChange::SetExpressionText {
            object: id,
            slot: ferritecad_document::ExpressionSlot::RevolveAngle,
            source: "137.5 deg".into(),
        }],
        destination: Default::default(),
    };
    assert!(apply(&mut seed, change));
    let saved = root.path().join("saved.fcad");
    std::fs::copy(seed.sessions.export_path().expect("accepted file"), &saved).expect("save");
    drop(seed);
    let mut w = open(&saved, Drawn::Native);
    let feature = objects(&w)
        .into_iter()
        .find(|o| o.id == id)
        .expect("sector");
    let ObjectPayload::Revolve(r) = feature.payload else {
        panic!("Revolve")
    };
    assert_eq!(
        r.extent,
        RevolveExtent::ByAngle {
            angle: Expression::new("137.5 deg", 137.5_f64.to_radians()).expect("literal"),
        }
    );
    let before = version(&w);
    let original = std::fs::read(&saved).expect("original bytes");
    let working = w.sessions.export_path().expect("working file");
    let accepted = std::fs::read(&working).expect("working bytes");
    enter(&mut w, id, ModelEdit::EditRevolve);
    let mut ui = Ui::new(&mut w);
    ui.type_value(&mut w, "137.5", "137.500");
    let labels = text(&ui.settle(&mut w));
    assert!(labels.iter().any(|s| s == "137.500"));
    let matches = "The form matches the saved Revolve: there is nothing to apply.";
    assert!(labels.iter().any(|s| s == matches));
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.sweeps.take_request().is_none());
    assert!(w.creates.sketch.sweeps.active());
    assert_eq!(version(&w), before);
    assert!(!w.sessions.can_undo());
    assert_eq!(std::fs::read(working).expect("working bytes"), accepted);
    assert_eq!(std::fs::read(saved).expect("original bytes"), original);
}
