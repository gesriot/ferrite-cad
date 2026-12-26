// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_fixtures::datum_planes::circle;
use ferritecad_kernel::{Measurement, SketchPlane};
use ferritecad_types::{Point3, Transform};

fn pyramid(path: &Path, turn: f64) -> Result<(Document, Transform)> {
    let motion = Transform::from_rotation(Vec3::new(2., 1., -3.)?.normalized()?, 0.83)?
        .then(&Transform::from_translation(Vec3::new(900., -300., 425.)?)?)?;
    let mut doc = Document::create(path)?;
    for (n, z, width, angle) in [(30, 0., 20., 0.), (10, 30., 10., turn)] {
        let placement = Transform::from_rotation(Vec3::Z, angle)?
            .then(&Transform::from_translation(Vec3::new(0., 0., z)?)?)?
            .then(&motion)?;
        doc.write_changes(&[
            EditChange::AddDatumPlane {
                object: id(n + 1),
                name: None,
                plane: DatumPlane::Fixed { placement },
            },
            sketch(n, square(n, width)?),
        ])?;
    }
    doc.write_changes(&[loft(&[30, 10], false, SolidOperation::NewBody)])?;
    Ok((doc, motion))
}

fn delta(a: Point3, b: Point3) -> Result<Vec3> {
    Vec3::new(a.x - b.x, a.y - b.y, a.z - b.z)
}

#[test]
fn each_lateral_plane_supports_a_sketch_and_an_inward_pocket() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let (mut doc, motion) = pyramid(&tmp.path().join("sides.fcad"), 0.)?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    check(&b, &mut k, 7000., 6)?;
    let names = signature(&b);
    let mut edits = vec![];
    for (i, (x, y)) in [(0., -1.), (1., 0.), (0., 1.), (-1., 0.)]
        .into_iter()
        .enumerate()
    {
        let side_name = side(30, i);
        let h = b.topology().features[&id(7)].resolve(side_name)?;
        let support = k.support_plane(&[h], &ctx)?;
        let n = motion.apply_to_vector(Vec3::new(6. * x, 6. * y, 1.)?.normalized()?)?;
        assert!(support.normal().cross(n)?.length() < 1e-12 && support.normal().dot(n) > 0.);
        let centre = motion.apply_to_point(Point3::new(7.5 * x, 7.5 * y, 15.)?)?;
        assert!(delta(centre, support.point())?.dot(n).abs() < 1e-9);
        let measurement = k.measure(h.shape(), Some(h))?;
        assert!(matches!(measurement, Measurement::Face {surface, ..} if surface=="plane"));
        let plane = support.sketch_plane(ctx.tolerance())?;
        let v = delta(centre, plane.origin())?;
        let at = [v.dot(plane.x_axis()), v.dot(plane.y_axis())];
        let from = id(50 + i);
        edits.push(EditChange::AddDatumPlane {
            object: from,
            name: None,
            plane: DatumPlane::Face {
                result: id(7),
                face: reference(&b, side_name, EntityKind::Face),
                offset_mm: Expression::constant(0.)?,
            },
        });
        edits.push(sketch(60 + i, circle(from, at, 1.)?));
        // Beyond the finite spline patch, the plane still limits the prism.
        let virtual_plane = SketchPlane::new(plane.origin(), plane.x_axis(), n)?.offset_by(-4.)?;
        let disk = circle(from, [at[0] + 100., at[1]], 1.)?;
        let section =
            ferritecad_eval::profile_from_sketch(&disk, id(60 + i), virtual_plane)?.profile?;
        let tool = k.extrude_to_face(&section, false, &[h], 1., &ctx)?.shape;
        assert!((k.shape_stats(tool)?.1 - 5. * PI).abs() < 1e-8);
        k.release(tool);
    }
    b.release_all(&mut k);
    edits.push(EditChange::AddFeature {
        object: id(80),
        body: id(2),
        name: None,
        feature: FeatureAddition::Extrude {
            profile: id(60),
            operation: SolidOperation::Cut,
            regions: vec![],
            reversed: true,
            end_condition: EndCondition::Blind {
                distance: Expression::constant(2.)?,
            },
        },
    });
    doc.write_changes(&edits)?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    assert_eq!(signature(&b), names);
    for i in 0..4 {
        assert_eq!(
            b.plane(id(50 + i)),
            b.sketch_presentation(id(60 + i)).map(|d| d.plane())
        );
    }
    let cut = b.shape(id(80)).expect("pocket");
    assert!(k.is_valid(cut)?);
    let volume = k.shape_stats(cut)?.1;
    assert!(
        (volume - (7000. - 2. * PI)).abs() < 2. * PI * 1e-7,
        "got {volume:.12}"
    );
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn draft_tracks_each_loft_input_after_replacing_supports() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let (mut doc, _) = pyramid(&tmp.path().join("draft.fcad"), 0.)?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let faces = (0..4)
        .map(|i| reference(&b, side(30, i), EntityKind::Face))
        .collect();
    b.release_all(&mut k);
    let angle = 4f64.to_radians();
    doc.write_changes(&[EditChange::AddFeature {
        object: id(80),
        body: id(2),
        name: None,
        feature: FeatureAddition::Draft {
            faces,
            plane: id(31),
            reversed: false,
            angle: Expression::constant(angle)?,
        },
    }])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    check(&b, &mut k, 7000., 6)?;
    let draft = b.shape(id(80)).expect("drafted");
    assert!(k.is_valid(draft)?);
    let top = 20. - 60. * angle.tan();
    let volume = 10. * (400. + 20. * top + top * top);
    let actual = k.shape_stats(draft)?.1;
    assert!((actual - volume).abs() < 1e-6, "{actual} vs {volume}");
    use ferritecad_kernel::{NamingInput, NamingRelation};
    let history = k.naming_history(draft)?;
    let input = &b.topology().features[&id(7)];
    let output = &b.topology().features[&id(80)];
    for i in 0..4 {
        let source = NamingInput::SubShape(input.resolve(side(30, i))?);
        let mut generated = history.relations.iter().filter_map(|(src, relation, h)| {
            if *src == source && *relation == NamingRelation::Generated {
                *h
            } else {
                None
            }
        });
        let h = generated.next().expect("draft wall");
        assert_eq!(generated.next(), None);
        assert_eq!(
            b.topology().producer(&output.entities[&h].digest),
            Some(id(80))
        );
        k.support_plane(&[h], &ctx)?;
    }
    for end in [false, true] {
        output.resolve(cap(end))?;
    }
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn a_twist_of_one_nanometre_is_not_a_plane() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    // A 10 mm upper edge turns out of its starting plane by 1e-6 mm.
    for turn in [1e-7, PI / 4.] {
        let (doc, _) = pyramid(&tmp.path().join(format!("{turn}.fcad")), turn)?;
        let b = rebuild_cold(&doc, &mut k, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        for i in 0..4 {
            let h = b.topology().features[&id(7)].resolve(side(30, i))?;
            assert_eq!(
                k.support_plane(&[h], &ctx).expect_err("twist").to_string(),
                concat!(
                    "invalid input: reading the outward plane of the selected faces: ",
                    "the named face is not planar"
                )
            );
        }
        b.release_all(&mut k);
    }
    Ok(())
}
