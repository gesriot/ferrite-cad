// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[path = "../../ferritecad-fixtures/tests/support/hole_model.rs"]
pub mod drill;
use document_edit::{edit, edit_json, inspect};
use drill::id;
use ferritecad_document::*;
use ferritecad_eval::rebuild_cold;
use ferritecad_kernel::{GeometryKernel, OperationContext, SubShapeKind, TessellationParams};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Result, Transform, Vec3};
use serde_json::{Value, json};
use std::{
    f64::consts::PI,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn source(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step/canonical")
        .join(file)
}
fn run(command: &str, input: &Path, output: &Path) {
    let result = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg(command)
        .arg(input)
        .arg("-o")
        .arg(output)
        .output()
        .expect("fixture");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
fn promote(path: &Path, new: &Path, i: usize) {
    let part = &inspect(path)["step_parts"][i];
    let change = EditChange::AddBody {
        object: id(2),
        name: None,
        feature_object: id(3),
        feature_name: Some("Stock".into()),
        feature: FeatureAddition::StepBody {
            import: part["import"]
                .as_str()
                .expect("fixture")
                .parse()
                .expect("fixture"),
            occurrence: part["occurrence"]
                .as_str()
                .expect("fixture")
                .parse()
                .expect("fixture"),
        },
    };
    edit(path, new, &[change], 0);
    assert_eq!(
        inspect(new)["step_parts"][i]["feature_id"],
        id(3).to_string()
    );
}

fn hole(x: f64, y: f64, z: f64) -> Result<Vec<EditChange>> {
    Ok(vec![
        EditChange::AddDatumPlane {
            object: id(5),
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::from_translation(Vec3::new(0., 0., z)?)?,
            },
        },
        EditChange::AddSketch {
            object: id(6),
            name: None,
            sketch: Sketch {
                plane: id(5),
                curves: vec![drill::centre(0, x, y)?],
                constraints: vec![],
            },
        },
        drill::add(drill::hole("through")),
    ])
}

fn round(feature: ObjectId, edge: EntityReference, r: f64) -> EditChange {
    EditChange::AddFeature {
        object: feature,
        body: id(2),
        name: Some("Outside round".into()),
        feature: FeatureAddition::Fillet {
            edges: vec![edge],
            radius_mm: drill::number(r),
            variable: None,
        },
    }
}

fn corner(path: &Path, feature: ObjectId, x: f64) -> Result<EntityReference> {
    let mut k = OcctKernel::new()?;
    let doc = Document::open_read_only(path)?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let f = &b.topology().features[&feature];
    let edge = f
        .topology
        .entities(SubShapeKind::Edge)
        .find(|e| {
            let faces = &f.topology.adjacent_faces[e];
            let mut points = f
                .topology
                .entities(SubShapeKind::Vertex)
                .filter(|v| faces.is_subset(&f.topology.adjacent_faces[v]))
                .map(|v| k.vertex_point(v).expect("fixture"))
                .collect::<Vec<_>>();
            points.sort_by(|a, b| a.z.total_cmp(&b.z));
            faces.len() == 2
                && points.len() == 2
                && points[0].z < points[1].z
                && points
                    .iter()
                    .all(|p| (p.x - x).abs() < 1e-7 && p.y.abs() < 1e-7)
        })
        .expect("vertical edge");
    let digest = f.entities[&edge].digest;
    let producer = b.topology().producer(&digest).expect("fixture");
    b.release_all(&mut k);
    Ok(EntityReference::new(ReferenceMeaning {
        producer,
        digest,
        kind: EntityKind::Edge,
        selection: Selection::One,
    }))
}
fn volume(path: &Path, expected: f64) -> Result<()> {
    let mut k = OcctKernel::new()?;
    let doc = Document::open_read_only(path)?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let shape = b.shape(id(2)).expect("fixture");
    assert!(k.is_valid(shape)?);
    let v = k.shape_stats(shape)?.1;
    assert!(
        (v - expected).abs() <= 1e-12 * expected,
        "{v} vs {expected}"
    );
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn one_of_four_is_drilled_at_its_world_position_and_exported_once() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let t = tempfile::tempdir()?;
    let path = |n: &str| t.path().join(n);
    run(
        "import-step",
        &source("03-nested-assembly.step"),
        &path("a.fcad"),
    );
    promote(&path("a.fcad"), &path("b.fcad"), 3);
    edit(&path("b.fcad"), &path("c.fcad"), &hole(40., 50., 20.)?, 0);
    volume(&path("c.fcad"), 8000. - 180. * PI)?;
    let mut k = OcctKernel::new()?;
    let loaded = ferritecad_scene::snapshot_of(
        &path("c.fcad"),
        &mut k,
        OcctKernel::import_step,
        &TessellationParams::default(),
        &OperationContext::default(),
    )?;
    let draws = loaded.snapshot.draws();
    assert_eq!(draws.len(), 4);
    assert!(draws.iter().all(|item| item.colour == draws[0].colour));
    assert_eq!(inspect(&path("c.fcad"))["bodies"][0]["name"], "Cube");
    run("export-step", &path("c.fcad"), &path("out.step"));
    run("import-step", &path("out.step"), &path("back.fcad"));
    let restored = inspect(&path("back.fcad"));
    assert_eq!(restored["step_parts"].as_array().expect("fixture").len(), 4);
    let doc = Document::open_read_only(path("back.fcad"))?;
    let imported = doc
        .step_import(doc.objects()?[0].id)?
        .expect("fixture")
        .imported;
    assert_eq!(imported.scene.instances.len(), 7);
    let mut offsets = vec![];
    for leaf in imported.leaves() {
        let (_, world) = imported.part(leaf.occurrence)?;
        assert!(
            (leaf.colour[1] - 0.447988).abs() < 1e-6,
            "{:?}",
            leaf.colour
        );
        offsets.push((world.rows()[0][3] as i32, world.rows()[1][3] as i32));
    }
    offsets.sort();
    assert_eq!(offsets, [(0, 0), (0, 0), (0, 40), (30, 0)]);
    Ok(())
}

fn replacement(input: &Path, file: &Path) -> Value {
    json!({"kind":"replace_step","object":inspect(input)["step_parts"][0]["import"],"file":file})
}

#[test]
fn supplier_revisions_preserve_the_drilled_and_rounded_plate_when_roots_survive() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let t = tempfile::tempdir()?;
    let p = |n: &str| t.path().join(n);
    let original = source("01-single-part.step");
    run("import-step", &original, &p("a.fcad"));
    promote(&p("a.fcad"), &p("b.fcad"), 0);
    let edge = corner(&p("b.fcad"), id(3), 0.)?;
    let mut changes = hole(10., 10., 20.)?;
    changes.push(round(id(8), edge, 1.));
    edit(&p("b.fcad"), &p("c.fcad"), &changes, 0);
    let area = 2400. - 9. * PI - (1. - PI / 4.);
    volume(&p("c.fcad"), 10. * area)?;
    let text = fs::read_to_string(original)?;
    let shuffled = text.replace(
        "#17,#137,#237,#284,#331,#338",
        "#338,#331,#284,#237,#137,#17",
    );
    assert_ne!(shuffled, text);
    let renumbered = shuffled
        .replace("#338", "#9888")
        .replace("#17 ", "#9001 ")
        .replace("#17)", "#9001)");
    let thicker = renumbered.replace(",10.));", ",14.));");
    for (case, step, z) in [
        ("shuffle", shuffled, 10.),
        ("renumber", renumbered, 10.),
        ("thick", thicker, 14.),
    ] {
        let dest = p(&format!("{case}.fcad"));
        fs::write(p("in.step"), step)?;
        let change = replacement(&p("c.fcad"), &p("in.step"));
        edit_json(
            &p("c.fcad"),
            &dest,
            &json!({"request_version":1,"changes":[change]}),
            0,
        );
        fs::remove_file(p("in.step"))?;
        assert_eq!(corner(&dest, id(3), 0.)?.meaning, edge.meaning);
        volume(&dest, z * area)?;
    }
    edit(&p("b.fcad"), &p("revision.fcad"), &hole(35., 20., 10.)?, 0);
    run("export-step", &p("revision.fcad"), &p("revision.step"));
    let change = replacement(&p("c.fcad"), &p("revision.step"));
    edit_json(
        &p("c.fcad"),
        &p("new.fcad"),
        &json!({"request_version":1,"changes":[change]}),
        0,
    );
    volume(&p("new.fcad"), 10. * (area - 9. * PI))?;
    Ok(())
}

#[test]
fn a_lost_edge_refuses_the_revision_until_the_same_edit_repairs_it() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let t = tempfile::tempdir()?;
    let p = |n: &str| t.path().join(n);
    run("import-step", &source("01-single-part.step"), &p("a.fcad"));
    promote(&p("a.fcad"), &p("b.fcad"), 0);
    let left = corner(&p("b.fcad"), id(3), 0.)?;
    let right = corner(&p("b.fcad"), id(3), 60.)?;
    edit(&p("b.fcad"), &p("round.fcad"), &[round(id(8), left, 1.)], 0);
    edit(
        &p("b.fcad"),
        &p("supplier.fcad"),
        &[round(id(9), left, 2.)],
        0,
    );
    run("export-step", &p("supplier.fcad"), &p("supplier.step"));
    let replace = replacement(&p("round.fcad"), &p("supplier.step"));
    let error = edit_json(
        &p("round.fcad"),
        &p("bad.fcad"),
        &json!({"request_version":1,"changes":[replace]}),
        2,
    );
    assert_eq!(
        error["error"]["message"],
        concat!(
            "Fillet ‘Outside round’ (radius 1 mm): the saved selection is missing – ",
            "select it again on the earlier result.\nAlso not built: Plate."
        )
    );
    assert!(
        error["error"]["details"]
            .as_str()
            .expect("fixture")
            .contains(&left.id.to_string())
    );
    let mut repair = ferritecad_fixtures::edit_request_json(&[EditChange::SetEdges {
        object: id(8),
        edges: vec![right],
    }]);
    repair["changes"]
        .as_array_mut()
        .expect("fixture")
        .insert(0, replace);
    edit_json(&p("round.fcad"), &p("good.fcad"), &repair, 0);
    volume(&p("good.fcad"), 24000. - 50. * (1. - PI / 4.))?;
    Ok(())
}

#[test]
fn distant_instance_keeps_its_ancestor_offset_and_local_dimensions() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let t = tempfile::tempdir()?;
    let p = |n: &str| t.path().join(n);
    let text = fs::read_to_string(source("03-nested-assembly.step"))?;
    fs::write(
        p("far.step"),
        text.replace("(30.,0.,0.)", "(1000000.,0.,0.)"),
    )?;
    run("import-step", &p("far.step"), &p("a.fcad"));
    promote(&p("a.fcad"), &p("b.fcad"), 3);
    let mut k = OcctKernel::new()?;
    let doc = Document::open_read_only(p("b.fcad"))?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let placed = b.shape(id(2)).expect("fixture");
    assert_eq!(
        k.projected_bounds(placed, Vec3::X)?,
        [1_000_000., 1_000_020.]
    );
    assert_eq!(k.projected_bounds(placed, Vec3::Y)?, [40., 60.]);
    b.release_all(&mut k);
    volume(&p("b.fcad"), 8000.)
}
