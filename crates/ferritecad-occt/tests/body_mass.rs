// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/combine_model.rs"]
mod combine_model;
use combine_model::*;
use ferritecad_document::*;
use ferritecad_eval::{MassProperties, MassReport, rebuild_cold};
use ferritecad_fixtures::{datum_planes::circle, result_sets::extrusion};
use ferritecad_kernel::OperationContext;
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, StableEntityId};
use std::f64::consts::PI;

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn material(n: usize, density: f64) -> EditChange {
    EditChange::SetMaterial {
        object: id(n),
        material: Some(Material::new("Custom", density).expect("positive")),
    }
}
fn report(d: &Document) -> Result<MassReport> {
    let mut kernel = OcctKernel::new()?;
    let built = rebuild_cold(d, &mut kernel, &OperationContext::default())?;
    assert!(built.all_built(), "{:?}", built.report());
    let mass = built.mass_properties(&d.objects()?, &mut kernel);
    built.release_all(&mut kernel);
    Ok(mass)
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9 * b.abs().max(1e-6), "{a} vs {b}")
}
fn check(p: MassProperties, mass: f64, centre: [f64; 3], moments: [f64; 3]) {
    near(p.mass_kg, mass);
    for (a, b) in p
        .centre_mm
        .into_iter()
        .chain(p.moments_kg_mm2)
        .zip(centre.into_iter().chain(moments))
    {
        near(a, b)
    }
}
fn brick(mass: f64, [x, y, z]: [f64; 3]) -> [f64; 3] {
    [y * y + z * z, x * x + z * z, x * x + y * y].map(|s| s * mass / 12.)
}

#[test]
fn material_is_optional_and_clearing_it_restores_the_original_payload() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut d = base(&dir.path().join("block.fcad"))?;
    d.write_changes(&block(10, 0., 20., 8.)?)?;
    let original = d
        .object(id(10))?
        .expect("body")
        .payload
        .to_storage_bytes()?;
    assert!(!String::from_utf8_lossy(&original).contains("material"));
    assert!(d.write_changes(&[material(12, 2700.)]).is_err());
    d.write_changes(&[material(10, 2700.)])?;
    d.write_changes(&[EditChange::SetMaterial {
        object: id(10),
        material: None,
    }])?;
    assert_eq!(
        original,
        d.object(id(10))?
            .expect("body")
            .payload
            .to_storage_bytes()?
    );
    for n in [0., -1., f64::INFINITY, f64::NAN] {
        assert!(Material::new("Metal", n).is_err());
    }
    assert!(Material::new(" ", 1.).is_err());
    Ok(())
}

#[test]
fn block_rotation_and_sealed_cavity_use_the_centroidal_axes() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut d = base(&dir.path().join("box.fcad"))?;
    d.write_changes(&block(10, 0., 20., 8.)?)?;
    assert!(report(&d)?.total.is_none());
    d.write_changes(&[material(10, 7850.)])?;
    let mass = 1600. * 7850e-9;
    let outer = brick(mass, [20., 10., 8.]);
    check(report(&d)?.total.expect("box"), mass, [10., 5., 4.], outer);
    d.write_changes(&[EditChange::AddFeature {
        object: id(13),
        name: None,
        body: id(10),
        feature: FeatureAddition::Shell {
            direction: ShellDirection::Inward,
            faces: vec![],
            thickness_mm: Expression::constant(1.)?,
        },
    }])?;
    let void = 18. * 8. * 6. * 7850e-9;
    let inner = brick(void, [18., 8., 6.]);
    let wall: [f64; 3] = std::array::from_fn(|i| outer[i] - inner[i]);
    check(
        report(&d)?.total.expect("hollow"),
        mass - void,
        [10., 5., 4.],
        wall,
    );
    d.write_changes(&[EditChange::AddFeature {
        object: id(14),
        name: None,
        body: id(10),
        feature: FeatureAddition::MoveBody {
            motion: Motion::Rotate {
                axis: DatumReference::Curve {
                    sketch: id(11),
                    curve: StableEntityId::from_bytes(id(1000).to_bytes())?,
                },
                angle: Expression::constant(PI / 2.)?,
            },
        },
    }])?;
    check(
        report(&d)?.total.expect("rotation"),
        mass - void,
        [10., -4., 5.],
        [wall[0], wall[2], wall[1]],
    );
    Ok(())
}

#[test]
fn cylinder_and_tube_agree_with_the_analytic_integrals() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for r in [0., 3.] {
        let dir = tempfile::tempdir()?;
        let mut d = base(&dir.path().join("round.fcad"))?;
        let mut profile = circle(id(1), [11., 14.], 5.)?;
        if r > 0. {
            profile.curves.extend(circle(id(1), [11., 14.], r)?.curves);
        }
        d.write_changes(&body(
            10,
            profile,
            extrusion(id(11), SolidOperation::NewBody, 17.)?,
        ))?;
        d.write_changes(&[material(10, 2700.)])?;
        let mass = PI * (25. - r * r) * 17. * 2700e-9;
        let axial = mass * (25. + r * r) / 2.;
        let transverse = mass * (3. * (25. + r * r) + 17. * 17.) / 12.;
        check(
            report(&d)?.total.expect("round"),
            mass,
            [11., 14., 8.5],
            [transverse, transverse, axial],
        );
    }
    Ok(())
}

#[test]
fn copy_keeps_its_density_and_total_shifts_each_inertia_to_the_common_centre() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut d = base(&dir.path().join("pair.fcad"))?;
    d.write_changes(&block(10, 0., 20., 8.)?)?;
    d.write_changes(&[material(10, 2700.)])?;
    let motion = Motion::Translate {
        x: Expression::constant(15.)?,
        y: Expression::constant(0.)?,
        z: Expression::constant(0.)?,
    };
    d.write_changes(&[EditChange::AddBody {
        object: id(20),
        name: None,
        feature_object: id(22),
        feature_name: None,
        feature: FeatureAddition::CopyBody {
            source: CopySource::Body(id(10)),
            motion,
        },
    }])?;
    d.write_changes(&[material(10, 8100.)])?;
    let both = report(&d)?;
    let m = 1600. * 2700e-9;
    assert_eq!(both.bodies.len(), 2);
    let mut moments = brick(4. * m, [20., 10., 8.]);
    for v in &mut moments[1..] {
        *v += 3. * m * 3.75 * 3.75 + m * 11.25 * 11.25;
    }
    check(both.total.expect("pair"), 4. * m, [13.75, 5., 4.], moments);
    // Use an independent tool so the dependency graph stays acyclic.
    d.write_changes(&block(30, 15., 20., 8.)?)?;
    d.write_changes(&[material(30, 7200.), combine(10, &[30], SolidOperation::Add)])?;
    let joined = report(&d)?;
    assert_eq!(joined.bodies.len(), 2);
    let target = joined
        .bodies
        .iter()
        .find(|b| b.body == id(10))
        .expect("target");
    near(
        target.properties.expect("combined").mass_kg,
        35. * 10. * 8. * 8100e-9,
    );
    Ok(())
}
