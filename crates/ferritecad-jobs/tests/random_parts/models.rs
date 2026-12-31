// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_fixtures::{
    datum_planes::{circle, sweep_face},
    result_sets::rectangle,
};
use ferritecad_kernel::NamingInput;
use ferritecad_types::StableEntityId;
use std::f64::consts::PI;

fn number(x: f64) -> Expression {
    Expression::constant(x).expect("finite")
}

fn plate(d: &mut Document, r: &mut Random, housing: bool) -> Result<f64> {
    let w = r.range(48., 76.);
    let h = r.range(36., 58.);
    let z = r.range(3., 12.);
    let mut profile = rectangle(id(1), [0., 0.], [w, h])?;
    let mut area = w * h;
    if housing {
        let rim = r.range(2., 5.);
        profile
            .curves
            .extend(rectangle(id(1), [rim, rim], [w - rim, h - rim])?.curves);
        area -= (w - 2. * rim) * (h - 2. * rim);
    } else {
        for i in 0..(16 + r.index(8)) {
            let radius = r.range(0.4, 2.);
            let x = (i % 6) as f64 * w / 6. + r.range(3., 4.);
            let y = (i / 6) as f64 * h / 4. + r.range(3., 4.);
            profile.curves.extend(circle(id(1), [x, y], radius)?.curves);
            area -= PI * radius.powi(2);
        }
    }
    model::base(d, profile, z)?;
    Ok(area * z)
}

fn pipe(d: &mut Document, r: &mut Random) -> Result<f64> {
    let [x, y, z] = std::array::from_fn(|_| r.range(25., 55.));
    let bend = r.range(5., 11.);
    let radius = r.range(1.5, 4.);
    let wall = if r.index(2) == 0 {
        0.
    } else {
        r.range(0.5, 1.)
    };
    let points = [[0.; 3], [x, 0., 0.], [x, y, 0.], [x, y, z]]
        .into_iter()
        .enumerate()
        .map(|(i, p)| PathPoint {
            id: StableEntityId::from_bytes(id(21 + i).to_bytes()).expect("station"),
            xyz: p.map(number),
            anchor: None,
            radius: None,
        })
        .collect();
    d.write_changes(&[EditChange::AddBody {
        object: id(2),
        name: None,
        feature_object: id(3),
        feature_name: None,
        feature: FeatureAddition::Pipe {
            section: PipeSection::Round {
                diameter: number(2. * radius),
                thickness: number(wall),
            },
            path: SpacePath::Points {
                points,
                radius: number(bend),
                closed: false,
            },
            operation: SolidOperation::NewBody,
        },
    }])?;
    let bore = if wall == 0. { 0. } else { radius - wall };
    Ok(PI * (radius.powi(2) - bore.powi(2)) * (x + y + z + (PI - 4.) * bend))
}

fn shaft(d: &mut Document, k: &mut OcctKernel, r: &mut Random) -> Result<f64> {
    let z = r.range(14., 28.);
    model::base(d, circle(id(1), [0., 0.], 5.)?, z)?;
    let b = rebuild_cold(d, k, &Default::default())?;
    let face = sweep_face(
        &b,
        k,
        id(3),
        NamingInput::Curve(StableEntityId::from_bytes(id(400).to_bytes())?),
    )?;
    b.release_all(k);
    let cosmetic = r.index(2) == 0;
    let length = r.range(4.5, 9.);
    d.write_changes(&[model::add(
        7,
        FeatureAddition::Thread {
            faces: vec![face],
            spec: ThreadSpec {
                size: 10.,
                pitch: 1.5,
                length_mm: Some(length),
                clearance_mm: 0.,
                left_handed: r.index(2) == 0,
                reversed: r.index(2) == 0,
                chamfer: false,
                cosmetic,
            },
        },
    )])?;
    if cosmetic {
        return Ok(25. * PI * z);
    }
    // At any axial station a turn has the same area. Integrate r² over
    // the crest, the root and the two linear flanks of a 60 degree thread.
    let relief = 0.0001;
    let major = 5. - relief;
    let slope = 1.5 * 3_f64.sqrt();
    let minor = 5. - slope * 5. / 16.;
    let crest = 1. / 8. + 2. * relief / slope;
    let flank = (major * major + major * minor + minor * minor) / 3.;
    let area = PI * (crest * major * major + 0.25 * minor * minor + (0.75 - crest) * flank);
    Ok(25. * PI * (z - length) + area * length)
}

fn scale(d: &mut Document, r: &mut Random) -> Result<f64> {
    let width = r.range(36., 74.);
    model::base(d, rectangle(id(1), [0., 0.], [width, 40.])?, 10.)?;
    model::drill(d, [10., 20.], 3.)?;
    let factors = if r.index(2) == 0 {
        [r.range(0.3, 2.5); 3]
    } else {
        std::array::from_fn(|_| r.range(0.4, 2.))
    };
    d.write_changes(&[model::add(
        7,
        FeatureAddition::MoveBody {
            motion: Motion::Scale {
                center: ScaleCenter::Body,
                factors: factors.map(number),
            },
        },
    )])?;
    Ok((400. * width - 90. * PI) * factors.iter().product::<f64>())
}

fn step(d: &mut Document, k: &mut OcctKernel, r: &mut Random) -> Result<f64> {
    let data = include_bytes!("../../../../fixtures/step/canonical/01-single-part.step");
    let import = k.import_step(data)?;
    let source = d.store_step_import(StepImportRequest {
        object: id(1),
        name: None,
        source: data,
        source_name: None,
        import: &import,
        importer: k.identity(),
    })?;
    let ferritecad_exchange::Import::Imported { scene, .. } = import else {
        unreachable!()
    };
    for s in scene.shapes() {
        k.release(s);
    }
    let factor = r.range(0.4, 1.2);
    d.write_changes(&[
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(3),
            feature_name: None,
            feature: FeatureAddition::StepBody {
                import: id(1),
                occurrence: source.leaves().next().expect("STEP part").occurrence,
            },
        },
        model::add(
            7,
            FeatureAddition::MoveBody {
                motion: Motion::Scale {
                    center: ScaleCenter::Body,
                    factors: [factor; 3].map(number),
                },
            },
        ),
    ])?;
    Ok(24000. * factor.powi(3))
}

fn pattern(d: &mut Document, r: &mut Random) -> Result<f64> {
    let width = r.range(72., 95.);
    model::base(d, rectangle(id(1), [0., 0.], [width, 40.])?, 10.)?;
    let radius = r.range(1., 2.5);
    model::drill(d, [10., 20.], radius)?;
    let along = r.range(12., 18.);
    let mut path = circle(id(1), [10. + along, 20.], along)?;
    path.curves[0].construction = true;
    path.curves[0].geometry = SketchGeometry::Ellipse {
        center: Point2::new(10. + along, 20.)?,
        semi_a: along,
        semi_b: r.range(9., 11.),
        angle: PI,
        trim: None,
    };
    let n = 4 + r.index(6);
    let curve = CurvePattern {
        path: DatumReference::Curve {
            sketch: id(7),
            curve: StableEntityId::from_bytes(id(700).to_bytes())?,
        },
        count: Some(number(n as f64)),
        spacing_mm: None,
        reversed: r.index(2) == 0,
        offset_mm: number(0.),
        tangent: r.index(2) == 0,
        skipped: vec![(1 + r.index(n - 1)) as u16],
    };
    d.write_changes(&[
        model::sketch(7, path)?,
        model::pattern(
            PatternTransform::AlongCurve(Box::new(curve)),
            PatternSource::Features {
                features: vec![id(6)],
            },
        ),
    ])?;
    Ok(400. * width - (n - 1) as f64 * 10. * PI * radius.powi(2))
}

fn outline(d: &mut Document, r: &mut Random) -> Result<f64> {
    use ferritecad_jobs::outline::{Outline, Placement};
    let w = r.range(20., 65.);
    let h = r.range(20., 45.);
    let gap = r.range(0.0001, 0.004);
    let (ext, src) = if r.index(2) == 0 {
        (
            "svg",
            format!(
                r#"<svg width="100mm" height="100mm" viewBox="0 0 100 100"><path d="M0 -{gap}H{w}V{h}H0V{gap}"/></svg>"#
            ),
        )
    } else {
        (
            "dxf",
            format!(
                "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n90\n5\n70\n0\n10\n0\n20\n-{gap}\n10\n{w}\n20\n-{gap}\n10\n{w}\n20\n{h}\n10\n0\n20\n{h}\n10\n0\n20\n{gap}\n0\nENDSEC\n0\nEOF\n"
            ),
        )
    };
    let pose = Placement {
        at: Point2::new(r.range(-20., 20.), r.range(-20., 20.))?,
        radians: r.range(-PI, PI),
        scale: r.range(0.6, 2.),
        ..Default::default()
    };
    let path = d.path().with_extension(ext);
    std::fs::write(&path, src)?;
    let read = |ctx: &OperationContext| {
        let raw = Outline::read(&path, None, ctx.cancel())?;
        raw.place_with_join(pose, 0.02, ctx.cancel())
    };
    interrupt(r, read)?;
    let (curves, report) = read(&Default::default())?;
    assert_eq!(report.joined_ends, 2);
    assert!(report.open_ends.is_empty());
    let z = r.range(2., 9.);
    model::base(
        d,
        Sketch {
            plane: id(1),
            curves,
            constraints: vec![],
        },
        z,
    )?;
    // Joining moves the left end to y=0. The right end remains at -gap.
    Ok(w * (h + gap / 2.) * pose.scale.powi(2) * z)
}

pub(super) fn make(
    kind: &str,
    d: &mut Document,
    k: &mut OcctKernel,
    r: &mut Random,
) -> Result<f64> {
    match kind {
        "plate" => plate(d, r, false),
        "housing" => plate(d, r, true),
        "pipe" => pipe(d, r),
        "shaft" => shaft(d, k, r),
        "step" => step(d, k, r),
        "scale" => scale(d, r),
        "curve" => pattern(d, r),
        "outline" => outline(d, r),
        "snap" => {
            use ferritecad_fixtures::snap;
            snap::stock(d, r.range(2., 4.), r.range(19., 24.))?;
            let style = if r.index(2) == 0 {
                SnapStyle::Window
            } else {
                SnapStyle::Ledge
            };
            let dims = SnapDimensions {
                thickness: number(r.range(1., 2.)),
                width: number(r.range(3., 6.)),
                length: number(r.range(8., 12.)),
                reach: number(r.range(0.7, 1.3)),
                clearance: number(r.range(0.1, 0.3)),
                ..snap::dimensions()
            };
            let [_, _, _, l, t, w, p, a, b, ..] = dims.values();
            d.write_changes(&snap::pair(snap::faces(d, k)?, style, dims))?;
            Ok(2400. + w * (l * t + (t + p / 2.) * p * (1. / a.tan() + 1. / b.tan())))
        }
        "joint" => {
            use ferritecad_fixtures::joint;
            let span = r.range(35., 48.);
            let t = r.range(2., 4.);
            joint::stock(d, t, span)?;
            let dims = JointDimensions {
                count: number(2. + r.index(4) as f64),
                radius: number(r.range(0., 0.8)),
                clearance: number(r.range(0.1, 0.3)),
                ..joint::dimensions()
            };
            d.write_changes(&joint::pair(joint::faces(d, k)?, dims))?;
            Ok(span * t * (20. + t / 2.))
        }
        "grid" => {
            let size = r.range(2., 4.);
            let wall = r.range(0.8, 1.2);
            let nx = 3 + r.index(3);
            let ny = 3 + r.index(3);
            let pitch = size + wall;
            let t = r.range(3., 6.);
            let depth = r.range(1., 2.);
            let through = r.index(2) == 1;
            let max = [nx, ny].map(|n| pitch * (n as f64 - 0.5));
            model::base(d, rectangle(id(1), [-pitch / 2.; 2], max)?, t)?;
            let b = rebuild_cold(d, k, &Default::default())?;
            let face = sweep_face(&b, k, id(3), NamingInput::Cap { end: true })?;
            b.release_all(k);
            d.write_changes(&[model::add(
                6,
                FeatureAddition::Grid {
                    faces: vec![face],
                    cell: CellShape::Square,
                    through,
                    dimensions: Box::new(GridDimensions {
                        size: number(size),
                        wall: number(wall),
                        margin: number(wall / 3.),
                        depth: number(depth),
                    }),
                },
            )])?;
            Ok((nx * ny) as f64
                * (t * pitch * pitch - size * size * if through { t } else { depth }))
        }
        _ => unreachable!(),
    }
}
