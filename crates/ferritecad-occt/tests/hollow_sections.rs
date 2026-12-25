// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/helix_model.rs"]
pub mod coil;
#[path = "../../ferritecad-fixtures/tests/support/loft_model.rs"]
pub mod loft_model;
#[path = "support/measurement.rs"]
mod measurement;
#[path = "../../ferritecad-fixtures/tests/support/path_model.rs"]
pub mod path_model;
#[path = "support/periodic.rs"]
mod periodic;

use ferritecad_document::*;
use ferritecad_eval::rebuild_cold;
use ferritecad_fixtures::datum_planes::circle;
use ferritecad_kernel::{GeometryKernel, NamingInput, OperationContext, SubShapeKind as Kind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Result, Transform, Unit};
use path_model::*;
use std::{
    f64::consts::{FRAC_PI_2 as Q, PI},
    path::Path,
};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn disk(x: f64, y: f64, r: f64, index: usize) -> Result<Sketch> {
    let mut s = circle(id(11), [x, y], r)?;
    s.curves[0].id = curve(index);
    Ok(s)
}

fn rounded() -> Sketch {
    chain(vec![
        line(10, [0., -10.], [0., 10.]),
        arc(11, -10., 10., 10., 0., Q),
        line(12, [-10., 20.], [-50., 20.]),
        arc(13, -50., 10., 10., Q, PI),
        line(14, [-60., 10.], [-60., -10.]),
        arc(15, -50., -10., 10., PI, PI + Q),
        line(16, [-50., -20.], [-10., -20.]),
        arc(17, -10., -10., 10., -Q, 0.),
    ])
}

fn rail(path: &Path, section: Sketch, spine: Sketch) -> Result<Document> {
    let mut doc = base(path, section, spine, Transform::IDENTITY)?;
    doc.write_changes(&[sweep(SolidOperation::NewBody, false)])?;
    Ok(doc)
}

fn measure(
    doc: Document,
    feature: ObjectId,
    case: &str,
    holes: &[NamingInput],
    table: &mut String,
) -> Result<f64> {
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{case}: {:?}", b.report());
    let shape = b.shape(feature).expect("section result");
    assert!(k.is_valid(shape)?);
    assert_eq!(k.solid_count(shape)?, 1);
    let volume = k.shape_stats(shape)?.1;
    let n = &b.topology().features[&feature];
    let row = measurement::row(case, &b, &mut k, feature)?;
    if case == "spline" && !holes.is_empty() {
        let ferritecad_kernel::Measurement::Body { area, .. } = k.measure(shape, None)? else {
            unreachable!()
        };
        close(area, 2. * PI * (1. + 0.5) * 4. * periodic::quarter_length());
    }
    if !holes.is_empty() {
        let history = k.naming_history(shape)?;
        for input in holes {
            let mut found = false;
            for (source, _, h) in &history.relations {
                if input == source
                    && let Some(h) = h
                    && h.kind() == Kind::Face
                {
                    found = true;
                    if case == "spring" {
                        let all = &n.bindings[&n.entities[h]];
                        assert_eq!(all.len(), 3);
                        assert!(all.contains(h));
                        assert!(n.resolve(n.entities[h]).is_err());
                    } else {
                        assert_eq!(n.resolve(n.entities[h])?, *h);
                    }
                }
            }
            assert!(found, "{case} missing hole wall for {input:?}");
        }
        // These groups repeat independently on each wall. No binding
        // may span the outside and the bore.
        let groups: Vec<_> = n
            .ambiguous()
            .map(|(key, total, _)| {
                assert!(n.resolve(key).is_err());
                (key.kind, total)
            })
            .collect();
        let expected = match case {
            "spring" => vec![
                (Kind::Face, 3),
                (Kind::Face, 3),
                (Kind::Edge, 5),
                (Kind::Edge, 5),
                (Kind::Vertex, 2),
                (Kind::Vertex, 2),
            ],
            "spline" => vec![(Kind::Edge, 2), (Kind::Edge, 2)],
            _ => vec![],
        };
        assert_eq!(groups, expected, "{case}");
        table.push_str(&row);
        table.push('\n');
    }
    b.release_all(&mut k);
    assert_eq!(k.live_shape_count(), 0);
    doc.close()?;
    Ok(volume)
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-7 * b, "{a} vs {b}");
}

fn section_input(i: usize) -> NamingInput {
    NamingInput::Section {
        plane: id(11),
        curve: curve(i),
        end: None,
    }
}

#[test]
fn hollow_sections_keep_each_wall_and_only_the_remaining_volume() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut table = measurement::header();
    let straight = polyline(&[[0., 0.], [0., 10.]]);
    for (case, spine, length) in [
        ("straight", straight, 10.),
        ("bend", bend(10.), 20. + 10. * Q),
        ("mitre", polyline(&[[0., 0.], [0., 10.], [-10., 10.]]), 20.),
        ("frame", frame(60., 40.), 200.),
        ("round", rounded(), 120. + 20. * PI),
        (
            "spline",
            chain(vec![periodic::periodic()]),
            4. * periodic::quarter_length(),
        ),
    ] {
        let mut build = |i, section, holes: &[NamingInput]| {
            let path = root.path().join(format!("{case}-{i}.fcad"));
            measure(
                rail(&path, section, spine.clone())?,
                id(7),
                case,
                holes,
                &mut table,
            )
        };
        let mut outer = disk(0., 0., 1., 0)?;
        let inner = disk(0., 0., 0.5, 1)?;
        let a = build(0, outer.clone(), &[])?;
        let b = build(1, inner.clone(), &[])?;
        outer.curves.extend(inner.curves);
        let tube = build(2, outer, &[section_input(1)])?;
        close(tube, a - b);
        close(tube, 0.75 * PI * length);
    }
    for (case, turns) in [("one", 1.), ("spring", 2.5)] {
        let mut outer = coil::section("spring")?;
        let inner = disk(10., 1., 0.5, 1)?;
        let mut spring = |i, section, holes: &[NamingInput]| {
            let path = root.path().join(format!("{case}-{i}.fcad"));
            let mut doc = coil::base(&path, Unit::Millimeter, "spring", section)?;
            doc.write_changes(&[coil::sweep(case)?])?;
            measure(doc, id(7), case, holes, &mut table)
        };
        let a = spring(0, outer.clone(), &[])?;
        let b = spring(1, inner.clone(), &[])?;
        outer.curves.extend(inner.curves);
        let tube = spring(2, outer, &[NamingInput::Curve(curve(1))])?;
        close(tube, a - b);
        close(tube, 0.75 * PI * 2. * PI * 10. * turns);
    }
    multiple(root.path(), &mut table)?;
    transition(root.path(), &mut table)?;

    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(Path::new(&dir).join("hollow-sections.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}

fn transition(root: &Path, table: &mut String) -> Result<()> {
    use loft_model as m;
    let mut build = |i, lower: Sketch, upper: Sketch, holes: &[NamingInput]| {
        let mut doc = Document::create(root.join(format!("duct-{i}.fcad")))?;
        doc.write_changes(&m::section(30, 0., Transform::IDENTITY, lower)?)?;
        doc.write_changes(&m::section(10, 20., Transform::IDENTITY, upper)?)?;
        doc.write_changes(&[m::loft(&[30, 10], false, SolidOperation::NewBody)])?;
        measure(doc, m::id(7), "duct", holes, table)
    };
    let mut lower = m::square(30, 20.)?;
    let mut upper = circle(m::id(11), [0., 0.], 10.)?;
    let a = build(0, lower.clone(), upper.clone(), &[])?;
    let low = m::square(30, 10.)?;
    let high = circle(m::id(11), [0., 0.], 5.)?;
    let b = build(1, low.clone(), high.clone(), &[])?;
    lower.curves.extend(low.curves);
    upper.curves.extend(high.curves);
    let holes = [(30, 4), (30, 5), (30, 6), (30, 7), (10, 1)].map(|(n, i)| NamingInput::Section {
        plane: m::id(n + 1),
        curve: m::curve(n, i),
        end: None,
    });
    let tube = build(2, lower, upper, &holes)?;
    close(tube, a - b);
    close(tube, a * 0.75);
    Ok(())
}

fn twin(n: usize, reverse: bool) -> Result<Sketch> {
    let mut shape = loft_model::square(n, 20.)?;
    for x in if reverse { [4., -4.] } else { [-4., 4.] } {
        shape.curves.extend(disk(x, 0., 1., 5)?.curves);
    }
    Ok(shape)
}

fn two_channels(path: &Path, swap: bool) -> Result<Document> {
    use loft_model as m;
    let mut doc = Document::create(path)?;
    doc.write_changes(&m::section(30, 0., Transform::IDENTITY, twin(30, false)?)?)?;
    doc.write_changes(&m::section(10, 20., Transform::IDENTITY, twin(10, swap)?)?)?;
    doc.write_changes(&[m::loft(&[30, 10], true, SolidOperation::NewBody)])?;
    Ok(doc)
}

fn multiple(root: &Path, table: &mut String) -> Result<()> {
    use loft_model as m;
    let doc = two_channels(&root.join("twin.fcad"), false)?;
    let holes = [(30, 4), (30, 5), (10, 4), (10, 5)].map(|(n, i)| NamingInput::Section {
        plane: m::id(n + 1),
        curve: m::curve(n, i),
        end: None,
    });
    close(
        measure(doc, m::id(7), "channels", &holes, table)?,
        20. * (400. - 2. * PI),
    );

    // The two equal channels straddle the same mean radius as the coil.
    let mut section = coil::section("spring")?;
    for (i, x) in [(1, 9.4), (2, 10.6)] {
        section.curves.extend(disk(x, 1., 0.25, i)?.curves);
    }
    let mut doc = coil::base(&root.join("coil.fcad"), Unit::Millimeter, "one", section)?;
    doc.write_changes(&[coil::sweep("one")?])?;
    let inputs = [1, 2].map(|i| NamingInput::Curve(curve(i)));
    let v = measure(doc, id(7), "coil", &inputs, table)?;
    close(v, 20. * PI * PI * (1. - 2. * 0.25 * 0.25));

    // A corner at a little over one outer radius has room for both
    // channels. Neither of their eccentricities adds to the outer reach.
    let mut section = disk(0., 0., 1., 0)?;
    for (i, x) in [(1, -0.6), (2, 0.6)] {
        section.curves.extend(disk(x, 0., 0.25, i)?.curves);
    }
    let doc = rail(
        &root.join("short.fcad"),
        section,
        polyline(&[[0., 0.], [0., 1.01], [-1.01, 1.01]]),
    )?;
    let v = measure(
        doc,
        id(7),
        "short",
        &[section_input(1), section_input(2)],
        table,
    )?;
    close(v, 2.02 * PI * (1. - 2. * 0.25 * 0.25));
    Ok(())
}

#[test]
fn swapping_loft_channels_rejects_intersecting_walls() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let doc = two_channels(&root.path().join("crossed.fcad"), true)?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(!b.all_built());
    assert_eq!(
        b.report().failed[0].message,
        format!(
            "Loft {}: geometry kernel failure: joining the section walls: \
             the section walls intersect or touch, \
             draw the holes in the same order in every sketch",
            loft_model::id(7)
        )
    );
    b.release_all(&mut k);
    assert_eq!(k.live_shape_count(), 0);
    Ok(())
}

fn operations(doc: &Document) -> Result<[FeatureAddition; 3]> {
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(doc, &mut k, &OperationContext::default())?;
    let n = &b.topology().features[&id(7)];
    let history = k.naming_history(b.shape(id(7)).expect("tube"))?;
    let face = |source: NamingInput| {
        history
            .relations
            .iter()
            .find_map(|(input, _, h)| {
                (*input == source)
                    .then_some(*h)
                    .flatten()
                    .filter(|x| x.kind() == Kind::Face)
            })
            .expect("named face")
    };
    let cap = face(NamingInput::Cap { end: true });
    let bore = face(section_input(1));
    let rim = n
        .topology
        .adjacent_faces
        .iter()
        .find(|(h, faces)| h.kind() == Kind::Edge && faces.contains(&bore) && faces.contains(&cap))
        .expect("inner rim")
        .0;
    let reference = |h, kind| {
        let digest = n.entities[&h].digest;
        EntityReference::new(ReferenceMeaning {
            producer: b.topology().producer(&digest).expect("owner"),
            digest,
            kind,
            selection: Selection::One,
        })
    };
    let features = [
        FeatureAddition::Fillet {
            edges: vec![reference(*rim, EntityKind::Edge)],
            radius_mm: Expression::constant(0.1)?,
            variable: None,
        },
        FeatureAddition::Shell {
            direction: ShellDirection::Inward,
            faces: vec![reference(cap, EntityKind::Face)],
            thickness_mm: Expression::constant(0.1)?,
        },
        FeatureAddition::Combine {
            operation: SolidOperation::Cut,
            tools: vec![id(30)],
            keep_tools: false,
        },
    ];
    b.release_all(&mut k);
    assert_eq!(k.live_shape_count(), 0);
    Ok(features)
}

#[test]
fn fillet_the_inner_rim_shell_the_annulus_and_cut_with_another_body() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut section = disk(0., 0., 1., 0)?;
    section.curves.extend(disk(0., 0., 0.5, 1)?.curves);
    let mut doc = rail(
        &tmp.path().join("operations.fcad"),
        section,
        polyline(&[[0., 0.], [0., 10.]]),
    )?;
    doc.write_changes(&[
        sketch(31, disk(0., 0., 2., 2)?),
        EditChange::AddBody {
            object: id(30),
            name: None,
            feature_object: id(32),
            feature_name: None,
            feature: ferritecad_fixtures::result_sets::extrusion(
                id(31),
                SolidOperation::NewBody,
                2.,
            )?,
        },
    ])?;
    let features = operations(&doc)?;
    doc.close()?;
    for (i, feature) in features.into_iter().enumerate() {
        let path = tmp.path().join(format!("operation-{i}.fcad"));
        std::fs::copy(tmp.path().join("operations.fcad"), &path)?;
        let mut doc = Document::open(path)?;
        doc.write_changes(&[EditChange::AddFeature {
            object: id(8),
            body: id(2),
            name: None,
            feature,
        }])?;
        let mut k = OcctKernel::new()?;
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        assert!(b.all_built(), "{i}: {:?}", b.report());
        let shape = b.shape(id(8)).expect("result");
        assert!(k.is_valid(shape)?);
        assert_eq!(k.solid_count(shape)?, 1);
        let v = k.shape_stats(shape)?.1;
        assert!(v > 0. && v < 7.5 * PI);
        match i {
            0 => assert!(v > 7.49 * PI),
            1 => close(v, PI * (7.5 - 9.9 * (0.9 * 0.9 - 0.6 * 0.6))),
            _ => close(v, 6. * PI),
        }
        b.release_all(&mut k);
        doc.close()?;
    }
    Ok(())
}

#[test]
fn the_warm_tube_keeps_the_same_names_and_measurements() -> Result<()> {
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut section = disk(0., 0., 1., 0)?;
    section.curves.extend(disk(0., 0., 0.5, 1)?.curves);
    let doc = rail(
        &dir.path().join("tube.fcad"),
        section,
        polyline(&[[0., 0.], [0., 10.]]),
    )?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let cold = rebuild_cold(&doc, &mut k, &ctx)?;
    let expected = measurement::row("tube", &cold, &mut k, id(7))?;
    cold.release_all(&mut k);
    let mut cache = CacheStore::open(
        dir.path().join("tube.sqlite"),
        doc.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    for outcome in [CacheOutcome::Miss, CacheOutcome::Hit] {
        let (b, events) = rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
        assert!(
            events
                .iter()
                .any(|e| e.feature == id(7) && e.outcome == outcome)
        );
        assert_eq!(measurement::row("tube", &b, &mut k, id(7))?, expected);
        b.release_all(&mut k);
        assert_eq!(k.live_shape_count(), 0);
    }
    Ok(())
}
