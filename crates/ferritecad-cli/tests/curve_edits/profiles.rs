// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::SketchConstraintRule as Rule;
use ferritecad_eval::{rebuild_cold, solver_available};
use ferritecad_kernel::OperationContext;
use ferritecad_occt::OcctKernel;
use ferritecad_types::ObjectId;
use std::f64::consts::PI;

fn volume(path: &Path, feature: ObjectId, sketch: ObjectId, expected: f64) -> TestResult {
    let doc = Document::open_read_only(path)?;
    let mut kernel = OcctKernel::new()?;
    let built = rebuild_cold(&doc, &mut kernel, &OperationContext::default())?;
    assert!(built.all_built(), "{:?}", built.report());
    if solver_available() {
        let report = built.solve_report(sketch).expect("constrained");
        assert_eq!(report.degrees_of_freedom(), 3);
        assert!(report.redundant().is_empty());
    }
    let actual = kernel.shape_stats(built.shape(feature).expect("solid"))?.1;
    built.release_all(&mut kernel);
    assert!(
        (actual / expected - 1.).abs() <= 1e-7,
        "{actual} vs {expected}"
    );
    Ok(())
}

fn mm(value: f64) -> Value {
    json!({"value":value,"unit":"mm"})
}
fn xy(x: f64, y: f64) -> Value {
    json!({"x":mm(x),"y":mm(y)})
}

#[test]
fn rotated_profiles_keep_their_analytic_volumes_after_large_size_changes() -> TestResult {
    if !native() {
        return Ok(());
    }
    for (mode, sides) in [
        (None, 0),
        (Some(false), 7),
        (Some(true), 7),
        (Some(true), 4),
        (Some(true), 6),
        (Some(true), 8),
    ] {
        let n = f64::from(sides);
        let f = Drawing::new(vec![], true);
        let added = f.root.path().join("profile.fcad");
        let change = match mode {
            None => {
                json!({"kind":"add_slot","sketch":f.sketch,"first":xy(2.,3.),"second":xy(8.,11.),"width":mm(4.)})
            }
            Some(circumscribed) => {
                json!({"kind":"add_polygon","sketch":f.sketch,"center":xy(2.,3.),"point":xy(8.,11.),"sides":sides,"circumscribed":circumscribed})
            }
        };
        response(
            edit(
                &f.path,
                &added,
                &json!({"request_version":1,"changes":[change]}),
            ),
            0,
        );
        let area = |size: f64, width: f64| match mode {
            None => width * size + PI * width * width / 4.,
            Some(true) => n * size * size * (PI / n).tan(),
            Some(false) => n * 0.5 * size * size * (2. * PI / n).sin(),
        };
        volume(&added, f.feature, f.sketch, 3. * area(10., 4.))?;
        let doc = Document::open_read_only(&added)?;
        let ObjectPayload::Sketch(s) = doc.object(f.sketch)?.expect("drawing").payload else {
            panic!("drawing")
        };
        if !solver_available() {
            assert!(s.constraints.is_empty());
            assert!(!s.curves.iter().any(|c| c.construction));
            continue;
        }
        let mut dimensions = 0;
        for c in s.constraints {
            let constraint = c.id;
            let (slot, width) = match c.rule {
                Rule::Distance { .. } => (ExpressionSlot::Distance { constraint }, false),
                Rule::PointLineDistance { .. } => {
                    (ExpressionSlot::Distance { constraint }, mode.is_none())
                }
                Rule::Radius { .. } => (ExpressionSlot::Radius { constraint }, false),
                _ => continue,
            };
            dimensions += 1;
            let factors: &[f64] = if mode == Some(true) {
                &[100., 10., 0.1, 0.01]
            } else {
                &[10., 0.1]
            };
            for &factor in factors {
                let path = f
                    .root
                    .path()
                    .join(format!("size-{dimensions}-{factor}.fcad"));
                let (size, w) = if width {
                    (10., 4. * factor)
                } else {
                    (10. * factor, 4.)
                };
                accepted(
                    &added,
                    &path,
                    &[EditChange::SetExpression {
                        object: f.sketch,
                        slot,
                        expression: Expression::constant(if width { w } else { size })?,
                    }],
                );
                volume(&path, f.feature, f.sketch, 3. * area(size, w))?;
            }
        }
        assert_eq!(dimensions, if mode.is_none() { 2 } else { 1 });
    }
    Ok(())
}

#[test]
fn a_rotated_slot_cuts_a_blind_pocket() -> TestResult {
    if !native() {
        return Ok(());
    }
    let mut f = Drawing::new(rectangle(), true);
    let profile = ObjectId::new();
    let pocket = ObjectId::new();
    f.doc.write_changes(&[EditChange::AddSketch {
        object: profile,
        name: Some("Slot".into()),
        sketch: Sketch {
            plane: f.plane,
            curves: vec![],
            constraints: vec![],
        },
    }])?;
    let slot = f.root.path().join("slot.fcad");
    response(
        edit(
            &f.path,
            &slot,
            &json!({"request_version":1,"changes":[{
                "kind":"add_slot","sketch":profile,"first":xy(3.,2.),"second":xy(6.,6.),"width":mm(2.)
            }]}),
        ),
        0,
    );
    let cut = f.root.path().join("cut.fcad");
    accepted(
        &slot,
        &cut,
        &[EditChange::AddFeature {
            object: pocket,
            body: f.body,
            name: Some("Pocket".into()),
            feature: FeatureAddition::Extrude {
                profile,
                regions: vec![],
                reversed: false,
                operation: SolidOperation::Cut,
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(1.5)?,
                },
            },
        }],
    );
    volume(&cut, pocket, profile, 240. - 1.5 * (10. + PI))
}
