// SPDX-License-Identifier: MIT
use super::cli::{cli_edit, export};
use super::widgets::{Ui, text};
use super::window::{apply, click, draft, enter, finish, open, start_new, version};
use super::*;
use crate::sessions::tests::tabs::Drawn;
use crate::sketch::drag_tests::sql_facts;
use ferritecad_document::{Document, EndCondition, Expression, FeatureAddition, SolidOperation};
use ferritecad_kernel::OperationContext;
use ferritecad_ui::ModelEdit;

fn joint(from: StableEntityId, to: StableEntityId) -> SketchConstraintRule {
    SketchConstraintRule::Coincident {
        a: SketchPointRef::new(from, SketchPointSelector::End),
        b: SketchPointRef::new(to, SketchPointSelector::Start),
    }
}

#[test]
fn rectangle_joints_keep_the_grid_clicks_and_follow_the_draft_history() {
    let f = fixtures::Drawing::new(vec![], false);
    let native =
        ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]);
    let mut w = open(&f.path, if native { Drawn::Native } else { Drawn::Mock });
    let before = version(&w);
    let mut ui = Ui::new(&mut w);
    start_new(&mut w, &mut ui);
    ui.press(&mut w, "Auto", false);
    ui.press(&mut w, "1 mm", false);
    ui.press(&mut w, "Line", false);
    let corners = [
        point(-9., -8.),
        point(0., -8.),
        point(0., 8.),
        point(-9., 8.),
    ];
    let bits = |p: Point2| [p.x.to_bits(), p.y.to_bits()];
    let clicks = [
        corners[0],
        point(-0.25, -8.),
        point(-0.25, 8.),
        corners[3],
        corners[0],
    ];
    for (n, p) in clicks.into_iter().enumerate() {
        click(&mut w, p, false);
        ui.wait_for_solve(&mut w);
        let d = draft(&w);
        assert_eq!(d.state.curves.len(), n, "{}", d.message);
        for (i, c) in d.state.curves.iter().enumerate() {
            let SketchGeometry::Line { start, end } = c.geometry else {
                panic!("line")
            };
            assert_eq!(
                bits(start),
                bits(corners[i]),
                "side {i} start after click {n}"
            );
            assert_eq!(
                bits(end),
                bits(corners[(i + 1) % 4]),
                "side {i} end after click {n}"
            );
        }
    }
    let d = draft(&w);
    let sketch = d.sketch;
    let shown = d.state.clone();
    let solver = ferritecad_eval::solver_available();
    assert_eq!(
        shown.constraints.len(),
        if solver { 10 } else { 0 },
        "rectangle joints"
    );
    let curves: Vec<_> = shown
        .curves
        .iter()
        .enumerate()
        .map(|(i, c)| SketchCurve {
            projection: None,
            id: c.id,
            construction: false,
            geometry: SketchGeometry::Line {
                start: corners[i],
                end: corners[(i + 1) % 4],
            },
        })
        .collect();
    let constraints = shown.constraints.clone();
    if solver {
        let joints: Vec<_> = constraints
            .iter()
            .filter(|c| matches!(c.rule, SketchConstraintRule::Coincident { .. }))
            .map(|c| c.rule.clone())
            .collect();
        assert_eq!(
            joints,
            (0..4)
                .map(|i| joint(curves[i].id, curves[(i + 1) % 4].id))
                .collect::<Vec<_>>()
        );
    }
    assert_eq!(
        shown.report.as_ref().map(|r| r.degrees_of_freedom()),
        solver.then_some(2)
    );
    assert_eq!(d.undo.len(), 4);
    ui.press(&mut w, "Undo", true);
    assert_eq!(draft(&w).state.curves, curves[..3]);
    assert_eq!(
        draft(&w).state.constraints,
        constraints[..if solver { 7 } else { 0 }]
    );
    ui.press(&mut w, "Redo", true);
    assert_eq!(draft(&w).state, shown);

    if solver {
        ui.press(&mut w, "Select", false);
        dragging::press(&mut w, corners[0]);
        dragging::movement(&mut w, point(-14., -11.));
        dragging::frame(&mut w);
        dragging::release(&mut w);
        let moved = &draft(&w).state.curves;
        for i in 0..4 {
            let SketchGeometry::Line { end, .. } = moved[i].geometry else {
                panic!("line")
            };
            let SketchGeometry::Line { start, .. } = moved[(i + 1) % 4].geometry else {
                panic!("line")
            };
            assert_eq!(end, start, "the joint stays closed during a drag");
            if i == 3 {
                assert_ne!(bits(end), bits(corners[0]), "both ends moved");
            }
        }
        ui.press(&mut w, "Undo", true);
        assert_eq!(draft(&w).state, shown);
    }
    let expected = [EditChange::AddSketch {
        object: sketch,
        name: Some("Sketch 1".into()),
        sketch: Sketch {
            plane: f.plane,
            curves,
            constraints,
        },
    }];
    let request = finish(&mut w, &mut ui);
    assert_eq!(request.changes, expected);
    assert!(apply(&mut w, request));
    enter(&mut w, sketch, ModelEdit::Sketch);
    click(&mut w, point(-4.5, -8.), false);
    ui.press(&mut w, "Delete", true);
    assert_eq!(
        draft(&w).removed_constraints().len(),
        if solver { 4 } else { 0 }
    );
    if solver {
        assert!(
            text(&ui.settle(&mut w)).contains(&"Removes 4 constraints of deleted curves.".into())
        );
    }
    ui.press(&mut w, "Cancel", false);
    if !native {
        return;
    }
    let peer = f.root.path().join("cli.fcad");
    cli_edit(&f.path, &peer, before, &expected);
    let accepted = w.sessions.export_path().expect("published drawing");
    assert_eq!(sql_facts(&accepted), sql_facts(&peer));
    let document = Document::open_read_only(&accepted).expect("window document");
    let other = Document::open_read_only(&peer).expect("CLI document");
    let peer_version = ferritecad_document::DocumentVersion {
        document_id: other.meta().document_id,
        content: other.content_version().expect("CLI content version"),
    };
    assert_eq!(
        document.objects().expect("objects"),
        other.objects().expect("CLI objects")
    );
    assert_eq!(
        document.dependencies().expect("links"),
        other.dependencies().expect("CLI links")
    );
    let source = w.scene.edit_source.as_ref().expect("accepted catalogue");
    let drawing = w
        .scene
        .sketches
        .presentation(source, sketch)
        .expect("accepted drawing");
    for file in [document, other] {
        let mut kernel = ferritecad_occt::OcctKernel::new().expect("native kernel");
        let cold = ferritecad_eval::rebuild_cold(&file, &mut kernel, &OperationContext::default())
            .expect("independent cold rebuild");
        assert!(cold.report().all_built());
        assert_eq!(cold.sketch_presentation(sketch), Some(drawing));
        cold.release_all(&mut kernel);
    }
    let body = EditChange::AddBody {
        object: f.body,
        name: Some("Body 1".into()),
        feature_object: f.feature,
        feature_name: Some("Extrude 1".into()),
        feature: FeatureAddition::Extrude {
            profile: sketch,
            regions: vec![],
            reversed: false,
            operation: SolidOperation::NewBody,
            end_condition: EndCondition::Blind {
                distance: Expression::constant(3.).expect("height"),
            },
        },
    };
    let solid = f.root.path().join("cli-solid.fcad");
    let rev = version(&w);
    cli_edit(&peer, &solid, peer_version, std::slice::from_ref(&body));
    assert!(apply(
        &mut w,
        EditRequest {
            source: accepted,
            destination: Default::default(),
            expected: rev,
            changes: vec![body],
        }
    ));
    let path = w.sessions.export_path().expect("published solid");
    assert_eq!(sql_facts(&path), sql_facts(&solid));
    for format in ["stl", "fbx"] {
        assert_eq!(export(&path, format), export(&solid, format), "{format}");
    }
}

#[test]
fn snapping_to_a_foreign_end_and_an_intermediate_corner_joins_both() {
    let old = line([-16., -7.], [-7., -7.]);
    let f = fixtures::Drawing::new(vec![old.clone()], false);
    let mut w = open(&f.path, Drawn::Mock);
    enter(&mut w, f.sketch, ModelEdit::Sketch);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Line", false);
    let foreign = point(-7., -7.);
    let middle = point(8., -7.);
    ui.press(&mut w, "Auto", false);
    ui.press(&mut w, "1 mm", false);
    for p in [foreign, middle, point(8., 8.), point(-7., 8.), middle] {
        click(&mut w, p, false);
        ui.wait_for_solve(&mut w);
    }
    let d = draft(&w);
    let curves = &d.state.curves[1..];
    assert_eq!(curves.len(), 4);
    assert_eq!(
        curves[0].geometry,
        SketchGeometry::Line {
            start: foreign,
            end: middle
        }
    );
    let joints: Vec<_> = d
        .state
        .constraints
        .iter()
        .filter(|c| matches!(c.rule, SketchConstraintRule::Coincident { .. }))
        .map(|c| c.rule.clone())
        .collect();
    if ferritecad_eval::solver_available() {
        assert_eq!(joints.len(), 5);
        assert!(joints.contains(&joint(old.id, curves[0].id)));
        for pair in curves.windows(2) {
            assert!(joints.contains(&joint(pair[0].id, pair[1].id)));
        }
        assert!(joints.contains(&SketchConstraintRule::Coincident {
            a: SketchPointRef::new(curves[0].id, SketchPointSelector::End),
            b: SketchPointRef::new(curves[3].id, SketchPointSelector::End)
        }));
    } else {
        assert!(joints.is_empty());
    }
    let mut changes: Vec<_> = curves
        .iter()
        .cloned()
        .map(|curve| EditChange::AddCurve {
            sketch: f.sketch,
            curve,
        })
        .collect();
    changes.extend(d.state.constraints.iter().cloned().map(|constraint| {
        EditChange::AddConstraint {
            sketch: f.sketch,
            constraint,
        }
    }));
    assert_eq!(finish(&mut w, &mut ui).changes, changes);
}
