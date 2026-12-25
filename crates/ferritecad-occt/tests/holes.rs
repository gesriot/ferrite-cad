// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/hole_model.rs"]
mod hole_model;
use ferritecad_document::*;
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_kernel::{GeometryKernel, OperationContext, SubShapeKind as Kind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, Unit, Vec3};
use hole_model::*;
use std::{f64::consts::PI, path::Path};

fn available() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn model(path: &Path, case: &str) -> Result<Document> {
    let points = if case == "ten" {
        (0..10)
            .map(|i| centre(i, 10. + 10. * (i % 5) as f64, 10. + 20. * (i / 5) as f64))
            .collect::<Result<Vec<_>>>()?
    } else {
        vec![centre(0, 10., 20.)?]
    };
    let mut doc = plate(path, Unit::Millimeter, 10., points)?;
    doc.write_changes(&[add(hole(case))])?;
    Ok(doc)
}
fn check(b: &RebuildResult, k: &mut OcctKernel, volume: f64, faces: usize) -> Result<()> {
    assert!(b.all_built(), "{:?}", b.report());
    let shape = b.shape(id(7)).expect("Hole");
    assert!(k.is_valid(shape)?);
    assert_eq!(k.solid_count(shape)?, 1);
    let observed = k.shape_stats(shape)?.1;
    assert!((observed - volume).abs() < 1e-7, "{observed} vs {volume}");
    assert_eq!(
        b.topology().features[&id(7)]
            .topology
            .entities(Kind::Face)
            .count(),
        faces
    );
    Ok(())
}
fn example(case: &str, removed: f64, faces: usize) -> Result<()> {
    if !available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let doc = model(&dir.path().join("plate.fcad"), case)?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    check(&b, &mut k, 24000. - removed * PI, faces)?;
    b.release_all(&mut k);
    doc.close()
}
#[test]
fn blind_drill_below_wall() -> Result<()> {
    example("drill", 72. + 9. / 59f64.to_radians().tan(), 8)
}
#[test]
fn through_plate() -> Result<()> {
    example("through", 90., 7)
}
#[test]
fn cylindrical_entrance() -> Result<()> {
    example("counterbore", 175., 9)
}
#[test]
fn conical_entrance() -> Result<()> {
    example("countersink", 126., 8)
}
#[test]
fn flat_bottom() -> Result<()> {
    example("flat", 72., 8)
}
#[test]
fn ten_tools_one_cut() -> Result<()> {
    example("ten", 900., 16)
}

use ferritecad_kernel::{HoleSection, NamingInput};
use ferritecad_topology::generative::Name;
use std::collections::{BTreeMap, BTreeSet};

fn signature(b: &RebuildResult) -> BTreeSet<Name> {
    b.topology().features[&id(7)]
        .bindings
        .keys()
        .copied()
        .collect()
}
fn sections(
    b: &RebuildResult,
    k: &mut OcctKernel,
) -> Result<BTreeMap<(ferritecad_types::StableEntityId, HoleSection), Name>> {
    let n = &b.topology().features[&id(7)];
    let mut names = BTreeMap::new();
    for (input, _, out) in k.naming_history(b.shape(id(7)).expect("hole"))?.relations {
        if let (NamingInput::Hole { point, section }, Some(face)) = (input, out)
            && face.kind() == Kind::Face
        {
            let name = n.entities[&face];
            assert_eq!(b.topology().producer(&name.digest), Some(id(7)));
            assert!(names.insert((point, section), name).is_none());
        }
    }
    assert_eq!(names.values().collect::<BTreeSet<_>>().len(), names.len());
    Ok(names)
}
#[test]
fn point_identity_survives_insertion_removal_and_construction() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = model(&dir.path().join("a.fcad"), "through")?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let first = centre(0, 10., 20.)?;
    let mut extra = centre(1, 40., 20.)?;
    extra.id = ferritecad_types::StableEntityId::from_bytes(id(98).to_bytes())?;
    let mut saved = BTreeMap::new();
    for (change, count) in [
        (None, 1),
        (
            Some(EditChange::AddCurve {
                sketch: id(6),
                curve: extra.clone(),
            }),
            2,
        ),
        (
            Some(EditChange::SetConstruction {
                sketch: id(6),
                curve: extra.id,
                construction: true,
            }),
            1,
        ),
        (
            Some(EditChange::SetConstruction {
                sketch: id(6),
                curve: extra.id,
                construction: false,
            }),
            2,
        ),
        (
            Some(EditChange::RemoveCurve {
                sketch: id(6),
                curve: extra.id,
            }),
            1,
        ),
    ] {
        if let Some(change) = change {
            doc.write_changes(&[change])?;
        }
        let b = rebuild_cold(&doc, &mut k, &ctx)?;
        check(&b, &mut k, 24000. - 90. * PI * count as f64, 6 + count)?;
        let result = sections(&b, &mut k)?;
        assert_eq!(result.len(), count);
        assert!(result.contains_key(&(first.id, HoleSection::Wall)));
        for (&key, &name) in &result {
            assert_eq!(*saved.entry(key).or_insert(name), name);
        }
        for (&(point, _), &name) in &saved {
            assert_eq!(
                b.topology().features[&id(7)].resolve(name).is_ok(),
                point == first.id || count == 2
            );
        }
        b.release_all(&mut k);
    }
    Ok(())
}
#[test]
fn diameter_edit_preserves_all_names() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut doc = model(&root.path().join("a.fcad"), "through")?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let old = signature(&b);
    b.release_all(&mut k);
    doc.write_changes(&[EditChange::constant(
        id(7),
        ExpressionSlot::HoleDiameter,
        5.,
    )?])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    check(&b, &mut k, 24000. - 62.5 * PI, 7)?;
    assert_eq!(old, signature(&b));
    b.release_all(&mut k);
    Ok(())
}
#[test]
fn adding_a_counterbore_preserves_wall_and_drill_names() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut doc = model(&root.path().join("a.fcad"), "drill")?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let old = sections(&b, &mut k)?;
    assert_eq!(old.len(), 2);
    b.release_all(&mut k);
    doc.write_changes(&[bore()])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let now = sections(&b, &mut k)?;
    assert_eq!(now.len(), 4);
    for (key, name) in old {
        assert_eq!(now[&key], name);
    }
    b.release_all(&mut k);
    Ok(())
}
fn bore() -> EditChange {
    EditChange::SetHoleHead {
        object: id(7),
        head: HoleHead::Counterbore {
            diameter: number(11.),
            depth: number(4.),
        },
    }
}
#[test]
fn a_fillet_on_the_entry_rim_reopens_but_the_counterbore_replaces_the_rim() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("rim.fcad");
    let mut doc = model(&path, "through")?;
    let ctx = OperationContext::default();
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let n = &b.topology().features[&id(7)];
    let rim = n
        .topology
        .entities(Kind::Edge)
        .find(|&edge| {
            k.pattern_axis(edge, false).is_err()
                && k.pattern_axis(edge, true)
                    .is_ok_and(|(p, _)| (p.z - 10.).abs() < 1e-8)
        })
        .expect("entry circle");
    let name = n.entities[&rim];
    let edge = EntityReference::new(ReferenceMeaning {
        producer: id(7),
        kind: EntityKind::Edge,
        selection: Selection::One,
        digest: name.digest,
    });
    b.release_all(&mut k);
    doc.write_changes(&[EditChange::AddFeature {
        object: id(8),
        body: id(2),
        name: None,
        feature: FeatureAddition::Fillet {
            variable: None,
            edges: vec![edge],
            radius_mm: number(0.5),
        },
    }])?;
    for _ in 0..2 {
        doc.close()?;
        doc = Document::open(&path)?;
        let b = rebuild_cold(&doc, &mut k, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        assert!(k.is_valid(b.shape(id(8)).expect("fillet"))?);
        b.release_all(&mut k);
    }
    doc.write_changes(&[bore()])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert!(b.topology().features[&id(7)].resolve(name).is_err());
    assert_eq!(b.report().failed[0].id, id(8));
    assert_eq!(b.report().failed[0].kind, "topology");
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn cache_reopens_all_names_and_volume() -> Result<()> {
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("test.fcad");
    let doc = model(&path, "counterbore")?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let expected = signature(&b);
    let volume = 24000. - 175. * PI;
    check(&b, &mut k, volume, 9)?;
    b.release_all(&mut k);
    doc.close()?;
    let doc = Document::open(&path)?;
    let mut cache = CacheStore::open(
        root.path().join("cache.sqlite"),
        doc.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    let cold = rebuild_cold(&doc, &mut k, &ctx)?;
    check(&cold, &mut k, volume, 9)?;
    assert_eq!(signature(&cold), expected);
    cold.release_all(&mut k);
    for hit in [CacheOutcome::Miss, CacheOutcome::Hit] {
        let (b, events) = rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
        check(&b, &mut k, volume, 9)?;
        assert_eq!(signature(&b), expected);
        assert!(
            events
                .iter()
                .any(|e| e.feature == id(7) && e.outcome == hit),
            "{events:?}"
        );
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn overlapping_holes_bind_split_sections_only_within_a_point() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut doc = plate(
        &root.path().join("slot.fcad"),
        Unit::Millimeter,
        10.,
        (0..5)
            .map(|i| centre(i, 10. + 4. * i as f64, 20.))
            .collect::<Result<_>>()?,
    )?;
    doc.write_changes(&[add(hole("through"))])?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let n = &b.topology().features[&id(7)];
    let mut origins = BTreeMap::<_, BTreeSet<_>>::new();
    for (input, _, out) in k.naming_history(b.shape(id(7)).expect("hole"))?.relations {
        if let (NamingInput::Hole { point, section }, Some(out)) = (input, out) {
            origins.entry(out).or_default().insert((point, section));
        }
    }
    let witness = |member| {
        let mut roots = origins.get(&member).cloned().unwrap_or_default();
        for face in &n.topology.adjacent_faces[&member] {
            roots.extend(origins.get(face).into_iter().flatten().copied());
        }
        roots
    };
    let mut split = 0;
    for (&name, set) in &n.bindings {
        if set.len() > 1 {
            let roots = witness(*set.first().expect("bound"));
            assert!(!roots.is_empty());
            for &member in set {
                assert_eq!(witness(member), roots);
            }
            assert_eq!(n.resolve_set(name, Selection::AllDescendants)?, set);
            assert_eq!(
                n.resolve(name).expect_err("ambiguous").to_string(),
                format!(
                    "unresolved topology reference: name {} ({}) resolves to {} entities \
                     under one; refusing to choose",
                    name.digest,
                    name.kind,
                    set.len()
                )
            );
            if name.kind == Kind::Face {
                assert_eq!(roots.len(), 1);
                split += 1;
            }
        }
    }
    assert_eq!(split, 4);
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn reversed_against_free_space() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut doc = model(&tmp.path().join("reversed.fcad"), "through")?;
    doc.write_changes(&[EditChange::SetHoleDirection {
        object: id(7),
        reversed: true,
    }])?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let report = b.report();
    b.release_all(&mut k);
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].kind, "kernel");
    assert_eq!(
        report.failed[0].message,
        format!(
            "Hole {}: geometry kernel failure: hole at point {} leaves no face in the result",
            id(7),
            centre(0, 10., 20.)?.id
        )
    );
    Ok(())
}

#[test]
fn measure_holes_and_compare_semantic_bindings() -> Result<()> {
    use std::fmt::Write;
    use std::time::Instant;
    if !available() {
        return Ok(());
    }
    let ctx = OperationContext::default();
    let mut table = String::from(
        "case\tvolume\txmin\txmax\tymin\tymax\tzmin\tzmax\t\
         faces\tedges\tvertices\tambiguous\tsolids\tnames\n",
    );
    for case in [
        "drill",
        "through",
        "counterbore",
        "countersink",
        "flat",
        "ten",
    ] {
        let root = tempfile::tempdir()?;
        let path = root.path().join("model.fcad");
        model(&path, case)?.close()?;
        let mut times = vec![];
        let mut first = None;
        for _ in 0..11 {
            let doc = Document::open_read_only(&path)?;
            let mut k = OcctKernel::new()?;
            let start = Instant::now();
            let b = rebuild_cold(&doc, &mut k, &ctx)?;
            times.push(start.elapsed());
            assert!(b.all_built(), "{:?}", b.report());
            let n = &b.topology().features[&id(7)];
            let h = b.shape(id(7)).expect("hole");
            let mut line = format!("{case}\t{:.12}", k.shape_stats(h)?.1);
            for v in [Vec3::X, Vec3::Y, Vec3::Z] {
                let [lo, hi] = k.projected_bounds(h, v)?;
                write!(line, "\t{lo:.12}\t{hi:.12}").expect("string");
            }
            for kind in [Kind::Face, Kind::Edge, Kind::Vertex] {
                write!(line, "\t{}", n.topology.entities(kind).count()).expect("string");
            }
            write!(line, "\t{}\t{}\t", n.ambiguous().count(), k.solid_count(h)?).expect("string");
            for (name, set) in &n.ancestry {
                let owner = b.topology().producer(&name.digest).expect("producer");
                let mut members: Vec<_> = set.iter().map(|h| n.entities[h].digest).collect();
                members.sort();
                write!(line, "{owner}:{}:{}=", name.kind, name.digest).expect("string");
                for digest in members {
                    write!(line, "{digest},").expect("string");
                }
                line.push(';');
            }
            if let Some(row) = &first {
                assert_eq!(row, &line);
            } else {
                first = Some(line);
            }
            b.release_all(&mut k);
        }
        writeln!(table, "{}", first.expect("measurement")).expect("string");
        times.sort();
        println!(
            "hole {case}: 11 cold rebuilds, median {:?}, range {:?} to {:?}",
            times[5], times[0], times[10]
        );
    }
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(Path::new(&dir).join("hole.tsv"))?.write_all(table.as_bytes())?;
    }
    Ok(())
}

#[test]
fn cache_and_names_ignore_storage_order_and_non_point_geometry() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let a = centre(0, 10., 20.)?;
    let b = centre(1, 40., 20.)?;
    let mut doc = plate(
        &root.path().join("order.fcad"),
        Unit::Millimeter,
        10.,
        vec![a.clone(), b],
    )?;
    doc.write_changes(&[add(hole("through"))])?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let old = rebuild_cold(&doc, &mut k, &ctx)?;
    let key = old.result_key(id(7)).expect("key");
    let names = signature(&old);
    old.release_all(&mut k);
    let mut guide = centre(4, 30., 20.)?;
    guide.construction = true;
    let circle = SketchCurve {
        projection: None,
        id: centre(5, 0., 0.)?.id,
        construction: false,
        geometry: SketchGeometry::Circle {
            center: Point2::new(30., 20.)?,
            radius: 2.,
        },
    };
    doc.write_changes(&[
        EditChange::RemoveCurve {
            sketch: id(6),
            curve: a.id,
        },
        EditChange::AddCurve {
            sketch: id(6),
            curve: circle,
        },
        EditChange::AddCurve {
            sketch: id(6),
            curve: guide,
        },
        EditChange::AddCurve {
            sketch: id(6),
            curve: a.clone(),
        },
    ])?;
    let changed = rebuild_cold(&doc, &mut k, &ctx)?;
    check(&changed, &mut k, 24000. - 180. * PI, 8)?;
    assert_eq!(changed.result_key(id(7)), Some(key));
    assert_eq!(signature(&changed), names);
    changed.release_all(&mut k);
    doc.write_changes(&[EditChange::SetCurveGeometry {
        sketch: id(6),
        curve: a.id,
        geometry: centre(0, 13., 21.)?.geometry,
    }])?;
    let moved = rebuild_cold(&doc, &mut k, &ctx)?;
    check(&moved, &mut k, 24000. - 180. * PI, 8)?;
    assert_ne!(moved.result_key(id(7)), Some(key));
    assert_eq!(signature(&moved), names);
    moved.release_all(&mut k);
    Ok(())
}
