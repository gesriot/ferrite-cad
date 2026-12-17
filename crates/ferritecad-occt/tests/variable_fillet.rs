// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/fillet_model.rs"]
mod fillet_model;
#[path = "support/measurement.rs"]
mod measurement;

use ferritecad_document::*;
use ferritecad_eval::{CacheOutcome, RebuildResult, rebuild_cached, rebuild_cold};
use ferritecad_kernel::{GeometryKernel, NamingOperation, OperationContext, SubShapeKind as Kind};
use ferritecad_occt::OcctKernel;
use ferritecad_topology::generative::{Name, generated};
use ferritecad_types::{Result, Unit};
use fillet_model::*;
use std::{collections::BTreeSet, f64::consts::PI, fmt::Write, path::Path};

fn model(
    path: &Path,
    case: &str,
    a: f64,
    b: f64,
    flip: bool,
) -> Result<(Document, EntityReference)> {
    let Stock {
        mut doc,
        edge,
        start,
        end,
    } = stock(path, Unit::Millimeter, case)?;
    doc.write_changes(&[add(
        edge,
        a,
        Some(variable(if flip { end } else { start }, b)),
    )])?;
    Ok((doc, edge))
}
fn names(b: &RebuildResult) -> BTreeSet<Name> {
    b.topology().features[&id(7)]
        .bindings
        .keys()
        .copied()
        .collect()
}
fn check(b: &RebuildResult, k: &mut OcctKernel, length: f64, a: f64, r: f64) -> Result<f64> {
    assert!(b.all_built(), "{:?}", b.report());
    let h = b.shape(id(7)).expect("rounded");
    assert!(k.is_valid(h)?);
    assert_eq!(k.solid_count(h)?, 1);
    let volume = k.shape_stats(h)?.1;
    let v = 24000. - volume;
    let expected = removed(length, a, r);
    assert!(
        (v / expected - 1.).abs() < 1e-6,
        "removed {v}, expected {expected}"
    );
    Ok(volume)
}
fn plate(case: &str, a: f64, r: f64, flip: bool) -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let (doc, edge) = model(&root.path().join("plate.fcad"), case, a, r, flip)?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let length = if case == "A" { 60. } else { 40. };
    check(&b, &mut k, length, a, r)?;
    let n = &b.topology().features[&id(7)];
    let face = n.resolve(generated(
        id(7),
        NamingOperation::Fillet,
        Name {
            kind: Kind::Edge,
            digest: edge.meaning.digest,
        },
        Kind::Face,
    ))?;
    let mut contacts = BTreeSet::new();
    for v in n.topology.entities(Kind::Vertex) {
        if n.topology.adjacent_faces[&v].contains(&face) {
            let p = k.vertex_point(v)?;
            let (s, x) = if case == "A" { (p.x, p.y) } else { (p.y, p.x) };
            let end = s > length / 2.;
            assert!((s - if end { length } else { 0. }).abs() < 1e-7);
            let radius = if end == flip { a } else { r };
            let top = (p.z - 10.).abs() < 1e-7;
            let (u, w) = if top { (x, 10. - p.z) } else { (10. - p.z, x) };
            assert!(
                (u - radius).abs() < 1e-7 && w.abs() < 1e-7,
                "{p:?} expected {radius}"
            );
            assert!(contacts.insert((end, top)));
        }
    }
    assert_eq!(contacts.len(), 4);
    b.release_all(&mut k);
    Ok(())
}
#[test]
fn long_edge_and_generated_face() -> Result<()> {
    plate("A", 1., 3., false)
}
#[test]
fn reverse_start_exchanges_the_end_contacts() -> Result<()> {
    plate("A", 1., 3., true)
}
#[test]
fn short_edge_and_generated_face() -> Result<()> {
    plate("B", 0.5, 4., false)
}
#[test]
fn equal_radii() -> Result<()> {
    plate("A", 2., 2., false)
}
#[test]
fn one_ulp_apart() -> Result<()> {
    plate("A", 2., 2f64.next_up(), false)
}

#[test]
fn open_arc_is_between_constant_rounds() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let (doc, _) = model(&root.path().join("arc.fcad"), "arc", 1., 2., false)?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let h = b.shape(id(7)).expect("rounded");
    assert_eq!(k.solid_count(h)?, 1);
    assert!(k.is_valid(h)?);
    let actual = 500. * PI - k.shape_stats(h)?.1;
    let constant = |r: f64| PI * ((10. - r) * (1. - PI / 4.) * r * r + r * r * r / 6.);
    assert!(constant(1.) < actual && actual < constant(2.), "{actual}");
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn cache_separates_end_values_and_start_meanings_but_preserves_names() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("plate.fcad");
    let Stock {
        mut doc,
        edge,
        start,
        end,
    } = stock(&path, Unit::Millimeter, "A")?;
    doc.write_changes(&[add(edge, 1., None)])?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let constant = rebuild_cold(&doc, &mut k, &ctx)?;
    let signature = names(&constant);
    check(&constant, &mut k, 60., 1., 1.)?;
    constant.release_all(&mut k);
    let mut cache = CacheStore::open(
        root.path().join("cache.sqlite"),
        doc.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    for (vertex, r) in [(start, 3.), (start, 2.), (end, 2.)] {
        doc.write_changes(&[EditChange::SetFilletVariable {
            object: id(7),
            variable: Some(variable(vertex, r)),
        }])?;
        doc.close()?;
        doc = Document::open(&path)?;
        let b = rebuild_cold(&doc, &mut k, &ctx)?;
        let v = check(&b, &mut k, 60., 1., r)?;
        assert_eq!(names(&b), signature);
        b.release_all(&mut k);
        for expected in [CacheOutcome::Miss, CacheOutcome::Hit] {
            let (b, events) = rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
            assert!(
                events
                    .iter()
                    .any(|e| e.feature == id(7) && e.outcome == expected),
                "{events:?}"
            );
            assert_eq!(names(&b), signature);
            assert!((check(&b, &mut k, 60., 1., r)? - v).abs() < 1e-7);
            b.release_all(&mut k);
        }
    }
    Ok(())
}

#[test]
fn measure_variable_fillet_and_compare_semantic_bindings() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut table = measurement::header();
    for (case, edge, a, r, flip) in [
        ("forward", "A", 1., 3., false),
        ("reverse", "A", 1., 3., true),
        ("short", "B", 0.5, 4., false),
        ("equal", "A", 2., 2., false),
        ("arc", "arc", 1., 2., false),
    ] {
        let path = root.path().join(format!("{case}.fcad"));
        model(&path, edge, a, r, flip)?.0.close()?;
        let mut first = None;
        for _ in 0..3 {
            let doc = Document::open_read_only(&path)?;
            let mut k = OcctKernel::new()?;
            let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
            assert!(b.all_built(), "{:?}", b.report());
            let line = measurement::row(case, &b, &mut k, id(7))?;
            if let Some(row) = &first {
                assert_eq!(row, &line);
            } else {
                first = Some(line);
            }
            b.release_all(&mut k);
        }
        writeln!(table, "{}", first.expect("measurement")).expect("string");
    }
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(Path::new(&dir).join("variable-fillet.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}

#[test]
fn touching_the_bottom_at_one_vertex_does_not_clip_the_round() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    for (case, r) in [("exact", 10.), ("ulp", 10f64.next_up())] {
        let (doc, _) = model(&root.path().join(format!("{case}.fcad")), "A", 1., r, false)?;
        let mut k = OcctKernel::new()?;
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        check(&b, &mut k, 60., 1., r)?;
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn measure_constant_and_variable_on_the_same_edge() -> Result<()> {
    use ferritecad_kernel::FilletRequest;
    use std::time::Instant;
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let Stock {
        doc, edge, start, ..
    } = stock(&root.path().join("edge.fcad"), Unit::Millimeter, "A")?;
    let ctx = OperationContext::default();
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let target = b.shape(id(3)).expect("blank");
    let n = &b.topology().features[&id(3)];
    let selected = n.resolve(Name {
        kind: Kind::Edge,
        digest: edge.meaning.digest,
    })?;
    let vertex = n.resolve(Name {
        kind: Kind::Vertex,
        digest: start.meaning.digest,
    })?;
    for end in [1., 3.] {
        let request = FilletRequest::new(target, &[selected], 1.)?;
        let request = if end == 1. {
            request
        } else {
            request.with_end_radius(vertex, end)?
        };
        let mut times = Vec::new();
        for _ in 0..11 {
            let now = Instant::now();
            let result = k.fillet_edges(&request, &ctx)?;
            times.push(now.elapsed());
            assert!((result.removed_volume / removed(60., 1., end) - 1.).abs() < 1e-6);
            k.release(result.shape);
        }
        times.sort();
        println!(
            "Fillet 1 to {end} mm: median {:?}, range {:?} to {:?}",
            times[5], times[0], times[10]
        );
    }
    b.release_all(&mut k);
    Ok(())
}
