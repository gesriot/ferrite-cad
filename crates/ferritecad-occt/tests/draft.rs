// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/draft_model.rs"]
mod draft_model;
use draft_model::*;
use ferritecad_document::*;
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_kernel::{GeometryKernel, OperationContext, SubShapeKind as Kind};
use ferritecad_occt::OcctKernel;
use ferritecad_topology::generative::Name;
use ferritecad_types::{Result, Unit, Vec3};
use std::{collections::BTreeSet, f64::consts::PI, path::Path};

fn available() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn model(path: &Path, case: &str) -> Result<Document> {
    let Blank { mut doc, walls, .. } = stock(path, Unit::Millimeter, case == "cylinder")?;
    let selected = if case == "pair" {
        vec![walls[1], walls[3]]
    } else {
        walls
    };
    let offset = case == "offset";
    // A face datum on the bottom points out of the material.
    doc.write_changes(&[draft(
        selected,
        id(if offset { 5 } else { 6 }),
        !offset,
        five(),
    )])?;
    if offset {
        doc.write_changes(&[EditChange::constant(
            id(5),
            ExpressionSlot::DatumOffset,
            5.,
        )?])?;
    }
    Ok(doc)
}

fn check(b: &RebuildResult, k: &mut OcctKernel, volume: f64, faces: usize) -> Result<()> {
    assert!(b.all_built(), "{:?}", b.report());
    let h = b.shape(id(7)).expect("draft");
    assert!(k.is_valid(h)?);
    assert_eq!(k.solid_count(h)?, 1);
    let actual = k.shape_stats(h)?.1;
    assert!((actual - volume).abs() < 1e-7, "{actual} vs {volume}");
    assert_eq!(
        b.topology().features[&id(7)]
            .topology
            .entities(Kind::Face)
            .count(),
        faces
    );
    Ok(())
}

fn example(case: &str, expected: f64, faces: usize) -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let doc = model(&tmp.path().join("model.fcad"), case)?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    check(&b, &mut k, expected, faces)?;
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn four_walls_narrow_along_pull() -> Result<()> {
    example("plate", volume_at(5.), 6)
}

#[test]
fn offset_edit_moves_the_neutral_section() -> Result<()> {
    let u = 5. * 5f64.to_radians().tan();
    example(
        "offset",
        10. / 6. * ((60. + 2. * u) * (40. + 2. * u) + (60. - 2. * u) * (40. - 2. * u) + 4. * 2400.),
        6,
    )
}

#[test]
fn cylindrical_wall_becomes_a_frustum() -> Result<()> {
    let r = 10. - 10. * 5f64.to_radians().tan();
    example("cylinder", PI * 10. / 3. * (100. + 10. * r + r * r), 3)
}

#[test]
fn two_opposite_x_faces() -> Result<()> {
    example("pair", 400. * (60. - 10. * 5f64.to_radians().tan()), 6)
}

#[test]
fn perpendicular_face_reports_its_name() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let Blank { mut doc, top, .. } = stock(&tmp.path().join("bad.fcad"), Unit::Millimeter, false)?;
    let name = top.meaning.digest;
    doc.write_changes(&[draft(vec![top], id(1), false, five())])?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let report = b.report();
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].id, id(7));
    assert_eq!(report.failed[0].kind, "kernel");
    assert_eq!(
        report.failed[0].message,
        format!(
            "Draft {}: geometry kernel failure: drafting face {name}: could not recompute a face",
            id(7)
        )
    );
    b.release_all(&mut k);
    Ok(())
}

fn signature(b: &RebuildResult) -> BTreeSet<Name> {
    b.topology().features[&id(7)]
        .bindings
        .keys()
        .copied()
        .collect()
}

#[test]
fn cache_reopens_all_names_and_volume() -> Result<()> {
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("test.fcad");
    let doc = model(&path, "plate")?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let expected = signature(&b);
    let volume = volume_at(5.);
    check(&b, &mut k, volume, 6)?;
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
    check(&cold, &mut k, volume, 6)?;
    assert_eq!(signature(&cold), expected);
    cold.release_all(&mut k);
    for hit in [CacheOutcome::Miss, CacheOutcome::Hit] {
        let (b, events) = rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
        check(&b, &mut k, volume, 6)?;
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
fn measure_draft_and_compare_semantic_bindings() -> Result<()> {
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
    for case in ["plate", "offset", "cylinder", "pair"] {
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
            let h = b.shape(id(7)).expect("draft");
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
            "draft {case}: 11 cold rebuilds, median {:?}, range {:?} to {:?}",
            times[5], times[0], times[10]
        );
    }
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(Path::new(&dir).join("draft.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}

fn reference(b: &RebuildResult, n: Name, kind: EntityKind) -> EntityReference {
    EntityReference::new(ReferenceMeaning {
        producer: b.topology().producer(&n.digest).expect("owner"),
        digest: n.digest,
        kind,
        selection: Selection::One,
    })
}

#[test]
fn generated_walls_and_modified_caps_follow_native_history() -> Result<()> {
    use ferritecad_kernel::{NamingInput, NamingRelation};
    if !available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let Blank {
        mut doc,
        walls,
        top,
    } = stock(&dir.path().join("faces.fcad"), Unit::Millimeter, false)?;
    doc.write_changes(&[draft(walls.clone(), id(6), true, five())])?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let input = &b.topology().features[&id(3)];
    let output = &b.topology().features[&id(7)];
    let mut generated = 0;
    let mut modified = 0;
    for (src, relation, dest) in k.naming_history(b.shape(id(7)).expect("draft"))?.relations {
        let NamingInput::SubShape(src) = src else {
            unreachable!("single solid input")
        };
        if src.kind() != Kind::Face {
            continue;
        }
        let old = input.entities[&src];
        let is_wall = walls.iter().any(|f| f.meaning.digest == old.digest);
        if let Some(out) = dest {
            let new = output.entities[&out];
            if is_wall {
                assert_eq!(relation, NamingRelation::Generated);
                assert_ne!(old, new);
                assert_eq!(b.topology().producer(&new.digest), Some(id(7)));
                assert!(output.resolve(old).is_err());
                generated += 1;
            } else {
                assert_eq!(relation, NamingRelation::Modified);
                assert_eq!(old, new);
                assert_eq!(output.resolve(old)?, out);
                modified += 1;
            }
        }
    }
    assert_eq!((generated, modified), (4, 2));
    assert!(
        output
            .bindings
            .keys()
            .any(|n| n.digest == top.meaning.digest)
    );
    assert_eq!(output.ambiguous().count(), 0);
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn angle_changes_key_and_volume_but_keeps_all_names() -> Result<()> {
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut doc = model(&tmp.path().join("cache.fcad"), "plate")?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let mut cache = CacheStore::open(
        tmp.path().join("cache.sqlite"),
        doc.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    let (b, _) = rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
    let names = signature(&b);
    let key = b.result_key(id(7)).expect("original key");
    b.release_all(&mut k);
    doc.write_changes(&[EditChange::constant(
        id(7),
        ExpressionSlot::DraftAngle,
        3f64.to_radians(),
    )?])?;
    let (b, events) = rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
    assert_ne!(b.result_key(id(7)).expect("edited key"), key);
    assert!(
        events
            .iter()
            .any(|e| e.feature == id(7) && e.outcome == CacheOutcome::Miss)
    );
    assert_eq!(signature(&b), names);
    check(&b, &mut k, volume_at(3.), 6)?;
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn adding_faces_preserves_previous_tapers_and_reordering_preserves_key() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let Blank {
        mut doc, mut walls, ..
    } = stock(&tmp.path().join("more.fcad"), Unit::Millimeter, false)?;
    doc.write_changes(&[draft(vec![walls[1], walls[3]], id(1), false, five())])?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let original: Vec<_> = signature(&b)
        .into_iter()
        .filter(|n| n.kind == Kind::Face && b.topology().producer(&n.digest) == Some(id(7)))
        .collect();
    assert_eq!(original.len(), 2);
    b.release_all(&mut k);
    doc.write_changes(&[EditChange::SetFaces {
        object: id(7),
        faces: walls.clone(),
    }])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    check(&b, &mut k, volume_at(5.), 6)?;
    let names = signature(&b);
    for n in original {
        assert!(names.contains(&n));
    }
    let key = b.result_key(id(7)).expect("key");
    b.release_all(&mut k);
    walls.reverse();
    doc.write_changes(&[EditChange::SetFaces {
        object: id(7),
        faces: walls
            .into_iter()
            .map(|f| EntityReference::new(f.meaning))
            .collect(),
    }])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert_eq!(b.result_key(id(7)), Some(key));
    assert_eq!(signature(&b), names);
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn fillet_on_the_drafted_top_edge_survives_cold_open() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("rim.fcad");
    let Blank {
        mut doc,
        walls,
        top,
    } = stock(&path, Unit::Millimeter, false)?;
    doc.write_changes(&[draft(walls, id(1), false, five())])?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let n = &b.topology().features[&id(7)];
    let edge = n
        .topology
        .entities(Kind::Edge)
        .find(|e| {
            n.topology.adjacent_faces[e]
                .iter()
                .any(|f| n.entities[f].digest == top.meaning.digest)
        })
        .expect("top edge");
    let edge = reference(&b, n.entities[&edge], EntityKind::Edge);
    b.release_all(&mut k);
    doc.write_changes(&[EditChange::AddFeature {
        object: id(8),
        body: id(2),
        name: None,
        feature: FeatureAddition::Fillet {
            variable: None,
            edges: vec![edge],
            radius_mm: number(1.),
        },
    }])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let names = b.topology().features[&id(8)]
        .bindings
        .keys()
        .copied()
        .collect::<BTreeSet<_>>();
    let v = k.shape_stats(b.shape(id(8)).expect("round"))?.1;
    assert!(v < volume_at(5.));
    b.release_all(&mut k);
    doc.close()?;
    let doc = Document::open_read_only(&path)?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let h = b.shape(id(8)).expect("fillet");
    assert!(k.is_valid(h)?);
    assert_eq!(k.shape_stats(h)?.1, v);
    assert_eq!(
        b.topology().features[&id(8)]
            .bindings
            .keys()
            .copied()
            .collect::<BTreeSet<_>>(),
        names
    );
    b.release_all(&mut k);
    Ok(())
}

fn rounded(all: bool) -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let Blank {
        mut doc, mut walls, ..
    } = stock(&tmp.path().join("round.fcad"), Unit::Millimeter, false)?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let n = &b.topology().features[&id(3)];
    let edges: Vec<_> = n
        .topology
        .entities(Kind::Edge)
        .filter(|&edge| {
            k.pattern_axis(edge, false)
                .is_ok_and(|(_, dir)| dir.z.abs() > 0.99)
        })
        .map(|edge| reference(&b, n.entities[&edge], EntityKind::Edge))
        .collect();
    assert_eq!(edges.len(), 4);
    b.release_all(&mut k);
    doc.write_changes(&[EditChange::AddFeature {
        object: id(8),
        body: id(2),
        name: None,
        feature: FeatureAddition::Fillet {
            variable: None,
            edges,
            radius_mm: number(3.),
        },
    }])?;
    if all {
        let b = rebuild_cold(&doc, &mut k, &ctx)?;
        let n = &b.topology().features[&id(8)];
        for f in n.topology.entities(Kind::Face) {
            if b.topology().producer(&n.entities[&f].digest) == Some(id(8)) {
                walls.push(reference(&b, n.entities[&f], EntityKind::Face));
            }
        }
        assert_eq!(walls.len(), 8);
        b.release_all(&mut k);
    }
    doc.write_changes(&[draft(walls, id(1), false, five())])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    check(&b, &mut k, 23078.4025058819, 10)?;
    let n = &b.topology().features[&id(7)];
    assert_eq!(
        n.topology
            .entities(Kind::Face)
            .filter(|f| b.topology().producer(&n.entities[f].digest) == Some(id(7)))
            .count(),
        8
    );
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn draft_propagates_from_flat_faces_to_rounds() -> Result<()> {
    rounded(false)
}

#[test]
fn explicitly_drafting_all_rounds_gives_the_same_solid() -> Result<()> {
    rounded(true)
}
