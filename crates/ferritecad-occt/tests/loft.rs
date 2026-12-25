// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/loft_model.rs"]
mod loft_model;
use ferritecad_document::*;
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_kernel::{GeometryKernel, OperationContext, SubShapeKind as Kind};
use ferritecad_occt::OcctKernel;
use ferritecad_topology::generative::Name;
use ferritecad_types::{Result, Vec3};
use loft_model::*;
use std::{collections::BTreeSet, f64::consts::PI, path::Path};

fn available() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn check(b: &RebuildResult, k: &mut OcctKernel, volume: f64, faces: usize) -> Result<()> {
    assert!(b.all_built(), "{:?}", b.report());
    let h = b.shape(id(7)).expect("loft");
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
fn ruled_pyramid() -> Result<()> {
    example("linear", 30. / 3. * (400. + 100. + 200.), 6)
}
#[test]
fn smooth_pyramid() -> Result<()> {
    example("pyramid", 7000., 6)
}
#[test]
fn circular_sections() -> Result<()> {
    example("cone", 3500. * PI / 3., 3)
}
#[test]
fn ruled_waist() -> Result<()> {
    example("ruled", 2. * 10. / 3. * (400. + 100. + 200.), 10)
}
#[test]
fn smooth_waist() -> Result<()> {
    example("smooth", 3733.333333333335, 6)
}
#[test]
fn divided_edge() -> Result<()> {
    example("round", 7161.905278421114, 7)
}
#[test]
fn inclined_cap() -> Result<()> {
    example("tilt", 4488.033871712586, 6)
}
#[test]
fn turned_square() -> Result<()> {
    example("turn", 4276.142374915397, 6)
}
#[test]
fn cut_through_plate() -> Result<()> {
    example("cut", 24000. - 10. / 3. * (400. + 100. + 200.), 10)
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
    let doc = model(&path, "linear")?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let expected = signature(&b);
    let volume = 7000.;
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

fn many_sections(path: &Path, ruled: bool) -> Result<Document> {
    use ferritecad_types::Transform;
    let mut doc = Document::create(path)?;
    let mut changes = Vec::new();
    let profiles: Vec<_> = (50..70).step_by(2).collect();
    for (i, &n) in profiles.iter().enumerate() {
        let radius = 10. - 0.5 * i as f64;
        let point = |j: usize| {
            let a = 2. * PI * (j % 32) as f64 / 32.;
            Point2::new(radius * a.cos(), radius * a.sin())
        };
        let mut shape = Sketch {
            plane: id(n + 1),
            curves: vec![],
            constraints: vec![],
        };
        for j in 0..32 {
            shape.curves.push(SketchCurve {
                projection: None,
                id: curve(n, j),
                construction: false,
                geometry: SketchGeometry::Line {
                    start: point(j)?,
                    end: point(j + 1)?,
                },
            });
        }
        changes.extend(section(n, 5. * i as f64, Transform::IDENTITY, shape)?);
    }
    changes.push(loft(&profiles, ruled, SolidOperation::NewBody));
    doc.write_changes(&changes)?;
    Ok(doc)
}

#[test]
fn measure_loft_and_compare_semantic_bindings() -> Result<()> {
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
        "linear",
        "pyramid",
        "cone",
        "ruled",
        "smooth",
        "round",
        "tilt",
        "turn",
        "cut",
        "order",
        "many-smooth",
        "many-ruled",
    ] {
        let root = tempfile::tempdir()?;
        let path = root.path().join("model.fcad");
        match case {
            "many-ruled" => many_sections(&path, true)?,
            "many-smooth" => many_sections(&path, false)?,
            _ => model(&path, case)?,
        }
        .close()?;
        let mut times = vec![];
        let mut first = None;
        for _ in 0..11 {
            let doc = Document::open_read_only(&path)?;
            let mut k = OcctKernel::new()?;
            let start = Instant::now();
            let b = rebuild_cold(&doc, &mut k, &ctx)?;
            times.push(start.elapsed());
            assert!(b.all_built(), "{:?}", b.report());
            if case.starts_with("many-") {
                let faces = if case == "many-ruled" { 290 } else { 34 };
                check(&b, &mut k, 8673.715716837065, faces)?;
            }
            let n = &b.topology().features[&id(7)];
            let h = b.shape(id(7)).expect("loft");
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
            "loft {case}: 11 cold rebuilds, median {:?}, range {:?} to {:?}",
            times[5], times[0], times[10]
        );
    }
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(Path::new(&dir).join("loft.tsv"))?.write_all(table.as_bytes())?;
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

fn cap(end: bool) -> Name {
    use ferritecad_kernel::NamingOperation;
    use ferritecad_topology::generative::{cap_root, generated};
    generated(
        id(7),
        NamingOperation::Loft,
        cap_root(id(7), end, Some(id(if end { 11 } else { 31 }))),
        Kind::Face,
    )
}

fn side(section: usize, index: usize) -> Name {
    use ferritecad_kernel::NamingOperation;
    use ferritecad_topology::generative::{curve_root, generated};
    generated(
        id(7),
        NamingOperation::Loft,
        curve_root(id(7), curve(section, index), Some(id(section + 1))),
        Kind::Face,
    )
}

#[test]
fn cap_names_follow_section_order_and_not_uuid_order() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let doc = model(&tmp.path().join("caps.fcad"), "linear")?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let n = &b.topology().features[&id(7)];
    for (end, z, area) in [(false, 0., 400.), (true, 30., 100.)] {
        let (origin, _, actual) = k.face_plane(n.resolve(cap(end))?)?;
        assert!((origin[2] - z).abs() < 1e-9);
        assert!((actual - area).abs() < 1e-8);
    }
    for i in 0..4 {
        assert_eq!(n.resolve(side(30, i))?, n.resolve(side(10, i))?);
    }
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn compatibility_keeps_all_sources_of_split_faces() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let doc = model(&tmp.path().join("round.fcad"), "round")?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let n = &b.topology().features[&id(7)];
    let mut faces = BTreeSet::new();
    for (i, count) in [1, 2, 1, 1].into_iter().enumerate() {
        let set = n.resolve_set(side(30, i), Selection::AllDescendants)?;
        assert_eq!(set.len(), count);
        assert_eq!(n.resolve(side(30, i)).is_ok(), count == 1);
        faces.extend(set.iter().copied());
    }
    assert_eq!(faces.len(), 5);
    assert_eq!(
        n.resolve_set(side(10, 0), Selection::AllDescendants)?,
        &faces
    );
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn fillet_on_named_lower_rim_survives_reopen() -> Result<()> {
    rim_fillet(false)
}

#[test]
fn variable_fillet_on_named_lower_rim_survives_reopen() -> Result<()> {
    rim_fillet(true)
}

fn rim_fillet(vary: bool) -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("rim.fcad");
    let mut doc = model(&path, "linear")?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let n = &b.topology().features[&id(7)];
    let faces = BTreeSet::from([n.resolve(cap(false))?, n.resolve(side(30, 0))?]);
    let rim: Vec<_> = n
        .topology
        .adjacent_faces
        .iter()
        .filter(|(h, f)| h.kind() == Kind::Edge && **f == faces)
        .map(|(h, _)| n.entities[h])
        .collect();
    assert_eq!(rim.len(), 1);
    let edge = reference(&b, rim[0], EntityKind::Edge);
    let variable = if vary {
        let wall = n.resolve(side(30, 3))?;
        let vertex = n
            .topology
            .entities(Kind::Vertex)
            .find(|v| {
                let incident = &n.topology.adjacent_faces[v];
                faces.is_subset(incident) && incident.contains(&wall)
            })
            .expect("lower corner");
        Some(VariableFillet {
            start: reference(&b, n.entities[&vertex], EntityKind::Vertex),
            end_radius_mm: Expression::constant(0.5)?,
        })
    } else {
        None
    };
    b.release_all(&mut k);
    doc.write_changes(&[EditChange::AddFeature {
        object: id(8),
        body: id(2),
        name: None,
        feature: FeatureAddition::Fillet {
            variable,
            edges: vec![edge],
            radius_mm: Expression::constant(1.)?,
        },
    }])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let h = b.shape(id(8)).expect("fillet");
    let volume = k.shape_stats(h)?.1;
    assert!(volume > 6900. && volume < 7000.);
    if vary {
        // The wall moves in 5 mm over a height of 30. A round of radius r
        // removes the two tangent triangles less the sector at the centre.
        let angle = 6f64.atan();
        let area = 1. / (angle / 2.).tan() - (PI - angle) / 2.;
        // Below the greatest possible contact height 2r, at least this
        // much of the rim remains between the two sloping end walls.
        let span = 20. - 2. * 2. / 6.;
        let removed = 30. / 3. * (400. + 200. + 100.) - volume;
        assert!(
            span * 0.5 * 0.5 * area < removed && removed < 20. * area,
            "{removed}"
        );
    }
    let names = b.topology().features[&id(8)].bindings.clone();
    b.release_all(&mut k);
    doc.close()?;
    let mut cold = OcctKernel::new()?;
    let b = rebuild_cold(&Document::open(&path)?, &mut cold, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let h = b.shape(id(8)).expect("fillet");
    assert!(cold.is_valid(h)?);
    assert_eq!(cold.shape_stats(h)?.1, volume);
    assert!(
        names
            .keys()
            .eq(b.topology().features[&id(8)].bindings.keys())
    );
    b.release_all(&mut cold);
    Ok(())
}
#[test]
fn ruled_changes_archive_key_and_span_names_but_keeps_both_caps() -> Result<()> {
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut doc = model(&tmp.path().join("cache.fcad"), "smooth")?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let mut cache = CacheStore::open(
        tmp.path().join("cache.sqlite"),
        doc.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    let (b, _) = rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
    check(&b, &mut k, 3733.333333333335, 6)?;
    let names = signature(&b);
    for section in [30, 20, 10] {
        for i in 0..4 {
            b.topology().features[&id(7)].resolve(side(section, i))?;
        }
    }
    let key = b.result_key(id(7)).expect("original key");
    b.release_all(&mut k);
    doc.write_changes(&[EditChange::SetLoftRuled {
        object: id(7),
        ruled: true,
    }])?;
    let (b, events) = rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
    assert_ne!(b.result_key(id(7)).expect("edited key"), key);
    assert!(
        events
            .iter()
            .any(|e| e.feature == id(7) && e.outcome == CacheOutcome::Miss)
    );
    check(&b, &mut k, 14000. / 3., 10)?;
    let after = signature(&b);
    for end in [false, true] {
        assert!(names.contains(&cap(end)) && after.contains(&cap(end)));
    }
    let n = &b.topology().features[&id(7)];
    for i in 0..4 {
        let pair = n.resolve_set(side(20, i), Selection::AllDescendants)?;
        assert_eq!(pair.len(), 2);
        for section in [30, 10] {
            assert_eq!(
                pair,
                n.resolve_set(side(section, i), Selection::AllDescendants)?
            );
        }
    }
    assert_ne!(after, names);
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn changing_section_size_keeps_all_names() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut doc = model(&tmp.path().join("resize.fcad"), "linear")?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let names = signature(&b);
    b.release_all(&mut k);
    let changes: Vec<_> = square(10, 12.)?
        .curves
        .into_iter()
        .enumerate()
        .map(|(i, c)| EditChange::SetCurveGeometry {
            sketch: id(10),
            curve: curve(10, i),
            geometry: c.geometry,
        })
        .collect();
    doc.write_changes(&changes)?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    check(&b, &mut k, 30. / 3. * (400. + 240. + 144.), 6)?;
    assert_eq!(signature(&b), names);
    b.release_all(&mut k);
    Ok(())
}

#[path = "loft/planar.rs"]
mod planar;
