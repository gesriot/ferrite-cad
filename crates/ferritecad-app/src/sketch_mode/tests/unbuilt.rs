// SPDX-License-Identifier: MIT
use super::cli::cli_edit;
use super::constraint_widgets::click_label;
use super::widgets::{Ui, text};
use super::window::{apply, draft, enter, finish, open, version};
use super::*;
use crate::commands::actions;
use crate::sessions::tests::tabs::{Drawn, Window};
use crate::sketch::drag_tests::sql_facts;
use ferritecad_document::{DatumPlane, Document, Expression};
use ferritecad_kernel::OperationContext;
use ferritecad_ui::ModelEdit;

#[test]
fn unbuilt_sketch_on_a_failed_offset_plane_has_no_editor() {
    let mut f = fixtures::Drawing::new(vec![], false);
    let plane = ObjectId::new();
    let sketch = ObjectId::new();
    fixtures::put(
        &mut f.doc,
        plane,
        "Offset",
        ObjectPayload::DatumPlane(DatumPlane::Offset {
            from: f.plane,
            distance_mm: Expression::new("1 mm / 0", 5.).expect("saved offset"),
        }),
    );
    fixtures::put(
        &mut f.doc,
        sketch,
        "On offset",
        ObjectPayload::Sketch(Sketch {
            plane,
            curves: vec![],
            constraints: vec![],
        }),
    );
    let w = open(&f.path, Drawn::Mock);
    let source = w.scene.edit_source.as_ref().expect("accepted catalogue");
    assert!(source.refusal.is_none());
    assert!(source.datum_planes.iter().any(|(id, _)| *id == f.plane));
    assert!(!source.datum_planes.iter().any(|(id, _)| *id == plane));
    assert!(source.model_tree.rows.iter().any(|row| row.id.0 == sketch));
    assert!(actions(source, (sketch, None, None)).is_empty());
    assert!(!Editor::default().begin_with(&f.path, source, &w.scene.sketches, sketch));
}

#[test]
fn native_unbuilt_sketch_opens_diagnoses_and_repairs_the_stored_drawing() {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return;
    }
    let circle = curve(SketchGeometry::Circle {
        center: point(0., 0.),
        radius: 3.,
    });
    let circle_id = circle.id;
    let mut side = line([-8., 6.], [7., 6.]);
    side.construction = true;
    let edge = side.id;
    let mut f = fixtures::Drawing::new(vec![circle, side], false);
    let sketch = f.sketch;
    let radius = |r| SketchConstraintRule::Radius {
        curve: circle_id,
        radius: Expression::constant(r).expect("radius"),
    };
    let [three, four, horizontal] = std::array::from_fn(|_| StableEntityId::new());
    let horizontal_rule = SketchConstraintRule::Horizontal {
        a: SketchPointRef::new(edge, SketchPointSelector::Start),
        b: SketchPointRef::new(edge, SketchPointSelector::End),
    };
    let constraints = [
        (three, radius(3.)),
        (four, radius(4.)),
        (horizontal, horizontal_rule),
    ];
    let changes = constraints.map(|(id, rule)| EditChange::AddConstraint {
        sketch,
        constraint: SketchConstraint { id, rule },
    });
    f.doc
        .write_changes(&changes)
        .expect("save the broken sketch");
    if !ferritecad_eval::solver_available() {
        let mut w = Window::new(Drawn::Native, None);
        let mut loads = crate::Loads::default();
        let tab = w.sessions.tab();
        let count = w.tabs.count();
        let generation = Window::begin_load(&mut loads, &f.path);
        let answer =
            crate::sessions::open_for_view(w.private.path(), &f.path, &OperationContext::default());
        assert!(!w.deliver_load(&mut loads, generation, answer, Ok(())));
        let crate::Status::Failed { message, .. } = loads.status() else {
            panic!("Open must report the missing solver");
        };
        assert_eq!(
            message,
            "unsupported: Sketch \"Drawing\" carries 3 constraint(s) and this build did not \
                 link planegcs, so FerriteCAD has no sketch solver; build it with \
                 tools/build-planegcs.sh and point FCAD_PLANEGCS_DIR at the result"
        );
        assert_eq!(w.sessions.tab(), tab);
        assert_eq!(w.tabs.count(), count);
        assert!(w.scene.document.is_none() && w.scene.edit_source.is_none());
        assert!(w.creates.sketch.viewport.draft.is_none());
        let mut ui = Ui::new(&mut w);
        // The command stays on the bar even when Open could not install a document.
        let pressed = ui.press(&mut w, "Edit sketch…", false);
        assert_eq!(
            pressed.tool_refusal.as_deref(),
            Some("Open or create a document first.")
        );
        assert!(w.creates.sketch.viewport.draft.is_none());
        assert!(w.scene.document.is_none() && w.scene.edit_source.is_none());
        return;
    }
    let saved = f.saved();
    let mut w = open(&f.path, Drawn::Native);
    let before = version(&w);
    let source = w.scene.edit_source.as_ref().expect("accepted catalogue");
    let row = (sketch, None, None);
    assert_eq!(actions(source, row), [ModelEdit::Sketch]);
    assert!(w.scene.sketches.presentation(source, sketch).is_none());
    let note = &source
        .model_tree
        .rows
        .iter()
        .find(|r| r.id == row)
        .expect("sketch")
        .note;
    assert_eq!(
        note,
        "Constraint conflict: Radius 3 mm on Circle 1; Radius 4 mm on Circle 1"
    );
    let diagnosis = "constraint problem: Sketch \"Drawing\" has constraints that disagree: Radius 3 mm on Circle 1, Radius 4 mm on Circle 1";
    let calls = || draft::SOLVES.with(|n| n.get());
    let before_open = calls();
    enter(&mut w, sketch, ModelEdit::Sketch);
    assert_eq!(calls(), before_open + 1);
    let d = draft(&w);
    assert_eq!(d.original.as_ref(), Some(&saved));
    assert_eq!(
        serde_json::to_vec(&d.state.curves).expect("draft bytes"),
        serde_json::to_vec(&saved.curves).expect("stored bytes")
    );
    assert_eq!(d.state.constraints, saved.constraints);
    assert!(d.state.report.is_none() && d.undo.is_empty() && d.redo.is_empty());
    assert_eq!(d.message, diagnosis);
    let mut ui = Ui::new(&mut w);
    let words = text(&ui.settle(&mut w));
    assert!(words.contains(&"These constraints disagree:".to_string()));
    let marks = draft(&w).marks();
    assert_eq!(marks.curve(circle_id), Some(issues::CONFLICT));
    assert_eq!(marks.curve(edge), None);
    assert_eq!(marks.rule(horizontal), None);
    for (id, label) in [
        (three, "Radius 3 mm on Circle 1"),
        (four, "Radius 4 mm on Circle 1"),
    ] {
        assert_eq!(marks.rule(id), Some(issues::CONFLICT));
        assert!(words.contains(&label.to_string()));
        ui.press(&mut w, label, false);
        assert_eq!(draft(&w).state.selected, [Selection::Constraint(id)]);
    }
    assert_eq!(calls(), before_open + 1);
    click_label(&mut w, &mut ui, horizontal);
    let state = draft(&w).state.clone();
    let before_delete = calls();
    ui.press(&mut w, "Delete", true);
    let d = draft(&w);
    assert_eq!(calls(), before_delete + 1);
    assert_eq!(d.state, state);
    assert!(d.undo.is_empty() && d.redo.is_empty());
    assert_eq!(d.message, diagnosis);
    let path = w.sessions.export_path().expect("accepted path");
    let bytes = std::fs::read(&path).expect("accepted bytes");
    let before_finish = calls();
    ui.press(&mut w, "Finish", false);
    assert_eq!(calls(), before_finish + 1);
    assert_eq!(draft(&w).message, diagnosis);
    assert!(w.creates.sketch.viewport.take_request().is_none());
    assert_eq!(version(&w), before);
    assert_eq!(std::fs::read(path).expect("unchanged bytes"), bytes);

    let before_repair = calls();
    click_label(&mut w, &mut ui, four);
    ui.press(&mut w, "Delete", true);
    let d = draft(&w);
    assert_eq!(calls(), before_repair + 1);
    assert_eq!(d.undo.len(), 1);
    assert!(d.state.report.is_some());
    assert_eq!(d.marks().curve(circle_id), None);
    assert_eq!(d.marks().rule(three), None);
    assert!(d.message.is_empty());
    let expected = [EditChange::RemoveConstraint {
        sketch,
        constraint: four,
    }];
    let request = finish(&mut w, &mut ui);
    assert_eq!(request.expected, before);
    assert_eq!(request.changes, expected);
    let peer = f.root.path().join("cli.fcad");
    cli_edit(&f.path, &peer, before, &expected);
    assert!(apply(&mut w, request));
    assert_ne!(version(&w), before);
    let source = w.scene.edit_source.as_ref().expect("repaired catalogue");
    assert_eq!(
        actions(source, row),
        [
            ModelEdit::Sketch,
            ModelEdit::Extrude,
            ModelEdit::Revolve,
            ModelEdit::Loft,
            ModelEdit::Sweep,
            ModelEdit::Helix
        ]
    );
    let accepted = w
        .scene
        .sketches
        .presentation(source, sketch)
        .expect("repaired drawing");
    let path = w.sessions.export_path().expect("accepted revision");
    assert_eq!(sql_facts(&path), sql_facts(&peer));
    let document = Document::open_read_only(&path).expect("window document");
    let other = Document::open_read_only(peer).expect("CLI document");
    assert_eq!(
        document.objects().expect("objects"),
        other.objects().expect("CLI objects")
    );
    assert_eq!(
        document.dependencies().expect("links"),
        other.dependencies().expect("CLI links")
    );
    for file in [document, other] {
        let mut kernel = ferritecad_occt::OcctKernel::new().expect("native kernel");
        let cold = ferritecad_eval::rebuild_cold(&file, &mut kernel, &OperationContext::default())
            .expect("independent cold rebuild");
        assert!(cold.report().all_built());
        assert_eq!(cold.sketch_presentation(sketch), Some(accepted));
        cold.release_all(&mut kernel);
    }
}
