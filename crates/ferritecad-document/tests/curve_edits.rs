// SPDX-License-Identifier: MIT
#![allow(clippy::panic)]
#[path = "../../ferritecad-fixtures/tests/support/curve_edits.rs"]
mod support;
use ferritecad_document::*;
use ferritecad_types::StableEntityId;
use support::*;

#[test]
fn additions_round_trip_every_geometry_and_preserve_order() -> TestResult {
    let mut f = Drawing::new(vec![], false);
    let mut guide = line([20., 0.], [20., 8.]);
    guide.construction = true;
    let curves = vec![
        line([0., 0.], [10., 0.]),
        curve(SketchGeometry::Circle {
            center: point(4., 4.),
            radius: 2.,
        }),
        curve(SketchGeometry::Arc {
            center: point(1., 2.),
            radius: 3.,
            start_angle: 1.,
            end_angle: -1.,
        }),
        curve(SketchGeometry::Point { at: point(2., 4.) }),
        guide,
    ];
    let changes: Vec<_> = curves
        .iter()
        .map(|c| EditChange::AddCurve {
            sketch: f.sketch,
            curve: c.clone(),
        })
        .collect();
    f.doc.write_changes(&changes)?;
    assert_eq!(f.saved().curves, curves);
    let reopened = Document::open_read_only(&f.path)?;
    assert_eq!(
        reopened.object(f.sketch)?.expect("sketch").payload,
        ObjectPayload::Sketch(f.saved())
    );
    Ok(())
}

#[test]
fn curve_edits_refuse_occupied_missing_and_wrong_kind_without_writes() -> TestResult {
    let mut f = Drawing::new(rectangle(), false);
    let saved = f.saved();
    let absent = StableEntityId::new();
    let cases = [
        (
            EditChange::AddCurve {
                sketch: f.sketch,
                curve: saved.curves[0].clone(),
            },
            format!(
                "cannot edit object {}: invalid input: curve {} already exists",
                f.sketch, saved.curves[0].id
            ),
        ),
        (
            EditChange::RemoveCurve {
                sketch: f.sketch,
                curve: absent,
            },
            format!(
                "cannot edit object {}: invalid input: sketch has no curve {absent}",
                f.sketch
            ),
        ),
        (
            EditChange::SetConstruction {
                sketch: f.sketch,
                curve: absent,
                construction: true,
            },
            format!(
                "cannot edit object {}: invalid input: sketch has no curve {absent}",
                f.sketch
            ),
        ),
    ];
    let bytes = std::fs::read(&f.path)?;
    let version = f.doc.content_version()?;
    for (change, expected) in cases {
        assert_eq!(
            f.doc
                .write_changes(&[change])
                .expect_err("refusal")
                .to_string(),
            expected
        );
        assert_eq!(f.doc.content_version()?, version);
        assert_eq!(std::fs::read(&f.path)?, bytes);
    }
    for change in [
        EditChange::AddCurve {
            sketch: f.plane,
            curve: saved.curves[0].clone(),
        },
        EditChange::RemoveCurve {
            sketch: f.plane,
            curve: absent,
        },
        EditChange::SetConstruction {
            sketch: f.plane,
            curve: absent,
            construction: true,
        },
    ] {
        assert_eq!(
            f.doc
                .write_changes(&[change])
                .expect_err("wrong kind")
                .to_string(),
            format!(
                "invalid input: datum plane 'XY' ({}) is not a Sketch; only a Sketch has \
                 editable curves.",
                f.plane
            )
        );
        assert_eq!(f.doc.content_version()?, version);
        assert_eq!(std::fs::read(&f.path)?, bytes);
    }
    Ok(())
}

#[test]
fn constraints_are_checked_once_after_the_complete_curve_edit_batch() -> TestResult {
    for constraint_first in [true, false] {
        let circle = curve(SketchGeometry::Circle {
            center: point(0., 0.),
            radius: 2.,
        });
        let mut f = Drawing::new(vec![circle.clone()], false);
        let constraint = SketchConstraint {
            id: StableEntityId::new(),
            rule: SketchConstraintRule::Radius {
                curve: circle.id,
                radius: Expression::constant(2.)?,
            },
        };
        f.doc.write_changes(&[EditChange::AddConstraint {
            sketch: f.sketch,
            constraint: constraint.clone(),
        }])?;
        let bytes = std::fs::read(&f.path)?;
        let version = f.doc.content_version()?;
        let remove = EditChange::RemoveCurve {
            sketch: f.sketch,
            curve: circle.id,
        };
        let error = f
            .doc
            .write_changes(std::slice::from_ref(&remove))
            .expect_err("saved constraint");
        assert_eq!(
            error.to_string(),
            format!(
                "invalid input: constraint {} refers to curve {}, which is not a curve of \
                 this sketch",
                constraint.id, circle.id
            )
        );
        assert_eq!(f.doc.content_version()?, version);
        assert_eq!(std::fs::read(&f.path)?, bytes);
        let mut changes = vec![
            remove,
            EditChange::RemoveConstraint {
                sketch: f.sketch,
                constraint: constraint.id,
            },
        ];
        if constraint_first {
            changes.reverse();
        }
        f.doc.write_changes(&changes)?;
        assert!(f.saved().curves.is_empty());
        assert!(f.saved().constraints.is_empty());
    }
    Ok(())
}

#[test]
fn remove_then_add_reuses_identity_and_construction_preserves_other_curves() -> TestResult {
    let mut f = Drawing::new(rectangle(), false);
    let saved = f.saved();
    let mut replacement = saved.curves[1].clone();
    replacement.geometry = SketchGeometry::Circle {
        center: point(2., 3.),
        radius: 1.,
    };
    f.doc.write_changes(&[
        EditChange::RemoveCurve {
            sketch: f.sketch,
            curve: replacement.id,
        },
        EditChange::AddCurve {
            sketch: f.sketch,
            curve: replacement.clone(),
        },
        EditChange::SetConstruction {
            sketch: f.sketch,
            curve: replacement.id,
            construction: true,
        },
    ])?;
    replacement.construction = true;
    assert_eq!(
        f.saved().curves,
        vec![
            saved.curves[0].clone(),
            saved.curves[2].clone(),
            saved.curves[3].clone(),
            replacement.clone()
        ]
    );
    let version = f.doc.model_version()?;
    f.doc.write_changes(&[EditChange::SetConstruction {
        sketch: f.sketch,
        curve: replacement.id,
        construction: true,
    }])?;
    assert_eq!(f.doc.model_version()?, version);
    Ok(())
}

#[test]
fn trim_refusal_names_the_moving_curve_in_the_resulting_drawing() -> TestResult {
    let mut f = Drawing::new(
        vec![
            line([0., 0.], [12., 0.]),
            line([3., -1.], [3., 1.]),
            line([8., -1.], [8., 1.]),
        ],
        false,
    );
    let before = f.saved();
    let guide = before.curves[1].id;
    let change = EditChange::TrimCurve {
        sketch: f.sketch,
        curve: before.curves[0].id,
        point: point(5., 0.),
    };
    let err = f
        .doc
        .write_changes_with_solver(
            &[change],
            ferritecad_types::Tolerance::default(),
            true,
            |_, sketch| {
                if sketch.constraints.is_empty() {
                    return Ok(None);
                }
                // Splitting Line 1 inserted a new Line 2 before the first guide.
                let mut solved = sketch.clone();
                assert_eq!(solved.curves[2].id, guide);
                solved.curves[2].geometry = line([4., -1.], [4., 1.]).geometry;
                Ok(Some((solved, 0)))
            },
        )
        .expect_err("the guide moved");
    let text = err.to_string();
    assert!(
        text.contains("the edit would move Line 3 when solved"),
        "{text}"
    );
    assert!(
        !text.contains(&guide.to_string()) && !text.contains(&f.sketch.to_string()),
        "{text}"
    );
    assert_eq!(f.saved(), before);
    Ok(())
}

#[test]
fn a_batch_reuses_only_the_identical_input_including_its_rules() -> TestResult {
    use SketchPointSelector::{End, Start};
    for change_rules in [false, true] {
        let curves = rectangle();
        let sketch_point = |i: usize, at| SketchPointRef::new(curves[i].id, at);
        let mut drawing = Drawing::new(curves.clone(), false);
        let sketch = drawing.sketch;
        let corner = |i: usize| EditChange::FilletCorner {
            sketch,
            a: sketch_point(i, End),
            b: sketch_point((i + 1) % 4, Start),
            radius: 1.,
            parameter: None,
        };
        let mut changes = vec![corner(0)];
        if change_rules {
            changes.push(EditChange::AddConstraint {
                sketch,
                constraint: SketchConstraint {
                    id: StableEntityId::new(),
                    rule: SketchConstraintRule::Horizontal {
                        a: sketch_point(2, Start),
                        b: sketch_point(2, End),
                    },
                },
            });
        }
        changes.push(corner(1));
        let mut calls = 0;
        let answers =
            drawing
                .doc
                .write_changes_with_solver(&changes, Default::default(), true, |_, s| {
                    calls += 1;
                    Ok(Some((s.clone(), 100 - s.constraints.len())))
                })?;
        assert_eq!(calls, 3 + usize::from(change_rules));
        assert_eq!(
            answers[0].degrees_of_freedom_after,
            answers[1].degrees_of_freedom_before + usize::from(change_rules)
        );
    }
    Ok(())
}
