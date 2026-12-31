// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_fixtures::result_sets::extrusion;
use ferritecad_jobs::drawing::{LineKind, Options, Sheet, View};
use ferritecad_kernel::{DrawingPart, GeometryKernel, OperationContext};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Result, StableEntityId, Transform};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn plate(doc: &mut Document, w: f64, h: f64, fillet: f64, radius: f64) -> Result<ObjectId> {
    let plane = ObjectId::new();
    let sketch = ObjectId::new();
    let body = ObjectId::new();
    let mut curves = vec![];
    let mut add = |geometry| {
        curves.push(SketchCurve {
            id: StableEntityId::new(),
            projection: None,
            construction: false,
            geometry,
        })
    };
    let points = [[fillet, 0.], [w, 0.], [w, h], [0., h], [0., fillet]];
    for pair in points.windows(2) {
        add(SketchGeometry::Line {
            start: Point2::new(pair[0][0], pair[0][1])?,
            end: Point2::new(pair[1][0], pair[1][1])?,
        });
    }
    add(SketchGeometry::Arc {
        center: Point2::new(fillet, fillet)?,
        radius: fillet,
        start_angle: PI,
        end_angle: PI + FRAC_PI_2,
    });
    for i in 1..=4 {
        for j in 1..=4 {
            add(SketchGeometry::Circle {
                center: Point2::new(w * f64::from(i) / 5., h * f64::from(j) / 5.)?,
                radius,
            });
        }
    }
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: plane,
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        EditChange::AddSketch {
            object: sketch,
            name: None,
            sketch: Sketch {
                plane,
                curves,
                constraints: vec![],
            },
        },
        EditChange::AddBody {
            object: body,
            name: None,
            feature_object: ObjectId::new(),
            feature_name: None,
            feature: extrusion(sketch, SolidOperation::NewBody, 6.)?,
        },
    ])?;
    Ok(body)
}

fn top() -> Options {
    Options {
        views: [View::Top].into(),
        ..Options::default()
    }
}

#[test]
fn paper_gutters_determine_the_mesh_and_the_final_ratio() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("fit.fcad"))?;
    plate(&mut doc, 260., 110., 6., 7.)?;
    let mut setup = Sheet::defaults(&doc);
    setup.auto_paper = false;
    let ctx = OperationContext::default();
    let sheet = Sheet::compose(&doc, &top(), None, setup, OcctKernel::new, &ctx)?;
    assert_eq!(sheet.plan.views[0].scale, 0.5);
    let fixed = |scale| Sheet::read(&doc, &Options { scale, ..top() }, OcctKernel::new, &ctx);
    let manual = fixed(0.5)?;
    assert_eq!(sheet.page().svg(&ctx)?, manual.page().svg(&ctx)?);
    let count = |s: &Sheet| {
        s.drawing.views[0]
            .strokes
            .iter()
            .map(|v| v.points.len())
            .sum::<usize>()
    };
    assert!(count(&sheet) > count(&fixed(0.2)?));
    Ok(())
}

#[test]
fn only_annotations_reuse_the_placed_geometry() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("notes.fcad"))?;
    let p = ferritecad_fixtures::result_sets::plate(&mut doc)?;
    let ctx = OperationContext::default();
    let mut sheet = Sheet::read(&doc, &top(), OcctKernel::new, &ctx)?;
    sheet.auto()?;
    let mut plan = sheet.plan.clone();
    plan.notes.push(DrawingNote {
        text: "Deburr".into(),
        tip: [130., 92.],
        at: [40., 30.],
    });
    plan.dimensions[0].style.text = "REF".into();
    doc.write_changes(&[EditChange::SetDrawing(Box::new(plan.clone()))])?;
    let updated = sheet.reannotate(&doc, &plan)?.expect("annotation edit");
    assert!(Arc::ptr_eq(&sheet.drawing, &updated.drawing));
    assert!(Arc::ptr_eq(&sheet.picks, &updated.picks));
    let fresh = Sheet::read(&doc, &top(), OcctKernel::new, &ctx)?;
    assert_eq!(updated.page().svg(&ctx)?, fresh.page().svg(&ctx)?);
    let mut changed = plan.clone();
    changed.views[0].scale = 0.5;
    assert!(updated.reannotate(&doc, &changed)?.is_none());
    let hole = ferritecad_fixtures::feature_changes::circular_tool(
        &doc,
        p.body,
        [20., 20.],
        3.,
        EndCondition::ThroughAll,
    )?;
    doc.write_changes(&hole.changes)?;
    assert!(updated.reannotate(&doc, &plan)?.is_none());
    Ok(())
}

#[test]
#[ignore = "extended comparison with the full-size projection"]
fn two_hundred_rounded_plates() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let ctx = OperationContext::default();
    let mut seed = 176u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(seed) / f64::from(u32::MAX)
    };
    for case in 0..200 {
        let (w, h) = (80. + 620. * random(), 70. + 200. * random());
        let (r, f) = (1. + 4. * random(), 2. + 5. * random());
        let mut doc = Document::create(dir.path().join(format!("{case}.fcad")))?;
        let body = plate(&mut doc, w, h, f, r)?;
        let mut kernel = OcctKernel::new()?;
        let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &ctx)?;
        let parts = [DrawingPart {
            shape: built.shape(body).expect("plate"),
            placement: Transform::IDENTITY,
        }];
        let mut setup = Sheet::defaults(&doc);
        setup.auto_paper = false;
        let sheet = Sheet::compose_live(&doc, &top(), None, setup, &built, &mut kernel, &ctx)?;
        let scale = sheet.plan.views[0].scale;
        let old = kernel.drawing(&parts, &[View::Top], 1., &ctx)?;
        let extent = |i: usize| {
            let values = || old.views[0].iter().flat_map(|l| [l.start[i], l.end[i]]);
            values().fold(f64::NEG_INFINITY, f64::max) - values().fold(f64::INFINITY, f64::min)
        };
        let expected = [2., 1., 0.5, 0.2, 0.1]
            .into_iter()
            .find(|s| extent(0) * s + 56. <= 297. && extent(1) * s + 68. <= 210.)
            .expect("fits");
        assert_eq!(scale, expected, "case {case}");
        let projected = kernel.sheet_drawing(&parts, &[View::Top], scale, &ctx)?;
        let mut lengths = [[0.; 2]; 21];
        for line in &projected.views[0] {
            if line.kind == LineKind::Center {
                continue;
            }
            let [x, y] = line.start;
            let [u, v] = line.end;
            let chord = (u - x).hypot(v - y);
            if chord < 1e-8 {
                continue;
            }
            let side = match line.kind {
                LineKind::Visible => 0,
                LineKind::Hidden => 1,
                _ => unreachable!("no tangent generators in the end view"),
            };
            let (index, length) = if y.abs() + v.abs() < 1e-7 {
                (0, chord)
            } else if (x - w).abs() + (u - w).abs() < 1e-7 {
                (1, chord)
            } else if (y - h).abs() + (v - h).abs() < 1e-7 {
                (2, chord)
            } else if x.abs() + u.abs() < 1e-7 {
                (3, chord)
            } else {
                let i = (x * 5. / w).round();
                let j = (y * 5. / h).round();
                let (index, a, b, radius) = if i == 0. && j == 0. {
                    (4, f, f, f)
                } else {
                    (
                        5 + (i as usize - 1) * 4 + (j as usize - 1),
                        i * w / 5.,
                        j * h / 5.,
                        r,
                    )
                };
                for (p, q) in [(x, y), (u, v), (x.midpoint(u), y.midpoint(v))] {
                    assert!(((p - a).hypot(q - b) - radius).abs() * scale <= 0.0180001);
                }
                // Integrate on the source circle, not along its shorter chords.
                (index, 2. * radius * (chord / (2. * radius)).asin())
            };
            lengths[index][side] += length;
        }
        for (i, [visible, hidden]) in lengths.into_iter().enumerate() {
            let expected = [w - f, h, w, h - f, FRAC_PI_2 * f]
                .get(i)
                .copied()
                .unwrap_or(TAU * r);
            // Each edge has one exposed and one occluded copy on the two faces.
            assert!(
                (visible - expected).abs() < 1e-6 && (hidden - expected).abs() < 1e-6,
                "case {case}, edge {i}: {visible}, {hidden}, expected {expected}"
            );
        }
        built.release_all(&mut kernel);
    }
    Ok(())
}

#[test]
fn a_crossing_plate_splits_the_near_edge_and_keeps_the_far_edge_hidden() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("overlap.fcad"))?;
    let body = plate(&mut doc, 120., 80., 4., 3.)?;
    let mut kernel = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &ctx)?;
    let shape = built.shape(body).expect("plate");
    let parts = [
        DrawingPart {
            shape,
            placement: Transform::IDENTITY,
        },
        DrawingPart {
            shape,
            placement: Transform::from_translation(ferritecad_types::Vec3::new(60., -8., 10.)?)?,
        },
    ];
    let mut lengths = [0.; 2];
    let lines = kernel.sheet_drawing(&parts, &[View::Top], 1., &ctx)?;
    for line in &lines.views[0] {
        if line.start[1].abs() + line.end[1].abs() < 1e-7 {
            let i = usize::from(line.kind == LineKind::Hidden);
            lengths[i] += (line.start[0] - line.end[0]).abs();
        }
    }
    assert!((lengths[0] - 56.).abs() < 1e-6, "{lengths:?}");
    assert!((lengths[1] - 176.).abs() < 1e-6, "{lengths:?}");

    // A progress callback during meshing can cancel without consuming
    // any shape borrowed from the displayed revision.
    let token = ctx.cancel().clone();
    let interrupt = ctx
        .clone()
        .with_progress(ferritecad_kernel::ProgressSink::new(move |p| {
            if p > 0. && p < 0.225 {
                token.cancel();
            }
        }));
    assert!(matches!(
        kernel.sheet_drawing(&parts, &[View::Top], 1., &interrupt),
        Err(ferritecad_types::CadError::Cancelled)
    ));
    assert!(kernel.is_valid(shape)?);
    built.release_all(&mut kernel);
    Ok(())
}
