// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/curve_edits.rs"]
mod support;
use ferritecad_document::*;
use ferritecad_eval::{profile_from_sketch, rebuild_cold};
use ferritecad_kernel::*;
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, StableEntityId as Id};
use support::*;

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn lettering(s: &str) -> SketchText {
    SketchText::new(
        s,
        &FontData::ubuntu(),
        Expression::constant(5.).expect("height"),
        Expression::constant(0.).expect("angle"),
    )
    .expect("Ubuntu")
}
fn element(t: SketchText) -> SketchCurve {
    curve(SketchGeometry::Text {
        at: Point2::ORIGIN,
        text: Box::new(t),
    })
}
fn profile(t: SketchText) -> ferritecad_types::Result<Profile> {
    profile_from_sketch(
        &Sketch {
            plane: ObjectId::new(),
            curves: vec![element(t)],
            constraints: vec![],
        },
        ObjectId::new(),
        SketchPlane::world_xy(),
    )?
    .profile
}

#[test]
fn text_counters_dots_empty_and_overlap() -> TestResult {
    for (s, regions, holes) in [
        ("ао8", 3, 4),
        ("ё i", 5, 1),
        ("Кухня", 5, 1),
        ("8\n8", 2, 4),
    ] {
        let p = profile(lettering(s))?;
        assert_eq!(p.regions().len(), regions, "{s}");
        assert_eq!(
            p.regions().iter().map(|r| r.inner.len()).sum::<usize>(),
            holes,
            "{s}"
        );
    }
    assert!(profile(lettering(" ")).is_err());
    let mut over = lettering("oo");
    over.spacing_mm = -1.;
    let p = profile(over)?;
    assert_eq!(p.regions().len(), 1);
    assert_eq!(p.inner().len(), 2);
    Ok(())
}

#[test]
fn text_anchor_alone_follows_constraints() -> TestResult {
    if !ferritecad_eval::solver_available() {
        return Ok(());
    }
    let c = element(lettering("F"));
    let point = SketchPointRef::new(c.id, SketchPointSelector::At);
    let s = Sketch {
        plane: ObjectId::new(),
        curves: vec![c],
        constraints: vec![SketchConstraint {
            id: Id::new(),
            rule: SketchConstraintRule::Fixed {
                point,
                x: Expression::constant(12.)?,
                y: Expression::constant(3.)?,
            },
        }],
    };
    let (solved, _) = ferritecad_eval::solve_sketch(&s, ObjectId::new())?.expect("solve");
    assert!(
        matches!(solved.curves[0].geometry,SketchGeometry::Text{at,..} if at==Point2{x:12.,y:3.})
    );
    Ok(())
}

// Independently integrate the signed font outlines by Green's theorem.
// Three Gauss nodes integrate a cubic times its derivative exactly.
fn area(text: &SketchText) -> ferritecad_types::Result<f64> {
    let mut sum = 0.;
    let s = (3f64 / 5.).sqrt();
    for (_, [a, b, c, d]) in text.spans(Id::new(), Point2::ORIGIN)? {
        for (x, w) in [(-s, 5.), (0., 8.), (s, 5.)] {
            let t = (x + 1.) / 2.;
            let u = 1. - t;
            let px =
                a.x * u * u * u + 3. * b.x * u * u * t + 3. * c.x * u * t * t + d.x * t * t * t;
            let dy = 3. * ((b.y - a.y) * u * u + 2. * (c.y - b.y) * u * t + (d.y - c.y) * t * t);
            sum += px * dy * w / 18.;
        }
    }
    Ok(sum.abs())
}

#[test]
fn text_add_cut_and_new_body_match_font_area() -> TestResult {
    if !native() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let mut t = lettering("ао8 ёi!");
    t.angle = Expression::constant(0.37)?;
    let ink = area(&t)?;
    let p = profile(t)?;
    let disk = Profile::new(
        SketchPlane::world_xy(),
        ProfileLoop::closed_curve(ProfileSegment::new(
            Id::new(),
            SegmentGeometry::circle(PlanarPoint::ORIGIN, 40.)?,
        ))?,
        vec![],
    )?;
    let stock = k
        .extrude(
            &ExtrudeRequest::new(disk, ExtrudeExtent::blind(4.)?, true),
            &ctx,
        )?
        .shape;
    let base = k.shape_stats(stock)?.1;
    for (kind, reverse, sign) in [
        (BooleanKind::Fuse, false, 1.),
        (BooleanKind::Cut, true, -1.),
    ] {
        let tool = k
            .extrude(
                &ExtrudeRequest::new(p.clone(), ExtrudeExtent::blind(1.25)?, reverse),
                &ctx,
            )?
            .shape;
        let v = k.shape_stats(tool)?.1;
        assert!(
            (v / (ink * 1.25) - 1.).abs() < 1e-7,
            "{v} vs {}",
            ink * 1.25
        );
        let result = k
            .boolean(&BooleanRequest::new(kind, stock, tool)?, &ctx)?
            .shape;
        k.validate_solids(result)?;
        let delta = k.shape_stats(result)?.1 - base;
        assert!((delta / (sign * ink * 1.25) - 1.).abs() < 1e-7, "{delta}");
        k.release(tool);
        k.release(result);
    }
    k.release(stock);
    Ok(())
}

#[test]
fn text_cold_rebuild_and_neighbour_names() -> TestResult {
    if !native() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let mut c = element(lettering("К8i"));
    let mut drawing = Drawing::new(vec![c.clone()], true);
    let names = |drawing: &Drawing,
                 k: &mut OcctKernel|
     -> ferritecad_types::Result<std::collections::BTreeSet<_>> {
        let built = rebuild_cold(&drawing.doc, k, &OperationContext::default())?;
        let names = built
            .topology()
            .feature(drawing.feature)
            .expect("names")
            .bindings
            .keys()
            .filter(|n| n.kind == SubShapeKind::Face)
            .copied()
            .collect();
        built.release_all(k);
        Ok(names)
    };
    let before = names(&drawing, &mut k)?;
    if let SketchGeometry::Text { text, .. } = &mut c.geometry {
        **text = text.edited("К1i", Some(&FontData::ubuntu()), false)?;
    }
    drawing.replace(vec![c]);
    let after = names(&drawing, &mut k)?;
    let neighbours = profile(lettering("Кi"))?.segments().count();
    assert!(
        before.intersection(&after).count() >= neighbours,
        "lost side names"
    );
    Ok(())
}

#[test]
#[ignore = "local cold rebuild timing"]
fn text_forty() -> TestResult {
    if !native() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let text = lettering(&"Кухня 123!".repeat(4));
    let drawing = Drawing::new(vec![element(text)], true);
    let started = std::time::Instant::now();
    let built = rebuild_cold(&drawing.doc, &mut k, &OperationContext::default())?;
    eprintln!(
        "40 characters, cold rebuild {:?}, {} faces",
        started.elapsed(),
        built
            .topology()
            .feature(drawing.feature)
            .expect("names")
            .named_face_count()
    );
    built.release_all(&mut k);
    Ok(())
}

#[test]
fn text_on_bottom_face_is_readable_from_outside() -> TestResult {
    use ferritecad_types::{Point3, Vec3};
    let frame =
        FacePlane::new(Point3::ORIGIN, Vec3::new(0., 0., -1.)?)?.sketch_plane(Default::default())?;
    let t = lettering("F");
    let front = profile(t.clone())?;
    let sketch = Sketch {
        plane: ObjectId::new(),
        curves: vec![element(t)],
        constraints: vec![],
    };
    let back = profile_from_sketch(&sketch, ObjectId::new(), frame)?.profile?;
    for (a, b) in front.segments().zip(back.segments()) {
        let local = a.geometry.start()?;
        let world = back.plane().to_model(b.geometry.start()?)?;
        assert!((local.x - world.x).abs() < 1e-8 && (local.y + world.y).abs() < 1e-8);
    }
    Ok(())
}
