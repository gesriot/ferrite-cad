// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/combine_model.rs"]
mod combine_model;
#[path = "support/measurement.rs"]
mod measurement;
use combine_model::*;
use ferritecad_document::*;
use ferritecad_eval::{CacheOutcome, rebuild_cached, rebuild_cold};
use ferritecad_kernel::{GeometryKernel, Measurement, OperationContext, SubShapeKind as Kind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, StableEntityId, Transform, Vec3};

fn available() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn shift(x: f64, y: f64, z: f64) -> Result<Motion> {
    Ok(Motion::Translate {
        x: Expression::constant(x)?,
        y: Expression::constant(y)?,
        z: Expression::constant(z)?,
    })
}

fn moving(n: usize, motion: Motion) -> EditChange {
    EditChange::AddFeature {
        object: id(n),
        name: Some(format!("Move {n}")),
        body: id(10),
        feature: FeatureAddition::MoveBody { motion },
    }
}

fn copy(n: usize, source: usize, motion: Motion) -> EditChange {
    EditChange::AddBody {
        object: id(n),
        name: Some(format!("Part {n}")),
        feature_object: id(n + 2),
        feature_name: Some(format!("Copy {n}")),
        feature: FeatureAddition::CopyBody {
            source: CopySource::Body(id(source)),
            motion,
        },
    }
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-12 * b.abs(), "{a} vs {b}");
}

#[test]
fn round_trip_preserves_each_name_length_area_and_volume() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("round.fcad");
    let mut d = base(&path)?;
    d.write_changes(&block(10, 0., 20., 8.)?)?;
    let turn = |angle| -> Result<Motion> {
        Ok(Motion::Rotate {
            axis: DatumReference::Curve {
                sketch: id(11),
                curve: StableEntityId::from_bytes(id(1002).to_bytes())?,
            },
            angle: Expression::constant(angle)?,
        })
    };
    let plane = |n| DatumReference::Plane { object: id(n) };
    let destination = Transform::from_rotation(Vec3::Y, 0.381)?
        .then(&Transform::from_translation(Vec3::new(11., 12., 13.)?)?)?;
    d.write_changes(&[
        moving(13, shift(900., -300., 425.)?),
        moving(14, turn(0.417)?),
        moving(15, turn(-0.417)?),
        moving(16, shift(-900., 300., -425.)?),
        EditChange::AddDatumPlane {
            object: id(2),
            name: None,
            plane: DatumPlane::Fixed {
                placement: destination,
            },
        },
        moving(
            17,
            Motion::Align {
                from: plane(1),
                to: plane(2),
            },
        ),
        copy(20, 10, shift(44., 0., 0.)?),
        copy(30, 20, shift(0., 40., 0.)?),
    ])?;
    d.close()?;
    let d = Document::open_read_only(&path)?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let original = &b.topology().features[&id(12)];
    let mut table = measurement::header();
    for (i, case) in [
        (13, "shift"),
        (14, "turn"),
        (16, "back"),
        (17, "frame"),
        (22, "copy"),
        (32, "nested"),
    ] {
        let shape = b.shape(id(i)).expect("built");
        let names = &b.topology().features[&id(i)];
        assert_eq!(names.ambiguous().count(), 0);
        assert!(k.is_valid(shape)?);
        let Measurement::Body { volume, area, .. } = k.measure(shape, None)? else {
            unreachable!()
        };
        close(volume, 1600.);
        close(area, 880.);
        if i < 20 {
            assert!(names.bindings.keys().eq(original.bindings.keys()));
            for (name, entities) in &original.bindings {
                let old = *entities.first().expect("original");
                let new = *names.bindings[name].first().expect("new");
                assert_eq!(b.topology().producer(&name.digest), Some(id(12)));
                use Measurement::{Edge, Face, Vertex};
                match (
                    k.measure(old.shape(), Some(old))?,
                    k.measure(shape, Some(new))?,
                ) {
                    (Face { area: a, .. }, Face { area: b, .. })
                    | (Edge { length: a, .. }, Edge { length: b, .. }) => close(a, b),
                    (Vertex { point: [x, y, z] }, Vertex { point }) => {
                        let start = ferritecad_types::Point3::new(x, y, z)?;
                        let p = match i {
                            13 => ferritecad_types::Point3::new(x + 900., y - 300., z + 425.)?,
                            14 => {
                                let (s, c) = 0.417_f64.sin_cos();
                                let (dy, dz) = (y - 310., z + 425.);
                                ferritecad_types::Point3::new(
                                    x + 900.,
                                    10. + dy * c + dz * s,
                                    dz * c - dy * s,
                                )?
                            }
                            16 => start,
                            _ => destination.apply_to_point(start)?,
                        };
                        for (actual, expected) in point.into_iter().zip([p.x, p.y, p.z]) {
                            assert!((actual - expected).abs() < 1e-10, "{actual} vs {expected}");
                        }
                    }
                    _ => unreachable!(),
                }
            }
        } else {
            assert_eq!(names.bindings.len(), original.bindings.len());
            for name in names.bindings.keys() {
                assert_eq!(b.topology().producer(&name.digest), Some(id(i)));
            }
        }
        table.push_str(&measurement::row(case, &b, &mut k, id(i))?);
        table.push('\n');
    }
    b.release_all(&mut k);
    let mut cache = CacheStore::open(
        tmp.path().join("c"),
        d.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    for outcome in [CacheOutcome::Miss, CacheOutcome::Hit] {
        let (b, events) = rebuild_cached(&d, &mut k, &mut cache, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        for n in [13, 14, 15, 16, 17, 22, 32] {
            assert!(
                events
                    .iter()
                    .any(|e| e.feature == id(n) && e.outcome == outcome),
                "{events:?}"
            );
        }
        assert!(
            table
                .trim_end()
                .ends_with(&measurement::row("nested", &b, &mut k, id(32))?)
        );
        b.release_all(&mut k);
    }
    if let Some(root) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(std::path::Path::new(&root).join("move-body.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}

#[test]
fn linked_copy_tracks_edits_to_a_consumed_tool_and_rollback() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut d = base(&tmp.path().join("tools.fcad"))?;
    d.write_changes(&block(10, 0., 10., 10.)?)?;
    d.write_changes(&block(20, 5., 10., 10.)?)?;
    d.write_changes(&[
        combine(10, &[20], SolidOperation::Add),
        copy(30, 20, shift(20., 0., 0.)?),
    ])?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let mut cache = CacheStore::open(
        tmp.path().join("c"),
        d.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    let mv = EditChange::AddFeature {
        object: id(23),
        name: None,
        body: id(20),
        feature: FeatureAddition::MoveBody {
            motion: shift(1., 0., 0.)?,
        },
    };
    for (changes, volume, x) in [
        (vec![], 1000., 25.),
        (
            vec![EditChange::constant(
                id(22),
                ExpressionSlot::ExtrudeDistance,
                12.,
            )?],
            1200.,
            25.,
        ),
        (vec![mv], 1200., 26.),
        (
            vec![EditChange::SetRollback {
                object: id(20),
                feature: Some(id(22)),
            }],
            1200.,
            25.,
        ),
        (
            vec![
                EditChange::SetRollback {
                    object: id(20),
                    feature: None,
                },
                EditChange::SetSuppressed {
                    object: id(23),
                    suppressed: true,
                },
            ],
            1200.,
            25.,
        ),
    ] {
        if !changes.is_empty() {
            d.write_changes(&changes)?;
        }
        let (b, _) = rebuild_cached(&d, &mut k, &mut cache, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        assert!(b.shape(id(20)).is_none());
        let h = b.shape(id(30)).expect("copy");
        close(k.shape_stats(h)?.1, volume);
        close(k.projected_bounds(h, Vec3::X)?[0], x);
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn moved_faces_edges_and_profiles_remain_usable() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    for case in ["fillet", "shell", "hole", "join"] {
        let mut d = base(&tmp.path().join(format!("{case}.fcad")))?;
        d.write_changes(&block(10, 0., 10., 10.)?)?;
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        let face = ferritecad_fixtures::datum_planes::sweep_face(
            &b,
            &mut k,
            id(12),
            ferritecad_kernel::NamingInput::Cap { end: true },
        )?;
        let original = &b.topology().features[&id(12)];
        let edge = original
            .topology
            .entities(Kind::Edge)
            .find(|e| {
                original.topology.adjacent_faces[e]
                    .iter()
                    .any(|f| original.entities[f].digest == face.meaning.digest)
            })
            .expect("top rim");
        let rim = EntityReference::new(ReferenceMeaning {
            producer: id(12),
            kind: EntityKind::Edge,
            digest: original.entities[&edge].digest,
            selection: Selection::One,
        });
        b.release_all(&mut k);
        d.write_changes(&[moving(13, shift(900., 0., 0.)?)])?;
        let mut sketch = ferritecad_fixtures::datum_planes::circle(id(2), [0., 0.], 1.)?;
        sketch.curves[0].geometry = SketchGeometry::Point {
            at: Point2::new(905., 5.)?,
        };
        sketch.curves.push(SketchCurve {
            id: StableEntityId::new(),
            construction: true,
            projection: Some(Box::new(Projection {
                result: id(13),
                entity: rim,
            })),
            geometry: SketchGeometry::Line {
                start: Point2::new(0., 0.)?,
                end: Point2::new(1., 0.)?,
            },
        });
        d.write_changes(&[
            EditChange::AddDatumPlane {
                object: id(2),
                name: None,
                plane: DatumPlane::Face {
                    result: id(13),
                    face,
                    offset_mm: Expression::constant(0.)?,
                },
            },
            EditChange::AddSketch {
                object: id(3),
                name: None,
                sketch,
            },
        ])?;
        let (feature, expected) = match case {
            "fillet" => (
                FeatureAddition::Fillet {
                    edges: vec![rim],
                    radius_mm: Expression::constant(1.)?,
                    variable: None,
                },
                1000. - 10. * (1. - std::f64::consts::FRAC_PI_4),
            ),
            "shell" => (
                FeatureAddition::Shell {
                    direction: ShellDirection::Inward,
                    faces: vec![face],
                    thickness_mm: Expression::constant(1.)?,
                },
                424.,
            ),
            "hole" => (
                FeatureAddition::Hole {
                    sketch: id(3),
                    reversed: false,
                    diameter: Expression::constant(2.)?,
                    extent: HoleExtent::ThroughAll,
                    head: HoleHead::Simple,
                },
                1000. - 10. * std::f64::consts::PI,
            ),
            _ => {
                d.write_changes(&block(20, 905., 10., 10.)?)?;
                (
                    FeatureAddition::Combine {
                        tools: vec![id(20)],
                        operation: SolidOperation::Add,
                        keep_tools: false,
                    },
                    1500.,
                )
            }
        };
        d.write_changes(&[EditChange::AddFeature {
            object: id(14),
            body: id(10),
            name: None,
            feature,
        }])?;
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        assert!(b.all_built(), "{case}: {:?}", b.report());
        close(b.plane(id(2)).expect("top").origin().z, 10.);
        let drawing = b.sketch_presentation(id(3)).expect("on face");
        let SketchGeometry::Line { start, end } = drawing.curves()[1].geometry() else {
            unreachable!()
        };
        close((start.x - end.x).hypot(start.y - end.y), 10.);
        assert!(
            [start.x, end.x]
                .into_iter()
                .all(|x| (900. - 1e-9..=910. + 1e-9).contains(&x))
        );
        close(k.shape_stats(b.shape(id(10)).expect("body"))?.1, expected);
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn branch_point_follows_parent_edits_without_following_later_features() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut d = base(&dir.path().join("branch.fcad"))?;
    d.write_changes(&block(10, 0., 10., 10.)?)?;
    d.write_changes(&[
        copy(20, 10, shift(40., 0., 0.)?),
        EditChange::SetCopySource {
            object: id(22),
            source: CopySource::Feature(id(12)),
        },
        moving(13, shift(-20., 0., 0.)?),
    ])?;
    d.write_changes(&[EditChange::constant(
        id(12),
        ExpressionSlot::ExtrudeDistance,
        17.,
    )?])?;
    let mut kernel = OcctKernel::new()?;
    let b = rebuild_cold(&d, &mut kernel, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    for (part, x) in [(10, -20.), (20, 40.)] {
        let h = b.shape(id(part)).expect("branch");
        close(kernel.shape_stats(h)?.1, 1700.);
        close(kernel.projected_bounds(h, Vec3::X)?[0], x);
    }
    b.release_all(&mut kernel);
    assert_eq!(d.dependent_closure(id(13))?, [id(13)]);
    assert_eq!(d.dependent_closure(id(12))?, [id(12), id(13), id(22)]);
    Ok(())
}

#[test]
fn a_link_cannot_reuse_a_missing_or_degraded_original() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut d = base(&dir.path().join("missing.fcad"))?;
    d.write_changes(&block(10, 0., 10., 10.)?)?;
    d.write_changes(&[
        copy(20, 10, shift(40., 0., 0.)?),
        copy(30, 20, shift(0., 40., 0.)?),
    ])?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    d.write_changes(&[EditChange::SetSuppressed {
        object: id(12),
        suppressed: true,
    }])?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    let report = b.report();
    assert_eq!(report.failed[0].id, id(22));
    assert_eq!(
        report.failed[0].message,
        "invalid input: the source ‘Part 10’ has no built result"
    );
    assert!(b.shape(id(20)).is_none());
    b.release_all(&mut k);
    let sketch = ferritecad_fixtures::datum_planes::circle(id(1), [0., 0.], 1.)?;
    let axis = DatumReference::Curve {
        sketch: id(4),
        curve: sketch.curves[0].id,
    };
    d.write_changes(&[
        EditChange::SetSuppressed {
            object: id(12),
            suppressed: false,
        },
        EditChange::AddSketch {
            object: id(4),
            name: None,
            sketch,
        },
        moving(
            13,
            Motion::Rotate {
                axis,
                angle: Expression::constant(1.)?,
            },
        ),
    ])?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    let r = b.report();
    assert_eq!(r.failed[0].id, id(13));
    assert_eq!(
        r.failed[0].message,
        "invalid input: the rotation axis needs a straight line"
    );
    assert!(b.shape(id(10)).is_some());
    for n in [22, 32] {
        assert!(b.shape(id(n)).is_none());
        assert!(r.skipped.iter().any(|s| s.id == id(n) && s.cause == id(13)));
    }
    b.release_all(&mut k);
    assert_eq!(
        d.dependent_closure(id(12))?,
        [id(12), id(13), id(22), id(32)]
    );
    let ids = d.dependent_closure(id(10))?;
    assert_eq!(ids, [id(10), id(12), id(13), id(22), id(32)]);
    d.write_changes(
        &ids.into_iter()
            .map(|object| EditChange::RemoveObject { object })
            .collect::<Vec<_>>(),
    )?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    assert!(b.all_built());
    assert!(b.shape(id(20)).is_none());
    b.release_all(&mut k);
    Ok(())
}
