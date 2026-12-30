// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[allow(dead_code)]
#[path = "../../ferritecad-fixtures/tests/support/hole_model.rs"]
mod posts;
#[path = "../../ferritecad-fixtures/tests/support/rib_model.rs"]
mod webs;
use document_edit::{edit, edit_json};
use ferritecad_document::*;
use ferritecad_kernel::{OperationContext, SubShapeKind};
use ferritecad_types::{ContentHash, ObjectId, Result, Transform, Unit, Vec3};
use posts::{centre, number};
use std::{collections::BTreeSet, f64::consts::PI, path::Path};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn repeat(body: ObjectId, sources: &[ObjectId], transform: PatternTransform) -> EditChange {
    EditChange::AddFeature {
        object: webs::id(20),
        body,
        name: None,
        feature: FeatureAddition::Pattern {
            source: PatternSource::Features {
                features: sources.to_vec(),
            },
            transform,
        },
    }
}
fn row(count: f64, spacing: f64, [x, y, z]: [f64; 3]) -> PatternTransform {
    PatternTransform::Linear {
        direction: PatternDirection::Vector { x, y, z },
        reversed: false,
        count: number(count),
        spacing_mm: number(spacing),
        second: None,
    }
}
fn circle() -> Result<PatternTransform> {
    Ok(PatternTransform::Circular {
        axis: PatternAxis::Axis {
            origin: ferritecad_types::Point3::new(30., 20., 0.)?,
            direction: Vec3::new(0., 0., 1.)?,
        },
        reversed: false,
        count: number(4.),
        angle: number(2. * PI),
    })
}
fn grid(pitch: f64, direction: Vec3, step: f64) -> PatternTransform {
    PatternTransform::Linear {
        direction: PatternDirection::Vector {
            x: 1.,
            y: 0.,
            z: 0.,
        },
        reversed: false,
        count: number(2.),
        spacing_mm: number(pitch),
        second: Some(Box::new(PatternRows {
            direction,
            reversed: false,
            count: number(2.),
            spacing_mm: number(step),
        })),
    }
}
fn rib() -> EditChange {
    use webs::id;
    EditChange::AddFeature {
        body: id(3),
        object: id(7),
        name: None,
        feature: FeatureAddition::Rib {
            sketch: id(6),
            thickness: number(2.),
            side: RibSide::Both,
            draft: number(0.),
        },
    }
}
fn boss(bore: f64) -> EditChange {
    posts::add(FeatureAddition::Boss {
        sketch: posts::id(6),
        diameter: number(8.),
        bore: number(bore),
        draft: number(0.),
        fillet: number(0.),
        extent: BossExtent::Height { height: number(6.) },
        reversed: false,
    })
}
fn measure(path: &Path, feature: ObjectId, volume: f64) -> Result<BTreeSet<ContentHash>> {
    let d = Document::open_read_only(path)?;
    let mut k = ferritecad_occt::OcctKernel::new()?;
    let b = ferritecad_eval::rebuild_cold(&d, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let shape = b.shape(feature).expect("feature");
    assert!(k.is_valid(shape)?);
    let actual = k.shape_stats(shape)?.1;
    assert!(
        (actual - volume).abs() < volume * 1e-7,
        "{actual} vs {volume}"
    );
    let faces = b.topology().features[&feature]
        .entities
        .iter()
        .filter(|(h, _)| h.kind() == SubShapeKind::Face)
        .map(|(_, n)| n.digest)
        .collect::<Vec<_>>();
    let unique: BTreeSet<_> = faces.iter().copied().collect();
    assert_eq!(unique.len(), faces.len(), "ambiguous face");
    b.release_all(&mut k);
    assert_eq!(k.live_shape_count(), 0);
    Ok(unique)
}

#[test]
fn three_webs_and_mirror_follow_the_bracket_and_keep_names() -> Result<()> {
    use webs::id;
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let p = |i| tmp.path().join(format!("{i}.fcad"));
    webs::bracket(&p(0), 0., &[[7., 13.], [13., 7.]], false)?;
    let start = EditChange::constant(id(5), ExpressionSlot::DatumOffset, 4.)?;
    let plane = EditChange::AddDatumPlane {
        object: id(12),
        name: None,
        plane: DatumPlane::Offset {
            from: id(1),
            distance_mm: number(10.),
        },
    };
    edit(&p(0), &p(1), &[start, plane, rib()], 0);
    let volume = |width: f64, t: f64, n: f64| 375. * width + 0.5 * 20. * 20. * t * n;
    for (i, transform, n) in [
        (2, row(3., 6., [0., 0., 1.]), 3.),
        (
            3,
            PatternTransform::Mirror {
                plane: PatternPlane::Datum { object: id(12) },
            },
            2.,
        ),
    ] {
        edit(&p(1), &p(i), &[repeat(id(3), &[id(7)], transform)], 0);
        let faces = measure(&p(i), id(20), volume(20., 2., n))?;
        assert_eq!(faces.len(), 8 + 3 * n as usize);
        edit(
            &p(i),
            &p(i + 2),
            &[
                EditChange::constant(id(7), ExpressionSlot::RibThickness, 3.)?,
                EditChange::constant(id(4), ExpressionSlot::ExtrudeDistance, 28.)?,
            ],
            0,
        );
        assert_eq!(faces, measure(&p(i + 2), id(20), volume(28., 3., n))?);
        if i == 2 {
            edit(
                &p(4),
                &p(6),
                &[EditChange::constant(
                    id(20),
                    ExpressionSlot::PatternCount,
                    4.,
                )?],
                0,
            );
            let more = measure(&p(6), id(20), volume(28., 3., 4.))?;
            assert!(faces.is_subset(&more));
        }
    }
    Ok(())
}

#[test]
fn web_grid_reaches_two_separate_brackets() -> Result<()> {
    use webs::id;
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let p = |i| tmp.path().join(format!("{i}.fcad"));
    webs::bracket(&p(0), 0., &[[7., 13.], [13., 7.]], false)?;
    let bracket_pair = EditChange::AddFeature {
        object: id(15),
        body: id(3),
        name: None,
        feature: FeatureAddition::Pattern {
            source: PatternSource::Body,
            transform: row(2., 60., [1., 0., 0.]),
        },
    };
    let copies = repeat(id(3), &[id(7)], grid(60., Vec3::new(0., 0., 1.)?, 6.));
    edit(&p(0), &p(1), &[bracket_pair, rib(), copies], 0);
    measure(&p(1), id(20), 2. * 7500. + 4. * 400.)?;
    Ok(())
}

#[test]
fn a_rib_copy_must_meet_both_walls_across_its_width() -> Result<()> {
    use webs::id;
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let p = |i| tmp.path().join(format!("{i}.fcad"));
    webs::bracket(&p(0), 0., &[[7., 13.], [13., 7.]], false)?;
    edit(&p(0), &p(1), &[rib()], 0);
    // Still sits on the shelf, partly overhangs its end, or misses it completely.
    for (transform, index) in [
        (row(2., 4., [1., 0., 0.]), 1),
        (row(3., 5., [0., 0., 1.]), 2),
        (row(2., 30., [0., 0., 1.]), 1),
    ] {
        let error = edit(&p(1), &p(2), &[repeat(id(3), &[id(7)], transform)], 2).to_string();
        assert!(
            error.contains(&format!("Rib instance {index}")) && error.contains("walls"),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn grid_and_row_repeat_every_post_and_preserve_grid_names() -> Result<()> {
    use posts::id;
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let p = |i| tmp.path().join(format!("{i}.fcad"));
    let pattern = webs::id(20);
    let volume = |n: f64| 24000. + n * PI * 12. * 6.;
    for two in [false, true] {
        let mut points = vec![centre(1, 10., 10.)?];
        let mut transform = row(3., 20., [1., 0., 0.]);
        if two {
            points.push(centre(2, 10., 30.)?);
        } else {
            transform = grid(20., Vec3::new(0., 1., 0.)?, 20.);
        }
        let i = if two { 4 } else { 0 };
        posts::plate(&p(i), Unit::Millimeter, 10., points)?.close()?;
        edit(
            &p(i),
            &p(i + 1),
            &[boss(4.), repeat(id(2), &[id(7)], transform)],
            0,
        );
        let n = if two { 6 } else { 4 };
        let faces = measure(&p(i + 1), pattern, volume(n as f64))?;
        assert_eq!(faces.len(), 6 + 4 * n);
        if !two {
            edit(
                &p(1),
                &p(2),
                &[EditChange::constant(
                    pattern,
                    ExpressionSlot::PatternCount,
                    3.,
                )?],
                0,
            );
            assert!(faces.is_subset(&measure(&p(2), pattern, volume(6.))?));
        } else {
            // Moving along Y leaves one of the two post centres off the plate.
            let error = edit(
                &p(4),
                &p(6),
                &[
                    boss(4.),
                    repeat(id(2), &[id(7)], row(2., 15., [0., 1., 0.])),
                ],
                2,
            );
            assert!(error.to_string().contains("Boss instance 1"), "{error}");
        }
    }
    Ok(())
}

#[test]
fn omitted_bore_makes_a_solid_drafted_post_without_a_floor_or_inner_face() -> Result<()> {
    use posts::id;
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let p = |i| tmp.path().join(format!("{i}.fcad"));
    posts::plate(&p(0), Unit::Millimeter, 10., vec![centre(1, 10., 10.)?])?.close()?;
    let mut request = ferritecad_fixtures::edit_request_json(&[boss(4.)]);
    request["changes"][0]["feature"]
        .as_object_mut()
        .expect("feature")
        .remove("bore");
    edit_json(&p(0), &p(1), &request, 0);
    let names = measure(&p(1), id(7), 24000. + PI * 16. * 6.)?;
    assert_eq!(names.len(), 8);
    let invalid = edit(&p(0), &p(4), &[boss(-1.)], 2);
    assert!(invalid.to_string().contains("bore"), "{invalid}");
    let angle = 3f64.to_radians();
    let changes = |bore| -> Result<_> {
        Ok([
            boss(bore),
            EditChange::constant(id(7), ExpressionSlot::BossDraft, angle)?,
            EditChange::constant(id(7), ExpressionSlot::BossFillet, 0.8)?,
        ])
    };
    // The same outer meridian with a straight central cylinder removed.
    edit(&p(0), &p(2), &changes(0.)?, 0);
    edit(&p(0), &p(3), &changes(4.)?, 0);
    let dz = 6. / 100_000.;
    let v = (0..100_000)
        .map(|i| {
            let z = dz * (f64::from(i) + 0.5);
            let r = if z < 0.8 * (1. - angle.sin()) {
                4. + 0.8 * (1. / angle.cos() - angle.tan()) - (0.64 - (z - 0.8).powi(2)).sqrt()
            } else {
                4. - z * angle.tan()
            };
            PI * r * r * dz
        })
        .sum::<f64>();
    assert_eq!(measure(&p(2), id(7), 24000. + v)?.len(), 9);
    assert_eq!(measure(&p(3), id(7), 24000. + v - PI * 4. * 6.)?.len(), 11);
    posts::plate(&p(5), Unit::Millimeter, 10., vec![centre(1, 20., 20.)?])?.close()?;
    let mut ring = changes(0.)?.to_vec();
    ring.push(repeat(id(2), &[id(7)], circle()?));
    edit(&p(5), &p(6), &ring, 0);
    assert_eq!(measure(&p(6), webs::id(20), 24000. + 4. * v)?.len(), 18);
    Ok(())
}

#[test]
fn a_web_shares_a_row_with_a_hole_or_a_solid_post() -> Result<()> {
    use webs::id;
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let p = |i| tmp.path().join(format!("{i}.fcad"));
    webs::bracket(&p(0), 0., &[[7., 13.], [13., 7.]], false)?;
    for (i, feature, delta) in [
        (
            1,
            FeatureAddition::Hole {
                sketch: id(12),
                diameter: number(4.),
                reversed: false,
                head: HoleHead::Simple,
                extent: HoleExtent::ThroughAll,
            },
            -PI * 4. * 5.,
        ),
        (
            2,
            FeatureAddition::Boss {
                sketch: id(12),
                diameter: number(4.),
                reversed: false,
                bore: number(0.),
                draft: number(0.),
                fillet: number(0.),
                extent: BossExtent::Height { height: number(6.) },
            },
            PI * 4. * 6.,
        ),
    ] {
        edit(
            &p(0),
            &p(i),
            &[
                EditChange::constant(id(5), ExpressionSlot::DatumOffset, 4.)?,
                rib(),
                EditChange::AddDatumPlane {
                    object: id(11),
                    name: None,
                    plane: DatumPlane::Fixed {
                        placement: Transform::from_rows([
                            [1., 0., 0., 0.],
                            [0., 0., 1., 0.],
                            [0., -1., 0., 0.],
                        ])?,
                    },
                },
                EditChange::AddSketch {
                    object: id(12),
                    name: None,
                    sketch: Sketch {
                        plane: id(11),
                        curves: vec![centre(1, 28., -4.)?],
                        constraints: vec![],
                    },
                },
                EditChange::AddFeature {
                    object: id(13),
                    body: id(3),
                    name: None,
                    feature,
                },
                repeat(id(3), &[id(7), id(13)], row(3., 6., [0., 0., 1.])),
            ],
            0,
        );
        measure(&p(i), id(20), 7500. + 3. * (400. + delta))?;
    }
    Ok(())
}

#[test]
fn rotated_web_keeps_the_cylindrical_contact_of_the_original() -> Result<()> {
    use posts::id;
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let p = |i| tmp.path().join(format!("{i}.fcad"));
    posts::plate(&p(0), Unit::Millimeter, 10., vec![centre(1, 30., 20.)?])?.close()?;
    edit(
        &p(0),
        &p(1),
        &[
            boss(0.),
            EditChange::AddDatumPlane {
                object: id(11),
                name: None,
                plane: DatumPlane::Fixed {
                    placement: Transform::from_rows([
                        [1., 0., 0., 0.],
                        [0., 0., -1., 20.],
                        [0., 1., 0., 0.],
                    ])?,
                },
            },
            EditChange::AddSketch {
                object: id(12),
                name: None,
                sketch: Sketch {
                    plane: id(11),
                    curves: vec![SketchCurve {
                        id: ferritecad_types::StableEntityId::new(),
                        construction: false,
                        projection: None,
                        geometry: SketchGeometry::Line {
                            start: Point2::new(35., 13.)?,
                            end: Point2::new(37., 11.)?,
                        },
                    }],
                    constraints: vec![],
                },
            },
            EditChange::AddFeature {
                object: id(13),
                body: id(2),
                name: None,
                feature: FeatureAddition::Rib {
                    sketch: id(12),
                    thickness: number(2.),
                    draft: number(0.),
                    side: RibSide::Both,
                },
            },
            repeat(id(2), &[id(13)], circle()?),
        ],
        0,
    );
    // Integral of (8 - sqrt(16 - y²))² / 2 across the two-millimetre web.
    let web = 80. - 1. / 3. - 8. * (15f64.sqrt() + 16. * 0.25f64.asin());
    measure(&p(1), webs::id(20), 24000. + PI * 16. * 6. + 4. * web)?;
    Ok(())
}

#[test]
fn restored_sources_build_the_tool_at_its_original_support() -> Result<()> {
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    use ferritecad_kernel::GeometryKernel;
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    for post in [false, true] {
        let path = tmp
            .path()
            .join(if post { "post.fcad" } else { "bracket.fcad" });
        let (source, change, volume) = if post {
            use posts::id;
            posts::plate(&path, Unit::Millimeter, 10., vec![centre(1, 10., 10.)?])?.close()?;
            (id(7), boss(4.), 24000. + PI * 12. * 6. * 2.)
        } else {
            webs::bracket(&path, 0., &[[7., 13.], [13., 7.]], false)?;
            (webs::id(7), rib(), 7500. + 800.)
        };
        let mut d = Document::open(&path)?;
        d.write_changes(&[change])?;
        let mut k = ferritecad_occt::OcctKernel::new()?;
        let mut cache = CacheStore::open(
            d.cache_path(),
            d.meta().document_id,
            k.identity().id(),
            k.identity().version(),
        )?;
        let ctx = OperationContext::default();
        rebuild_cached(&d, &mut k, &mut cache, &ctx)?
            .0
            .release_all(&mut k);
        let pattern = webs::id(20);
        if post {
            use posts::id;
            d.write_changes(&[
                EditChange::AddDatumPlane {
                    object: id(12),
                    name: None,
                    plane: DatumPlane::Fixed {
                        placement: Transform::from_rows([
                            [0., 0., 1., 30.],
                            [1., 0., 0., 0.],
                            [0., 1., 0., 0.],
                        ])?,
                    },
                },
                repeat(
                    id(2),
                    &[source],
                    PatternTransform::Mirror {
                        plane: PatternPlane::Datum { object: id(12) },
                    },
                ),
            ])?;
        } else {
            d.write_changes(&[repeat(webs::id(3), &[source], row(2., 6., [0., 0., 1.]))])?;
        }
        let names = measure(&path, pattern, volume)?;
        for outcome in [CacheOutcome::Miss, CacheOutcome::Hit] {
            let (cached, events) = rebuild_cached(&d, &mut k, &mut cache, &ctx)?;
            assert!(cached.all_built(), "{:?}", cached.report());
            for (feature, result) in [(source, CacheOutcome::Hit), (pattern, outcome)] {
                assert!(
                    events
                        .iter()
                        .any(|e| e.feature == feature && e.outcome == result),
                    "{events:?}"
                );
            }
            let faces = cached.topology().features[&pattern]
                .entities
                .iter()
                .filter(|(h, _)| h.kind() == SubShapeKind::Face)
                .map(|(_, n)| n.digest)
                .collect::<BTreeSet<_>>();
            assert_eq!(names, faces);
            cached.release_all(&mut k);
            assert_eq!(k.live_shape_count(), 0);
        }
    }
    Ok(())
}
