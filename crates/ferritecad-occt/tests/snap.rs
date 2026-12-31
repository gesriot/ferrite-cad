// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_eval::rebuild_cold;
use ferritecad_fixtures::snap::*;
use ferritecad_kernel::{
    BooleanKind, BooleanRequest, GeometryKernel, NamingInput, OperationContext, ShapeHandle,
    SubShapeKind,
};
use ferritecad_occt::OcctKernel;
use ferritecad_types::Result;
use std::collections::BTreeMap;

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
// Binary STL drops the B-Rep incidence. Check both orientations of every
// edge after the writer has rounded the coordinates to single precision.
fn closed(k: &mut OcctKernel, h: ShapeHandle) -> Result<()> {
    let bytes = ferritecad_export::binary_stl(&k.tessellate(
        h,
        &Default::default(),
        &OperationContext::default(),
    )?)?;
    let mut sides = BTreeMap::new();
    for tri in bytes[84..].as_chunks::<50>().0 {
        let p = tri[12..48].as_chunks::<12>().0;
        for i in 0..3 {
            let (a, b) = (p[i], p[(i + 1) % 3]);
            assert_ne!(a, b);
            *sides.entry((a, b)).or_insert(0usize) += 1;
        }
    }
    assert!(!sides.is_empty());
    for (&(a, b), &n) in &sides {
        assert_eq!(n, 1);
        assert_eq!(sides.get(&(b, a)), Some(&1));
    }
    Ok(())
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-7 * b.abs().max(1.), "{a} vs {b}");
}

#[test]
fn snap_fit_profiles_and_clearances() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let mut seed = 673228u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(seed) / f64::from(u32::MAX)
    };
    for i in 0..200 {
        let mut d = Document::create(dir.path().join(format!("{i}.fcad")))?;
        let wall = 2. + random();
        stock(&mut d, wall, 22. + random())?;
        let n = |v| Expression::constant(v).expect("finite");
        let style = if i % 2 == 0 {
            SnapStyle::Window
        } else {
            SnapStyle::Ledge
        };
        let dims = SnapDimensions {
            length: n(8. + random() * 5.),
            width: n(3. + random()),
            thickness: n(1. + random()),
            entry: n(0.4 + random() * 0.4),
            release: n(0.8 + random() * 0.6),
            clearance: n(0.1 + random() * 0.25),
            reach: n(0.7 + random() * 0.6),
            count: n(1. + f64::from(i % 3)),
            y: n(-10.),
            ..dimensions()
        };
        let [_, y, _, l, t, w, p, entry, release, g, count, pitch] = dims.values();
        let peak = l + p / release.tan();
        let end = peak + p / entry.tan();
        d.write_changes(&pair(faces(&d, &mut k)?, style, dims))?;
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        let [a, c] = [8, 9].map(|n| b.shape(id(n)).expect("built"));
        for n in [8, 9] {
            assert_eq!(b.topology().features[&id(n)].ambiguous().count(), 0);
            closed(&mut k, b.shape(id(n)).expect("shape"))?;
        }
        near(
            k.shape_stats(a)?.1 - 2400.,
            count * w * (t * end + p * (end - l) / 2.),
        );
        let delta = if style == SnapStyle::Window {
            -wall * (end - l + 2. * g)
        } else {
            p * t
        };
        near(
            k.shape_stats(c)?.1 - k.shape_stats(b.shape(id(7)).expect("stock"))?.1,
            count * (w + 2. * g) * delta,
        );
        let fused = k
            .boolean(&BooleanRequest::new(BooleanKind::Fuse, a, c)?, &ctx)?
            .shape;
        near(
            k.shape_stats(fused)?.1,
            k.shape_stats(a)?.1 + k.shape_stats(c)?.1,
        );
        k.release(fused);
        // These are plane faces. Check the two ends of each generator, for
        // every instance, so the gap holds over the whole width.
        let mut vertices = |n| {
            b.topology().features[&id(n)]
                .topology
                .entities(SubShapeKind::Vertex)
                .map(|v| k.vertex_point(v).map(|p| [p.x, p.y, p.z]))
                .collect::<Result<Vec<_>>>()
        };
        let hook = vertices(8)?;
        let receiver = vertices(9)?;
        let has = |v: &[[f64; 3]], q: [f64; 3]| {
            assert!(
                v.iter().any(|p| (0..3).all(|i| (p[i] - q[i]).abs() < 1e-7)),
                "missing {q:?}"
            )
        };
        for j in 0..count as usize {
            for sign in [-1., 1.] {
                let side = y + j as f64 * pitch + sign * w / 2.;
                let front = if style == SnapStyle::Window {
                    -g
                } else {
                    -g - p
                };
                for z in [0., l, end] {
                    has(&hook, [front, side, z]);
                }
                has(&hook, [front + p, side, peak]);
                for x in if style == SnapStyle::Window {
                    [0., wall]
                } else {
                    [-p, 0.]
                } {
                    has(&receiver, [x, side + sign * g, l - g]);
                    has(
                        &receiver,
                        [
                            x,
                            side + sign * g,
                            if style == SnapStyle::Window {
                                end + g
                            } else {
                                l - g - t
                            },
                        ],
                    );
                }
            }
        }
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn snap_fit_rebuild_and_refusal_are_repeatable() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let mut d = Document::create(dir.path().join("snap.fcad"))?;
    stock(&mut d, 3., 20.)?;
    d.write_changes(&pair(faces(&d, &mut k)?, SnapStyle::Window, dimensions()))?;
    let mut names = None;
    for _ in 0..12 {
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        let current = [8, 9].map(|n| {
            let h = b.shape(id(n)).expect("built");
            assert!(
                k.naming_history(h)
                    .expect("history")
                    .relations
                    .iter()
                    .any(|(i, _, _)| matches!(i, NamingInput::Detail(_)))
            );
            b.topology().features[&id(n)]
                .entities
                .values()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
        });
        assert_eq!(&current, names.get_or_insert_with(|| current.clone()));
        b.release_all(&mut k);
    }
    d.write_changes(&[EditChange::constant(id(8), ExpressionSlot::SnapY, 80.)?])?;
    for _ in 0..12 {
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        assert!(!b.all_built());
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn snap_edits_rebuild_the_catch_and_keep_the_profile_names() -> Result<()> {
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    use ferritecad_fixtures::result_sets::{extrusion, rectangle};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let mut d = Document::create(dir.path().join("housing.fcad"))?;
    stock(&mut d, 3., 20.)?;
    let mut changes = pair(faces(&d, &mut k)?, SnapStyle::Window, dimensions());
    let EditChange::AddFeature {
        feature: FeatureAddition::Catch { hook, .. },
        ..
    } = &mut changes[1]
    else {
        unreachable!()
    };
    *hook = id(3);
    assert!(d.write_changes(&changes).is_err());
    d.write_changes(&pair(faces(&d, &mut k)?, SnapStyle::Window, dimensions()))?;
    let mut cache = CacheStore::open(
        dir.path().join("cache"),
        d.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    let mut names = None;
    for i in 0..4 {
        if i == 2 {
            d.write_changes(&[
                EditChange::constant(id(3), ExpressionSlot::ExtrudeDistance, 4.)?,
                EditChange::constant(id(7), ExpressionSlot::ExtrudeDistance, 23.)?,
                EditChange::constant(id(8), ExpressionSlot::SnapClearance, 0.35)?,
            ])?;
        }
        let (b, events) = rebuild_cached(&d, &mut k, &mut cache, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        let current = [8, 9].map(|n| {
            assert!(
                events.iter().any(|e| e.feature == id(n)
                    && e.outcome
                        == if i % 2 == 0 {
                            CacheOutcome::Miss
                        } else {
                            CacheOutcome::Hit
                        }),
                "{events:?}"
            );
            b.topology().features[&id(n)]
                .bindings
                .keys()
                .copied()
                .collect::<Vec<_>>()
        });
        assert_eq!(&current, names.get_or_insert_with(|| current.clone()));
        b.release_all(&mut k);
    }
    let mut cut = extrusion(id(11), SolidOperation::Cut, 5.)?;
    if let FeatureAddition::Extrude { reversed, .. } = &mut cut {
        *reversed = true
    }
    d.write_changes(&[
        EditChange::SetRollback {
            object: id(2),
            feature: Some(id(3)),
        },
        EditChange::AddSketch {
            object: id(11),
            name: None,
            sketch: rectangle(id(1), [-15., 8.], [-8., 12.])?,
        },
        EditChange::AddFeature {
            body: id(2),
            object: id(12),
            name: None,
            feature: cut,
        },
        EditChange::SetRollback {
            object: id(2),
            feature: None,
        },
    ])?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    b.release_all(&mut k);
    let objects = d.objects()?;
    let ObjectPayload::Sketch(wall) = &objects
        .iter()
        .find(|o| o.id == id(5))
        .expect("wall")
        .payload
    else {
        unreachable!()
    };
    let wider = rectangle(id(1), [0., -20.], [3.8, 20.])?;
    d.write_changes(
        &wall
            .curves
            .iter()
            .zip(wider.curves)
            .map(|(old, new)| EditChange::SetCurveGeometry {
                sketch: id(5),
                curve: old.id,
                geometry: new.geometry,
            })
            .collect::<Vec<_>>(),
    )?;

    // Insert a round ahead of the detail, then change its radius.
    let b = rebuild_cold(&d, &mut k, &Default::default())?;
    let base = &b.topology().features[&id(3)];
    let caps = [false, true].map(|end| {
        ferritecad_fixtures::datum_planes::sweep_face(&b, &mut k, id(3), NamingInput::Cap { end })
            .expect("cap")
            .meaning
            .digest
    });
    let edge = base
        .topology
        .entities(SubShapeKind::Edge)
        .find(|e| {
            base.topology.adjacent_faces[e]
                .iter()
                .all(|f| !caps.contains(&base.entities[f].digest))
        })
        .expect("vertical edge");
    let digest = base.entities[&edge].digest;
    let reference = EntityReference::new(ReferenceMeaning {
        producer: b.topology().producer(&digest).expect("owner"),
        kind: EntityKind::Edge,
        digest,
        selection: Selection::One,
    });
    b.release_all(&mut k);
    d.write_changes(&[
        EditChange::SetRollback {
            object: id(2),
            feature: Some(id(3)),
        },
        EditChange::AddFeature {
            object: id(17),
            body: id(2),
            name: None,
            feature: FeatureAddition::Fillet {
                variable: None,
                edges: vec![reference],
                radius_mm: Expression::constant(0.8)?,
            },
        },
        EditChange::SetRollback {
            object: id(2),
            feature: None,
        },
    ])?;
    for r in [0.9, 1.2] {
        d.write_changes(&[EditChange::constant(
            id(17),
            ExpressionSlot::FilletRadius,
            r,
        )?])?;
        let b = rebuild_cold(&d, &mut k, &Default::default())?;
        assert!(b.all_built(), "{:?}", b.report());
        closed(&mut k, b.shape(id(8)).expect("built after rounding"))?;
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn snap_size_columns_drive_all_dimensions() -> Result<()> {
    use ExpressionSlot::*;
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let mut doc = Document::create(dir.path().join("sizes.fcad"))?;
    stock(&mut doc, 3., 22.)?;
    doc.write_changes(&pair(faces(&doc, &mut k)?, SnapStyle::Window, dimensions()))?;
    let mut changes = Vec::new();
    for (i, (slot, name, value)) in [
        (SnapX, "px", "0 mm"),
        (SnapY, "py", "0 mm"),
        (SnapDirection, "bearing", "0 deg"),
        (SnapLength, "arm", "10 mm"),
        (SnapThickness, "web", "1.5 mm"),
        (SnapWidth, "span", "5 mm"),
        (SnapReach, "reach", "1 mm"),
        (SnapEntry, "ramp", "30 deg"),
        (SnapRelease, "back", "60 deg"),
        (SnapClearance, "play", "0.2 mm"),
        (SnapCount, "copies", "1"),
        (SnapPitch, "step", "10 mm"),
    ]
    .into_iter()
    .enumerate()
    {
        changes.push(EditChange::AddParameter {
            object: id(20 + i),
            name: name.into(),
            dimension: slot.dimension(),
            expression: value.into(),
        });
        changes.push(EditChange::SetExpressionText {
            object: id(8),
            slot,
            source: name.into(),
        });
    }
    doc.write_changes(&changes)?;
    let table = SizeTable::from_csv(
        "Size,px,py,bearing,arm,web,span,reach,ramp,back,play,copies,step\nFirst,0,0,0 deg,10,1.5,5,1,30 deg,60 deg,0.2,1,10\nSecond,0,-6,0 deg,11,1.6,6,1.2,35 deg,65 deg,0.25,2,12",
        &doc.objects()?,
        None,
    )?;
    doc.write_changes(&[EditChange::SetSizes(Box::new(table))])?;
    let mut volumes = Vec::new();
    for name in ["First", "Second", "First"] {
        doc.write_changes(&[doc.sizes()?.expect("table").selected(name)?])?;
        let b = rebuild_cold(&doc, &mut k, &Default::default())?;
        assert!(b.all_built(), "{:?}", b.report());
        volumes.push(k.shape_stats(b.shape(id(9)).expect("built"))?.1);
        b.release_all(&mut k);
    }
    assert!((volumes[0] - volumes[1]).abs() > 1e-6);
    assert!((volumes[0] - volumes[2]).abs() < 1e-7);
    Ok(())
}
