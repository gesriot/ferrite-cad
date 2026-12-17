// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/helix_model.rs"]
mod helix_model;
use ferritecad_document::*;
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_kernel::{GeometryKernel, OperationContext, SubShapeKind as Kind};
use ferritecad_occt::OcctKernel;
use ferritecad_topology::generative::Name;
use ferritecad_types::{Result, Vec3};
use helix_model::*;
use std::{collections::BTreeSet, f64::consts::PI, path::Path};

fn available() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn check(b: &RebuildResult, k: &mut OcctKernel, volume: f64, faces: usize) -> Result<()> {
    assert!(b.all_built(), "{:?}", b.report());
    let h = b.shape(id(7)).expect("helix");
    assert!(k.is_valid(h)?);
    assert_eq!(k.solid_count(h)?, 1);
    let actual = k.shape_stats(h)?.1;
    assert!(
        (actual - volume).abs() < 1e-6 * volume,
        "{actual} vs {volume}"
    );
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

fn square(turns: f64) -> f64 {
    2. * PI * 2. * 2. * 10. * turns
}
fn thread() -> f64 {
    2. * PI * (1.8 * 1.2 / 2.) * ((9. + 9. + 10.2) / 3.) * 5.
}
fn add() -> f64 {
    PI * 9. * 9. * 12. + thread()
}
fn cut() -> f64 {
    PI * 12. * 12. * 20. - 2. * PI * (2. * 1.) * 11.5 * 2.
}

#[test]
fn one_turn() -> Result<()> {
    example("one", square(1.), 6)
}
#[test]
fn fractional_turn() -> Result<()> {
    example("fraction", square(2.5), 4 * 3 + 2)
}
#[test]
fn ten_turns() -> Result<()> {
    example("ten", square(10.), 4 * 10 + 2)
}
#[test]
fn spring() -> Result<()> {
    example("spring", 2. * PI * PI * 10. * 2.5, 3 + 2)
}
#[test]
fn triangular_thread() -> Result<()> {
    example("thread", thread(), 3 * 5 + 2)
}
#[test]
fn join_thread_at_cylindrical_wall() -> Result<()> {
    // Six wall patches, two cylinder caps, two exposed flanks per turn, two thread ends.
    example("add", add(), 6 + 2 + 2 * 5 + 2)
}
#[test]
fn cut_only_the_part_inside_the_wall() -> Result<()> {
    // Three wall patches, two cylinder caps, three groove faces per turn and two ends.
    example("cut", cut(), 3 + 2 + 3 * 2 + 2)
}
fn signature(b: &RebuildResult) -> BTreeSet<Name> {
    b.topology().features[&id(7)]
        .bindings
        .keys()
        .copied()
        .collect()
}

#[test]
fn equivalent_expressions_reopen_cached_names_and_volume() -> Result<()> {
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("test.fcad");
    let doc = model(&path, "one")?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let expected = signature(&b);
    let volume = square(1.);
    check(&b, &mut k, volume, 6)?;
    b.release_all(&mut k);
    doc.close()?;
    let mut doc = Document::open(&path)?;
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
        if hit == CacheOutcome::Hit {
            doc.write_changes(&[
                EditChange::SetExpressionText {
                    object: id(7),
                    slot: ExpressionSlot::HelixPitch,
                    source: "10 mm / 2".into(),
                },
                EditChange::SetExpressionText {
                    object: id(7),
                    slot: ExpressionSlot::HelixTurns,
                    source: "2 / 2".into(),
                },
            ])?;
        }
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
        NamingOperation::Helix,
        cap_root(id(7), end, Some(id(11))),
        Kind::Face,
    )
}

fn side(index: usize) -> Name {
    use ferritecad_kernel::NamingOperation;
    use ferritecad_topology::generative::{curve_root, generated};
    generated(
        id(7),
        NamingOperation::Helix,
        curve_root(id(7), curve(index), Some(id(11))),
        Kind::Face,
    )
}

fn quarter(case: &str, sense: f64, travel: f64) -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let doc = model(&tmp.path().join("model.fcad"), case)?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    check(&b, &mut k, square(0.25), 6)?;
    let n = &b.topology().features[&id(7)];
    for end in [false, true] {
        let face = n.resolve(cap(end))?;
        assert!((k.face_plane(face)?.2 - 2. * 2.).abs() < 1e-6);
        let mut corners = BTreeSet::new();
        for v in n.topology.entities(Kind::Vertex) {
            if !n.topology.adjacent_faces[&v].contains(&face) {
                continue;
            }
            let p = k.vertex_point(v)?;
            let (radial, normal, z) = if end {
                (sense * p.y, p.x, p.z - travel * 5. * 0.25)
            } else {
                (p.x, p.y, p.z)
            };
            assert!(normal.abs() < 1e-6, "{case}: {p:?}");
            assert!(((radial - 10.).abs() - 1.).abs() < 1e-6);
            assert!(((z - 1.).abs() - 1.).abs() < 1e-6);
            assert!(corners.insert((radial > 10., z > 1.)));
        }
        assert_eq!(corners.len(), 4);
    }
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn right_quarter_ends_on_positive_y() -> Result<()> {
    quarter("quarter", 1., 1.)
}

#[test]
fn left_quarter_ends_on_negative_y() -> Result<()> {
    quarter("left", -1., 1.)
}

#[test]
fn reversed_quarter_descends_to_negative_y() -> Result<()> {
    quarter("reverse", -1., -1.)
}

fn names_after(change: EditChange, turns: usize) -> Result<()> {
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut doc = model(&root.path().join("model.fcad"), "one")?;
    let mut k = OcctKernel::new()?;
    let mut cache = CacheStore::open(
        root.path().join("cache.sqlite"),
        doc.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    let ctx = OperationContext::default();
    let (b, _) = rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
    let old = signature(&b);
    b.release_all(&mut k);
    doc.write_changes(&[change])?;
    let (b, events) = rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
    assert!(
        events
            .iter()
            .any(|e| e.feature == id(7) && e.outcome == CacheOutcome::Miss),
        "{events:?}"
    );
    check(&b, &mut k, square(turns as f64), 4 * turns + 2)?;
    let new = signature(&b);
    let n = &b.topology().features[&id(7)];
    let mut faces = BTreeSet::from([n.resolve(cap(false))?, n.resolve(cap(true))?]);
    for i in 0..4 {
        let name = side(i);
        assert!(old.contains(&name));
        let members = n.resolve_set(name, Selection::AllDescendants)?;
        assert_eq!(members.len(), turns);
        assert_eq!(n.resolve(name).is_ok(), turns == 1);
        faces.extend(members);
    }
    assert_eq!(faces.len(), 4 * turns + 2);
    if turns == 1 {
        assert_eq!(old, new);
    } else {
        // A span split changes the incident sets. Only the two cap bindings
        // are still direct names. The four original sides survive as ancestors.
        let common: BTreeSet<_> = old.intersection(&new).copied().collect();
        assert_eq!(common, BTreeSet::from([cap(false), cap(true)]));
    }
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn pitch_keeps_names() -> Result<()> {
    names_after(
        EditChange::constant(id(7), ExpressionSlot::HelixPitch, 6.)?,
        1,
    )
}

#[test]
fn second_turn_changes_key_and_shares_side_names() -> Result<()> {
    names_after(
        EditChange::constant(id(7), ExpressionSlot::HelixTurns, 2.)?,
        2,
    )
}

#[test]
fn handedness_keeps_names() -> Result<()> {
    names_after(
        EditChange::SetHelixHandedness {
            object: id(7),
            left_handed: true,
        },
        1,
    )
}

#[test]
fn reverse_keeps_names() -> Result<()> {
    names_after(
        EditChange::SetReversed {
            object: id(7),
            reversed: true,
        },
        1,
    )
}

fn refused(sketch: Sketch, pitch: f64, reason: &str) -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut doc = base(
        &tmp.path().join("bad.fcad"),
        ferritecad_types::Unit::Millimeter,
        "one",
        sketch,
    )?;
    doc.write_changes(&[
        sweep("one")?,
        EditChange::constant(id(7), ExpressionSlot::HelixPitch, pitch)?,
        EditChange::constant(id(7), ExpressionSlot::HelixTurns, 2.)?,
    ])?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(b.shape(id(7)).is_none());
    assert_eq!(b.report().failed.len(), 1);
    assert_eq!(
        b.report().failed[0].message,
        format!("invalid input: Helix {} {reason}", id(7))
    );
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn overlapping_turns() -> Result<()> {
    refused(
        section("one")?,
        1.5,
        "profile must span less than one pitch along the axis",
    )
}

#[test]
fn touching_turns() -> Result<()> {
    refused(
        section("one")?,
        2.,
        "profile must span less than one pitch along the axis",
    )
}

#[test]
fn turns_closer_than_the_tolerance_touch() -> Result<()> {
    refused(
        section("one")?,
        2. + 1e-9,
        "profile must span less than one pitch along the axis",
    )
}

#[test]
fn section_within_the_tolerance_touches_the_axis() -> Result<()> {
    refused(
        ferritecad_fixtures::result_sets::rectangle(id(11), [1e-9, 0.], [2., 2.])?,
        5.,
        "profile touches or crosses the axis",
    )
}

/// An expression such as `0.9 / 0.3` exceeds a whole count by one ULP.
#[test]
fn turns_just_above_a_whole_count_split_evenly() -> Result<()> {
    if !available() {
        return Ok(());
    }
    for (whole, faces) in [(1_f64, 4 * 2 + 2), (3., 4 * 4 + 2)] {
        let turns = whole.next_up();
        let tmp = tempfile::tempdir()?;
        let mut doc = model(&tmp.path().join("model.fcad"), "one")?;
        doc.write_changes(&[EditChange::constant(
            id(7),
            ExpressionSlot::HelixTurns,
            turns,
        )?])?;
        let mut k = OcctKernel::new()?;
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        check(&b, &mut k, square(turns), faces)?;
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn clockwise_arc_reaches_axis_between_its_endpoints() -> Result<()> {
    let mut sketch = section("one")?;
    sketch.curves.truncate(2);
    sketch.curves[0].geometry = SketchGeometry::Arc {
        center: Point2::new(1., 0.)?,
        radius: 1.,
        start_angle: -PI / 2.,
        end_angle: -3. * PI / 2.,
    };
    sketch.curves[1].geometry = SketchGeometry::Line {
        start: Point2::new(1., 1.)?,
        end: Point2::new(1., -1.)?,
    };
    refused(sketch, 5., "profile touches or crosses the axis")
}

#[test]
fn circle_uses_its_full_axial_extent() -> Result<()> {
    refused(
        section("spring")?,
        2.,
        "profile must span less than one pitch along the axis",
    )
}

#[test]
fn touching_axis() -> Result<()> {
    refused(
        ferritecad_fixtures::result_sets::rectangle(id(11), [0., 0.], [2., 2.])?,
        5.,
        "profile touches or crosses the axis",
    )
}

#[test]
fn crossing_axis() -> Result<()> {
    refused(
        ferritecad_fixtures::result_sets::rectangle(id(11), [-1., 0.], [1., 2.])?,
        5.,
        "profile touches or crosses the axis",
    )
}

#[test]
fn fillet_on_named_lower_rim_survives_reopen() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("rim.fcad");
    let mut doc = model(&path, "one")?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let n = &b.topology().features[&id(7)];
    let faces = BTreeSet::from([n.resolve(cap(false))?, n.resolve(side(0))?]);
    let rim: Vec<_> = n
        .topology
        .adjacent_faces
        .iter()
        .filter(|(h, f)| h.kind() == Kind::Edge && **f == faces)
        .map(|(h, _)| n.entities[h])
        .collect();
    assert_eq!(rim.len(), 1);
    let edge = reference(&b, rim[0], EntityKind::Edge);
    b.release_all(&mut k);
    doc.write_changes(&[EditChange::AddFeature {
        object: id(8),
        body: id(2),
        name: None,
        feature: FeatureAddition::Fillet {
            edges: vec![edge],
            radius_mm: Expression::constant(0.2)?,
        },
    }])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let h = b.shape(id(8)).expect("fillet");
    let volume = k.shape_stats(h)?.1;
    assert!(volume > 0. && volume < square(1.));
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
fn measure_helix_and_compare_semantic_bindings() -> Result<()> {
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
    for (case, volume, faces) in [
        ("one", square(1.), 6),
        ("fraction", square(2.5), 4 * 3 + 2),
        ("ten", square(10.), 4 * 10 + 2),
        ("hundred", square(100.), 4 * 100 + 2),
        ("quarter", square(0.25), 6),
        ("left", square(0.25), 6),
        ("reverse", square(0.25), 6),
        ("thread", thread(), 3 * 5 + 2),
        ("add", add(), 6 + 2 + 2 * 5 + 2),
        ("cut", cut(), 3 + 2 + 3 * 2 + 2),
        ("spring", 2. * PI * PI * 10. * 2.5, 3 + 2),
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
            check(&b, &mut k, volume, faces)?;
            let n = &b.topology().features[&id(7)];
            let h = b.shape(id(7)).expect("helix");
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
            "helix {case}: 11 cold rebuilds, median {:?}, range {:?} to {:?}",
            times[5], times[0], times[10]
        );
    }
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(Path::new(&dir).join("helix.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}
