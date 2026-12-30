// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_fixtures::{
    feature_changes::circular_tool,
    result_sets::{extrusion, plate, rectangle},
};
use ferritecad_jobs::drawing::{Options, Paper, Sheet, View};
use ferritecad_kernel::OperationContext;
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Result, StableEntityId, Transform, Unit};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn drill_plate(
    doc: &mut Document,
    size: [f64; 3],
    radius: f64,
    holes: impl IntoIterator<Item = [f64; 2]>,
) -> Result<()> {
    let (plane, sketch) = (ObjectId::new(), ObjectId::new());
    let mut profile = rectangle(plane, [0., 0.], [size[0], size[1]])?;
    for [x, y] in holes {
        profile.curves.push(SketchCurve {
            projection: None,
            construction: false,
            id: StableEntityId::new(),
            geometry: SketchGeometry::Circle {
                center: Point2::new(x, y)?,
                radius,
            },
        });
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
            sketch: profile,
        },
        EditChange::AddBody {
            object: ObjectId::new(),
            name: Some("Drill plate".into()),
            feature_object: ObjectId::new(),
            feature_name: None,
            feature: extrusion(sketch, SolidOperation::NewBody, size[2])?,
        },
    ])?;
    Ok(())
}

fn blind(doc: &mut Document) -> Result<()> {
    let p = plate(doc)?;
    let cut = circular_tool(
        doc,
        p.body,
        [14., 17.],
        3.,
        EndCondition::Blind {
            distance: Expression::constant(4.)?,
        },
    )?;
    doc.write_changes(&cut.changes)?;
    Ok(())
}

fn cut(doc: &Document, offset: f64) -> Result<Sheet> {
    let context = OperationContext::default();
    let options = Options {
        paper: Paper::A3,
        ..Default::default()
    };
    let mut plan = Sheet::read(doc, &options, OcctKernel::new, &context)?.plan;
    plan.section = Some(SectionView {
        source: View::Top,
        vertical: true,
        offset,
        center: [0.; 2],
    });
    let mut sheet = Sheet::compose(
        doc,
        &options,
        Some(plan),
        Sheet::defaults(doc),
        OcctKernel::new,
        &context,
    )?;
    sheet.auto()?;
    Ok(sheet)
}

#[test]
fn sketch_bore_measures_from_left_and_bottom_in_third_angle() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create_with(dir.path().join("inch.fcad"), Unit::Inch, Unit::Degree)?;
    drill_plate(&mut doc, [76.2, 50.8, 12.7], 3.175, [[19.05, 31.75]])?;
    let sheet = cut(&doc, 19.05)?;
    let pos = |view| {
        sheet
            .plan
            .views
            .iter()
            .find(|v| v.view == view)
            .expect("projection")
            .center
    };
    assert!(pos(View::Top)[1] < pos(View::Front)[1]);
    assert!(pos(View::Right)[0] > pos(View::Front)[0]);
    assert!((sheet.section_area() - (50.8 - 6.35) * 12.7).abs() < 1e-7);
    let page = sheet.page();
    let mut text: Vec<_> = page
        .dimensions
        .iter()
        .map(|d| d.label.text.as_str())
        .collect();
    text.sort();
    assert_eq!(text, ["0,5", "0,75", "1,25", "2", "3", "Ø0,25 THRU"]);
    assert!(page.labels().any(|l| l.text == "A–A"));
    assert!(page.labels().any(|l| l.text == "A"));
    Ok(())
}

#[test]
fn first_angle_blind_depth_and_tolerance_are_independent() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("blind.fcad"))?;
    blind(&mut doc)?;
    let mut sheet = cut(&doc, 14.)?;
    let pos = |view| {
        sheet
            .plan
            .views
            .iter()
            .find(|v| v.view == view)
            .expect("projection")
            .center
    };
    assert!(pos(View::Top)[1] > pos(View::Front)[1]);
    assert!(pos(View::Right)[0] < pos(View::Front)[0]);
    assert!((sheet.section_area() - (40. * 10. - 6. * 4.)).abs() < 1e-7);
    let page = sheet.page();
    assert!(page.labels().any(|l| l.text == "E"));
    let mut text: Vec<_> = page
        .dimensions
        .iter()
        .map(|d| d.label.text.as_str())
        .collect();
    text.sort();
    assert_eq!(text, ["10", "14", "17", "40", "60", "Ø6 × 4"]);
    let index = sheet
        .plan
        .dimensions
        .iter()
        .position(|d| d.kind == DimensionKind::Width)
        .expect("width");
    for (spec, printed) in [
        ("±0.05", "±0,05"),
        ("+0.2/-0.1", "+0,2 / −0,1"),
        ("H7", "H7"),
    ] {
        sheet.plan.dimensions[index].style = DimensionStyle {
            tolerance: Tolerance::parse(spec)?,
            text: "REF".into(),
        };
        let a = sheet
            .measure(&sheet.plan.dimensions[index])
            .expect("reading");
        assert_eq!(a.value, Some(60.));
        assert_eq!(a.label.text, format!("60 {printed} REF"));
    }
    assert!(Tolerance::parse("-0.2/+0.3").is_err());
    doc.write_changes(&[EditChange::SetDrawing(Box::new(sheet.plan.clone()))])?;
    assert_eq!(doc.drawing_sheet()?.as_ref(), Some(&sheet.plan));
    Ok(())
}

#[test]
fn a3_section_and_fifty_readings_fit_the_print_budget() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("print.fcad"))?;
    // Two coordinates per bore, one grouped callout and three overall spans.
    let holes = (0..23).map(|i| [4. + 4. * f64::from(i), 2.2 + 0.8 * f64::from((i * 7) % 23)]);
    drill_plate(&mut doc, [96., 22., 3.], 1., holes)?;
    let ctx = OperationContext::default();
    let options = Options {
        paper: Paper::A3,
        views: [View::Top, View::Front].into(),
        ..Default::default()
    };
    let start = std::time::Instant::now();
    let mut plan = Sheet::read(&doc, &options, OcctKernel::new, &ctx)?.plan;
    let baseline = start.elapsed();
    // Reserve room on either side of Top for the two sets of ordinates.
    plan.layout.as_mut().expect("layout").positioned = true;
    for view in &mut plan.views {
        view.center = [163., if view.view == View::Top { 152. } else { 17. }];
    }
    plan.section = Some(SectionView {
        source: View::Top,
        vertical: true,
        offset: 4.,
        center: [365., 146.],
    });
    let start = std::time::Instant::now();
    let mut sheet = Sheet::compose(
        &doc,
        &options,
        Some(plan),
        Sheet::defaults(&doc),
        OcctKernel::new,
        &ctx,
    )?;
    sheet.auto()?;
    let page = sheet.page();
    assert_eq!(page.size, Paper::A3.size());
    let group = sheet
        .plan
        .dimensions
        .iter()
        .find(|d| d.kind == DimensionKind::Hole)
        .expect("grouped hole callout");
    let x = |t| sheet.picks[&(View::Top, t)].center.expect("bore centre")[0];
    assert_eq!(group.targets.len(), 23);
    assert!(group.targets.windows(2).all(|pair| x(pair[0]) < x(pair[1])));
    assert_eq!(page.dimensions.len(), 50);
    assert!(page.dimensions.iter().all(|d| !d.label.missing));
    assert!(!page.pdf(&ctx)?.is_empty());
    assert!(!page.svg(&ctx)?.is_empty());
    let elapsed = start.elapsed();
    eprintln!("A3 projections {baseline:?}, with section, 50 dimensions and exports {elapsed:?}");
    assert!(elapsed.saturating_sub(baseline).as_secs_f64() < 1.);
    Ok(())
}

#[test]
fn central_cut_leaves_the_view_caption_clear() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("caption.fcad"))?;
    plate(&mut doc)?;
    let sheet = cut(&doc, 30.)?;
    let x = sheet
        .plan
        .views
        .iter()
        .find(|v| v.view == View::Top)
        .expect("top view")
        .center[0];
    let page = sheet.page();
    let caption = page
        .labels()
        .find(|l| l.text == "Top")
        .expect("top caption");
    assert!((caption.at[0] - x).abs() > caption.width() / 2.);
    Ok(())
}

#[test]
fn moving_views_carries_only_linked_coordinates_and_manual_labels() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("linked.fcad"))?;
    plate(&mut doc)?;
    let mut sheet = cut(&doc, 30.)?;
    let manual = sheet
        .plan
        .dimensions
        .iter_mut()
        .find(|d| d.view == View::Top)
        .expect("top dimension");
    manual.automatic = false;
    let [x, y] = manual.at;
    let center = |plan: &DrawingSheet, v| {
        plan.views
            .iter()
            .find(|p| p.view == v)
            .expect("view")
            .center
    };
    let [a, b] = center(&sheet.plan, View::Front);
    let [_, c] = center(&sheet.plan, View::Top);
    let [d, _] = center(&sheet.plan, View::Right);
    let moved = sheet.moved_view(View::Front, [6., 4.]);
    assert_eq!(center(&moved, View::Front), [a + 6., b + 4.]);
    assert_eq!(center(&moved, View::Top), [a + 6., c]);
    assert_eq!(center(&moved, View::Right), [d, b + 4.]);
    assert_eq!(
        center(&moved, View::Isometric),
        center(&sheet.plan, View::Isometric)
    );
    assert_eq!(
        moved
            .dimensions
            .iter()
            .find(|d| !d.automatic)
            .expect("manual")
            .at,
        [x + 6., y]
    );
    assert_eq!(moved.section, sheet.plan.section);
    sheet.check_positions(&moved)?;
    for (view, expected) in [
        (View::Top, [a + 6., b]),
        (View::Right, [a, b + 4.]),
        (View::Isometric, [a, b]),
    ] {
        let moved = sheet.moved_view(view, [6., 4.]);
        assert_eq!(center(&moved, View::Front), expected);
    }
    let crossed = sheet.moved_view(View::Top, [0., b - c - 1.]);
    assert!(sheet.check_positions(&crossed).is_err());
    Ok(())
}
