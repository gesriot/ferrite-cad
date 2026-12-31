// SPDX-License-Identifier: MIT
#[allow(dead_code)]
#[path = "../../ferritecad-fixtures/tests/support/pattern_model.rs"]
mod model;
use ferritecad_document::*;
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_fixtures::{
    datum_planes::{circle, sweep_face},
    result_sets::rectangle,
};
use ferritecad_kernel::{GeometryKernel, NamingInput, OperationContext, ShapeHandle, SubShapeKind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::Result;
use model::id;
use std::{
    collections::{BTreeMap, BTreeSet},
    f64::consts::PI,
};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn grid(
    d: &mut Document,
    k: &mut OcctKernel,
    cell: CellShape,
    through: bool,
    dimensions: [f64; 4],
) -> Result<()> {
    let b = rebuild_cold(d, k, &Default::default())?;
    let face = sweep_face(&b, k, id(3), NamingInput::Cap { end: true })?;
    b.release_all(k);
    let [size, wall, margin, depth] = dimensions.map(|v| Expression::constant(v).expect("finite"));
    d.write_changes(&[model::add(
        6,
        FeatureAddition::Grid {
            faces: vec![face],
            cell,
            through,
            dimensions: Box::new(GridDimensions {
                size,
                wall,
                margin,
                depth,
            }),
        },
    )])?;
    Ok(())
}

fn cells(k: &mut OcctKernel, b: &RebuildResult) -> Result<usize> {
    let h = b.shape(id(6)).expect("grid");
    Ok(k.naming_history(h)?
        .relations
        .iter()
        .filter_map(|(from, _, _)| match from {
            NamingInput::Detail(index) => Some(index >> 4),
            _ => None,
        })
        .collect::<BTreeSet<_>>()
        .len())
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
fn grid_two_hundred_plates_keep_webs_and_margins() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut seed = 557321u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(seed) / f64::from(u32::MAX)
    };
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    for i in 0..200 {
        let mut d = Document::create(dir.path().join(format!("{i}.fcad")))?;
        let x = 11. + random() * 3.;
        let y = 10. + random() * 2.;
        let t = 3. + random();
        let hole = 1. + random();
        let size = 3.5 + random();
        let wall = 0.7 + random() * 0.4;
        let margin = 0.6 + random() * 0.5;
        let mut sketch = rectangle(id(1), [-x, -y], [x, y])?;
        sketch.curves.extend(circle(id(1), [0., 0.], hole)?.curves);
        model::base(&mut d, sketch, t)?;
        use CellShape::*;
        let cell = [Square, Hexagon, Triangle, Circle][i % 4];
        let through = i % 8 < 4;
        grid(&mut d, &mut k, cell, through, [size, wall, margin, 1.])?;
        let b = rebuild_cold(&d, &mut k, &Default::default())?;
        assert!(b.all_built(), "{i} {cell:?} {:?}", b.report());
        let h = b.shape(id(6)).expect("solid");
        let count = cells(&mut k, &b)?;
        assert!(count > 0);
        let area = size
            * size
            * match cell {
                Square => 1.,
                Hexagon => 3f64.sqrt() / 2.,
                Triangle => 3. * 3f64.sqrt() / 4.,
                Circle => PI / 4.,
            };
        near(
            k.shape_stats(h)?.1,
            (4. * x * y - PI * hole * hole) * t
                - count as f64 * area * if through { t } else { 1. },
        );
        let topology = &b.topology().features[&id(6)];
        assert_eq!(topology.ambiguous().count(), 0);
        let mut groups = BTreeMap::<u64, Vec<_>>::new();
        for (src, _, dst) in k.naming_history(h)?.relations {
            if let (NamingInput::Detail(index), Some(face)) = (src, dst) {
                if index % 16 == 1 {
                    assert!(!through);
                    continue;
                }
                assert_eq!(face.kind(), SubShapeKind::Face);
                groups.entry(index >> 4).or_default().push(face);
            }
        }
        // Use the actual analytic walls to check the closest points, including
        // the circular fastener and all neighbours, independently of the lattice.
        let stock = b.shape(id(3)).expect("plate");
        let sides = b.topology().features[&id(3)]
            .topology
            .entities(SubShapeKind::Face)
            .filter(|f| !k.face_plane(*f).is_ok_and(|(_, n, _)| n[2].abs() > 0.1))
            .collect::<Vec<_>>();
        assert_eq!(sides.len(), 5);
        let ctx = OperationContext::default();
        let mut check = |a, b, min: f64| -> Result<()> {
            let pair = [a, b].map(|part: ferritecad_kernel::SubShapeHandle| {
                ferritecad_kernel::LocatedElement {
                    shape: part.shape(),
                    part: Some(part),
                    world: ferritecad_types::Transform::IDENTITY,
                }
            });
            let measured = k.measure_between(pair, &ctx)?.distance;
            assert!(measured + 1e-7 >= min, "{cell:?} {measured} < {min}");
            Ok(())
        };
        assert_ne!(h, stock);
        for (address, faces) in &groups {
            for &a in faces {
                for &s in &sides {
                    check(a, s, margin)?;
                }
                for other in groups.range(..*address).flat_map(|(_, v)| v) {
                    check(a, *other, wall)?;
                }
            }
        }
        closed(&mut k, h)?;
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn grid_one_thousand_in_one_cut_and_stable_names() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let mut d = Document::create(dir.path().join("plate.fcad"))?;
    model::base(&mut d, rectangle(id(1), [-2., -2.], [158., 98.])?, 2.)?;
    grid(&mut d, &mut k, CellShape::Square, true, [2., 2., 0.75, 1.])?;
    let mut names = None;
    for pass in 0..2 {
        if pass == 1 {
            d.write_changes(&[
                EditChange::constant(id(6), ExpressionSlot::GridSize, 1.9)?,
                EditChange::constant(id(6), ExpressionSlot::GridWall, 2.1)?,
            ])?;
        }
        let b = rebuild_cold(&d, &mut k, &Default::default())?;
        assert!(b.all_built(), "{:?}", b.report());
        let named = &b.topology().features[&id(6)];
        assert_eq!(cells(&mut k, &b)?, 1000);
        assert_eq!(named.ambiguous().count(), 0);
        assert_eq!(named.named_face_count(), 4006);
        let current = named.bindings.keys().copied().collect::<Vec<_>>();
        assert_eq!(&current, names.get_or_insert_with(|| current.clone()));
        let h = b.shape(id(6)).expect("grid");
        near(
            k.shape_stats(h)?.1,
            32000. - 2000. * if pass == 0 { 4. } else { 3.61 },
        );
        closed(&mut k, h)?;
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn grid_no_fit_and_too_deep_are_refused_every_time() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let mut d = Document::create(dir.path().join("plate.fcad"))?;
    model::base(&mut d, rectangle(id(1), [-5., -5.], [5., 5.])?, 2.)?;
    grid(&mut d, &mut k, CellShape::Square, false, [6., 1., 2.1, 1.])?;
    for i in 0..24 {
        if i == 12 {
            d.write_changes(&[
                EditChange::constant(id(6), ExpressionSlot::GridMargin, 1.)?,
                EditChange::constant(id(6), ExpressionSlot::GridDepth, 3.)?,
            ])?;
        }
        let b = rebuild_cold(&d, &mut k, &Default::default())?;
        assert!(!b.all_built(), "{i}");
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn grid_keeps_fastener_axes_and_skips_hidden_cell_lines() -> Result<()> {
    use ferritecad_kernel::{DrawingPart, DrawingView, LineKind};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let mut d = Document::create(dir.path().join("part.fcad"))?;
    let mut plate = rectangle(id(1), [-15., -15.], [15., 15.])?;
    plate.curves.extend(circle(id(1), [0., 0.], 1.)?.curves);
    model::base(&mut d, plate, 3.)?;
    grid(&mut d, &mut k, CellShape::Circle, true, [4., 1., 1., 1.])?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    let h = b.shape(id(6)).expect("built");
    let parts = [DrawingPart {
        shape: h,
        placement: ferritecad_types::Transform::IDENTITY,
    }];
    let views = [DrawingView::Top, DrawingView::Front];
    let walls = b.topology().grid_faces(h);
    assert_eq!(walls.len(), cells(&mut k, &b)?);
    let lines = k.drawing_with_grids(&parts, &views, 1., true, &walls, &ctx)?;
    let full = k.sheet_drawing(&parts, &views, 1., &ctx)?;
    for (actual, all) in lines.views.iter().zip(&full.views) {
        let count = |v: &Vec<ferritecad_kernel::DrawingLine>, kind| {
            v.iter().filter(|l| l.kind == kind).count()
        };
        assert_eq!(
            count(actual, LineKind::Visible),
            count(all, LineKind::Visible)
        );
        assert!(count(actual, LineKind::Hidden) < count(all, LineKind::Hidden));
        assert!((1..=2).contains(&count(actual, LineKind::Center)));
    }
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn grid_size_columns_drive_all_dimensions() -> Result<()> {
    use ExpressionSlot::*;
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let mut doc = Document::create(dir.path().join("sizes.fcad"))?;
    model::base(&mut doc, rectangle(id(1), [-15., -15.], [15., 15.])?, 3.)?;
    grid(
        &mut doc,
        &mut k,
        CellShape::Hexagon,
        false,
        [6., 1., 2., 1.],
    )?;
    let mut changes = Vec::new();
    for (i, (slot, name, value)) in [
        (GridSize, "opening", "6 mm"),
        (GridWall, "web", "1 mm"),
        (GridMargin, "border", "2 mm"),
        (GridDepth, "recess", "1 mm"),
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
            object: id(6),
            slot,
            source: name.into(),
        });
    }
    doc.write_changes(&changes)?;
    let table = SizeTable::from_csv(
        "Size,opening,web,border,recess\nFirst,6,1,2,1\nSecond,4,1.2,1,2",
        &doc.objects()?,
        None,
    )?;
    doc.write_changes(&[EditChange::SetSizes(Box::new(table))])?;
    let mut volumes = Vec::new();
    for name in ["First", "Second", "First"] {
        doc.write_changes(&[doc.sizes()?.expect("table").selected(name)?])?;
        let b = rebuild_cold(&doc, &mut k, &Default::default())?;
        assert!(b.all_built(), "{:?}", b.report());
        volumes.push(k.shape_stats(b.shape(id(6)).expect("built"))?.1);
        b.release_all(&mut k);
    }
    assert!((volumes[0] - volumes[1]).abs() > 1e-6);
    assert!((volumes[0] - volumes[2]).abs() < 1e-7);
    Ok(())
}

#[test]
fn grid_follows_rounds_plate_thickness_and_new_holes() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let mut d = Document::create(dir.path().join("edit-grid.fcad"))?;
    model::base(&mut d, rectangle(id(1), [-15., -15.], [15., 15.])?, 3.)?;
    grid(&mut d, &mut k, CellShape::Hexagon, true, [4., 1., 1., 1.])?;
    let b = rebuild_cold(&d, &mut k, &Default::default())?;
    let initial = cells(&mut k, &b)?;
    b.release_all(&mut k);
    d.write_changes(&[
        EditChange::constant(id(3), ExpressionSlot::ExtrudeDistance, 4.)?,
        EditChange::SetRollback {
            object: id(2),
            feature: Some(id(3)),
        },
        model::sketch(11, circle(id(1), [0., 0.], 1.)?)?,
        model::add(
            12,
            ferritecad_fixtures::result_sets::extrusion(id(11), SolidOperation::Cut, 5.)?,
        ),
        EditChange::SetRollback {
            object: id(2),
            feature: None,
        },
    ])?;
    let b = rebuild_cold(&d, &mut k, &Default::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    assert_eq!(cells(&mut k, &b)?, initial - 1);
    b.release_all(&mut k);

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
        closed(&mut k, b.shape(id(6)).expect("built after rounding"))?;
        b.release_all(&mut k);
    }
    Ok(())
}
