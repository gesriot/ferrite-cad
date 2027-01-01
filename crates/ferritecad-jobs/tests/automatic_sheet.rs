// SPDX-License-Identifier: MIT
//! Read the printed dimensions independently from the model measurement.
#[allow(dead_code)]
#[path = "../../ferritecad-fixtures/tests/support/pattern_model.rs"]
mod model;
use ferritecad_document::*;
use ferritecad_fixtures::{
    datum_planes::circle,
    feature_changes::plate_edge,
    result_sets::{plate, rectangle},
};
use ferritecad_jobs::drawing::{Options, Page, Sheet, View};
use ferritecad_kernel::OperationContext;
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, StableEntityId, Transform};
use model::id;
use std::f64::consts::PI;

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn read(doc: &Document) -> Result<(Sheet, f64)> {
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let built = ferritecad_eval::rebuild_cold(doc, &mut k, &ctx)?;
    assert!(built.all_built(), "{:?}", built.report());
    let body = ferritecad_fixtures::feature_changes::body(doc)?;
    let volume = k.shape_stats(built.shape(body).expect("part"))?.1;
    let mut sheet = Sheet::compose_live(
        doc,
        &Options::default(),
        None,
        Sheet::defaults(doc),
        &built,
        &mut k,
        &ctx,
    )?;
    built.release_all(&mut k);
    sheet.auto()?;
    assert!(sheet.omissions().is_empty(), "{:?}", sheet.omissions());
    let plan = sheet.plan.clone();
    sheet.auto()?;
    assert_eq!(plan, sheet.plan);
    Ok((sheet, volume))
}

fn check(page: &Page, expected: usize) {
    let labels: Vec<_> = page.dimensions.iter().map(|a| &a.label).collect();
    assert_eq!(labels.len(), expected, "{labels:?}");
    for (i, a) in labels.iter().enumerate() {
        assert!(!a.missing);
        let half = |l: &ferritecad_jobs::drawing::Label| {
            let (s, c) = l.angle.sin_cos();
            [
                (l.width() * c.abs() + l.height * s.abs()) * 0.5,
                (l.width() * s.abs() + l.height * c.abs()) * 0.5,
            ]
        };
        let r = half(a);
        for j in 0..2 {
            assert!(a.at[j] - r[j] > 5. && a.at[j] + r[j] < page.size[j] - 5.);
        }
        for b in &labels[..i] {
            let t = half(b);
            assert!(
                (0..2).any(|j| (a.at[j] - b.at[j]).abs() > r[j] + t[j] + 0.5),
                "{a:?} meets {b:?}"
            );
        }
        // Check the printed segments independently of the layout code.
        // An arrow ends on its support. A pitch circle passes through centres.
        let previous = page.dimensions[..i].iter().flat_map(|d| &d.lines);
        for line in &page.dimensions[i].lines {
            if line.fill || !line.dash.is_empty() {
                continue;
            }
            for other in page.lines.iter().chain(previous.clone()) {
                if other.fill {
                    continue;
                }
                for u in line.points.windows(2) {
                    for v in other.points.windows(2) {
                        assert!(!crosses(u, v), "{} crosses {v:?} at {u:?}", a.text);
                    }
                }
            }
        }
    }
}

fn crosses(u: &[[f64; 2]], v: &[[f64; 2]]) -> bool {
    let side = |s: &[[f64; 2]], p: [f64; 2]| {
        (s[0][0] - p[0]) * (s[1][1] - p[1]) - (s[1][0] - p[0]) * (s[0][1] - p[1])
    };
    let (a, b) = (side(v, u[0]), side(v, u[1]));
    a * b < -1e-7
        && side(u, v[0]) * side(u, v[1]) < -1e-7
        && (a / (a - b)).min(b / (b - a)) * (u[1][0] - u[0][0]).hypot(u[1][1] - u[0][1]) > 0.2
}

fn text(page: &Page) -> Vec<&str> {
    let mut labels: Vec<_> = page
        .dimensions
        .iter()
        .map(|a| a.label.text.as_str())
        .collect();
    labels.sort();
    labels
}

fn flange(doc: &mut Document, angles: &[f64]) -> Result<()> {
    let mut profile = circle(id(1), [0., 0.], 40.)?;
    profile.curves.extend(circle(id(1), [0., 0.], 15.)?.curves);
    for &angle in angles {
        let (s, c) = angle.to_radians().sin_cos();
        profile
            .curves
            .extend(circle(id(1), [30. * c, 30. * s], 3.)?.curves);
    }
    model::base(doc, profile, 14.)
}

#[test]
fn flange_has_thickness_and_live_pitch_circle_without_a_closed_chain() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("flange.fcad"))?;
    flange(&mut doc, &[0., 60., 120., 180., 240., 300.])?;
    let (mut sheet, _) = read(&doc)?;
    let page = sheet.page();
    check(&page, 4);
    assert_eq!(
        text(&page),
        ["14", "6 × Ø6 THRU PCD Ø60 EQ", "Ø30 THRU", "Ø80"]
    );
    let ring = page
        .dimensions
        .iter()
        .flat_map(|a| &a.lines)
        .find(|l| l.points.len() > 90 && l.dash == [6., 1., 1., 1.])
        .expect("pitch circle");
    let top = sheet
        .plan
        .views
        .iter()
        .find(|v| v.view == View::Top)
        .expect("top");
    for p in &ring.points {
        assert!(
            ((p[0] - top.center[0]).hypot(p[1] - top.center[1]) - 30. * top.scale).abs() < 1e-7
        );
    }
    let ctx = OperationContext::default();
    let pdf = String::from_utf8(page.pdf(&ctx)?).expect("ASCII");
    let svg = page.svg(&ctx)?;
    assert!(
        pdf.contains("/Subtype /Type3") && pdf.contains("/ToUnicode") && pdf.contains("/CharProcs")
    );
    assert_eq!(pdf.matches(" Tj ET").count(), page.labels().count());
    for label in page.labels() {
        assert!(svg.contains(&format!("<title>{}</title>", label.text)));
    }
    assert!(svg.contains("stroke-dasharray=\"6 1 1 1 "));
    let i = sheet
        .plan
        .dimensions
        .iter()
        .position(|d| d.kind == DimensionKind::Height)
        .expect("thickness");
    let mut manual = sheet.plan.dimensions.remove(i);
    let issues = sheet.omissions();
    assert_eq!(issues.len(), 1);
    assert!(issues[0].text.contains("14") && issues[0].target.is_some());
    assert!(!sheet.page().labels().any(|l| l.text.contains("Check")));
    manual.automatic = false;
    manual.style.text = "REF".into();
    sheet.plan.dimensions.push(manual.clone());
    sheet.auto()?;
    assert_eq!(sheet.plan.dimensions[0], manual);
    assert_eq!(sheet.plan.dimensions.len(), 4);
    doc.write_changes(&[EditChange::SetDrawing(Box::new(sheet.plan.clone()))])?;
    let again = Sheet::read(&doc, &Options::default(), OcctKernel::new, &ctx)?;
    assert_eq!(again.plan, sheet.plan);
    Ok(())
}

#[test]
fn uneven_holes_have_absolute_angles_and_repeated_corners_share_one_callout() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("ring.fcad"))?;
    flange(&mut doc, &[10., 80., 170., 260.])?;
    let (ring, _) = read(&doc)?;
    let page = ring.page();
    assert!(text(&page).contains(&"4 × Ø6 THRU PCD Ø60 10° 80° 170° 260°"));
    for chamfer in [true, false] {
        let mut doc = Document::create(dir.path().join(format!("{chamfer}.fcad")))?;
        let plate = plate(&mut doc)?;
        let edges = (0..4)
            .map(|i| plate_edge(&doc, plate.body, i))
            .collect::<Result<_>>()?;
        let amount = Expression::constant(3.)?;
        let feature = if chamfer {
            FeatureAddition::Chamfer {
                edges,
                distance_mm: amount,
            }
        } else {
            FeatureAddition::Fillet {
                edges,
                radius_mm: amount,
                variable: None,
            }
        };
        doc.write_changes(&[EditChange::AddFeature {
            object: id(100),
            body: plate.body,
            name: None,
            feature,
        }])?;
        let (sheet, _) = read(&doc)?;
        let page = sheet.page();
        check(&page, 4);
        assert!(text(&page).contains(&if chamfer { "4 × 3 × 45°" } else { "4 × R3" }));
    }
    Ok(())
}

fn turned(doc: &mut Document, length: f64, step: f64, r: f64, q: f64) -> Result<()> {
    let pts = [
        [0., 0.],
        [0., r],
        [step, r],
        [step, q],
        [length, q],
        [length, 0.],
        [0., 0.],
    ];
    let mut curves = vec![];
    for p in pts.windows(2) {
        curves.push(SketchCurve {
            id: StableEntityId::new(),
            projection: None,
            construction: false,
            geometry: SketchGeometry::Line {
                start: Point2::new(p[0][0], p[0][1])?,
                end: Point2::new(p[1][0], p[1][1])?,
            },
        });
    }
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(1),
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        model::sketch(
            4,
            Sketch {
                plane: id(1),
                curves,
                constraints: vec![],
            },
        )?,
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(3),
            feature_name: None,
            feature: FeatureAddition::Revolve {
                profile: id(4),
                regions: vec![],
                axis: RevolveAxis::SketchX,
                extent: RevolveExtent::FullTurn,
                operation: SolidOperation::NewBody,
            },
        },
    ])?;
    Ok(())
}

fn drilled(
    doc: &mut Document,
    w: f64,
    h: f64,
    z: f64,
    count: usize,
    pitch: f64,
    diameter: f64,
) -> Result<()> {
    let mut profile = rectangle(id(1), [0., 0.], [w, h])?;
    for i in 0..count {
        for j in 0..count {
            profile.curves.extend(
                circle(
                    id(1),
                    [4. + pitch * i as f64, 4. + pitch * j as f64],
                    diameter / 2.,
                )?
                .curves,
            );
        }
    }
    model::base(doc, profile, z)
}

#[test]
fn four_hundred_bores_use_two_pitches_and_two_edge_offsets() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("array.fcad"))?;
    drilled(&mut doc, 160., 160., 6., 20, 8., 4.)?;
    let (sheet, _) = read(&doc)?;
    let page = sheet.page();
    check(&page, 8);
    assert_eq!(
        text(&page),
        [
            "160",
            "160",
            "19 × 8",
            "19 × 8",
            "4",
            "4",
            "400 × Ø4 THRU",
            "6"
        ]
    );
    Ok(())
}

#[test]
fn two_hundred_plates_and_stepped_shafts_from_printed_numbers() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut state = 477_u32;
    let mut next = |n| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from((state >> 8) % n)
    };
    for case in 0..200 {
        let mut doc = Document::create(dir.path().join(format!("{case}.fcad")))?;
        let shaft = case % 2 == 0;
        if shaft {
            turned(
                &mut doc,
                60. + next(95),
                9. + next(19),
                13. + next(8),
                5. + next(7),
            )?;
        } else {
            drilled(
                &mut doc,
                70. + next(50),
                65. + next(60),
                4. + next(12),
                3 + next(3) as usize,
                7. + next(7),
                2. + next(4),
            )?;
        }
        let (sheet, volume) = read(&doc)?;
        let page = sheet.page();
        check(&page, if shaft { 4 } else { 8 });
        let mut sizes = vec![];
        let mut offsets = vec![];
        let mut diameters = vec![];
        let mut holes = vec![];
        let parse = |s: &str| {
            s.trim_start_matches('Ø')
                .replace(',', ".")
                .parse::<f64>()
                .expect("printed number")
        };
        for (d, a) in sheet.plan.dimensions.iter().zip(&page.dimensions) {
            let t = &a.label.text;
            match d.kind {
                DimensionKind::Width | DimensionKind::Height => sizes.push(parse(t)),
                DimensionKind::Diameter => diameters.push(parse(t)),
                DimensionKind::Hole => holes.extend(
                    t.split_whitespace()
                        .filter(|&t| t != "×" && t != "THRU")
                        .map(parse),
                ),
                DimensionKind::OffsetX | DimensionKind::OffsetY => offsets.push(t.as_str()),
                _ => unreachable!(),
            }
        }
        let recovered = if shaft {
            diameters.sort_by(f64::total_cmp);
            assert_eq!((sizes.len(), offsets.len(), diameters.len()), (1, 1, 2));
            let shoulder = parse(offsets[0]);
            PI / 4.
                * (diameters[1].powi(2) * shoulder + diameters[0].powi(2) * (sizes[0] - shoulder))
        } else {
            assert_eq!((sizes.len(), offsets.len(), holes.len()), (3, 4, 2));
            assert_eq!(offsets[..2], ["4", "4"]);
            let (n, pitch) = offsets[2].split_once(" × ").expect("pitch");
            assert_eq!(offsets[2], offsets[3]);
            assert_eq!((parse(n) + 1.).powi(2), holes[0]);
            assert!(parse(pitch) > holes[1]);
            sizes[1] * (sizes[0] * sizes[2] - holes[0] * PI / 4. * holes[1].powi(2))
        };
        assert!(
            (recovered - volume).abs() <= 1e-7 * volume,
            "case {case}: {recovered} vs {volume}"
        );
    }
    Ok(())
}

#[test]
fn auto_retries_the_ink_fit_and_keeps_the_result_on_reopen() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("crowded.fcad"))?;
    flange(&mut doc, &[0., 60., 120., 180., 240., 300.])?;
    let (mut sheet, _) = read(&doc)?;
    let original = sheet.plan.size;
    let group = sheet
        .plan
        .dimensions
        .iter_mut()
        .find(|d| d.targets.len() > 2)
        .expect("bolt circle");
    group.style.text = "W".repeat(64);
    sheet.auto()?;
    assert!(sheet.plan.size[0] > original[0]);
    doc.write_changes(&[EditChange::SetDrawing(Box::new(sheet.plan.clone()))])?;
    let reopened = Sheet::read(
        &doc,
        &Options::default(),
        OcctKernel::new,
        &OperationContext::default(),
    )?;
    assert_eq!(reopened.plan, sheet.plan);
    check(&reopened.page(), 4);
    Ok(())
}

#[test]
fn a_manual_label_blocks_the_first_lane_and_survives_repeated_auto() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("manual.fcad"))?;
    plate(&mut doc)?;
    let (mut sheet, _) = read(&doc)?;
    let mut manual = sheet
        .plan
        .dimensions
        .iter()
        .find(|d| d.view == View::Top)
        .expect("depth")
        .clone();
    manual.automatic = false;
    let mut anchor = sheet
        .page()
        .dimensions
        .into_iter()
        .find(|a| a.label.text == "60")
        .expect("width")
        .label
        .at;
    anchor[1] -= 2.;
    sheet.plan.notes.push(DrawingNote {
        text: "Datum".into(),
        at: anchor,
        tip: [anchor[0] + 5., anchor[1] - 6.],
    });
    sheet.plan.dimensions = vec![manual.clone()];
    for _ in 0..2 {
        sheet.auto()?;
        assert_eq!(sheet.plan.dimensions[0], manual);
        let page = sheet.page();
        check(&page, 3);
        let width = page
            .dimensions
            .iter()
            .find(|a| a.label.text == "60")
            .expect("width");
        assert!(
            (width.label.at[1] - anchor[1]).abs() > 3.5,
            "dimension crosses the note"
        );
    }
    Ok(())
}

#[test]
fn two_manual_distances_already_determine_the_overall_width() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("chain.fcad"))?;
    let mut profile = rectangle(id(1), [0., 0.], [60., 40.])?;
    profile.curves.extend(circle(id(1), [25., 12.], 3.)?.curves);
    model::base(&mut doc, profile, 10.)?;
    let (mut sheet, _) = read(&doc)?;
    let top = sheet
        .plan
        .views
        .iter()
        .find(|v| v.view == View::Top)
        .expect("top");
    let bore = sheet
        .picks
        .values()
        .find(|p| p.view == View::Top && p.callout)
        .expect("hole");
    let mut walls: Vec<_> = sheet
        .picks
        .values()
        .filter(|p| {
            p.view == View::Top
                && p.straight
                && (p.path[1][1] - p.path[0][1]).abs() > 39. * top.scale
        })
        .collect();
    walls.sort_by(|a, b| a.path[0][0].total_cmp(&b.path[0][0]));
    let manual: Vec<_> = [walls[0], walls[walls.len() - 1]]
        .into_iter()
        .map(|wall| SheetDimension {
            view: View::Top,
            kind: DimensionKind::Distance,
            targets: vec![wall.target, bore.target],
            at: [
                wall.path[0][0].midpoint(bore.center.expect("circle")[0]),
                top.center[1] - 20. * top.scale - 12.,
            ],
            automatic: false,
            style: Default::default(),
        })
        .collect();
    sheet.plan.dimensions = manual.clone();
    sheet.auto()?;
    assert_eq!(sheet.plan.dimensions[..2], manual);
    assert!(sheet.omissions().is_empty());
    assert_eq!(
        text(&sheet.page()),
        ["10", "12", "25", "35", "40", "Ø6 THRU"]
    );
    Ok(())
}

#[test]
fn equal_drills_on_two_rings_keep_separate_pitch_diameters() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("two-rings.fcad"))?;
    let mut profile = circle(id(1), [0., 0.], 40.)?;
    for (radius, n) in [(30., 6), (18., 4)] {
        for i in 0..n {
            let (s, c) = (2. * PI * f64::from(i) / f64::from(n)).sin_cos();
            profile
                .curves
                .extend(circle(id(1), [radius * c, radius * s], 2.)?.curves);
        }
    }
    model::base(&mut doc, profile, 8.)?;
    let (sheet, _) = read(&doc)?;
    assert_eq!(
        text(&sheet.page()),
        [
            "4 × Ø4 THRU PCD Ø36 EQ",
            "6 × Ø4 THRU PCD Ø60 EQ",
            "8",
            "Ø80"
        ]
    );
    Ok(())
}

#[test]
fn an_inclined_row_has_one_located_start_and_a_direction() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("row.fcad"))?;
    let mut profile = rectangle(id(1), [0., 0.], [60., 40.])?;
    for i in 0..4 {
        profile
            .curves
            .extend(circle(id(1), [7. + 8. * f64::from(i), 9. + 6. * f64::from(i)], 2.)?.curves);
    }
    model::base(&mut doc, profile, 10.)?;
    let (sheet, _) = read(&doc)?;
    assert_eq!(
        text(&sheet.page()),
        ["10", "4 × Ø4 THRU  3 × 10  36,87°", "40", "60", "7", "9"]
    );
    Ok(())
}
