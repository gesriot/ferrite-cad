// SPDX-License-Identifier: MIT
use ferritecad_document::{Document, ObjectPayload};
use ferritecad_exchange::{Import, Scene};
use ferritecad_kernel::{GeometryKernel, Measurement, OperationContext, ShapeHandle, SubShapeKind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::Result;
use serde_json::Value;
use std::{fs, path::Path, process::Command};

pub fn run(op: &str, path: &Path, out: &Path, code: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .args([op, "--json"])
        .arg(path)
        .arg("-o")
        .arg(out)
        .output()
        .expect("command");
    assert_eq!(
        output.status.code(),
        Some(code),
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout).expect("single JSON response");
    assert_eq!(json["operation"], op);
    assert_eq!(json["ok"], true);
    json
}

pub fn read(k: &mut OcctKernel, path: &Path) -> Result<Scene> {
    let doc = Document::open_read_only(path)?;
    let id = doc.objects()?[0].id;
    let bytes = doc.step_import(id)?.expect("stored STEP").source;
    doc.close()?;
    let Import::Imported { scene, .. } = k.import_step(&bytes)? else {
        unreachable!("rejected STEP")
    };
    Ok(scene)
}

#[derive(Debug)]
pub struct Solid {
    dimensions: [f64; 3],
    volume: f64,
    area: f64,
    solids: u64,
    cavities: u64,
    cavity_volume: f64,
    faces: usize,
    lengths: Vec<f64>,
}

pub fn measured(k: &mut OcctKernel, shape: ShapeHandle) -> Result<Solid> {
    let Measurement::Body {
        dimensions,
        volume,
        area,
        solids,
        cavities,
        cavity_volume,
        ..
    } = k.measure(shape, None)?
    else {
        unreachable!()
    };
    let topo = k.shape_topology(shape)?;
    let faces = topo.entities(SubShapeKind::Face).count();
    let mut lengths = Vec::new();
    for edge in topo.entities(SubShapeKind::Edge) {
        let Measurement::Edge { length, .. } = k.measure(shape, Some(edge))? else {
            unreachable!()
        };
        lengths.push(length);
    }
    lengths.sort_by(f64::total_cmp);
    Ok(Solid {
        dimensions,
        volume,
        area,
        solids,
        cavities,
        cavity_volume,
        faces,
        lengths,
    })
}

pub fn same(a: &Solid, b: &Solid) {
    assert_eq!(
        (a.solids, a.faces, a.lengths.len(), a.cavities),
        (b.solids, b.faces, b.lengths.len(), b.cavities),
        "{a:?} vs {b:?}"
    );
    for (x, y) in a
        .dimensions
        .iter()
        .chain(&a.lengths)
        .zip(b.dimensions.iter().chain(&b.lengths))
    {
        assert!((x - y).abs() <= 1e-7, "length {x} vs {y}");
    }
    for (x, y) in [
        (a.volume, b.volume),
        (a.area, b.area),
        (a.cavity_volume, b.cavity_volume),
    ] {
        assert!((x - y).abs() <= 1e-7 * x.abs(), "property {x} vs {y}");
    }
}

pub fn export(path: &Path) -> Result<String> {
    let file = path.with_extension("step");
    let original = fs::read(path)?;
    let mut r = run("export-step", path, &file, 0);
    let result = r["result"].take();
    let text = fs::read_to_string(&file)?;
    assert_eq!(result["bytes"], text.len());
    assert_eq!(result["complete"], true);
    let other = path.with_extension("second.stp");
    run("export-step", path, &other, 0);
    assert!(
        text.as_bytes() == fs::read(other)?,
        "different bytes in second process"
    );
    assert!(original == fs::read(path)?);
    let header = text.split("ENDSEC;").next().expect("header");
    let doc = Document::open_read_only(path)?;
    let stamp = &doc.meta().modified_at;
    let compact = header.replace(['\n', ' '], "");
    let version = env!("CARGO_PKG_VERSION");
    assert!(
        compact.contains(&format!(
            "FILE_NAME('','{stamp}',(''),(''),'','FerriteCAD{version}','');"
        )),
        "{header}"
    );
    assert!(header.contains("AUTOMOTIVE_DESIGN"));
    assert!(!text.contains("TESSELLATED"));
    assert!(!text.contains("TRIANGULATED"));
    doc.close()?;
    run("import-step", &file, &path.with_extension("back.fcad"), 0);
    Ok(text)
}

pub fn check(path: &Path, expected: f64) -> Result<String> {
    let text = export(path)?;
    let mut k = OcctKernel::new()?;
    let doc = Document::open_read_only(path)?;
    let built = ferritecad_eval::rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let scene = read(&mut k, &path.with_extension("back.fcad"))?;
    let mut bodies = doc.objects()?;
    let consumed = ferritecad_document::consumed_bodies(&bodies);
    bodies.retain(|o| matches!(o.payload, ObjectPayload::Body(_)) && !consumed.contains(&o.id));
    assert_eq!(text.matches(" = PRODUCT(").count(), bodies.len());
    assert_eq!(scene.definitions.len(), bodies.len());
    assert_eq!(scene.instances.len(), bodies.len());
    let output = path.with_extension("as-bodies.fcad");
    let status = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .args(["import-step", "--as-bodies"])
        .arg(path.with_extension("step"))
        .arg("-o")
        .arg(&output)
        .output()?;
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    let promoted = Document::open_read_only(&output)?;
    let placed = ferritecad_eval::rebuild_cold(&promoted, &mut k, &OperationContext::default())?;
    assert!(placed.all_built(), "{:?}", placed.report());
    let parts = promoted
        .objects()?
        .into_iter()
        .filter(|o| matches!(o.payload, ObjectPayload::Body(_)))
        .collect::<Vec<_>>();
    assert_eq!(parts.len(), bodies.len());
    for (body, definition) in parts.iter().zip(&scene.definitions) {
        let input = measured(&mut k, definition.shape)?;
        let actual = measured(&mut k, placed.shape(body.id).expect("placed part"))?;
        same(&input, &actual);
        for (x, y) in input
            .dimensions
            .into_iter()
            .zip(actual.dimensions)
            .chain([(input.volume, actual.volume), (input.area, actual.area)])
        {
            assert!((x - y).abs() <= 1e-12 * x.abs(), "{x} vs {y}");
        }
    }
    placed.release_all(&mut k);
    for (body, part) in bodies.iter().zip(&scene.definitions) {
        if let Some(name) = &body.name {
            assert_eq!(&part.name, name);
        }
        let initial = measured(&mut k, built.shape(body.id).expect("source body"))?;
        assert!(
            (initial.volume - expected).abs() <= expected * 1e-6,
            "{} vs {expected}",
            initial.volume
        );
        same(&initial, &measured(&mut k, part.shape)?);
    }
    built.release_all(&mut k);
    for shape in scene.shapes() {
        k.release(shape);
    }
    doc.close()?;
    Ok(text)
}
