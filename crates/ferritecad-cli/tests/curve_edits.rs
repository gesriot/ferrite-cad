// SPDX-License-Identifier: MIT
#![allow(clippy::panic)]
#[path = "curve_edits/arcs.rs"]
mod arcs;
#[path = "../../ferritecad-occt/tests/support/measurement.rs"]
mod measurement;
#[path = "curve_edits/profiles.rs"]
mod profiles;
#[path = "../../ferritecad-fixtures/tests/support/curve_edits.rs"]
mod support;
use ferritecad_document::*;
use serde_json::{Value, json};
use std::path::Path;
use std::process::{Command, Output};
use support::*;
fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ferritecad"))
}
fn edit(source: &Path, destination: &Path, input: &Value) -> Output {
    let request = destination.with_extension("json");
    std::fs::write(&request, input.to_string()).expect("request");
    let document = Document::open_read_only(source).expect("document");
    let version = document.content_version().expect("version").to_string();
    let bytes = std::fs::read(source).expect("source bytes");
    let output = cli()
        .arg("edit")
        .arg(source)
        .args(["--expect-version", &version, "--request"])
        .arg(request)
        .arg("--output")
        .arg(destination)
        .arg("--json")
        .output()
        .expect("edit");
    assert_eq!(std::fs::read(source).expect("unchanged"), bytes);
    assert_eq!(
        document.content_version().expect("version").to_string(),
        version
    );
    if !output.status.success() {
        assert!(!destination.exists());
    }
    output
}
fn response(output: Output, code: i32) -> Value {
    assert_eq!(
        output.status.code(),
        Some(code),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    serde_json::from_slice(&output.stdout).expect("JSON response")
}
fn accepted(source: &Path, destination: &Path, changes: &[EditChange]) {
    let out = response(
        edit(
            source,
            destination,
            &ferritecad_fixtures::edit_request_json(changes),
        ),
        0,
    );
    assert_eq!(out["ok"], true, "{out}");
}
#[test]
fn cli_adds_scrambled_rectangle_then_extrudes_rebuilds_and_exports_it() -> TestResult {
    if !native() {
        return Ok(());
    }
    let mut f = Drawing::new(vec![], false);
    put(
        &mut f.doc,
        f.body,
        "Part",
        ObjectPayload::Body(Body {
            material: None,
            tip_feature: None,
            rollback: None,
        }),
    );
    let curves = variants(&rectangle()).remove(5);
    let added = f.root.path().join("rectangle.fcad");
    accepted(
        &f.path,
        &added,
        &curves
            .iter()
            .map(|curve| EditChange::AddCurve {
                sketch: f.sketch,
                curve: curve.clone(),
            })
            .collect::<Vec<_>>(),
    );
    let solid = f.root.path().join("extruded.fcad");
    accepted(
        &added,
        &solid,
        &[EditChange::AddFeature {
            object: f.feature,
            body: f.body,
            name: Some("Extrude".into()),
            feature: FeatureAddition::Extrude {
                profile: f.sketch,
                regions: vec![],
                reversed: false,
                operation: SolidOperation::NewBody,
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(3.)?,
                },
            },
        }],
    );
    let rebuilt = cli().arg("rebuild").arg(&solid).arg("--cold").output()?;
    assert!(
        rebuilt.status.success(),
        "{}",
        String::from_utf8_lossy(&rebuilt.stdout)
    );
    let stl = f.root.path().join("body.stl");
    let exported = cli()
        .arg("export-stl")
        .arg(&solid)
        .arg("--output")
        .arg(&stl)
        .output()?;
    assert!(
        exported.status.success(),
        "{}",
        String::from_utf8_lossy(&exported.stderr)
    );
    assert!(std::fs::metadata(stl)?.len() > 84);
    Ok(())
}
#[test]
fn cli_remove_curve_preserves_the_remaining_stored_order() -> TestResult {
    if !native() {
        return Ok(());
    }
    let f = Drawing::new(rectangle(), false);
    let mut expected = f.saved();
    let removed = expected.curves.remove(1);
    let out = f.root.path().join("removed.fcad");
    accepted(
        &f.path,
        &out,
        &[EditChange::RemoveCurve {
            sketch: f.sketch,
            curve: removed.id,
        }],
    );
    assert_eq!(
        Document::open_read_only(out)?
            .object(f.sketch)?
            .expect("sketch")
            .payload,
        ObjectPayload::Sketch(expected)
    );
    Ok(())
}
#[test]
fn cli_set_construction_changes_only_the_named_flag() -> TestResult {
    if !native() {
        return Ok(());
    }
    let f = Drawing::new(rectangle(), false);
    let mut expected = f.saved();
    expected.curves[1].construction = true;
    let out = f.root.path().join("construction.fcad");
    accepted(
        &f.path,
        &out,
        &[EditChange::SetConstruction {
            sketch: f.sketch,
            curve: expected.curves[1].id,
            construction: true,
        }],
    );
    assert_eq!(
        Document::open_read_only(out)?
            .object(f.sketch)?
            .expect("sketch")
            .payload,
        ObjectPayload::Sketch(expected)
    );
    Ok(())
}
#[test]
fn cli_rebuild_calls_an_open_sketch_built_and_gives_its_complete_profile_reason() -> TestResult {
    if !native() {
        return Ok(());
    }
    let c = line([0., 0.], [10., 0.]);
    let f = Drawing::new(vec![c.clone()], false);
    let output = cli().arg("rebuild").arg(&f.path).arg("--cold").output()?;
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8(output.stdout)?;
    let row = text
        .lines()
        .find(|l| l.starts_with(&format!("  {}  ", f.sketch)))
        .expect("sketch line");
    assert_eq!(
        row,
        format!(
            "  {}  {:<12}  {:<16}Built; no profile: Line 1 end is free. Close the profile.",
            f.sketch, "Drawing", "sketch"
        )
    );
    assert!(!row.contains(&c.id.to_string()));
    Ok(())
}
#[test]
fn cli_curve_refusals_have_complete_text_and_leave_the_source_unchanged() -> TestResult {
    if !native() {
        return Ok(());
    }
    let f = Drawing::new(rectangle(), false);
    let duplicate = f.saved().curves[0].clone();
    let absent = ferritecad_types::StableEntityId::new();
    for (change, expected) in [
        (
            EditChange::AddCurve {
                sketch: f.sketch,
                curve: duplicate.clone(),
            },
            format!(
                "cannot edit object {}: invalid input: curve {} already exists",
                f.sketch, duplicate.id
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
    ] {
        let out = response(
            edit(
                &f.path,
                &f.root.path().join("refused.fcad"),
                &ferritecad_fixtures::edit_request_json(&[change]),
            ),
            2,
        );
        assert_eq!(out["error"]["message"], expected);
    }
    Ok(())
}
fn unknown(mut change: Value) {
    let f = Drawing::new(vec![], false);
    change["sketch"] = json!(f.sketch);
    change["unexpected"] = json!(true);
    let out = response(
        edit(
            &f.path,
            &f.root.path().join("unknown.fcad"),
            &json!({"request_version":1,"changes":[change]}),
        ),
        2,
    );
    assert_eq!(
        out["error"]["message"],
        "invalid input: invalid edit request JSON"
    );
}
#[test]
fn add_curve_rejects_unknown_fields() {
    let f = Drawing::new(vec![], false);
    unknown(
        ferritecad_fixtures::edit_request_json(&[EditChange::AddCurve {
            sketch: f.sketch,
            curve: line([0., 0.], [1., 0.]),
        }])["changes"][0]
            .clone(),
    );
}
#[test]
fn remove_curve_rejects_unknown_fields() {
    unknown(json!({"kind":"remove_curve","curve":ferritecad_types::StableEntityId::new()}));
}
#[test]
fn set_construction_rejects_unknown_fields() {
    unknown(json!({
        "kind":"set_construction",
        "curve":ferritecad_types::StableEntityId::new(),
        "construction":true
    }));
}

#[path = "support/step_roundtrip.rs"]
mod step_roundtrip;

#[test]
fn ellipse_units_orientation_and_exact_dxf() -> TestResult {
    if !native() {
        return Ok(());
    }
    let f = Drawing::new(vec![], false);
    let dst = f.root.path().join("ellipse.fcad");
    let id = ferritecad_types::StableEntityId::new();
    let angle = 0.73f64;
    let input = json!({"request_version":1,"changes":[{"kind":"add_curve","sketch":f.sketch,"curve":{"id":id,"construction":false,"geometry":{
        "kind":"ellipse","center":{"x":{"value":1,"unit":"in"},"y":{"value":0,"unit":"mm"}},
        "semi_a":{"value":0.5,"unit":"in"},"semi_b":{"value":1,"unit":"in"},"angle":{"value":angle,"unit":"rad"}
    }}}]});
    response(edit(&f.path, &dst, &input), 0);
    let doc = Document::open_read_only(&dst)?;
    let ObjectPayload::Sketch(sketch) = doc.object(f.sketch)?.expect("sketch").payload else {
        unreachable!()
    };
    let e = sketch.curves[0].geometry.ellipse().expect("analytic");
    assert_eq!((e.center.x, e.a, e.b, e.angle), (25.4, 12.7, 25.4, angle));
    let out = f.root.path().join("ellipse.dxf");
    let result = cli()
        .arg("export-dxf")
        .arg(&dst)
        .arg("--output")
        .arg(&out)
        .arg("--sketch")
        .arg(f.sketch.to_string())
        .output()?;
    assert!(result.status.success(), "{result:?}");
    let dxf = std::fs::read_to_string(out)?;
    assert!(dxf.contains("\nELLIPSE\n") && !dxf.contains("POLYLINE"));
    let value = |code| {
        dxf.split(&format!("\n{code}\n"))
            .nth(1)
            .expect("group")
            .lines()
            .next()
            .expect("value")
            .parse::<f64>()
            .expect("number")
    };
    assert!((value(11) + 25.4 * angle.sin()).abs() < 1e-10);
    assert!((value(21) - 25.4 * angle.cos()).abs() < 1e-10);
    assert_eq!(value(40), 0.5);
    Ok(())
}

#[test]
fn ellipse_trim_mirror_and_pattern_keep_analytic_parameters() -> TestResult {
    if !native() || !ferritecad_eval::solver_available() {
        return Ok(());
    }
    let mut axis = line([0., -15.], [0., 15.]);
    axis.construction = true;
    let ellipse = curve(SketchGeometry::Ellipse {
        center: point(10., 0.),
        semi_a: 5.,
        semi_b: 3.,
        angle: 0.,
        trim: None,
    });
    let mut cutter = line([0., 0.], [20., 0.]);
    cutter.construction = true;
    let f = Drawing::new(vec![ellipse.clone(), axis.clone(), cutter], false);
    let offset = OffsetChain::connected(&f.saved().curves, ellipse.id, 1e-7)?;
    assert!(
        offset
            .preview(1., OffsetSide::Outward)
            .expect_err("no parallel ellipse")
            .to_string()
            .contains("cannot be stored exactly")
    );
    let trimmed = f.root.path().join("trim.fcad");
    accepted(
        &f.path,
        &trimmed,
        &[EditChange::TrimCurve {
            sketch: f.sketch,
            curve: ellipse.id,
            point: point(10., 3.),
        }],
    );
    let mirrored = f.root.path().join("mirror.fcad");
    accepted(
        &trimmed,
        &mirrored,
        &[EditChange::MirrorCurves {
            sketch: f.sketch,
            curves: vec![ellipse.id],
            axis: axis.id,
        }],
    );
    let doc = Document::open_read_only(&mirrored)?;
    let ObjectPayload::Sketch(sketch) = doc.object(f.sketch)?.expect("sketch").payload else {
        unreachable!()
    };
    let reflected = sketch
        .curves
        .last()
        .expect("copy")
        .geometry
        .ellipse()
        .expect("ellipse");
    assert_eq!(
        (reflected.center.x, reflected.a, reflected.b),
        (-10., 5., 3.)
    );
    let [a, b] = reflected.trim.expect("arc");
    assert!((a - b - std::f64::consts::PI).abs() < 1e-10);
    assert!((reflected.point(a.midpoint(b)).y + 3.).abs() < 1e-10);
    let mut sketch = f.saved();
    sketch.constraints.push(SketchConstraint {
        id: ferritecad_types::StableEntityId::new(),
        rule: SketchConstraintRule::Pattern {
            pattern: SketchPattern::Circular {
                sources: vec![ellipse.id],
                center: point(0., 0.),
                center_point: None,
                count: Expression::constant(4.)?,
                step: None,
            },
        },
    });
    let expanded = sketch.expanded()?;
    let copy = expanded.curves[3]
        .geometry
        .ellipse()
        .expect("pattern ellipse");
    assert!(
        (copy.center.y - 10.).abs() < 1e-10
            && (copy.angle - std::f64::consts::FRAC_PI_2).abs() < 1e-10
    );
    Ok(())
}
