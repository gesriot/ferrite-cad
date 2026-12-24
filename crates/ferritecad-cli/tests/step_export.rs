// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/combine_model.rs"]
mod combine_model;
#[path = "../../ferritecad-fixtures/tests/support/fillet_model.rs"]
mod fillet_model;
#[path = "../../ferritecad-fixtures/tests/support/helix_model.rs"]
mod helix_model;
#[path = "../../ferritecad-fixtures/tests/support/loft_model.rs"]
mod loft_model;
#[path = "support/step_roundtrip.rs"]
mod step_roundtrip;

use ferritecad_document::*;
use ferritecad_fixtures::result_sets::{plate, slot};
use ferritecad_kernel::GeometryKernel;
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Result, Unit};
use std::{f64::consts::PI, path::Path};
use step_roundtrip::*;

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

#[test]
fn plate_and_inch_products_with_equal_unicode_names() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("plate.fcad");
    let mut doc = Document::create(&path)?;
    plate(&mut doc)?;
    doc.close()?;
    let text = check(&path, 60. * 40. * 10.)?;
    assert!(text.contains("SI_UNIT(.MILLI.,.METRE.)"));
    assert!(text.contains("PRODUCT('Plate','Plate'"));
    assert_eq!(text.matches(" = MANIFOLD_SOLID_BREP(").count(), 1);
    let path = tmp.path().join("inches.fcad");
    let mut doc = Document::create_with(&path, Unit::Inch, Unit::Degree)?;
    for _ in 0..2 {
        let p = plate(&mut doc)?;
        doc.write_changes(&[EditChange::RenameObject {
            object: p.body,
            name: "Крышка 工具 🔧".into(),
        }])?;
    }
    doc.close()?;
    let text = check(&path, 60. * 40. * 10.)?;
    assert!(text.contains("CONVERSION_BASED_UNIT('INCH'"));
    assert_eq!(text.matches(" = MANIFOLD_SOLID_BREP(").count(), 2);
    Ok(())
}

#[test]
fn split_body_has_one_product_and_two_solids() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("split.fcad");
    let mut doc = Document::create(&path)?;
    let p = plate(&mut doc)?;
    let s = slot(&doc, &p, &mut OcctKernel::new()?)?;
    doc.write_changes(&s.changes)?;
    doc.close()?;
    let text = check(&path, 56. * 40. * 10.)?;
    assert_eq!(text.matches(" = MANIFOLD_SOLID_BREP(").count(), 2);
    Ok(())
}

#[test]
fn closed_shell_keeps_the_cavity() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("closed.fcad");
    let mut doc = Document::create(&path)?;
    let p = plate(&mut doc)?;
    doc.write_changes(&[EditChange::AddFeature {
        body: p.body,
        object: ObjectId::new(),
        name: None,
        feature: FeatureAddition::Shell {
            direction: ShellDirection::Outward,
            faces: vec![],
            thickness_mm: Expression::constant(2.)?,
        },
    }])?;
    doc.close()?;
    let text = check(&path, 64. * 44. * 14. - 60. * 40. * 10.)?;
    assert_eq!(text.matches(" = BREP_WITH_VOIDS(").count(), 1);
    Ok(())
}

#[test]
fn helix() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("thread.fcad");
    helix_model::model(&path, "one")?.close()?;
    check(&path, 2. * PI * 4. * 10.)?;
    Ok(())
}

#[test]
fn loft() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("loft.fcad");
    loft_model::model(&path, "linear")?.close()?;
    check(&path, 30. * (100. + 200. + 400.) / 3.)?;
    Ok(())
}

#[test]
fn variable_fillet() -> Result<()> {
    if !native() {
        return Ok(());
    }
    use fillet_model::*;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("rounded.fcad");
    let Stock {
        mut doc,
        edge,
        start,
        end,
    } = stock(&path, Unit::Millimeter, "A")?;
    assert_ne!(start, end);
    doc.write_changes(&[add(edge, 1., Some(variable(start, 3.)))])?;
    doc.close()?;
    check(&path, 24000. - removed(60., 1., 3.))?;
    Ok(())
}

#[test]
fn canonical_assemblies_keep_their_names_tree_placements_colours_and_geometry() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/step/canonical");
    let mut count = 0;
    for file in std::fs::read_dir(root)? {
        let path = file?.path();
        if path.extension().is_none_or(|e| e != "step") {
            continue;
        }
        count += 1;
        let model = tmp
            .path()
            .join(path.file_name().expect("name"))
            .with_extension("fcad");
        run("import-step", &path, &model, 0);
        let a = read(&mut k, &model)?;
        export(&model)?;
        let b = read(&mut k, &model.with_extension("back.fcad"))?;
        assert_eq!(a.source_unit, b.source_unit);
        assert_eq!(a.instances, b.instances, "{path:?}");
        assert_eq!(a.definitions.len(), b.definitions.len());
        for (first, next) in a.definitions.iter().zip(&b.definitions) {
            assert_eq!((&first.name, first.solids), (&next.name, next.solids));
            if first.solids > 0 {
                same(
                    &measured(&mut k, first.shape)?,
                    &measured(&mut k, next.shape)?,
                );
            }
        }
        for shape in a.shapes().chain(b.shapes()) {
            k.release(shape);
        }
    }
    assert_eq!(count, 7);
    Ok(())
}

#[test]
fn partial_file_skips_a_failed_tip_its_preview_a_suppressed_root_and_an_empty_body() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("mixed.fcad");
    let mut doc = Document::create(&path)?;
    let failed = plate(&mut doc)?;
    let suppressed = plate(&mut doc)?;
    let empty = plate(&mut doc)?;
    plate(&mut doc)?;
    doc.write_changes(&[
        EditChange::AddFeature {
            body: failed.body,
            object: ObjectId::new(),
            name: Some("Thin".into()),
            feature: FeatureAddition::Shell {
                direction: ShellDirection::Inward,
                faces: vec![],
                thickness_mm: Expression::constant(100.)?,
            },
        },
        EditChange::SetSuppressed {
            object: suppressed.base,
            suppressed: true,
        },
        EditChange::RemoveObject { object: empty.base },
    ])?;
    doc.close()?;
    let file = path.with_extension("step");
    let response = run("export-step", &path, &file, 6);
    let r = &response["result"];
    assert_eq!(r["complete"], false);
    assert_eq!(r["bodies"], 1);
    assert_eq!(
        std::fs::read_to_string(file)?
            .matches(" = PRODUCT(")
            .count(),
        1
    );
    let omitted = r["omissions"].as_array().expect("omissions");
    assert_eq!(omitted.len(), 3);
    for (o, id) in omitted
        .iter()
        .zip([failed.body, suppressed.body, empty.body])
    {
        assert_eq!(o["id"], id.to_string());
        assert_eq!(o["name"], "Plate");
    }
    assert_eq!(omitted[0]["reason"], r["rebuild"]["failed"][0]["message"]);
    assert_eq!(omitted[1]["reason"], "the shown feature is suppressed");
    assert_eq!(omitted[2]["reason"], "the body is empty");
    Ok(())
}

#[test]
fn a_consumed_tool_is_neither_written_nor_reported_missing() -> Result<()> {
    if !native() {
        return Ok(());
    }
    use combine_model::*;
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("joined.fcad");
    let mut doc = base(&path)?;
    doc.write_changes(&block(10, 0., 10., 10.)?)?;
    doc.write_changes(&block(20, 5., 10., 10.)?)?;
    doc.write_changes(&[combine(10, &[20], SolidOperation::Add)])?;
    doc.close()?;
    let text = check(&path, 1500.)?;
    assert_eq!(text.matches(" = PRODUCT(").count(), 1);

    // A failed tool takes the target with it. Only the target is missing.
    let mut doc = Document::open(&path)?;
    doc.write_changes(&block(30, 50., 10., 10.)?)?;
    doc.write_changes(&[EditChange::AddFeature {
        body: id(20),
        object: ObjectId::new(),
        name: Some("Thin".into()),
        feature: FeatureAddition::Shell {
            direction: ShellDirection::Inward,
            faces: vec![],
            thickness_mm: Expression::constant(100.)?,
        },
    }])?;
    doc.close()?;
    for (op, file) in [("export-step", "part.step"), ("export-fbx", "part.fbx")] {
        let response = run(op, &path, &tmp.path().join(file), 6);
        let omitted = response["result"]["omissions"].as_array().expect("list");
        assert_eq!(omitted.len(), 1, "{omitted:?}");
        assert!(omitted[0].to_string().contains(&id(10).to_string()));
    }
    Ok(())
}

#[test]
fn deliberate_rollback_writes_the_shown_plate() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("history.fcad");
    let mut doc = Document::create(&path)?;
    let p = plate(&mut doc)?;
    let s = slot(&doc, &p, &mut OcctKernel::new()?)?;
    doc.write_changes(&s.changes)?;
    doc.write_changes(&[EditChange::SetRollback {
        object: p.body,
        feature: Some(p.base),
    }])?;
    doc.close()?;
    check(&path, 60. * 40. * 10.)?;
    Ok(())
}

#[test]
fn aliases_force_and_cancellation_at_publication() -> Result<()> {
    use ferritecad_jobs::{Existing, export_document_as_step};
    use ferritecad_kernel::{OperationContext, ProgressSink};
    use std::{fs, process::Command};
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("plate.fcad");
    let mut doc = Document::create(&path)?;
    plate(&mut doc)?;
    doc.close()?;
    let original = fs::read(&path)?;
    let file = tmp.path().join("out.step");
    let export_to = |to: &Path, force: bool| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ferritecad"));
        c.arg("export-step").arg(&path).arg("-o").arg(to);
        if force {
            c.arg("--force");
        }
        c.output().expect("export")
    };
    fs::hard_link(&path, &file)?;
    for dest in [&path, &file] {
        let refusal = export_to(dest, true);
        assert!(!refusal.status.success());
        assert!(
            String::from_utf8_lossy(&refusal.stderr)
                .contains("the native document cannot also be the STEP output")
        );
        assert!(fs::read(dest)? == original);
    }
    fs::remove_file(&file)?;
    fs::write(&file, "previous")?;
    assert!(!export_to(&file, false).status.success());
    assert_eq!(fs::read(&file)?, b"previous");
    if !native() {
        return Ok(());
    }
    let ctx = OperationContext::default();
    let token = ctx.cancel().clone();
    let ctx = ctx.with_progress(ProgressSink::new(move |x| {
        if x >= 0.95 {
            token.cancel()
        }
    }));
    let error = export_document_as_step(&path, &file, Existing::Replace, OcctKernel::new, &ctx)
        .expect_err("cancel");
    assert!(matches!(error, ferritecad_types::CadError::Cancelled));
    assert_eq!(fs::read(&file)?, b"previous");
    assert_eq!(fs::read_dir(tmp.path())?.count(), 2);
    assert!(export_to(&file, true).status.success());
    assert!(fs::read_to_string(&file)?.ends_with("END-ISO-10303-21;\n"));
    Ok(())
}

#[test]
fn simultaneous_exports_keep_their_own_units_and_colours() -> Result<()> {
    use ferritecad_jobs::{Existing, export_document_as_step};
    use ferritecad_kernel::OperationContext;
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/step/canonical");
    let cases = ["04-instance-colours", "05-inch-units", "02-flat-assembly"];
    for case in cases {
        let path = tmp.path().join(case).with_extension("fcad");
        run(
            "import-step",
            &root.join(case).with_extension("step"),
            &path,
            0,
        );
        export(&path)?;
    }
    std::thread::scope(|scope| {
        for case in cases {
            let path = tmp.path().join(case).with_extension("fcad");
            scope.spawn(move || {
                let output = path.with_extension("thread.step");
                let expected = std::fs::read(path.with_extension("step")).expect("baseline");
                for _ in 0..3 {
                    export_document_as_step(
                        &path,
                        &output,
                        Existing::Replace,
                        OcctKernel::new,
                        &OperationContext::default(),
                    )
                    .expect("STEP");
                    let actual = std::fs::read(&output).expect("STEP file");
                    assert!(expected == actual);
                }
            });
        }
    });
    Ok(())
}
