// SPDX-License-Identifier: MIT
#![allow(clippy::panic)]
#[path = "../../ferritecad-fixtures/tests/support/curve_edits.rs"]
mod support;
use ferritecad_document::*;
use ferritecad_kernel::{GeometryKernel, Measurement, SubShapeKind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Transform, Unit};
use std::{f64::consts::PI, path::Path, process::Command};
use support::*;

#[derive(Default)]
struct DrawingData {
    units: u32,
    paths: Vec<(bool, Vec<[f64; 3]>)>,
    circles: Vec<[f64; 3]>,
}

// Independent group reader. Fields can appear in any order before vertex data.
fn read(text: &str) -> DrawingData {
    let mut lines = text.lines();
    let mut groups = Vec::new();
    while let Some(code) = lines.next() {
        groups.push((
            code.trim().parse::<i32>().expect("group code"),
            lines.next().expect("group value").trim(),
        ));
    }
    assert_eq!(groups.last(), Some(&(0, "EOF")));
    let mut data = DrawingData::default();
    let units = groups
        .iter()
        .position(|g| *g == (9, "$INSUNITS"))
        .expect("units");
    assert_eq!(groups[units + 1].0, 70);
    data.units = groups[units + 1].1.parse().expect("unit code");
    for entity in groups.chunk_by(|_, b| b.0 != 0) {
        let field = |code| entity.iter().find(|p| p.0 == code).expect("field").1;
        let number = |code| field(code).parse::<f64>().expect("number");
        match entity[0].1 {
            "CIRCLE" => data.circles.push([number(10), number(20), number(40)]),
            "LWPOLYLINE" => {
                let mut vertices: Vec<[f64; 3]> = Vec::new();
                for &(code, value) in entity {
                    match code {
                        10 => vertices.push([value.parse().expect("x"), f64::NAN, 0.]),
                        20 => vertices.last_mut().expect("vertex")[1] = value.parse().expect("y"),
                        42 => {
                            vertices.last_mut().expect("vertex")[2] = value.parse().expect("bulge")
                        }
                        _ => {}
                    }
                }
                assert_eq!(
                    vertices.len(),
                    field(90).parse::<usize>().expect("vertex count")
                );
                assert!(vertices.iter().flatten().all(|n| n.is_finite()));
                data.paths.push((field(70) == "1", vertices));
            }
            "SECTION" | "ENDSEC" | "EOF" => {}
            other => panic!("unexpected entity {other}"),
        }
    }
    data
}

fn write(path: &Path, target: &Path, args: &[&str]) -> DrawingData {
    let before = std::fs::read(path).expect("source");
    let output = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("export-dxf")
        .arg(path)
        .arg("--output")
        .arg(target)
        .args(args)
        .arg("--json")
        .output()
        .expect("run");
    assert!(output.status.success(), "{output:?}");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("report");
    assert_eq!(json["operation"], "export-dxf");
    let text = std::fs::read_to_string(target).expect("DXF");
    assert_eq!(json["result"]["bytes"], text.len());
    assert_eq!(std::fs::read(path).expect("source"), before);
    read(&text)
}

fn area(path: &[[f64; 3]]) -> f64 {
    let mut total = 0.;
    for (&[x, y, b], &[u, v, _]) in path.iter().zip(path.iter().cycle().skip(1)) {
        total += (x * v - y * u) / 2.;
        if b != 0. {
            let turn = 4. * b.atan();
            let radius = (x - u).hypot(y - v) / (2. * (turn / 2.).sin());
            total += radius.powi(2) * (turn - turn.sin()) / 2.;
        }
    }
    total.abs()
}

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

#[test]
fn tilted_slot_and_its_two_caps_keep_area_and_hole_position_in_both_units() -> TestResult {
    if !native() {
        return Ok(());
    }
    for (unit, code, scale) in [(Unit::Millimeter, 4, 1.), (Unit::Inch, 1, 25.4)] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("slot.fcad");
        let mut doc = Document::create_with(&path, unit, Unit::Degree)?;
        let (plane, sketch, feature) = (ObjectId::new(), ObjectId::new(), ObjectId::new());
        let placement =
            Transform::from_rows([[1., 0., 0., 11.], [0., 0.8, -0.6, 23.], [0., 0.6, 0.8, 41.]])?;
        put(
            &mut doc,
            plane,
            "Tilt",
            ObjectPayload::DatumPlane(DatumPlane::Fixed { placement }),
        );
        let mut curves = SketchProfile::slot(point(0., 0.), point(40., 0.), 20.)?.curves;
        curves.push(curve(SketchGeometry::Circle {
            center: point(8., 3.),
            radius: 2.,
        }));
        let mut guide = line([100., 100.], [200., 100.]);
        guide.construction = true;
        curves.push(guide);
        put(
            &mut doc,
            sketch,
            "Slot",
            ObjectPayload::Sketch(Sketch {
                plane,
                curves,
                constraints: vec![],
            }),
        );
        put(
            &mut doc,
            feature,
            "Extrude",
            ObjectPayload::Extrude(Extrude {
                profile: sketch,
                regions: vec![],
                previous: None,
                reversed: false,
                operation: SolidOperation::NewBody,
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(3.)?,
                },
            }),
        );
        put(
            &mut doc,
            ObjectId::new(),
            "Body",
            ObjectPayload::Body(Body {
                tip_feature: Some(feature),
                rollback: None,
                material: None,
            }),
        );
        let mut kernel = OcctKernel::new()?;
        let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &Default::default())?;
        let check = |data: DrawingData, expected: f64, x: f64, y: f64| {
            assert_eq!(data.units, code);
            assert_eq!(data.paths.len(), 1);
            let (closed, path) = &data.paths[0];
            assert!(*closed);
            assert_eq!(path.len(), 4);
            assert_eq!(path.iter().filter(|v| v[2] != 0.).count(), 2);
            assert_eq!(data.circles.len(), 1);
            let [u, v, r] = data.circles[0];
            assert!(
                (u * scale - x).abs() < 1e-7
                    && (v * scale - y).abs() < 1e-7
                    && (r * scale - 2.).abs() < 1e-7,
                "{u} {v} {r} vs {x} {y}"
            );
            let measured = (area(path) - PI * r * r) * scale * scale;
            assert!(
                (measured - expected).abs() < expected * 1e-7,
                "{measured} vs {expected}"
            );
        };
        let expected = 800. + 96. * PI;
        check(
            write(
                &path,
                &dir.path().join("sketch.dxf"),
                &["--sketch", &sketch.to_string()],
            ),
            expected,
            8.,
            3.,
        );
        let names = built.topology().feature(feature).expect("named solid");
        let list = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .arg("print-topology")
            .arg(&path)
            .output()?;
        assert!(list.status.success(), "{list:?}");
        let report = String::from_utf8(list.stdout)?;
        assert!(report.contains(&format!("feature {feature}")));
        let mut refused = false;
        let mut count = 0;
        for (&face, name) in &names.entities {
            if face.kind() != SubShapeKind::Face {
                continue;
            }
            let Measurement::Face { area, radius, .. } =
                kernel.measure(face.shape(), Some(face))?
            else {
                panic!("face")
            };
            if !refused && radius.is_some() {
                let output = dir.path().join("previous.dxf");
                std::fs::write(&output, b"previous")?;
                let failure = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
                    .arg("export-dxf")
                    .arg(&path)
                    .arg("--feature")
                    .arg(feature.to_string())
                    .arg("--face")
                    .arg(name.digest.to_string())
                    .arg("--output")
                    .arg(&output)
                    .args(["--force", "--json"])
                    .output()?;
                assert!(!failure.status.success());
                let json: serde_json::Value = serde_json::from_slice(&failure.stdout)?;
                assert_eq!(json["ok"], false);
                assert!(
                    json["error"]["message"]
                        .as_str()
                        .expect("reason")
                        .contains("planar"),
                    "{json}"
                );
                assert_eq!(std::fs::read(output)?, b"previous");
                refused = true;
            }
            if (area - expected).abs() > 1e-6 {
                continue;
            }
            assert!(report.contains(&format!("kind=face digest={} entities=1", name.digest)));
            let normal = kernel.support_plane(&[face], &Default::default())?.normal();
            let data = write(
                &path,
                &dir.path().join(format!("cap{count}.dxf")),
                &[
                    "--feature",
                    &feature.to_string(),
                    "--face",
                    &name.digest.to_string(),
                ],
            );
            check(data, area, 19., 46. * normal.z.signum());
            count += 1;
        }
        assert_eq!(count, 2);
        assert!(refused);
        built.release_all(&mut kernel);
    }
    Ok(())
}

#[test]
fn periodic_spline_closes_on_the_sketch_and_the_cutting_face() -> TestResult {
    if !native() {
        return Ok(());
    }
    let points = [(0., 0.), (30., 0.), (30., 20.), (0., 20.)].map(|(x, y)| SplinePoint {
        id: ferritecad_types::StableEntityId::new(),
        at: point(x, y),
    });
    let f = Drawing::new(
        vec![curve(SketchGeometry::Spline {
            points: points.to_vec(),
            closed: true,
        })],
        true,
    );
    let mut kernel = OcctKernel::new()?;
    let built = ferritecad_eval::rebuild_cold(&f.doc, &mut kernel, &Default::default())?;
    let data = write(
        &f.path,
        &f.root.path().join("curve.dxf"),
        &["--sketch", &f.sketch.to_string()],
    );
    let [(true, poly)] = data.paths.as_slice() else {
        panic!("one closed spline")
    };
    let spline = built.sketch_presentation(f.sketch).expect("shown").curves()[0]
        .spline()
        .expect("spline");
    let check = |vertices: &[[f64; 3]], sign: f64| {
        assert!(vertices.len() > 12);
        for span in &spline.spans {
            for i in 0..=200 {
                let t = i as f64 / 200.;
                let s = 1. - t;
                let basis = [s * s * s, 3. * s * s * t, 3. * s * t * t, t * t * t];
                let x = span.iter().zip(basis).map(|(p, b)| p.x * b).sum::<f64>();
                let y = sign * span.iter().zip(basis).map(|(p, b)| p.y * b).sum::<f64>();
                assert!(
                    vertices.iter().zip(vertices.iter().cycle().skip(1)).any(
                        |(&[a, b, h], &[u, v, _])| {
                            assert_eq!(h, 0.);
                            let (dx, dy) = (u - a, v - b);
                            let part =
                                (((x - a) * dx + (y - b) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
                            (x - a - part * dx).hypot(y - b - part * dy) <= 0.01
                        }
                    ),
                    "missed sample {x}, {y}"
                );
            }
        }
    };
    check(poly, 1.);
    let names = built.topology().feature(f.feature).expect("prism");
    let mut caps = 0;
    for (&face, name) in &names.entities {
        if face.kind() != SubShapeKind::Face {
            continue;
        }
        if let Ok(plane) = kernel.support_plane(&[face], &Default::default()) {
            let data = write(
                &f.path,
                &f.root.path().join(format!("spline{caps}.dxf")),
                &[
                    "--feature",
                    &f.feature.to_string(),
                    "--face",
                    &name.digest.to_string(),
                ],
            );
            let [(true, path)] = data.paths.as_slice() else {
                panic!("one closed cap")
            };
            check(path, plane.normal().z.signum());
            caps += 1;
        }
    }
    assert_eq!(caps, 2);
    built.release_all(&mut kernel);
    Ok(())
}

#[test]
fn sketch_text_exports_closed_paths_in_inches() -> TestResult {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("inch.fcad");
    let mut doc = Document::create_with(&source, Unit::Inch, Unit::Degree)?;
    let (plane, sketch) = (ObjectId::new(), ObjectId::new());
    put(
        &mut doc,
        plane,
        "XY",
        ObjectPayload::DatumPlane(DatumPlane::Fixed {
            placement: Transform::IDENTITY,
        }),
    );
    let text = SketchText::new(
        "8i",
        &FontData::ubuntu(),
        Expression::constant(25.4)?,
        Expression::constant(PI / 2.)?,
    )?;
    put(
        &mut doc,
        sketch,
        "Letters",
        ObjectPayload::Sketch(Sketch {
            plane,
            curves: vec![curve(SketchGeometry::Text {
                at: point(50.8, 0.),
                text: Box::new(text),
            })],
            constraints: vec![],
        }),
    );
    doc.close()?;
    let result = write(
        &source,
        &dir.path().join("inch.dxf"),
        &["--sketch", &sketch.to_string()],
    );
    assert_eq!(result.units, 1);
    assert_eq!(result.paths.len(), 5);
    assert!(result.paths.iter().all(|(closed, points)| {
        *closed
            && points
                .iter()
                .all(|[x, y, _]| *x > 0.8 && *x < 2.1 && *y > 0.)
    }));
    Ok(())
}
