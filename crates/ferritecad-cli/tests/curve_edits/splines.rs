// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_eval::{CacheOutcome, rebuild_cached};
use ferritecad_jobs::{DocumentSession, HistoryLimits, LiveDocument};
use ferritecad_kernel::{GeometryKernel, TessellationParams};
use std::fmt::Write as _;
use trimming::saved;

fn spline(closed: bool, coords: &[(f64, f64)]) -> SketchCurve {
    curve(SketchGeometry::Spline {
        closed,
        points: coords
            .iter()
            .enumerate()
            .map(|(i, &(x, y))| ferritecad_document::SplinePoint {
                id: id(200 + i),
                at: point(x, y),
            })
            .collect(),
    })
}

fn periodic() -> SketchCurve {
    spline(
        true,
        &[
            (0., 0.),
            (6., -1.),
            (10., 3.),
            (8., 7.),
            (4., 9.),
            (0., 8.),
            (-3., 3.),
        ],
    )
}

fn replace(f: &Drawing, geometry: SketchGeometry) -> EditChange {
    EditChange::SetCurveGeometry {
        sketch: f.sketch,
        curve: id(0),
        geometry,
    }
}

fn moved(f: &Drawing) -> EditChange {
    let mut g = periodic().geometry;
    let SketchGeometry::Spline { points, .. } = &mut g else {
        unreachable!()
    };
    points[2].at.x += 1.;
    replace(f, g)
}

fn side_bore(
    k: &mut OcctKernel,
    ctx: &OperationContext,
) -> Result<String, Box<dyn std::error::Error>> {
    use ferritecad_types::Transform;
    let mut f = drawing(vec![periodic()], vec![], true);
    f.doc.write_changes(&[EditChange::SetExpression {
        object: f.feature,
        slot: ExpressionSlot::ExtrudeDistance,
        expression: mm(12.),
    }])?;
    let plane = uuid(110).parse()?;
    let sketch = uuid(111).parse()?;
    let cut = uuid(112).parse()?;
    put(
        &mut f.doc,
        plane,
        "XZ",
        ObjectPayload::DatumPlane(DatumPlane::Fixed {
            placement: Transform::from_rows([
                [1., 0., 0., 0.],
                [0., 0., -1., 30.],
                [0., 1., 0., 0.],
            ])?,
        }),
    );
    put(
        &mut f.doc,
        sketch,
        "Bore",
        ObjectPayload::Sketch(Sketch {
            plane,
            curves: vec![SketchCurve {
                id: id(1),
                construction: false,
                geometry: SketchGeometry::Circle {
                    center: point(4., 6.),
                    radius: 2.,
                },
            }],
            constraints: vec![],
        }),
    );
    f.doc.write_changes(&[EditChange::AddFeature {
        object: cut,
        body: f.body,
        name: Some("Cut".into()),
        feature: FeatureAddition::Extrude {
            profile: sketch,
            regions: vec![],
            reversed: false,
            operation: SolidOperation::Cut,
            end_condition: EndCondition::Blind { distance: mm(60.) },
        },
    }])?;
    let b = rebuild_cold(&f.doc, k, ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let shape = b.shape(cut).expect("drilled prism");
    let faces: Vec<_> = b.topology().features[&cut]
        .topology
        .entities(ferritecad_kernel::SubShapeKind::Face)
        .collect();
    let archive = k.encode_shape_with(shape, &faces)?;
    let (n, volume) = k.shape_stats(shape)?;
    assert_eq!(n, 4);
    // Integrate the removed y thickness over the drill disk. With
    // x = 4 + 2 sin(t), the weight is 8 cos²(t) on [-pi/2, pi/2].
    // Bisect the two cubic crossings at each x. Simpson's rule with
    // 1024 and 4096 intervals agrees within 1e-12 mm³.
    let expected = 12. * 100.068464528168 - 126.213795446439;
    assert!(
        (volume / expected - 1.).abs() < 1e-7,
        "{volume} vs {expected}"
    );
    assert_eq!(archive, k.encode_shape_with(shape, &faces)?);
    let row = measurement::row("side-bore", &b, k, cut)?;
    b.release_all(k);
    Ok(row)
}

#[test]
fn spline_body_rebuilds_on_point_edit_then_restores_the_same_names_from_cache() -> TestResult {
    if !crate::native() {
        return Ok(());
    }
    let mut f = drawing(vec![periodic()], vec![], true);
    let ctx = OperationContext::default();
    let mut k = OcctKernel::new()?;
    let mut cache = CacheStore::open(
        f.root.path().join("cache.sqlite"),
        f.doc.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    let mut names = None;
    let mut table = measurement::header();
    let mut previous = None;
    for (case, expected) in [
        ("periodic", CacheOutcome::Miss),
        ("moved", CacheOutcome::Miss),
        ("restored", CacheOutcome::Hit),
        ("inserted", CacheOutcome::Miss),
    ] {
        if case == "moved" {
            f.doc.write_changes(&[moved(&f)])?;
        }
        if case == "inserted" {
            let mut g = f.saved().curves.remove(0).geometry;
            let SketchGeometry::Spline { points, .. } = &mut g else {
                unreachable!()
            };
            points.insert(
                2,
                ferritecad_document::SplinePoint {
                    id: id(240),
                    at: point(9., 0.),
                },
            );
            f.doc.write_changes(&[replace(&f, g)])?;
        }
        let (b, events) = rebuild_cached(&f.doc, &mut k, &mut cache, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        assert!(
            events
                .iter()
                .any(|e| e.feature == f.feature && e.outcome == expected),
            "{case} {events:?}"
        );
        let (count, volume) = k.shape_stats(b.shape(f.feature).expect("solid"))?;
        assert_eq!(count, 3);
        if let Some(v) = previous {
            assert_eq!(f64::abs(volume - v) < 1e-7, expected == CacheOutcome::Hit);
        } else {
            assert!((volume / (3. * 100.068464528168) - 1.).abs() < 1e-7);
        }
        previous = Some(volume);
        let row = measurement::row(case, &b, &mut k, f.feature)?;
        let identity = row.rsplit_once('\t').expect("names").1;
        assert!(!identity.is_empty());
        assert_eq!(names.get_or_insert_with(|| identity.to_owned()), identity);
        writeln!(table, "{row}")?;
        b.release_all(&mut k);
    }
    let f = drawing(
        vec![
            line([0., 0.], [10., 0.]),
            spline(false, &[(0., 0.), (3., 4.), (8., 2.), (10., 0.)]),
        ],
        vec![],
        true,
    );
    let b = rebuild_cold(&f.doc, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    writeln!(
        table,
        "{}",
        measurement::row("reversed", &b, &mut k, f.feature)?
    )?;
    b.release_all(&mut k);
    writeln!(table, "{}", side_bore(&mut k, &ctx)?)?;
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write as _;
        fs::File::create_new(Path::new(&dir).join("sketch-splines.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}

#[test]
fn spline_undo_checkpoint_cold_open_and_exports_keep_the_same_drawing() -> TestResult {
    if !crate::native() {
        return Ok(());
    }
    let mut f = drawing(vec![periodic()], vec![], true);
    let root = f.root.path();
    let image = root.join("image.fcad");
    let before = f.saved();
    f.doc
        .write_checkpoint_image(&root.join("scratch.fcad"), &image)?;
    let checkpoint = f.doc.add_checkpoint("Original", &image)?;
    let ctx = OperationContext::default();
    let mut live = LiveDocument::open(
        DocumentSession::open_in(root, &f.path, HistoryLimits::default())?,
        OcctKernel::new()?,
        |_, _| unreachable!("no imports"),
        TessellationParams::default(),
        &ctx,
    )?;
    let old = live.session().current().version();
    live.apply(old, vec![moved(&f)], &ctx)?.commit_step()?;
    let current = live.session().current();
    let edited = current.path();
    assert_ne!(saved(&f, edited), before);
    let restored = root.join("restored.fcad");
    Document::open_read_only(edited)?.extract_checkpoint_image(checkpoint.id, &restored)?;
    assert_eq!(saved(&f, &restored), before);
    live.undo(&ctx)?.commit_step()?;
    assert_eq!(live.session().current().version(), old);
    assert_eq!(saved(&f, live.session().current().path()), before);
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&Document::open_read_only(&restored)?, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    assert!(
        (k.shape_stats(b.shape(f.feature).expect("solid"))?.1 / (3. * 100.068464528168) - 1.).abs()
            < 1e-7
    );
    b.release_all(&mut k);
    for ext in ["stl", "fbx"] {
        let path = root.join(format!("spline.{ext}"));
        let out = crate::cli()
            .arg(format!("export-{ext}"))
            .arg(&restored)
            .arg("--output")
            .arg(&path)
            .output()?;
        assert!(
            out.status.success(),
            "{} {}",
            String::from_utf8_lossy(&out.stderr),
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(fs::metadata(path)?.len() > 84);
    }
    Ok(())
}

#[test]
fn cli_spline_constraints_survive_neighbour_insertion_and_deletion() -> TestResult {
    if !native() {
        return Ok(());
    }
    let f = drawing(vec![], vec![], false);
    let mut curve = spline(false, &[(0., 0.), (3., 4.), (8., 1.)]);
    curve.id = id(0);
    let mut geometry = curve.geometry.clone();
    let point_ref = at(0, SketchPointSelector::SplinePoint(id(201)));
    let add = EditChange::AddConstraint {
        sketch: f.sketch,
        constraint: SketchConstraint {
            id: id(10),
            rule: fixed(point_ref, 4., 5.),
        },
    };
    let named = f.root.path().join("named.fcad");
    accepted(
        &f.path,
        &named,
        &[
            EditChange::AddCurve {
                sketch: f.sketch,
                curve,
            },
            add,
        ],
    );
    let mut current = named;
    for step in 0..3 {
        let info = response(
            crate::cli()
                .arg("inspect")
                .arg(&current)
                .arg("--json")
                .output()?,
            0,
        );
        let sketch = &info["result"]["sketches"][0];
        let rule = &sketch["constraints"][0];
        let index = if step == 1 { 2 } else { 1 };
        assert_eq!(sketch["curves"][0]["label"], "Spline 1");
        assert_eq!(
            sketch["curves"][0]["geometry"]["points"][index]["id"],
            serde_json::json!(id(201))
        );
        assert!(
            rule["label"]
                .as_str()
                .expect("label")
                .contains(&format!("Spline 1 point {}", index + 1))
        );
        assert_eq!(rule["rule"]["point"]["at"], serde_json::json!(point_ref.at));
        let s = saved(&f, &current);
        let (answer, _) = solve_sketch(&s, f.sketch)?.expect("constrained");
        let SketchGeometry::Spline { points, .. } = &answer.curves[0].geometry else {
            unreachable!()
        };
        assert_eq!(points[index].id, id(201));
        assert!((points[index].at.x - 4.).hypot(points[index].at.y - 5.) < 1e-7);
        let SketchGeometry::Spline { points, .. } = &mut geometry else {
            unreachable!()
        };
        if step == 0 {
            points.insert(
                1,
                ferritecad_document::SplinePoint {
                    id: id(220),
                    at: point(1., 1.),
                },
            );
        } else {
            points.remove(1);
        }
        let next = f.root.path().join(format!("edit-{step}.fcad"));
        let changes = [replace(&f, geometry.clone())];
        if step < 2 {
            accepted(&current, &next, &changes);
            current = next;
        } else {
            let out = edit(
                &current,
                &next,
                &ferritecad_fixtures::edit_request_json(&changes),
            );
            assert!(!out.status.success());
            assert!(String::from_utf8_lossy(&out.stdout).contains("missing spline point"));
        }
    }
    Ok(())
}

#[test]
fn spline_loops_and_collapsed_points_refuse_the_entire_cli_edit() -> TestResult {
    if !crate::native() {
        return Ok(());
    }
    let f = drawing(vec![periodic()], vec![], true);
    for bad in [
        spline(true, &[(0., 0.), (10., 10.), (0., 10.), (10., 0.)]),
        spline(false, &[(1., 1.)]),
        spline(false, &[(0., 0.), (2., 3.), (2., 3.)]),
    ] {
        let changes = [replace(&f, bad.geometry)];
        let out = edit(
            &f.path,
            &f.root.path().join("refused.fcad"),
            &ferritecad_fixtures::edit_request_json(&changes),
        );
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).contains("spline"));
    }
    Ok(())
}
