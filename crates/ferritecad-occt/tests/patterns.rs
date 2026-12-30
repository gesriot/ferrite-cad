// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/pattern_model.rs"]
mod pattern_model;
use ferritecad_document::*;
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_kernel::{GeometryKernel, NamingInput, OperationContext, SubShapeKind as Kind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ErrorKind, Point3, Result, Transform};
use pattern_model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::{PI, TAU};

fn available() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn check(b: &RebuildResult, k: &mut OcctKernel, volume: f64, counts: (usize, usize)) -> Result<()> {
    assert!(b.all_built(), "{:?}", b.report());
    let h = b.shape(id(8)).expect("pattern");
    assert!(k.is_valid(h)?);
    assert_eq!(k.solid_count(h)?, 1);
    let v = k.shape_stats(h)?.1;
    assert!((v - volume).abs() < 1e-7, "{v} vs {volume}");
    let t = b.topology();
    let named = &t.features[&id(8)];
    let history = k.naming_history(h)?;
    let mut provenance = BTreeMap::<_, BTreeSet<_>>::new();
    for (input, _, dest) in &history.relations {
        if let (NamingInput::Instance { source, index }, Some(out)) = (input, dest) {
            provenance
                .entry(*out)
                .or_default()
                .insert((*index, *source));
        }
    }
    // Include the provenance of incident faces for new intersection boundaries.
    let origins = |entity| {
        let mut roots = provenance.get(&entity).cloned().unwrap_or_default();
        for face in &named.topology.adjacent_faces[&entity] {
            roots.extend(provenance.get(face).into_iter().flatten().copied());
        }
        roots
    };
    for (name, set) in &named.bindings {
        let first = *set.first().expect("bound");
        if provenance.contains_key(&first) {
            assert_eq!(t.producer(&name.digest), Some(id(8)));
        }
        if set.len() > 1 {
            let same = origins(first);
            assert!(!same.is_empty());
            for member in set {
                assert_eq!(
                    provenance.get(member),
                    provenance.get(&first),
                    "one source in one copy"
                );
                assert_eq!(origins(*member), same);
            }
            assert_eq!(named.resolve_set(*name, Selection::AllDescendants)?, set);
            assert_eq!(
                named.resolve(*name).expect_err("ambiguous").to_string(),
                format!(
                    "unresolved topology reference: name {} ({}) resolves to 2 entities \
                     under one; refusing to choose",
                    name.digest, name.kind
                )
            );
        }
    }
    assert_eq!((named.entities.len(), named.bindings.len()), counts);
    Ok(())
}

#[test]
fn row_names_each_copy_separately() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut doc = plate(&root.path().join("row.fcad"), 60.)?;
    doc.write_changes(&[row(5., 10.)?])?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    check(&b, &mut k, 24000. - 450. * PI, (56, 56))
}

#[test]
fn overlapping_holes_keep_every_indistinguishable_descendant() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut doc = plate(&root.path().join("slot.fcad"), 60.)?;
    doc.write_changes(&[row(5., 4.)?])?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let lens = 18. * (2.0_f64 / 3.).acos() - 4. * 5.0_f64.sqrt();
    check(&b, &mut k, 24000. - 10. * (45. * PI - 4. * lens), (80, 56))?;
    let names = &b.topology().features[&id(8)];
    for (kind, pairs) in [(Kind::Face, 4), (Kind::Edge, 12), (Kind::Vertex, 8)] {
        assert_eq!(
            names
                .ambiguous()
                .filter(|(n, size, _)| n.kind == kind && *size == 2)
                .count(),
            pairs
        );
    }
    let (edge, _, _) = names
        .ambiguous()
        .find(|(n, _, _)| n.kind == Kind::Edge)
        .expect("edge pair");
    let r = EntityReference::new(ReferenceMeaning {
        kind: EntityKind::Edge,
        producer: id(8),
        digest: edge.digest,
        selection: Selection::AllDescendants,
    });
    assert_eq!(
        b.topology()
            .resolve(EntityKind::Edge, id(9), id(8), &[r])?
            .len(),
        2
    );
    b.release_all(&mut k);
    doc.write_changes(&[add(
        9,
        FeatureAddition::Fillet {
            variable: None,
            edges: vec![r],
            radius_mm: Expression::constant(0.1)?,
        },
    )])?;
    let next = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    match next.status(id(9)).expect("fillet") {
        ferritecad_eval::RebuildStatus::Failed { error } => {
            assert_eq!(error.kind(), ErrorKind::Kernel, "{error}")
        }
        ferritecad_eval::RebuildStatus::Built => {
            assert!(k.is_valid(next.shape(id(9)).expect("rounded"))?)
        }
        other => {
            return Err(ferritecad_types::CadError::input(format!(
                "unexpected {other:?}"
            )));
        }
    }
    Ok(())
}

use ferritecad_fixtures::{
    datum_planes::{circle, sweep_face},
    result_sets::{extrusion, rectangle},
};
use ferritecad_types::{StableEntityId, Vec3};
use std::path::Path;

fn disk(path: &Path, span: f64) -> Result<Document> {
    let mut doc = Document::create(path)?;
    base(&mut doc, circle(id(1), [0., 0.], 30.)?, 5.)?;
    drill(&mut doc, [20., 0.], 2.)?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let cylinder = &b.topology().features[&id(3)];
    let rim = cylinder
        .topology
        .entities(Kind::Edge)
        .find(|e| k.pattern_axis(*e, false).is_err() && k.pattern_axis(*e, true).is_ok())
        .expect("outer disk circle");
    let reference = EntityReference::new(ReferenceMeaning {
        kind: EntityKind::Edge,
        producer: id(3),
        digest: cylinder.entities[&rim].digest,
        selection: Selection::One,
    });
    b.release_all(&mut k);
    doc.write_changes(&[pattern(
        PatternTransform::Circular {
            axis: PatternAxis::Edge { reference },
            reversed: false,
            count: Expression::constant(6.)?,
            angle: Expression::constant(span)?,
        },
        PatternSource::Features {
            features: vec![id(6)],
        },
    )])?;
    Ok(doc)
}

fn mirror(path: &Path, whole: bool) -> Result<Document> {
    let mut doc;
    let (plane, source) = if whole {
        doc = plate(path, 30.)?;
        let mut k = OcctKernel::new()?;
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        let face = sweep_face(
            &b,
            &mut k,
            id(3),
            NamingInput::Curve(StableEntityId::from_bytes(id(401).to_bytes())?),
        )?;
        b.release_all(&mut k);
        (
            DatumPlane::Face {
                result: id(6),
                face,
                offset_mm: Expression::constant(0.)?,
            },
            PatternSource::Body,
        )
    } else {
        doc = Document::create(path)?;
        base(&mut doc, rectangle(id(1), [0., 0.], [60., 40.])?, 10.)?;
        let vertices = [
            (5., 5.),
            (15., 5.),
            (15., 9.),
            (9., 9.),
            (9., 15.),
            (5., 15.),
        ];
        let mut l = Sketch {
            plane: id(10),
            curves: vec![],
            constraints: vec![],
        };
        for (i, (x, y)) in vertices.iter().copied().enumerate() {
            let (u, v) = vertices[(i + 1) % vertices.len()];
            l.curves.push(SketchCurve {
                projection: None,
                id: StableEntityId::new(),
                construction: false,
                geometry: SketchGeometry::Line {
                    start: Point2::new(x, y)?,
                    end: Point2::new(u, v)?,
                },
            });
        }
        doc.write_changes(&[
            EditChange::AddDatumPlane {
                object: id(10),
                name: None,
                plane: DatumPlane::Offset {
                    from: id(1),
                    distance_mm: Expression::constant(10.)?,
                },
            },
            sketch(5, l)?,
            add(6, extrusion(id(5), SolidOperation::Add, 5.)?),
        ])?;
        (
            DatumPlane::Fixed {
                placement: Transform::from_rows([
                    [0., 0., 1., 30.],
                    [1., 0., 0., 0.],
                    [0., 1., 0., 0.],
                ])?,
            },
            PatternSource::Features {
                features: vec![id(6)],
            },
        )
    };
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(7),
            name: None,
            plane,
        },
        pattern(
            PatternTransform::Mirror {
                plane: PatternPlane::Datum { object: id(7) },
            },
            source,
        ),
    ])?;
    Ok(doc)
}

#[test]
fn circular_edge_spans_one_turn_without_repeating_the_original() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let doc = disk(&root.path().join("disk.fcad"), TAU)?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    check(&b, &mut k, 4380. * PI, (44, 44))
}

#[test]
fn partial_span_includes_the_last_position() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let doc = disk(&root.path().join("half.fcad"), PI)?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    check(&b, &mut k, 4380. * PI, (44, 44))?;
    let named = &b.topology().features[&id(8)];
    let mut centres = vec![];
    for f in named.topology.entities(Kind::Face) {
        if let ferritecad_kernel::FaceSurface::Cylinder { radius } = k.face_surface(f)?
            && (radius - 2.).abs() < 1e-8
        {
            centres.push(k.cylinder_axis(f)?.0);
        }
    }
    assert_eq!(centres.len(), 6);
    assert!(
        centres
            .iter()
            .any(|p| (p[0] + 20.).abs() < 1e-7 && p[1].abs() < 1e-7)
    );
    Ok(())
}

#[test]
fn mirrored_boss_reflects_the_reentrant_corner() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let doc = mirror(&root.path().join("boss.fcad"), false)?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    check(&b, &mut k, 24000. + 2. * 64. * 5., (100, 100))?;
    let t = &b.topology().features[&id(8)].topology;
    let reflected = Point3::new(51., 9., 15.)?;
    assert!(
        t.entities(Kind::Vertex)
            .any(|v| k.vertex_point(v).ok() == Some(reflected))
    );
    Ok(())
}

#[test]
fn mirrored_half_fuses_across_the_support_face() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let doc = mirror(&root.path().join("body.fcad"), true)?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    check(&b, &mut k, 24000. - 180. * PI, (54, 54))
}

#[test]
fn edge_half_hole_counts_but_the_two_outer_tools_leave_no_face() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut doc = plate(&root.path().join("outside.fcad"), 60.)?;
    // Positions 0..5 contribute the entire geometry of the eight-position run.
    doc.write_changes(&[row(6., 10.)?])?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    check(&b, &mut k, 24000. - 495. * PI, (68, 68))?;
    b.release_all(&mut k);
    doc.write_changes(&[EditChange::constant(
        id(8),
        ExpressionSlot::PatternCount,
        8.,
    )?])?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let Some(ferritecad_eval::RebuildStatus::Failed { error }) = b.status(id(8)) else {
        return Err(ferritecad_types::CadError::input(format!(
            "expected outside tools to fail: {:?}",
            b.report()
        )));
    };
    assert_eq!(error.kind(), ErrorKind::Kernel);
    assert!(
        error
            .to_string()
            .ends_with("instances 6 and 7 of 8 leave no face in the result"),
        "{error}"
    );
    assert!(b.shape(id(8)).is_none());
    Ok(())
}

fn linear(path: &Path, count: f64, pitch: f64) -> Result<Document> {
    let mut d = plate(path, 60.)?;
    d.write_changes(&[row(count, pitch)?])?;
    Ok(d)
}

#[test]
fn restore_keeps_all_names_and_an_original_tool_can_be_recovered_on_a_pattern_miss() -> Result<()> {
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("cache.fcad");
    linear(&path, 5., 10.)?.close()?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let mut doc = Document::open(&path)?;
    let mut cache = CacheStore::open(
        root.path().join("cache.sqlite"),
        doc.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    for count in [5, 3] {
        if count == 3 {
            doc.write_changes(&[EditChange::constant(
                id(8),
                ExpressionSlot::PatternCount,
                3.,
            )?])?;
        }
        let cold = rebuild_cold(&doc, &mut k, &ctx)?;
        let signature = |b: &RebuildResult| {
            b.topology().features[&id(8)]
                .bindings
                .keys()
                .copied()
                .collect::<BTreeSet<_>>()
        };
        let expected = signature(&cold);
        cold.release_all(&mut k);
        for outcome in [CacheOutcome::Miss, CacheOutcome::Hit] {
            let (b, events) = rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
            assert!(b.all_built(), "{:?}", b.report());
            assert_eq!(signature(&b), expected);
            let volume = k.shape_stats(b.shape(id(8)).expect("pattern"))?.1;
            assert!((volume - (24000. - f64::from(count) * 90. * PI)).abs() < 1e-7);
            assert!(
                events
                    .iter()
                    .any(|e| e.feature == id(8) && e.outcome == outcome),
                "{events:?}"
            );
            if count == 3 {
                assert!(
                    events
                        .iter()
                        .any(|e| e.feature == id(6) && e.outcome == CacheOutcome::Hit)
                );
            }
            b.release_all(&mut k);
        }
    }
    Ok(())
}

fn copy_names(
    b: &RebuildResult,
    k: &mut OcctKernel,
    index: u16,
) -> Result<BTreeSet<ferritecad_topology::generative::Name>> {
    let n = &b.topology().features[&id(8)];
    let history = k.naming_history(n.shape().expect("pattern"))?;
    let output: BTreeSet<_> = history
        .relations
        .iter()
        .filter_map(|(input, _, dest)| {
            matches!(input,NamingInput::Instance{index:i,..} if *i==index)
                .then_some(*dest)
                .flatten()
        })
        .map(|entity| n.entities[&entity])
        .collect();
    assert!(!output.is_empty());
    Ok(output)
}

#[test]
fn fillet_on_second_instance_survives_reducing_count_and_cold_open() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("round.fcad");
    let mut doc = linear(&path, 5., 10.)?;
    let ctx = OperationContext::default();
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let copies = [copy_names(&b, &mut k, 1)?, copy_names(&b, &mut k, 2)?];
    assert!(copies[0].is_disjoint(&copies[1]));
    let n = &b.topology().features[&id(8)];
    let rim = copies[1]
        .iter()
        .find(|name| {
            name.kind == Kind::Edge
                && k.pattern_axis(n.resolve(**name).expect("unique"), false)
                    .is_err()
        })
        .expect("circle");
    let edge = EntityReference::new(ReferenceMeaning {
        producer: id(8),
        kind: EntityKind::Edge,
        selection: Selection::One,
        digest: rim.digest,
    });
    b.release_all(&mut k);
    doc.write_changes(&[add(
        9,
        FeatureAddition::Fillet {
            variable: None,
            edges: vec![edge],
            radius_mm: Expression::constant(0.5)?,
        },
    )])?;
    for count in [5, 3] {
        if count == 3 {
            doc.write_changes(&[EditChange::constant(
                id(8),
                ExpressionSlot::PatternCount,
                3.,
            )?])?;
        }
        doc.close()?;
        doc = Document::open(&path)?;
        let b = rebuild_cold(&doc, &mut k, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        assert_eq!(
            copies,
            [copy_names(&b, &mut k, 1)?, copy_names(&b, &mut k, 2)?]
        );
        assert!(k.is_valid(b.shape(id(9)).expect("fillet"))?);
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn source_radius_changes_geometry_without_changing_copy_names() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut doc = linear(&root.path().join("radius.fcad"), 5., 10.)?;
    let ctx = OperationContext::default();
    let mut k = OcctKernel::new()?;
    let a = rebuild_cold(&doc, &mut k, &ctx)?;
    doc.write_changes(&[EditChange::SetCurveGeometry {
        sketch: id(5),
        curve: StableEntityId::from_bytes(id(500).to_bytes())?,
        geometry: SketchGeometry::Circle {
            center: Point2::new(10., 20.)?,
            radius: 2.,
        },
    }])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    check(&b, &mut k, 24000. - 5. * 40. * PI, (56, 56))?;
    assert!(
        a.topology().features[&id(8)]
            .bindings
            .keys()
            .eq(b.topology().features[&id(8)].bindings.keys())
    );
    Ok(())
}

#[test]
fn changing_an_earlier_drill_end_leaves_later_copy_meanings_unchanged() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut doc = plate(&root.path().join("earlier.fcad"), 60.)?;
    doc.write_changes(&[
        sketch(11, circle(id(1), [10., 8.], 2.)?)?,
        add(12, extrusion(id(11), SolidOperation::Cut, 11.)?),
        pattern(
            PatternTransform::Linear {
                second: None,
                direction: PatternDirection::Vector {
                    x: 1.,
                    y: 0.,
                    z: 0.,
                },
                reversed: false,
                count: Expression::constant(5.)?,
                spacing_mm: Expression::constant(10.)?,
            },
            PatternSource::Features {
                features: vec![id(12)],
            },
        ),
    ])?;
    let ctx = OperationContext::default();
    let mut k = OcctKernel::new()?;
    let a = rebuild_cold(&doc, &mut k, &ctx)?;
    doc.write_changes(&[EditChange::SetEndCondition {
        object: id(6),
        end_condition: EndCondition::Blind {
            distance: Expression::constant(5.)?,
        },
    }])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert!(a.all_built() && b.all_built(), "{:?}", b.report());
    for i in 1..=4 {
        assert_eq!(copy_names(&a, &mut k, i)?, copy_names(&b, &mut k, i)?);
    }
    Ok(())
}

#[test]
fn measure_patterns_and_compare_semantic_bindings() -> Result<()> {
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
    for case in ["linear", "circular", "boss", "body", "edge", "overlap"] {
        let root = tempfile::tempdir()?;
        let path = root.path().join("model.fcad");
        match case {
            "linear" => linear(&path, 5., 10.)?,
            "circular" => disk(&path, TAU)?,
            "boss" => mirror(&path, false)?,
            "body" => mirror(&path, true)?,
            "edge" => linear(&path, 6., 10.)?,
            "overlap" => linear(&path, 5., 4.)?,
            _ => unreachable!(),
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
            let n = &b.topology().features[&id(8)];
            let h = b.shape(id(8)).expect("pattern");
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
            "pattern {case}: 11 cold rebuilds, median {:?}, range {:?} to {:?}",
            times[5], times[0], times[10]
        );
    }
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(Path::new(&dir).join("pattern.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}

#[test]
fn ordered_tools_keep_the_original_limit_at_a_thicker_destination() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut d = plate(&root.path().join("step.fcad"), 60.)?;
    d.write_changes(&[
        sketch(11, rectangle(id(1), [25., 10.], [35., 30.])?)?,
        add(12, extrusion(id(11), SolidOperation::Add, 18.)?),
        row(2., 20.)?,
    ])?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&d, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    // Through all ended one millimetre above the original plate, below the boss top.
    let v = k
        .shape_stats(b.shape(id(8)).expect("blind opening under boss"))?
        .1;
    assert!((v - (24000. + 1600. - 21. * 9. * PI)).abs() < 1e-6, "{v}");
    Ok(())
}

#[test]
fn two_source_cuts_apply_to_the_running_result() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut d = plate(&root.path().join("two.fcad"), 60.)?;
    d.write_changes(&[
        sketch(11, circle(id(1), [10., 8.], 2.)?)?,
        add(12, extrusion(id(11), SolidOperation::Cut, 5.)?),
        row(3., 10.)?,
        EditChange::SetPatternSource {
            object: id(8),
            source: PatternSource::Features {
                features: vec![id(6), id(12)],
            },
        },
    ])?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&d, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let v = k.shape_stats(b.shape(id(8)).expect("two rows"))?.1;
    assert!((v - (24000. - 3. * 110. * PI)).abs() < 1e-6, "{v}");
    Ok(())
}

fn drill_pattern(layout: PatternTransform) -> EditChange {
    pattern(
        layout,
        PatternSource::Features {
            features: vec![id(6)],
        },
    )
}

fn counterbore(doc: &mut Document, x: f64, y: f64) -> Result<()> {
    let n = Expression::constant;
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(10),
            name: None,
            plane: DatumPlane::Offset {
                from: id(1),
                distance_mm: n(10.)?,
            },
        },
        sketch(
            5,
            Sketch {
                plane: id(10),
                constraints: vec![],
                curves: vec![SketchCurve {
                    id: StableEntityId::new(),
                    construction: false,
                    projection: None,
                    geometry: SketchGeometry::Point {
                        at: Point2::new(x, y)?,
                    },
                }],
            },
        )?,
        add(
            6,
            FeatureAddition::Hole {
                sketch: id(5),
                diameter: n(6.)?,
                reversed: false,
                extent: HoleExtent::ThroughAll,
                head: HoleHead::Counterbore {
                    diameter: n(10.)?,
                    depth: n(4.)?,
                },
            },
        ),
    ])?;
    Ok(())
}

#[test]
fn six_counterbores_follow_stock_diameter_thickness_and_count() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut doc = Document::create(root.path().join("flange.fcad"))?;
    base(&mut doc, circle(id(1), [0., 0.], 35.)?, 10.)?;
    counterbore(&mut doc, 22., 0.)?;
    doc.write_changes(&[drill_pattern(PatternTransform::Circular {
        axis: PatternAxis::Axis {
            origin: Point3::ORIGIN,
            direction: Vec3::Z,
        },
        count: Expression::constant(6.)?,
        angle: Expression::constant(TAU)?,
        reversed: false,
    })])?;
    let mut k = OcctKernel::new()?;
    for (radius, h, n) in [(35., 10., 6.), (39., 8., 8.), (39., 8., 2.)] {
        if n != 6. {
            doc.write_changes(&[
                EditChange::SetCurveGeometry {
                    sketch: id(4),
                    curve: StableEntityId::from_bytes(id(400).to_bytes())?,
                    geometry: SketchGeometry::Circle {
                        center: Point2::new(0., 0.)?,
                        radius,
                    },
                },
                EditChange::constant(id(3), ExpressionSlot::ExtrudeDistance, h)?,
                EditChange::constant(id(10), ExpressionSlot::DatumOffset, h)?,
                EditChange::constant(id(8), ExpressionSlot::PatternCount, n)?,
            ])?;
        }
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        assert!(b.all_built(), "{:?}", b.report());
        let v = k.shape_stats(b.shape(id(8)).expect("flange"))?.1;
        let expected = PI * (radius * radius * h - n * (9. * h + 16. * 4.));
        assert!((v - expected).abs() < expected * 1e-7, "{v} vs {expected}");
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn grid_preserves_each_row_on_a_rotated_plate_and_a_cache_miss() -> Result<()> {
    use ferritecad_eval::rebuild_cached;
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut doc = Document::create(root.path().join("grid.fcad"))?;
    base(&mut doc, rectangle(id(1), [0., 0.], [68., 40.])?, 10.)?;
    counterbore(&mut doc, 8., 6.)?;
    doc.write_changes(&[
        EditChange::SetDatumPlane {
            object: id(1),
            plane: DatumPlane::Fixed {
                placement: Transform::from_rotation(Vec3::X, PI / 2.)?,
            },
        },
        drill_pattern(PatternTransform::Linear {
            direction: PatternDirection::Vector {
                x: 1.,
                y: 0.,
                z: 0.,
            },
            reversed: false,
            spacing_mm: Expression::constant(16.)?,
            count: Expression::constant(4.)?,
            second: Some(Box::new(PatternRows {
                direction: Vec3::Z,
                reversed: false,
                count: Expression::constant(3.)?,
                spacing_mm: Expression::new("0.5 in", 12.7)?,
            })),
        }),
    ])?;
    let mut k = OcctKernel::new()?;
    let mut cache = CacheStore::open(
        root.path().join("cache.sqlite"),
        doc.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    let mut initial = BTreeSet::new();
    for (pass, columns) in [4., 3., 3.].into_iter().enumerate() {
        if pass == 1 {
            doc.write_changes(&[EditChange::constant(
                id(8),
                ExpressionSlot::PatternCount,
                columns,
            )?])?;
        }
        let (b, _) = rebuild_cached(&doc, &mut k, &mut cache, &OperationContext::default())?;
        assert!(b.all_built(), "{:?}", b.report());
        let v = k.shape_stats(b.shape(id(8)).expect("grid"))?.1;
        let expected = 27200. - columns * 3. * 154. * PI;
        assert!((v - expected).abs() < 1e-7, "{v} vs {expected}");
        let names = b.topology().features[&id(8)]
            .entities
            .iter()
            .filter(|(s, _)| s.kind() == Kind::Face)
            .map(|(_, n)| *n)
            .collect::<BTreeSet<_>>();
        assert_eq!(names.len(), 6 + columns as usize * 9);
        if columns == 4. {
            initial = names;
        } else {
            assert!(names.is_subset(&initial));
        }
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn a_hundred_holes_and_a_mirrored_countersink() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    for mirror in [false, true] {
        let mut doc = Document::create(root.path().join(format!("{mirror}.fcad")))?;
        base(&mut doc, rectangle(id(1), [-600., 0.], [600., 20.])?, 10.)?;
        counterbore(&mut doc, -594., 10.)?;
        let (layout, removed) = if mirror {
            doc.write_changes(&[
                EditChange::SetHoleHead {
                    object: id(6),
                    head: HoleHead::Countersink {
                        diameter: Expression::constant(10.)?,
                        angle: Expression::constant(PI / 2.)?,
                    },
                },
                EditChange::AddDatumPlane {
                    object: id(11),
                    name: None,
                    plane: DatumPlane::Fixed {
                        placement: Transform::from_rotation(Vec3::Y, PI / 2.)?,
                    },
                },
            ])?;
            (
                PatternTransform::Mirror {
                    plane: PatternPlane::Datum { object: id(11) },
                },
                2. * (8. * 9. + 2. * 49. / 3.),
            )
        } else {
            (
                PatternTransform::Linear {
                    direction: PatternDirection::Vector {
                        x: 1.,
                        y: 0.,
                        z: 0.,
                    },
                    reversed: false,
                    count: Expression::constant(100.)?,
                    spacing_mm: Expression::constant(12.)?,
                    second: None,
                },
                100. * 154.,
            )
        };
        doc.write_changes(&[drill_pattern(layout)])?;
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        assert!(b.all_built(), "{:?}", b.report());
        let v = k.shape_stats(b.shape(id(8)).expect("pattern"))?.1;
        let expected = 240000. - PI * removed;
        assert!((v - expected).abs() < expected * 1e-7, "{v} vs {expected}");
        b.release_all(&mut k);
    }
    Ok(())
}
