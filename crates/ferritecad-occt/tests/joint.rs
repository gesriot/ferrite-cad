// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_eval::rebuild_cold;
use ferritecad_fixtures::joint::*;
use ferritecad_kernel::{
    BooleanKind, BooleanRequest, GeometryKernel, OperationContext, ShapeHandle, SubShapeKind,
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
fn joint_fit_profiles_and_clearances() -> Result<()> {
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
        let t = 2. + random() * 2.;
        let span = 36. + random() * 10.;
        stock(&mut d, t, span)?;
        let n = |v| Expression::constant(v).expect("finite");
        let gap = random() * 0.24 + 0.05;
        let radius = if i % 3 == 0 { 0. } else { 0.3 + random() * 0.5 };
        let (count, width) = if i % 2 == 0 {
            let c = 2. + f64::from(i % 5);
            (c, span / (2. * c))
        } else {
            let w = 3. + random() * 2.;
            ((span / (2. * w)).floor(), w)
        };
        let dims = JointDimensions {
            count: n(if i % 2 == 0 { count } else { 0. }),
            width: n(if i % 2 == 0 { 0. } else { width }),
            clearance: n(gap),
            radius: n(radius),
        };
        d.write_changes(&pair(faces(&d, &mut k)?, dims))?;
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        let [a, c] = [8, 9].map(|n| b.shape(id(n)).expect("built"));
        for n in [8, 9] {
            let ambiguous = b.topology().features[&id(n)]
                .ambiguous()
                .collect::<Vec<_>>();
            assert!(ambiguous.is_empty(), "{n} {ambiguous:?}");
            closed(&mut k, b.shape(id(n)).expect("shape"))?;
        }
        let stock = 20. * span * t;
        near(k.shape_stats(a)?.1 - stock, count * width * t * t);
        near(
            stock - k.shape_stats(c)?.1,
            count
                * t
                * ((width + 2. * gap) * (t + gap) + (std::f64::consts::PI - 2.) * radius * radius),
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
        let fingers = vertices(8)?;
        let sockets = vertices(9)?;
        let has = |v: &[[f64; 3]], q: [f64; 3]| {
            assert!(
                v.iter().any(|p| (0..3).all(|i| (p[i] - q[i]).abs() < 1e-7)),
                "missing {q:?}"
            )
        };
        for j in 0..count as usize {
            let y = (2. * j as f64 + 1. - count) * width;
            let s = 2_f64.sqrt() * radius;
            for sign in [-1., 1.] {
                let edge = y + sign * width / 2.;
                let side = edge + sign * gap;
                for z in [0., t] {
                    for x in [0., t] {
                        has(&fingers, [x, edge, z]);
                    }
                    for x in [0., t + gap - s] {
                        has(&sockets, [x, side, z]);
                    }
                    has(&sockets, [t + gap, side - sign * s, z]);
                }
            }
        }
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn oversized_cutter_refuses_the_pair_repeatedly() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut d = Document::create(dir.path().join("plate.fcad"))?;
    let mut k = OcctKernel::new()?;
    stock(&mut d, 3., 40.)?;
    d.write_changes(&pair(
        faces(&d, &mut k)?,
        JointDimensions {
            radius: Expression::constant(3.)?,
            ..dimensions()
        },
    ))?;
    for _ in 0..12 {
        let b = rebuild_cold(&d, &mut k, &Default::default())?;
        assert!(!b.all_built());
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn joint_size_columns_drive_all_dimensions() -> Result<()> {
    use ExpressionSlot::*;
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let mut doc = Document::create(dir.path().join("sizes.fcad"))?;
    stock(&mut doc, 3., 40.)?;
    doc.write_changes(&pair(faces(&doc, &mut k)?, dimensions()))?;
    let mut changes = Vec::new();
    for (i, (slot, name, value)) in [
        (JointCount, "tabs", "4"),
        (JointWidth, "tabwidth", "0 mm"),
        (JointClearance, "play", "0.2 mm"),
        (JointRadius, "tool", "0.5 mm"),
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
        "Size,tabs,tabwidth,play,tool\nFirst,4,0,0.2,0.5\nSecond,0,3,0.15,0.4",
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
