// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[allow(dead_code)]
#[path = "../../ferritecad-fixtures/tests/support/combine_model.rs"]
mod model;
use document_edit::{edit, inspect};
use ferritecad_document::*;
use ferritecad_fixtures::result_sets::{extrusion, rectangle};
use ferritecad_types::Result;
use model::id;
use serde_json::Value;
use std::{f64::consts::PI, path::Path, process::Command};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn rebuild(path: &Path) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .args(["rebuild", "--cold", "--json"])
        .arg(path)
        .output()
        .expect("cold rebuild");
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice::<Value>(&out.stdout).expect("json")["result"].take()
}

fn scale(n: usize, step: usize, k: [f64; 3], center: ScaleCenter) -> EditChange {
    EditChange::AddFeature {
        body: id(n),
        object: id(n + step),
        name: None,
        feature: FeatureAddition::MoveBody {
            motion: Motion::Scale {
                center,
                factors: k.map(|v| Expression::constant(v).expect("factor")),
            },
        },
    }
}

fn body(report: &Value, n: usize) -> &Value {
    report["measurements"]["bodies"]
        .as_array()
        .expect("bodies")
        .iter()
        .find(|b| b["body_id"] == id(n).to_string())
        .expect("visible body")
}

fn check_geometry(
    after: &Value,
    before: &Value,
    dimensions: [f64; 3],
    origin: [f64; 3],
    k: [f64; 3],
    volume: f64,
) {
    let p = &after["properties"];
    let actual = p["volume"].as_f64().expect("volume");
    assert!(
        (actual - volume).abs() < volume * 1e-7,
        "{actual} vs {volume}, {p}"
    );
    for (i, dim) in dimensions.into_iter().enumerate() {
        let actual = p["dimensions"][i].as_f64().expect("extent");
        assert!(
            (actual - dim * k[i]).abs() < 1e-7,
            "axis {i}: {actual} vs {}, {p}",
            dim * k[i]
        );
    }
    let entities = after["entities"].as_array().expect("scaled entities");
    let original = before["entities"].as_array().expect("original entities");
    assert_eq!(entities.len(), original.len());
    for src in original {
        let dst = entities
            .iter()
            .find(|e| e["digest"] == src["digest"])
            .expect("same name after scaling");
        assert_eq!(src["producer"], dst["producer"]);
        if src["kind"] == "vertex" {
            for i in 0..3 {
                let coord = |v: &Value| {
                    v["properties"]["point"][i]
                        .as_f64()
                        .expect("vertex coordinate")
                };
                let expected = origin[i] + k[i] * (coord(src) - origin[i]);
                assert!((expected - coord(dst)).abs() < 1e-7, "{src} -> {dst}");
            }
        }
    }
}

#[test]
fn two_hundred_bodies_scale_and_invert_through_the_cli() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut seed = 0x4d234u64;
    let mut random = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        (seed >> 11) as f64 / ((1u64 << 53) as f64)
    };
    for batch in 0..20 {
        let root = tempfile::tempdir()?;
        let path = |s: &str| root.path().join(format!("{s}.fcad"));
        let mut doc = model::base(&path("before"))?;
        let mut forward = Vec::new();
        let mut inverse = Vec::new();
        let mut cases = Vec::new();
        for i in 0..10 {
            let n = (i + 1) * 10;
            let x = 60. * random() - 30.;
            let y = 50. * random() - 25.;
            let width = 5. + 40. * random();
            let depth = 5. + 30. * random();
            let height = 3. + 25. * random();
            let (profile, depth, volume) = if (i + batch) % 2 == 0 {
                (
                    rectangle(
                        id(1),
                        [x - width / 2., y - depth / 2.],
                        [x + width / 2., y + depth / 2.],
                    )?,
                    depth,
                    width * depth * height,
                )
            } else {
                (
                    ferritecad_fixtures::datum_planes::circle(id(1), [x, y], width / 2.)?,
                    width,
                    PI * width * width / 4. * height,
                )
            };
            doc.write_changes(&model::body(
                n,
                profile,
                extrusion(id(n + 1), SolidOperation::NewBody, height)?,
            ))?;
            let mut k = [0.; 3].map(|_| 0.35 + 2.8 * random());
            if i % 2 == 0 {
                k = [k[0]; 3];
            }
            let center = match (batch + i) % 3 {
                0 => ScaleCenter::Body,
                1 => ScaleCenter::Origin,
                _ => ScaleCenter::Coordinates {
                    xyz: ferritecad_types::Point3::new(5., -6., 7.)?,
                },
            };
            let centre = [x, y, height / 2.];
            let fixed = match center {
                ScaleCenter::Body => centre,
                ScaleCenter::Origin => [0.; 3],
                _ => [5., -6., 7.],
            };
            forward.push(scale(n, 3, k, center));
            inverse.push(scale(n, 4, k.map(f64::recip), center));
            cases.push((n, [width, depth, height], volume, k, fixed));
        }
        doc.close()?;
        let before = rebuild(&path("before"));
        edit(&path("before"), &path("scaled"), &forward, 0);
        let result = rebuild(&path("scaled"));
        for &(n, dim, v, k, f) in &cases {
            check_geometry(
                body(&result, n),
                body(&before, n),
                dim,
                f,
                k,
                v * k[0] * k[1] * k[2],
            );
        }
        edit(&path("scaled"), &path("restored"), &inverse, 0);
        let back = rebuild(&path("restored"));
        for (n, dim, v, _, f) in cases {
            check_geometry(body(&back, n), body(&before, n), dim, f, [1.; 3], v);
        }
    }
    Ok(())
}

#[allow(dead_code)]
#[path = "../../ferritecad-fixtures/tests/support/hole_model.rs"]
mod holes;
#[path = "support/step_roundtrip.rs"]
mod step_roundtrip;

#[test]
fn shrinkage_saved_edit_fillet_hole_and_exchange() -> Result<()> {
    use holes::id;
    use serde_json::json;
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = |s: &str| root.path().join(format!("{s}.fcad"));
    let doc = holes::plate(
        &path("initial"),
        ferritecad_types::Unit::Millimeter,
        30.,
        vec![holes::centre(1, 20., 20.)?],
    )?;
    let fillet = ferritecad_fixtures::feature_changes::edge_addition(&doc, id(2), 0, 2., false)?;
    doc.close()?;
    let add = json!({"request_version":1,"changes":[{
        "kind":"add_feature","object":id(8),"body":id(2),"name":"Tool size",
        "feature":{"kind":"scale","center":{"kind":"origin"},"shrinkage":"1.5 %"}
    }]});
    document_edit::edit_json(&path("initial"), &path("larger"), &add, 0);
    let k = 1. / 0.985_f64;
    let saved = inspect(&path("larger"));
    assert_eq!(saved["motions"][0]["motion"]["kind"], "scale");
    let first = rebuild(&path("larger"));
    let properties = |r: &Value| r["measurements"]["bodies"][0]["properties"].clone();
    let check_volume = |r: &Value, expected: f64| {
        let volume = properties(r)["volume"].as_f64().expect("body volume");
        assert!(
            (volume - expected).abs() < 1e-7 * expected,
            "{volume} vs {expected}"
        );
    };
    check_volume(&first, 24000. * k.powi(3));
    let change = json!({"request_version":1,"changes":[{
        "kind":"set_motion","object":id(8),
        "motion":{"kind":"scale","center":{"kind":"origin"},"factor":"150 %"}
    }]});
    document_edit::edit_json(&path("larger"), &path("edited"), &change, 0);
    let second = rebuild(&path("edited"));
    check_volume(&second, 81000.);
    let faces = |r: &Value| {
        r["measurements"]["bodies"][0]["entities"]
            .as_array()
            .expect("entities")
            .iter()
            .filter(|e| e["kind"] == "face")
            .map(|e| (e["producer"].to_string(), e["digest"].to_string()))
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(faces(&first).len(), 6);
    assert_eq!(faces(&first), faces(&second));
    edit(
        &path("edited"),
        &path("finished"),
        &[fillet, holes::add(holes::hole("through"))],
        0,
    );
    let finished = rebuild(&path("finished"));
    let expected = 81000. - (4. - PI + 9. * PI) * 15.;
    check_volume(&finished, expected);
    // Edit the saved step in place. Both downstream features still resolve
    // against the same original edge and sketch after unequal scaling.
    let mut unequal = change.clone();
    unequal["changes"][0]["motion"] = json!({
        "kind":"scale","center":{"kind":"origin"},"factors":[1.25,1.5,1.2]
    });
    document_edit::edit_json(&path("finished"), &path("stretched"), &unequal, 0);
    let stretched = rebuild(&path("stretched"));
    assert!(
        stretched["motions"][0]["motion"]["warning"]
            .as_str()
            .expect("warning")
            .contains("ellipses")
    );
    let unequal_volume = 54000. - (4. - PI + 9. * PI) * 12.;
    check_volume(&stretched, unequal_volume);
    assert_eq!(faces(&finished), faces(&stretched));
    for element in stretched["measurements"]["bodies"][0]["entities"]
        .as_array()
        .expect("named elements")
    {
        assert!(
            element["properties"].get("unavailable").is_none(),
            "{element}"
        );
    }
    step_roundtrip::check(&path("stretched"), unequal_volume)?;
    for (i, expected) in [75., 60., 12.].into_iter().enumerate() {
        let actual = properties(&stretched)["dimensions"][i]
            .as_f64()
            .expect("extent");
        assert!((actual - expected).abs() < 1e-7, "{actual} vs {expected}");
    }

    let step = step_roundtrip::check(&path("finished"), expected)?;
    assert!(step.contains("CYLINDRICAL_SURFACE"));
    let svg = root.path().join("finished.svg");
    let output = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("export-drawing")
        .arg(path("finished"))
        .arg("-o")
        .arg(&svg)
        .args([
            "--view",
            "top",
            "--body",
            &id(2).to_string(),
            "--sheet",
            "A4",
            "--scale",
            "1:1",
            "--json",
        ])
        .output()?;
    assert!(output.status.success(), "{output:?}");
    let drawing = std::fs::read_to_string(&svg)?;
    let points = drawing
        .split(" d=\"")
        .skip(1)
        .flat_map(|s| s.split('"').next().expect("path").split(['M', 'L']))
        .filter_map(|s| {
            let mut xy = s.split_whitespace();
            Some([
                xy.next()?.parse::<f64>().ok()?,
                xy.next()?.parse::<f64>().ok()?,
            ])
        })
        .collect::<Vec<_>>();
    for (i, size) in [90., 60.].into_iter().enumerate() {
        let values = || points.iter().map(|p| p[i]);
        let span =
            values().fold(f64::NEG_INFINITY, f64::max) - values().fold(f64::INFINITY, f64::min);
        assert!((span - size).abs() < 1e-7, "axis {i}: {span}");
    }
    if let Some(dir) = std::env::var_os("FCAD_SCALE_ARTIFACTS") {
        let dir = Path::new(&dir);
        std::fs::create_dir_all(dir)?;
        for file in [
            path("larger"),
            path("edited"),
            path("finished"),
            path("finished").with_extension("step"),
            path("stretched"),
            path("stretched").with_extension("step"),
            svg,
        ] {
            std::fs::copy(&file, dir.join(file.file_name().expect("file")))?;
        }
    }
    Ok(())
}

#[test]
fn moving_a_saved_centre_repositions_the_scaled_solid() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = |s: &str| root.path().join(format!("{s}.fcad"));
    let mut doc = model::base(&path("before"))?;
    doc.write_changes(&model::block(10, 0., 20., 10.)?)?;
    doc.close()?;
    let point = |x| DatumPoint::Coordinates {
        xyz: [x, 4., 2.].map(|v| Expression::constant(v).expect("coordinate")),
    };
    let center = ScaleCenter::Point {
        point: DatumReference::DatumPoint { object: id(2) },
    };
    edit(
        &path("before"),
        &path("scaled"),
        &[
            EditChange::AddDatumPoint {
                object: id(2),
                name: None,
                point: point(3.),
            },
            scale(10, 3, [2.; 3], center),
        ],
        0,
    );
    edit(
        &path("scaled"),
        &path("moved"),
        &[EditChange::SetDatumPoint {
            object: id(2),
            point: point(-15.),
        }],
        0,
    );
    let before = rebuild(&path("before"));
    for (s, x) in [("scaled", 3.), ("moved", -15.)] {
        check_geometry(
            body(&rebuild(&path(s)), 10),
            body(&before, 10),
            [20., 10., 10.],
            [x, 4., 2.],
            [2.; 3],
            16000.,
        );
    }
    Ok(())
}
