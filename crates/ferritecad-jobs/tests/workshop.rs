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

fn inch(doc: &mut Document) -> Result<()> {
    let (plane, sketch) = (ObjectId::new(), ObjectId::new());
    let mut profile = rectangle(plane, [0., 0.], [76.2, 50.8])?;
    profile.curves.push(SketchCurve {
        projection: None,
        construction: false,
        id: StableEntityId::new(),
        geometry: SketchGeometry::Circle {
            center: Point2::new(19.05, 31.75)?,
            radius: 3.175,
        },
    });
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
            feature: extrusion(sketch, SolidOperation::NewBody, 12.7)?,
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
    inch(&mut doc)?;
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
    blind(&mut doc)?;
    let start = std::time::Instant::now();
    let mut sheet = cut(&doc, 14.)?;
    let d = sheet.plan.dimensions[0].clone();
    sheet.plan.dimensions.resize(50, d);
    let page = sheet.page();
    assert_eq!(page.size, Paper::A3.size());
    assert_eq!(page.dimensions.len(), 50);
    let ctx = OperationContext::default();
    assert!(!page.pdf(&ctx)?.is_empty());
    assert!(!page.svg(&ctx)?.is_empty());
    eprintln!(
        "A3 incl. both projections and exports {:?}",
        start.elapsed()
    );
    assert!(start.elapsed().as_secs_f64() < 1.);
    Ok(())
}
