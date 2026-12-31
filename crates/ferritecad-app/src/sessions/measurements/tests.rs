// SPDX-License-Identifier: MIT
use super::*;
use crate::shells::shell_model::{Blank, Model, id};
use ferritecad_document::{Document, EditChange, Expression, FeatureAddition, ShellDirection};
use ferritecad_kernel::{OperationContext, SubShapeKind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, Unit};
use serde_json::Value;
use std::{f64::consts::PI, process::Command, time::Duration};

#[derive(Clone, Copy)]
enum Solid {
    Plate,
    Cylinder,
    Wall,
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-7 * expected.abs(),
        "{actual} vs {expected}"
    );
}

fn length(actual: f64, expected: f64, mm: f64) {
    assert!(
        (actual - expected).abs() * mm <= 1e-7,
        "{actual} vs {expected}"
    );
}

fn number(value: &Value) -> f64 {
    value.as_f64().expect("number in the CLI report")
}

fn pair(solid: Solid, unit: Unit, mm: f64) -> Result<()> {
    use ferritecad_fixtures::result_sets::rectangle;

    let root = tempfile::tempdir()?;
    let path = root.path().join("solid.fcad");
    let document = Document::create_with(&path, unit, Unit::Degree)?;
    let mut kernel = OcctKernel::new()?;
    let mut m = match solid {
        Solid::Plate | Solid::Wall => Model::prism(
            document,
            &mut kernel,
            rectangle(id(1), [0., 0.], [60., 40.])?,
            10.,
        )?,
        Solid::Cylinder => Model::with_document(document, &mut kernel, Blank::Cylinder)?,
    };
    if matches!(solid, Solid::Wall) {
        m.document.write_changes(&[EditChange::AddFeature {
            body: m.body,
            object: id(20),
            name: Some("Cover".into()),
            feature: FeatureAddition::Shell {
                direction: ShellDirection::Outward,
                faces: vec![],
                thickness_mm: Expression::constant(2.)?,
            },
        }])?;
    }
    m.document.close()?;
    let out = Command::new(crate::creates::tests::ferritecad())
        .args(["rebuild", "--cold", "--json"])
        .arg(&path)
        .output()?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: Value = serde_json::from_slice(&out.stdout).expect("JSON");
    let report = &json["result"]["measurements"];
    assert_eq!(report["length_unit"], unit.symbol());
    let body = &report["bodies"][0];
    assert_eq!(body["body_id"], m.body.to_string());

    let (_, tab) = super::super::open_for_view(root.path(), &path, &OperationContext::default())?;
    let version = tab.current().version();
    let port = &tab.owner.as_ref().expect("live owner").port;
    let read = |entity| {
        let (tx, rx) = mpsc::channel();
        port.measure(
            version,
            MeasureTarget {
                body: m.body,
                entity,
            },
            move |value| {
                tx.send(value).expect("receiver");
            },
        );
        let measured = rx
            .recv_timeout(Duration::from_secs(30))
            .expect("reply")
            .expect("geometry");
        assert_eq!(measured.unit, unit);
        measured
    };
    let measured = read(None);
    let Measurement::Body {
        dimensions,
        volume,
        area,
        solids,
        cavities,
        cavity_volume,
        ..
    } = measured.geometry
    else {
        unreachable!()
    };
    let (size, material, surface, void) = match solid {
        Solid::Plate => ([60., 40., 10.], 24000., 6800., 0.),
        Solid::Cylinder => ([20., 20., 20.], 2000. * PI, 600. * PI, 0.),
        Solid::Wall => ([64., 44., 14.], 15424., 15456., 24000.),
    };
    let p = &body["properties"];
    for (i, side) in dimensions.into_iter().enumerate() {
        length(side, size[i] / mm, mm);
        length(number(&p["dimensions"][i]), side, mm);
    }
    close(volume, material / mm.powi(3));
    close(area, surface / mm.powi(2));
    close(cavity_volume, void / mm.powi(3));
    assert_eq!(solids, 1);
    assert_eq!(cavities, u64::from(void > 0.));
    assert_eq!(p["solids"], solids);
    assert_eq!(p["cavities"], cavities);
    close(number(&p["area"]), area);
    close(number(&p["volume"]), volume);
    close(number(&p["cavity_volume"]), cavity_volume);
    if matches!(solid, Solid::Wall) && unit == Unit::Millimeter {
        assert_eq!(
            lines(&measured, ferritecad_ui::Language::English)
                .lines()
                .last(),
            Some("Cavity volume  24000 mm³")
        );
    }

    let mut found = [false; 4];
    for row in body["entities"].as_array().expect("named entities") {
        let kind = match row["kind"].as_str().expect("kind") {
            "face" => SubShapeKind::Face,
            "edge" => SubShapeKind::Edge,
            "vertex" => SubShapeKind::Vertex,
            _ => unreachable!(),
        };
        let feature = serde_json::from_value(row["feature_id"].clone()).expect("feature");
        let digest = serde_json::from_value(row["digest"].clone()).expect("digest");
        let p = &row["properties"];
        match read(Some((feature, kind, digest))).geometry {
            Measurement::Face {
                area,
                surface,
                radius,
            } => {
                assert_eq!(p["surface"], surface);
                close(number(&p["area"]), area);
                if surface == "cylinder" {
                    length(radius.expect("cylinder"), 10. / mm, mm);
                    length(number(&p["radius"]), 10. / mm, mm);
                    close(area, 400. * PI / mm.powi(2));
                    found[0] = true;
                } else {
                    assert_eq!(surface, "plane");
                    assert_eq!(radius, None);
                    assert!(p["radius"].is_null());
                    found[1] = true;
                }
            }
            Measurement::Edge {
                length: arc,
                radius,
            } => {
                length(number(&p["length"]), arc, mm);
                if let Some(r) = radius {
                    length(r, 10. / mm, mm);
                    length(number(&p["radius"]), r, mm);
                    length(arc, 20. * PI / mm, mm);
                    found[2] = true;
                } else if (arc * mm - 60.).abs() < 1e-7 {
                    assert!(p["radius"].is_null());
                    found[2] = true;
                }
            }
            Measurement::Vertex { point } => {
                for (i, x) in point.into_iter().enumerate() {
                    length(number(&p["point"][i]), x, mm);
                }
                if matches!(solid, Solid::Plate) {
                    found[3] |= point
                        .iter()
                        .zip(size)
                        .all(|(x, y)| (x * mm - y).abs() < 1e-7);
                }
            }
            Measurement::Body { .. } => unreachable!(),
        }
    }
    match solid {
        Solid::Plate => assert_eq!(found, [false, true, true, true]),
        Solid::Cylinder => assert_eq!(found, [true, true, true, false]),
        Solid::Wall => assert!(found[1]),
    }
    Ok(())
}

fn in_both_units(solid: Solid) -> Result<()> {
    if ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        pair(solid, Unit::Millimeter, 1.)?;
        pair(solid, Unit::Inch, 25.4)?;
    }
    Ok(())
}

#[test]
fn native_plate_size_area_long_edge_and_corner_match_cli() -> Result<()> {
    in_both_units(Solid::Plate)
}

#[test]
fn native_cylinder_uses_the_exact_circle_and_surface_in_both_readers() -> Result<()> {
    in_both_units(Solid::Cylinder)
}

#[test]
fn native_closed_shell_reports_its_cavity_separately_in_both_readers() -> Result<()> {
    in_both_units(Solid::Wall)
}

#[test]
fn details_print_no_digits_beyond_the_measured_accuracy() {
    let print = |unit, geometry| {
        lines(
            &Measured { unit, geometry },
            ferritecad_ui::Language::English,
        )
    };
    let body = |size: f64, volume, area| Measurement::Body {
        centre: [0.; 3],
        moments: [0.; 3],
        dimensions: [size, 20.000_000_03, 20.],
        volume,
        area,
        solids: 1,
        cavities: 0,
        cavity_volume: 0.,
    };
    let text = print(
        Unit::Millimeter,
        body(13.0384602624, 5724.134019625, 24_000.),
    );
    assert!(text.contains("\n13.03846 × 20 × 20 mm\n"), "{text}");
    assert!(
        text.contains("Volume  5724.13402 mm³\nArea  24000 mm²"),
        "{text}"
    );
    assert!(text.ends_with("Cavity volume  0 mm³"), "{text}");
    // One millimetre is 0.001 m. A coarse unit needs more places.
    let text = print(Unit::Meter, body(0.012_345_678_9, 2.4e-5, 1_234_567_891.));
    assert!(
        text.contains("\n0.012345679 × 20.00000003 × 20 m\n"),
        "{text}"
    );
    assert!(
        text.contains("Volume  0.000024 m³\nArea  1234567891 m²"),
        "{text}"
    );
    let corner = Measurement::Vertex {
        point: [6.1e-16, -2e-9, -10.5],
    };
    assert_eq!(
        print(Unit::Millimeter, corner),
        "X  0 mm\nY  0 mm\nZ  -10.5 mm"
    );
}
