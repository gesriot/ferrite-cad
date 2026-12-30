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

#[test]
fn imports_share_bytes_but_own_their_instances_and_history() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let t = tempfile::tempdir()?;
    let p = |n: &str| t.path().join(n);
    let mut doc = Document::create(p("start.fcad"))?;
    ferritecad_fixtures::result_sets::plate(&mut doc)?;
    doc.close()?;
    let cube = source("07-bare-geometry.step");
    let other = source("05-inch-units.step");
    let request = json!({"request_version":1,"changes":[
        {"kind":"add_step","object":id(1),"file":cube,"name":"Supplier"},
        {"kind":"add_step","object":id(2),"file":other,"as_bodies":true},
        {"kind":"add_step","object":id(3),"file":cube}
    ]});
    edit_json(&p("start.fcad"), &p("added.fcad"), &request, 0);
    let doc = Document::open_read_only(p("added.fcad"))?;
    let step = |n| {
        doc.step_import(id(n))
            .expect("read")
            .expect("part")
            .imported
    };
    assert_eq!(step(1).source, step(3).source);
    assert_ne!(step(1).source, step(2).source);
    assert_ne!(step(1).scene.occurrences(), step(3).scene.occurrences());
    assert!(doc.validate()?.is_ok());
    doc.close()?;
    let next = json!({"request_version":1,"changes":[{"kind":"make_step_bodies","object":id(1)}]});
    edit_json(&p("added.fcad"), &p("b.fcad"), &next, 0);
    let info = inspect(&p("b.fcad"));
    assert_eq!(info["bodies"].as_array().expect("bodies").len(), 3);
    for part in info["step_parts"].as_array().expect("parts") {
        assert_eq!(
            part["feature_id"].is_null(),
            part["import"] == id(3).to_string()
        );
    }
    let bad = json!({"request_version":1,"changes":[
        {"kind":"add_step","object":id(4),"file":cube},
        {"kind":"add_step","object":id(1),"file":cube}]});
    edit_json(&p("added.fcad"), &p("duplicate.fcad"), &bad, 2);
    Ok(())
}

#[test]
fn a_rotated_supplier_part_makes_a_five_mm_pocket_at_900_mm() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let t = tempfile::tempdir()?;
    let p = |n: &str| t.path().join(n);
    let mut doc = Document::create(p("start.fcad"))?;
    let housing = ferritecad_fixtures::result_sets::plate(&mut doc)?.body;
    doc.close()?;
    let req = json!({"request_version":1,"changes":[{"kind":"add_step","object":id(1),
        "file":source("07-bare-geometry.step"),"as_bodies":true}]});
    edit_json(&p("start.fcad"), &p("stock.fcad"), &req, 0);
    let info = inspect(&p("stock.fcad"));
    let tool = &info["bodies"][1]["body_id"];
    let mm = |x: i32| json!({"value":x,"unit":"mm"});
    let req = json!({"request_version":1,"changes":[
        {"kind":"add_datum_plane","object":id(2),"plane":{"kind":"fixed",
            "placement":{"rows":[[1,0,0,0],[0,1,0,0],[0,0,1,0]]}}},
        {"kind":"add_datum_plane","object":id(3),"plane":{"kind":"fixed",
            "placement":{"rows":[[0,-1,0,900],[1,0,0,0],[0,0,1,5]]}}},
        {"kind":"add_feature","object":id(4),"body":tool,"feature":{
            "kind":"move_body","motion":{"kind":"align","from":{"kind":"plane","object":id(2)},
            "to":{"kind":"plane","object":id(3)}}}},
        {"kind":"add_feature","object":id(5),"body":housing,"feature":{
            "kind":"move_body","motion":{"kind":"translate","x":mm(870),"y":mm(-5),"z":mm(0)}}},
        {"kind":"add_feature","object":id(6),"body":housing,"feature":{
            "kind":"combine","operation":"cut","tools":[tool],"keep_tools":false}}
    ]});
    edit_json(&p("stock.fcad"), &p("pocket.fcad"), &req, 0);
    let doc = Document::open_read_only(p("pocket.fcad"))?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let shape = b.shape(housing).expect("housing");
    assert!((k.shape_stats(shape)?.1 - (24000. - 15. * 15. * 5.)).abs() < 1e-8);
    assert_eq!(k.projected_bounds(shape, Vec3::X)?, [870., 930.]);
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn every_unusable_placement_is_named_and_stays_in_the_scene() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut kernel = OcctKernel::new()?;
    let file = source("../interoperability/c3d-ap203-complex-assembly.stp");
    let plan = ferritecad_jobs::add_step(
        id(1),
        None,
        &file,
        true,
        &mut kernel,
        &OperationContext::default(),
    )?;
    assert_eq!(kernel.live_shape_count(), 0);
    assert_eq!(plan.changes.len(), 105);
    assert_eq!(plan.remaining.len(), 8);
    let mut seen = std::collections::BTreeSet::new();
    for part in &plan.remaining {
        assert!(seen.insert(part.occurrence));
        assert_eq!(part.reason, "the part has an invalid or non-positive solid");
    }
    for name in ["Устройство иницирования", "Шплинт чеки"] {
        assert_eq!(plan.remaining.iter().filter(|r| r.name == name).count(), 4);
    }
    let EditChange::AddStep { reading, .. } = &plan.changes[0] else {
        unreachable!()
    };
    for item in &plan.changes[1..] {
        let EditChange::AddBody {
            feature: FeatureAddition::StepBody { occurrence, .. },
            ..
        } = item
        else {
            unreachable!()
        };
        assert!(seen.insert(*occurrence));
    }
    assert_eq!(
        seen,
        reading.imported.leaves().map(|l| l.occurrence).collect()
    );
    Ok(())
}

#[test]
fn cancelling_after_transfer_releases_every_shape_and_returns_no_edit() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut kernel = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let cancel = ctx.cancel().clone();
    let ctx = ctx.with_progress(ferritecad_kernel::ProgressSink::new(move |fraction| {
        if fraction >= 0.7 {
            cancel.cancel();
        }
    }));
    let file = source("03-nested-assembly.step");
    let result = ferritecad_jobs::add_step(id(1), None, &file, true, &mut kernel, &ctx);
    assert!(matches!(result, Err(ferritecad_types::CadError::Cancelled)));
    assert_eq!(kernel.live_shape_count(), 0);
    Ok(())
}

#[test]
fn assigned_material_survives_step_export_import_and_conversion() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for unit in [
        ferritecad_types::Unit::Millimeter,
        ferritecad_types::Unit::Inch,
    ] {
        let dir = tempfile::tempdir()?;
        let p = |s: &str| dir.path().join(s);
        let mut d = Document::create_with(p("plate.fcad"), unit, ferritecad_types::Unit::Degree)?;
        let plate = ferritecad_fixtures::result_sets::plate(&mut d)?;
        d.close()?;
        let change = EditChange::SetMaterial {
            object: plate.body,
            material: Some(Material::new("Steel", 7850.)?),
        };
        edit(&p("plate.fcad"), &p("metal.fcad"), &[change], 0);
        run("export-step", &p("metal.fcad"), &p("out.step"));
        let step = fs::read_to_string(p("out.step"))?;
        let powers: Vec<_> = step
            .lines()
            .filter(|line| line.contains("DERIVED_UNIT_ELEMENT("))
            .map(|line| line.split_once(',').expect("unit power").1)
            .collect();
        assert_eq!(powers, ["1.);", "-3.);"]);
        run("import-step", &p("out.step"), &p("import.fcad"));
        promote(&p("import.fcad"), &p("part.fcad"), 0);
        for file in ["metal.fcad", "part.fcad"] {
            let path = p(file);
            let material = &inspect(&path)["bodies"][0]["material"];
            assert_eq!(material["name"], "Steel", "{file} {material}");
            assert!((material["density_kg_m3"].as_f64().expect("density") - 7850.).abs() < 7850e-9);
            let output = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
                .arg("rebuild")
                .arg(&path)
                .args(["--cold", "--json"])
                .output()?;
            assert!(output.status.success(), "{output:?}");
            let json: Value = serde_json::from_slice(&output.stdout).expect("rebuild");
            let total = &json["result"]["mass"]["total"];
            let mass = 60. * 40. * 10. * 7850e-9;
            let near = |actual: &Value, expected: f64| {
                assert!(
                    (actual.as_f64().expect("number") - expected).abs() <= 1e-9 * expected,
                    "{total} vs {expected}"
                )
            };
            near(&total["mass_kg"], mass);
            for (i, (c, s)) in [(30., 1700.), (20., 3700.), (5., 5200.)]
                .into_iter()
                .enumerate()
            {
                near(&total["centre_mm"][i], c);
                near(&total["moments_kg_mm2"][i], mass * s / 12.);
            }
        }
    }
    Ok(())
}

/// One part of a supplier with extra records on its product definition.
fn with_records(records: &str) -> Result<Vec<u8>> {
    let file = String::from_utf8(fs::read(source("01-single-part.step"))?).expect("ASCII");
    let mark = "#350 = PRODUCT_RELATED";
    assert!(file.contains(mark) && file.contains("#5 = PRODUCT_DEFINITION("));
    Ok(file.replace(mark, &format!("{records}{mark}")).into_bytes())
}

#[test]
fn a_supplier_material_needs_its_own_record_and_keeps_the_units_of_the_file() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let units = |mass: &str, length: &str| {
        format!(
            "{mass}{length}#902 = DERIVED_UNIT_ELEMENT(#900,1.);
#903 = DERIVED_UNIT_ELEMENT(#901,-3.);
#904 = DERIVED_UNIT((#902,#903));
"
        )
    };
    let si = |mass: &str, length: &str| {
        units(
            &format!("#900 = ( MASS_UNIT() NAMED_UNIT(*) SI_UNIT({mass},.GRAM.) );\n"),
            &format!("#901 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT({length},.METRE.) );\n"),
        )
    };
    let pounds = units(
        "#905 = ( MASS_UNIT() NAMED_UNIT(*) SI_UNIT(.KILO.,.GRAM.) );
#906 = MASS_MEASURE_WITH_UNIT(MASS_MEASURE(0.45359237),#905);
#907 = DIMENSIONAL_EXPONENTS(0.,1.,0.,0.,0.,0.,0.);
#900 = ( CONVERSION_BASED_UNIT('POUND',#906) MASS_UNIT() NAMED_UNIT(#907) );
",
        "#908 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );
#909 = LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#908);
#910 = DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.);
#901 = ( CONVERSION_BASED_UNIT('INCH',#909) LENGTH_UNIT() NAMED_UNIT(#910) );
",
    );
    let metal = |name: &str, density: &str| {
        format!(
            "#920 = PROPERTY_DEFINITION('material property','material name',#5);
#921 = REPRESENTATION('material name',(#922),#345);
#922 = DESCRIPTIVE_REPRESENTATION_ITEM('{name}','');
#923 = PROPERTY_DEFINITION_REPRESENTATION(#920,#921);
#924 = PROPERTY_DEFINITION('material property','density',#5);
#925 = REPRESENTATION('density',(#926),#345);
#926 = MEASURE_REPRESENTATION_ITEM('density measure',POSITIVE_RATIO_MEASURE({density}),#904);
#927 = PROPERTY_DEFINITION_REPRESENTATION(#924,#925);
"
        )
    };
    // An author and a validation volume belong to the part, not to its metal.
    let other = "#950 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );
#951 = DERIVED_UNIT_ELEMENT(#950,3.);
#952 = DERIVED_UNIT((#951));
#953 = PROPERTY_DEFINITION('geometric validation property','volume',#5);
#954 = REPRESENTATION('volume',(#955),#345);
#955 = MEASURE_REPRESENTATION_ITEM('volume measure',VOLUME_MEASURE(24000.),#952);
#956 = PROPERTY_DEFINITION_REPRESENTATION(#953,#954);
#960 = PROPERTY_DEFINITION('user defined attribute','',#5);
#961 = REPRESENTATION('',(#962),#345);
#962 = DESCRIPTIVE_REPRESENTATION_ITEM('Author','John');
#963 = PROPERTY_DEFINITION_REPRESENTATION(#960,#961);
";
    let steel = Some(("Steel", 7850.));
    for (records, expected) in [
        (si(".KILO.", "$") + &metal("Steel", "7850."), steel),
        (si("$", ".CENTI.") + &metal("Steel", "7.85"), steel),
        (si(".KILO.", ".MILLI.") + &metal("Steel", "7.85E-06"), steel),
        (
            pounds + &metal("Steel", "0.1"),
            Some(("Steel", 0.1 * 0.45359237 / 0.0254_f64.powi(3))),
        ),
        (si("$", ".CENTI.") + &metal("Steel", "7.85") + other, steel),
        (other.to_owned(), None),
        // No density without a unit, and no import lost to an odd name.
        (metal("Steel", "7.85").replace("),#904)", "),#346)"), None),
        (si("$", ".CENTI.") + &metal("Steel", "0."), None),
        (si("$", ".CENTI.") + &metal(" ", "7.85"), None),
        (
            si("$", ".CENTI.") + &metal("Steel\\X\\0A304", "7.85"),
            Some(("Steel 304", 7850.)),
        ),
    ] {
        let dir = tempfile::tempdir()?;
        let p = |s: &str| dir.path().join(s);
        fs::write(p("part.step"), with_records(&records)?)?;
        run("import-step", &p("part.step"), &p("import.fcad"));
        promote(&p("import.fcad"), &p("part.fcad"), 0);
        let material = inspect(&p("part.fcad"))["bodies"][0]["material"].clone();
        let Some((name, density)) = expected else {
            assert!(material.is_null(), "{material}\n{records}");
            continue;
        };
        assert_eq!(material["name"], name, "{records}");
        let read = material["density_kg_m3"].as_f64().expect("density");
        assert!(
            (read / density - 1.).abs() < 1e-12,
            "{read} vs {density}\n{records}"
        );
    }
    Ok(())
}
