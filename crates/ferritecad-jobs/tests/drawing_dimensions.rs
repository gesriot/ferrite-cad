// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_fixtures::{feature_changes::circular_tool, result_sets::plate};
use ferritecad_jobs::drawing::{Options, Sheet, View};
use ferritecad_kernel::OperationContext;
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, Unit};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn read(doc: &Document) -> Result<Sheet> {
    Sheet::read(
        doc,
        &Options {
            scale: 0.5,
            ..Options::default()
        },
        OcctKernel::new,
        &OperationContext::default(),
    )
}
#[test]
fn dimensions_follow_the_named_model_and_survive_a_round_trip() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let mut doc = Document::create(&path)?;
    let plate = plate(&mut doc)?;
    doc.close()?;
    let before = std::fs::read(&path)?;
    let doc = Document::open_read_only(&path)?;
    let mut sheet = read(&doc)?;
    assert_eq!(doc.drawing_sheet()?, None);
    doc.close()?;
    assert_eq!(std::fs::read(&path)?, before);
    sheet.auto()?;
    let mut values: Vec<_> = sheet
        .page()
        .dimensions
        .into_iter()
        .map(|d| d.label.text)
        .collect();
    values.sort();
    assert_eq!(values, ["10", "40", "60"]);
    let mut doc = Document::open(&path)?;
    doc.write_changes(&[EditChange::SetDrawing(Box::new(sheet.plan.clone()))])?;
    doc.close()?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.drawing_sheet()?, Some(sheet.plan.clone()));
    doc.write_changes(&[
        EditChange::constant(plate.base, ExpressionSlot::ExtrudeDistance, 18.)?,
        EditChange::SetMaterial {
            object: plate.body,
            material: Some(Material::new("Сталь", 7800.)?),
        },
    ])?;
    let sheet = read(&doc)?;
    let page = sheet.page();
    assert!(page.dimensions.iter().any(|d| d.label.text == "18"));
    assert!(page.labels().any(|l| l.text == "336,96 g"));
    let ctx = OperationContext::default();
    let svg = page.svg(&ctx)?;
    let pdf = String::from_utf8(page.pdf(&ctx)?).expect("ASCII PDF");
    assert!(svg.contains("Сталь"));
    assert!(pdf.contains("/Subtype /Type3") && pdf.contains("<0421>"));
    assert!(pdf.contains("/MediaBox [0 0 841.88976378 595.27559055]"));
    for line in page.lines() {
        for [x, y] in &line.points {
            let point = format!("{x:.6} {y:.6}");
            assert!(svg.contains(&point) && pdf.contains(&point));
        }
    }
    Ok(())
}

#[test]
fn diameter_is_not_a_radius_and_deleted_hole_never_jumps_to_neighbor() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("bores.fcad"))?;
    let plate = plate(&mut doc)?;
    let left = circular_tool(&doc, plate.body, [10., 15.], 2.75, EndCondition::ThroughAll)?;
    doc.write_changes(&left.changes)?;
    let right = circular_tool(&doc, plate.body, [35., 15.], 4., EndCondition::ThroughAll)?;
    doc.write_changes(&right.changes)?;
    let mut sheet = read(&doc)?;
    sheet.auto()?;
    assert!(sheet.page().labels().any(|l| l.text == "Ø5,5 THRU"));
    let mut holes: Vec<_> = sheet
        .picks
        .values()
        .filter(|p| p.view == View::Top && p.callout)
        .collect();
    holes.sort_by(|a, b| a.center.partial_cmp(&b.center).expect("finite"));
    assert_eq!(holes.len(), 2);
    let at = [42., 40.];
    let mut dim = SheetDimension {
        view: View::Top,
        kind: DimensionKind::Diameter,
        targets: vec![holes[0].target],
        at,
        automatic: false,
        style: Default::default(),
    };
    assert_eq!(sheet.measure(&dim).expect("diameter").label.text, "Ø5,5");
    dim.kind = DimensionKind::Radius;
    assert_eq!(sheet.measure(&dim).expect("radius").label.text, "R2,75");
    dim.kind = DimensionKind::Distance;
    dim.targets.push(holes[1].target);
    assert_eq!(sheet.measure(&dim).expect("axes").label.text, "25");
    let left_edge = sheet
        .picks
        .values()
        .filter(|p| {
            p.view == View::Top
                && p.straight
                && (p.path[0][1] - p.path.last().expect("edge end")[1]).abs() > 19.
        })
        .min_by(|a, b| {
            a.path[0][0]
                .total_cmp(&b.path[0][0])
                .then(b.depth.total_cmp(&a.depth))
        })
        .expect("left side");
    assert!((left_edge.depth - 10.).abs() < 1e-7);
    let mut offset = dim.clone();
    offset.targets[1] = left_edge.target;
    assert_eq!(
        sheet.measure(&offset).expect("axis to edge").label.text,
        "10"
    );
    sheet.plan.dimensions.push(dim);
    doc.write_changes(&[
        EditChange::SetDrawing(Box::new(sheet.plan)),
        EditChange::RemoveObject {
            object: right.feature,
        },
    ])?;
    let page = read(&doc)?.page();
    assert!(page.dimensions.last().expect("axes").label.missing);
    assert!(page.labels().any(|l| l.text == "Ø5,5 THRU"));
    assert!(!page.labels().any(|l| l.text == "Ø8 THRU"));
    // The vanished bore also loses its own horizontal location. The
    // remaining bore still owns the common vertical ordinate.
    assert!(page.dimensions.iter().any(|d| d.label.text == "10"));
    assert_eq!(page.labels().filter(|l| l.missing).count(), 3);
    Ok(())
}

#[test]
fn fifty_dimensions_use_document_units_and_true_angles() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create_with(dir.path().join("inches.fcad"), Unit::Inch, Unit::Degree)?;
    plate(&mut doc)?;
    let mut sheet = read(&doc)?;
    let find = |axis: usize| {
        sheet
            .picks
            .values()
            .find(|p| {
                p.view == View::Top && p.straight && (p.path[0][axis] - p.path[1][axis]).abs() > 15.
            })
            .expect("axis")
            .target
    };
    let mut d = SheetDimension {
        view: View::Top,
        kind: DimensionKind::Length,
        targets: vec![find(0)],
        at: [42., 30.],
        automatic: false,
        style: Default::default(),
    };
    assert_eq!(sheet.measure(&d).expect("length").label.text, "2,3622");
    d.targets.push(find(1));
    d.kind = DimensionKind::Angle;
    assert_eq!(sheet.measure(&d).expect("angle").label.text, "90°");
    sheet.plan.dimensions = vec![d; 50];
    let start = std::time::Instant::now();
    let page = sheet.page();
    let ctx = OperationContext::default();
    assert_eq!(page.dimensions.len(), 50);
    assert!(!page.pdf(&ctx)?.is_empty());
    assert!(!page.svg(&ctx)?.is_empty());
    eprintln!("50 dimensions, PDF and SVG: {:?}", start.elapsed());
    assert!(start.elapsed().as_secs_f64() < 1.);
    Ok(())
}
