// SPDX-License-Identifier: MIT
use ferritecad_document::{Document, EditChange, Material};
use ferritecad_fixtures::result_sets::plate;
use ferritecad_kernel::{GeometryKernel, Measurement, OperationContext, ProgressSink};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, Unit};
use std::{path::Path, process::Command};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn export(source: &Path, out: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ferritecad"));
    command
        .arg("export-3mf")
        .arg(source)
        .arg("-o")
        .arg(out)
        .arg("--json");
    command
}

#[test]
fn inches_and_two_equal_names_keep_both_sized_meshes() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("pair.fcad");
    let mut doc = Document::create_with(&path, Unit::Inch, Unit::Degree)?;
    let mut ids = Vec::new();
    for material in ["PLA", "ABS"] {
        let body = plate(&mut doc)?.body;
        ids.push(body);
        doc.write_changes(&[
            EditChange::RenameObject {
                object: body,
                name: "Крышка & <A>".into(),
            },
            EditChange::SetMaterial {
                object: body,
                material: Some(Material::new(material, 1050.)?),
            },
        ])?;
    }
    let mut kernel = OcctKernel::new()?;
    let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &Default::default())?;
    for id in &ids {
        let measured = kernel.measure(built.shape(*id).expect("body"), None)?;
        assert!(matches!(measured,Measurement::Body{volume,..} if (volume-24000.).abs()<1e-7));
    }
    built.release_all(&mut kernel);
    doc.close()?;
    let file = tmp.path().join("both.3mf");
    let first = export(&path, &file).output()?;
    assert!(first.status.success(), "{first:?}");
    let bytes = std::fs::read(&file)?;
    let data = String::from_utf8_lossy(&bytes);
    assert!(data.contains("unit=\"millimeter\""));
    assert_eq!(data.matches("<mesh>").count(), 2);
    let (materials, objects) = data.split_once("<object ").expect("objects");
    assert_eq!(materials.matches("<basematerials ").count(), 2);
    assert!(!objects.contains("<basematerials "));
    assert_eq!(data.matches("<item ").count(), 2);
    assert_eq!(data.matches("name=\"Крышка &amp; &lt;A&gt;\"").count(), 2);
    assert_eq!(data.matches("x=\"60\" y=\"40\" z=\"10\"").count(), 2);
    for name in ["PLA", "ABS"] {
        assert!(data.contains(&format!("<base name=\"{name}\"")));
    }
    let again = tmp.path().join("again.3mf");
    assert!(export(&path, &again).output()?.status.success());
    assert_eq!(bytes, std::fs::read(&again)?);
    let ambiguous = export(&path, &file)
        .args(["--force", "--solid", "Крышка & <A>"])
        .output()?;
    assert!(!ambiguous.status.success());
    assert_eq!(bytes, std::fs::read(&file)?);
    let one = export(&path, &again)
        .args(["--force", "--solid", &ids[1].to_string()])
        .output()?;
    assert!(one.status.success(), "{one:?}");
    let one = std::fs::read(again)?;
    let one = String::from_utf8_lossy(&one);
    assert_eq!(one.matches("<mesh>").count(), 1);
    assert!(one.contains("ABS") && !one.contains("PLA"));
    if let Some(folder) = std::env::var_os("FCAD_3MF_ARTIFACTS") {
        std::fs::copy(file, Path::new(&folder).join("pair.3mf"))?;
    }
    Ok(())
}

#[test]
fn cancelling_at_the_publication_boundary_keeps_the_old_file() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("source.fcad");
    let mut doc = Document::create(&path)?;
    plate(&mut doc)?;
    doc.close()?;
    let destination = tmp.path().join("print.3mf");
    std::fs::write(&destination, b"previous")?;
    let context = OperationContext::default();
    let cancel = context.cancel().clone();
    let context = context.with_progress(ProgressSink::new(move |f| {
        if f >= 0.95 {
            cancel.cancel();
        }
    }));
    use ferritecad_jobs::three_mf;
    let err = three_mf::export(
        three_mf::Request {
            document: &path,
            destination: &destination,
            existing: ferritecad_jobs::Existing::Replace,
            selection: three_mf::Selection::Names(&[]),
            params: Default::default(),
        },
        &mut OcctKernel::new()?,
        |k, b| k.import_step(b),
        &context,
    )
    .expect_err("cancelled");
    assert_eq!(err.kind(), ferritecad_types::ErrorKind::Cancellation);
    assert_eq!(std::fs::read(destination)?, b"previous");
    assert_eq!(std::fs::read_dir(tmp.path())?.count(), 2);
    Ok(())
}

#[test]
fn nested_step_reuses_geometry_and_keeps_local_placements() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("assembly.fcad");
    let import = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("import-step")
        .arg(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/step/canonical/03-nested-assembly.step"),
        )
        .arg("-o")
        .arg(&path)
        .output()?;
    assert!(import.status.success(), "{import:?}");
    let out = tmp.path().join("assembly.3mf");
    let result = export(&path, &out).output()?;
    assert!(result.status.success(), "{result:?}");
    let bytes = std::fs::read(out)?;
    let xml = String::from_utf8_lossy(&bytes);
    assert_eq!(xml.matches("<mesh>").count(), 1);
    assert_eq!(xml.matches("<item ").count(), 1);
    assert_eq!(xml.matches("1 0 0 0 1 0 0 0 1 30 0 0").count(), 2);
    assert_eq!(xml.matches("1 0 0 0 1 0 0 0 1 0 40 0").count(), 1);
    assert!(xml.contains("displaycolor=\"#26B359\"") || xml.contains("displaycolor=\"#26B259\""));
    Ok(())
}
