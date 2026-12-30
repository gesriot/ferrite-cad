// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_fixtures::{
    feature_changes::{circular_tool, plate_edge},
    result_sets::{extrusion, plate},
};
use ferritecad_jobs::{
    Existing, ImportStepRequest,
    drawing::{self, Drawing, LineKind, Options, View},
    import_step_document,
};
use ferritecad_kernel::{GeometryKernel, OperationContext};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{CadError, ObjectId, Result, Transform};
use std::{f64::consts::PI, path::Path};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn length(sheet: &Drawing, view: View, style: LineKind) -> f64 {
    sheet
        .views
        .iter()
        .find(|p| p.view == view)
        .expect("fixture")
        .strokes
        .iter()
        .filter(|s| s.kind == style)
        .flat_map(|s| s.points.windows(2))
        .map(|p| (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]))
        .sum()
}
fn near(actual: f64, expected: f64, epsilon: f64) {
    assert!(
        (actual - expected).abs() <= epsilon,
        "{actual} vs {expected}"
    );
}

fn draw(path: &Path, opts: &Options) -> Result<Drawing> {
    let ctx = OperationContext::default();
    let sheet = drawing::prepare(path, opts, OcctKernel::new, &ctx)?;
    let again = drawing::prepare(path, opts, OcctKernel::new, &ctx)?;
    assert_eq!(sheet.svg(&ctx)?, again.svg(&ctx)?);
    Ok(sheet)
}

#[test]
fn scaled_plate_and_through_hole() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let mut doc = Document::create(&path)?;
    let p = plate(&mut doc)?;
    doc.close()?;
    let opts = Options {
        scale: drawing::scale("1:2")?,
        bodies: [p.body].into(),
        ..Default::default()
    };
    let sheet = draw(&path, &opts)?;
    assert_eq!(sheet.views.len(), 4);
    let top = sheet
        .views
        .iter()
        .find(|v| v.view == View::Top)
        .expect("fixture");
    for (i, want) in [30., 20.].into_iter().enumerate() {
        let values = || {
            top.strokes
                .iter()
                .flat_map(|s| s.points.iter().map(|p| p[i]))
        };
        near(
            values().fold(f64::NEG_INFINITY, f64::max) - values().fold(f64::INFINITY, f64::min),
            want,
            1e-7,
        );
    }
    let mut doc = Document::open(&path)?;
    let cut = circular_tool(&doc, p.body, [30., 20.], 5., EndCondition::ThroughAll)?;
    doc.write_changes(&cut.changes)?;
    doc.close()?;
    let sheet = draw(&path, &opts)?;
    near(
        length(&sheet, View::Top, LineKind::Visible),
        100. + 5. * PI,
        0.005,
    );
    near(length(&sheet, View::Front, LineKind::Visible), 70., 1e-7);
    near(length(&sheet, View::Front, LineKind::Hidden), 10., 1e-7);
    near(length(&sheet, View::Right, LineKind::Hidden), 10., 1e-7);
    near(length(&sheet, View::Top, LineKind::Center), 20., 1e-7);
    let plain = draw(
        &path,
        &Options {
            hidden: false,
            ..opts
        },
    )?;
    assert_eq!(length(&plain, View::Front, LineKind::Hidden), 0.);
    near(length(&plain, View::Front, LineKind::Visible), 70., 1e-7);
    Ok(())
}

#[test]
fn cylinder_silhouette_and_center() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("shaft.fcad");
    let mut doc = Document::create(&path)?;
    let plane = ObjectId::new();
    let profile = ObjectId::new();
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: plane,
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        EditChange::AddSketch {
            object: profile,
            name: None,
            sketch: ferritecad_fixtures::datum_planes::circle(plane, [0., 0.], 5.)?,
        },
        EditChange::AddBody {
            object: ObjectId::new(),
            name: None,
            feature_object: ObjectId::new(),
            feature_name: None,
            feature: extrusion(profile, SolidOperation::NewBody, 50.)?,
        },
    ])?;
    doc.close()?;
    let sheet = draw(&path, &Options::default())?;
    near(
        length(&sheet, View::Top, LineKind::Visible),
        10. * PI,
        0.005,
    );
    near(length(&sheet, View::Front, LineKind::Visible), 120., 0.01);
    near(length(&sheet, View::Front, LineKind::Center), 55., 1e-7);
    Ok(())
}

#[test]
fn shell_cavity_and_separate_tangent_layer() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    for shell in [true, false] {
        let path = dir.path().join(format!("{shell}.fcad"));
        let mut doc = Document::create(&path)?;
        let p = plate(&mut doc)?;
        let feature = if shell {
            FeatureAddition::Shell {
                direction: ShellDirection::Outward,
                faces: vec![],
                thickness_mm: Expression::constant(2.)?,
            }
        } else {
            FeatureAddition::Fillet {
                edges: vec![plate_edge(&doc, p.body, 0)?],
                radius_mm: Expression::constant(2.)?,
                variable: None,
            }
        };
        doc.write_changes(&[EditChange::AddFeature {
            object: ObjectId::new(),
            body: p.body,
            name: None,
            feature,
        }])?;
        doc.close()?;
        let sheet = draw(&path, &Options::default())?;
        if shell {
            near(length(&sheet, View::Top, LineKind::Hidden), 200., 1e-7);
            near(length(&sheet, View::Front, LineKind::Hidden), 140., 1e-7);
        } else {
            near(
                length(&sheet, View::Top, LineKind::Visible),
                200. - 4. + PI,
                0.005,
            );
            assert!(length(&sheet, View::Isometric, LineKind::Smooth) > 0.);
            let sharp = draw(
                &path,
                &Options {
                    smooth: false,
                    ..Default::default()
                },
            )?;
            assert_eq!(length(&sharp, View::Isometric, LineKind::Smooth), 0.);
        }
    }
    Ok(())
}

#[test]
fn supplier_part_and_nested_step_placements() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    for file in ["01-single-part.step", "03-nested-assembly.step"] {
        let path = dir.path().join(file).with_extension("fcad");
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/step/canonical")
            .join(file);
        import_step_document(
            &ImportStepRequest {
                source: &source,
                destination: &path,
                name: None,
                existing: Existing::Replace,
            },
            OcctKernel::new,
            OcctKernel::import_step,
            &OperationContext::default(),
        )?;
        let sheet = draw(
            &path,
            &Options {
                scale: 0.1,
                ..Default::default()
            },
        )?;
        assert!(length(&sheet, View::Front, LineKind::Visible) > 0.);
    }
    Ok(())
}

#[test]
fn cancellation_during_projection_does_not_consume_the_body() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut kernel = OcctKernel::new()?;
    let doc = Document::open_read_only(ferritecad_fixtures::plate_source())?;
    let ctx = OperationContext::default();
    let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &ctx)?;
    let shape = built
        .shape(ferritecad_fixtures::feature_changes::body(&doc)?)
        .expect("fixture");
    let part = ferritecad_kernel::DrawingPart {
        shape,
        placement: Transform::IDENTITY,
    };
    let token = ctx.cancel().clone();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(10));
            token.cancel();
        });
        assert!(matches!(
            kernel.drawing(&[part; 2048], &[View::Front], 1., &ctx),
            Err(CadError::Cancelled)
        ));
    });
    let lines = kernel.drawing(&[part], &[View::Front], 1., &OperationContext::default())?;
    assert!(!lines.views[0].is_empty());
    built.release_all(&mut kernel);
    Ok(())
}

#[test]
fn assembly_can_be_interrupted_and_reports_the_incomplete_definition() -> Result<()> {
    use ferritecad_kernel::ProgressSink;
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("assembly.fcad");
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step/interoperability/c3d-ap203-complex-assembly.stp");
    import_step_document(
        &ImportStepRequest {
            source: &source,
            destination: &path,
            name: None,
            existing: Existing::Replace,
        },
        OcctKernel::new,
        OcctKernel::import_step,
        &OperationContext::default(),
    )?;
    let opts = Options {
        views: [View::Front].into(),
        scale: 0.1,
        paper: drawing::Paper::A2,
        ..Default::default()
    };
    let destination = dir.path().join("assembly.svg");
    let (tx, rx) = mpsc::channel();
    let ctx = OperationContext::default().with_progress(ProgressSink::new(move |f| {
        if f == 0.3 {
            let _ = tx.send(());
        }
    }));
    let token = ctx.cancel().clone();
    std::thread::scope(|scope| {
        let interrupt = scope.spawn(move || {
            rx.recv().expect("entered drawing");
            std::thread::sleep(Duration::from_millis(250));
            token.cancel();
            Instant::now()
        });
        let result = drawing::export(
            &path,
            &destination,
            Existing::Replace,
            &opts,
            OcctKernel::new,
            &ctx,
        );
        drop(ctx);
        let at = interrupt.join().expect("cancellation thread");
        eprintln!("Cancellation to return: {:?}", at.elapsed());
        assert!(matches!(result, Err(CadError::Cancelled)));
    });
    assert!(!destination.exists());
    let report = drawing::export(
        &path,
        &destination,
        Existing::Replace,
        &opts,
        OcctKernel::new,
        &OperationContext::default(),
    )?;
    assert_eq!(report.omissions.len(), 1);
    assert_eq!(report.omissions[0].1, "step.product_definition#2583");
    assert!(std::fs::read_to_string(destination)?.contains("Incomplete drawing"));
    Ok(())
}
