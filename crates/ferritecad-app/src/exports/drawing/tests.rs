// SPDX-License-Identifier: MIT
use super::*;

fn form(path: &Path) -> Form {
    Form::new(
        Source {
            alias: path.into(),
            document: path.into(),
            lease: None,
        },
        vec![],
    )
}
fn frame(ctx: &egui::Context, form: &mut Form, events: Vec<egui::Event>) -> egui::FullOutput {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(988., 768.),
            )),
            events,
            ..Default::default()
        },
        |ui| form.show(ui.ctx()),
    );
    output.textures_delta.clear();
    output
}
fn button(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
    output
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => {
                let rect = t.visual_bounding_rect();
                assert!(s.clip_rect.expand(1.).contains_rect(rect), "{label}");
                assert!(
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(988., 768.))
                        .contains_rect(rect)
                );
                Some(rect.center())
            }
            _ => None,
        })
        .expect(label)
}
fn click(ctx: &egui::Context, form: &mut Form, label: &str) {
    let pos = button(&frame(ctx, form, vec![]), label);
    frame(ctx, form, vec![egui::Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        frame(
            ctx,
            form,
            vec![egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            }],
        );
    }
}
#[test]
fn sheet_controls_fit_and_invalid_choices_start_no_work() {
    let ctx = egui::Context::default();
    let mut form = form(Path::new("unused"));
    for _ in 0..3 {
        frame(&ctx, &mut form, vec![]);
    }
    let output = frame(&ctx, &mut form, vec![]);
    for label in [
        "Bodies and STEP imports",
        "Front",
        "Top",
        "Right",
        "Isometric",
        "A4",
        "A3",
        "A2",
        "Scale",
        "Hidden edges",
        "Tangent edges",
        "Preview",
        "Save SVG…",
        "Cancel",
    ] {
        button(&output, label);
    }
    click(&ctx, &mut form, "A2");
    assert_eq!(form.options.paper, Paper::A2);
    click(&ctx, &mut form, "Hidden edges");
    assert!(!form.options.hidden);
    click(&ctx, &mut form, "Save SVG…");
    assert!(!form.save);
    form.scale = "1:0".into();
    click(&ctx, &mut form, "Preview");
    assert!(form.work.is_none() && form.message.contains("scale"));
    form.scale = "1:2".into();
    form.options.views.clear();
    form.start();
    assert!(form.work.is_none() && form.message.contains("view"));
}

fn ready(form: &mut Form, ctx: &egui::Context) {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while form.work.is_some() {
        form.poll(ctx);
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn only_the_current_preview_can_be_saved_and_it_matches_the_cli() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    std::fs::copy(ferritecad_fixtures::plate_source(), &path)?;
    let before = std::fs::read(&path)?;
    let mut form = form(&path);
    form.allow_sheet = true;
    form.scale = "1:2".into();
    form.options.paper = Paper::A3;
    form.options.views = [View::Top, View::Front].into();
    form.start();
    form.invalidate();
    ready(&mut form, &ctx);
    assert!(form.ready.is_none());
    form.start();
    ready(&mut form, &ctx);
    let intent = Intent {
        source: form.source.clone(),
        sheet: Output::Quick(form.ready.as_ref().expect("ready preview").0.clone()),
    };
    for _ in 0..3 {
        frame(&ctx, &mut form, vec![]);
    }
    click(&ctx, &mut form, "Create sheet");
    assert!(form.create);
    form.create = false;
    click(&ctx, &mut form, "Save SVG…");
    assert!(form.save);
    click(&ctx, &mut form, "A2");
    assert!(!form.save && form.ready.is_none());
    let saved = dir.path().join("window.svg");
    let cli = dir.path().join("cli.svg");
    let context = OperationContext::default();
    assert!(intent.publish(&path, true, &context).is_err());
    let report = intent.publish(&saved, false, &context)?;
    assert!(matches!(
        report,
        ExportStatus::WroteDrawing {
            views: 2,
            missing: 0,
            ..
        }
    ));
    assert!(intent.publish(&saved, false, &context).is_err());
    let output = std::process::Command::new(crate::creates::tests::ferritecad())
        .arg("export-drawing")
        .arg(&path)
        .args([
            "--view",
            "top,front",
            "--scale",
            "1:2",
            "--sheet",
            "A3",
            "-o",
        ])
        .arg(&cli)
        .output()?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(std::fs::read(&saved)?, std::fs::read(&cli)?);
    let doc = ferritecad_document::Document::open_read_only(&path)?;
    let sheet = drawing::Sheet::read(&doc, &Options::default(), OcctKernel::new, &context)?;
    let page = Arc::new(sheet.page());
    for ext in ["pdf", "svg"] {
        let saved = dir.path().join(format!("sheet.{ext}"));
        let intent = Intent {
            source: form.source.clone(),
            sheet: Output::Saved(page.clone(), sheet.plan.views.len(), ext),
        };
        assert_eq!(intent.extension(), ext);
        assert!(intent.publish(&path, true, &context).is_err());
        assert!(
            intent
                .publish(&saved.with_extension("txt"), false, &context)
                .is_err()
        );
        intent.publish(&saved, false, &context)?;
        assert!(std::fs::metadata(saved)?.len() > 100);
    }
    assert_eq!(std::fs::read(&path)?, before);
    Ok(())
}

#[test]
fn spring_preview_keeps_all_four_views_and_the_wire_diameter() -> Result<()> {
    use ferritecad_document::{
        DatumPlane, Document, EditChange, Expression, FeatureAddition, RevolveAxis, SolidOperation,
    };
    use ferritecad_types::Transform;
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("spring.fcad");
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
            sketch: ferritecad_fixtures::datum_planes::circle(plane, [20., 15.], 2.)?,
        },
        EditChange::AddBody {
            object: ObjectId::new(),
            name: None,
            feature_object: ObjectId::new(),
            feature_name: None,
            feature: FeatureAddition::Helix {
                profile,
                axis: RevolveAxis::SketchY,
                pitch: Expression::constant(8.)?,
                turns: Expression::constant(6.)?,
                left_handed: false,
                reversed: false,
                operation: SolidOperation::NewBody,
            },
        },
    ])?;
    doc.close()?;
    let mut f = form(&path);
    let start = std::time::Instant::now();
    f.start();
    ready(&mut f, &egui::Context::default());
    println!(
        "Six turns, four views including preview image: {:?}",
        start.elapsed()
    );
    let sheet = &f.ready.as_ref().expect("spring preview").0;
    assert_eq!(sheet.views.len(), 4);
    let front = sheet
        .views
        .iter()
        .find(|p| p.view == View::Front)
        .expect("front");
    let points = || front.strokes.iter().flat_map(|s| s.points.iter());
    let center = [0, 1].map(|i| {
        let coords = || points().map(|p| p[i]);
        (coords().fold(f64::INFINITY, f64::min) + coords().fold(f64::NEG_INFINITY, f64::max)) / 2.
    });
    let radii = || points().map(|p| (p[0] - center[0]).hypot(p[1] - center[1]));
    assert!((radii().fold(f64::INFINITY, f64::min) - 18.).abs() < 0.05);
    assert!((radii().fold(f64::NEG_INFINITY, f64::max) - 22.).abs() < 0.05);
    for view in &sheet.views {
        assert!(
            view.strokes
                .iter()
                .any(|s| s.kind == drawing::LineKind::Visible)
        );
        if view.view != View::Front {
            assert!(
                view.strokes
                    .iter()
                    .any(|s| s.kind == drawing::LineKind::Hidden)
            );
        }
    }
    Ok(())
}

#[test]
fn numeric_fields_keep_focus_in_drawing_scale() {
    let mut sheet = form(Path::new("plate.fcad"));
    crate::interface_frame::tests::number_entry::single("drawing scale", |ui| sheet.show(ui.ctx()));
}
