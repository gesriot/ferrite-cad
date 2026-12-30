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

#[test]
fn distance_uses_named_rim_planes_faces_and_axes_in_model_units() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("bores.fcad"))?;
    let plate = plate(&mut doc)?;
    for x in [10., 35.] {
        let tool = circular_tool(&doc, plate.body, [x, 15.], 3., EndCondition::ThroughAll)?;
        doc.write_changes(&tool.changes)?;
    }
    // A transverse cylinder presents its axis as a point in Front.
    let plane = ferritecad_types::ObjectId::new();
    let sketch = ferritecad_types::ObjectId::new();
    let pin = ferritecad_types::ObjectId::new();
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: plane,
            name: None,
            plane: DatumPlane::Fixed {
                placement: ferritecad_types::Transform::from_rotation(
                    ferritecad_types::Vec3::X,
                    std::f64::consts::FRAC_PI_2,
                )?,
            },
        },
        EditChange::AddSketch {
            object: sketch,
            name: None,
            sketch: ferritecad_fixtures::datum_planes::circle(plane, [20., 18.], 2.)?,
        },
        EditChange::AddBody {
            object: pin,
            name: None,
            feature_object: ferritecad_types::ObjectId::new(),
            feature_name: None,
            feature: ferritecad_fixtures::result_sets::extrusion(
                sketch,
                SolidOperation::NewBody,
                8.,
            )?,
        },
    ])?;
    let sheet = read(&doc)?;
    let front = || {
        sheet
            .picks
            .values()
            .filter(|p| p.view == View::Front && p.target.body == plate.body)
    };
    let mut rims: Vec<_> = front()
        .filter(|p| p.target.name.kind == EntityKind::Edge && p.center.is_some())
        .collect();
    rims.sort_by(|a, b| a.center.partial_cmp(&b.center).expect("finite"));
    assert_eq!(rims.len(), 4);
    let distance = |a, b| {
        sheet
            .measure(&SheetDimension {
                view: View::Front,
                kind: DimensionKind::Distance,
                targets: vec![a, b],
                at: [30., 30.],
                automatic: false,
                style: Default::default(),
            })
            .and_then(|d| d.value)
    };
    let check = |a, b, mm: f64| {
        for (l, r) in [(a, b), (b, a)] {
            let value = distance(l, r).expect("compatible supports");
            assert!((value - mm).abs() < 1e-7, "{value} != {mm}");
        }
    };
    let axis = sheet
        .picks
        .values()
        .find(|p| {
            p.view == View::Front
                && p.target.body == pin
                && p.target.name.kind == EntityKind::Face
                && p.radius.is_some()
        })
        .expect("pin axis");
    check(rims[0].target, axis.target, 8.);
    check(rims[0].target, rims[1].target, 10.);
    assert!(sheet.can_distance(Some(rims[0]), rims[1]));
    assert!(!sheet.can_distance(Some(rims[0]), rims[3]));
    assert_eq!(
        distance(rims[0].target, rims[3].target),
        None,
        "different bores"
    );
    assert_eq!(distance(rims[0].target, rims[2].target), None, "same level");
    let mut walls: Vec<_> = front().filter(|p| p.callout).collect();
    walls.sort_by(|a, b| a.center.partial_cmp(&b.center).expect("finite"));
    check(walls[0].target, walls[1].target, 25.);
    assert_eq!(
        distance(rims[0].target, walls[0].target),
        None,
        "piercing axis"
    );
    let planes = || {
        front()
            .filter(|p| p.target.name.kind == EntityKind::Face && !p.callout && !p.path.is_empty())
    };
    let sides = |i: usize| {
        let mut sides: Vec<_> = planes()
            .filter(|p| (p.path[0][i] - p.path.last().expect("end")[i]).abs() < 1e-7)
            .collect();
        sides.sort_by(|a, b| a.path[0][i].total_cmp(&b.path[0][i]));
        assert_eq!(sides.len(), 2);
        [sides[0].target, sides[1].target]
    };
    let [left, right] = sides(0);
    let [top, bottom] = sides(1);
    check(left, right, 60.);
    check(top, bottom, 10.);
    check(top, rims[1].target, 10.);
    check(left, walls[0].target, 10.);
    assert_eq!(distance(left, top), None);
    assert_eq!(distance(left, rims[1].target), None);
    Ok(())
}
