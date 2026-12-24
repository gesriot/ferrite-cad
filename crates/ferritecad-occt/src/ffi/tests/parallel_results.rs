// SPDX-License-Identifier: MIT
use super::single_pass::{assert_raw_mesh_bit_identical, make_box, make_cylinder};
use super::*;
use crate::OcctKernel;
use ferritecad_document::*;
use ferritecad_eval::rebuild_cold;
use ferritecad_fixtures::datum_planes::circle;
use ferritecad_kernel::{
    BooleanKind, GeometryKernel, OperationContext, PatternLayout, SubShapeKind,
};
use ferritecad_topology::archive_feature;
use ferritecad_types::{StableEntityId, Transform, Unit, Vec3};
use std::f64::consts::{FRAC_PI_2, TAU};

#[path = "../../../../ferritecad-fixtures/tests/support/hole_model.rs"]
mod holes;
#[path = "../../../../ferritecad-fixtures/tests/support/pattern_model.rs"]
mod patterns;
use patterns::id;

unsafe extern "C" {
    fn fc_test_parallel_boolean(tools: i32) -> i32;
    fn fc_test_set_booleans_serial(session: *mut RawSession, serial: i32);
    fn fc_test_parallel_booleans(session: *const RawSession) -> usize;
    fn fc_test_shift_edge_curve(session: *mut RawSession, id: u64) -> i32;
}

fn parallel_count(session: &Session) -> usize {
    // SAFETY: the session owns the counter and no operation is in flight.
    unsafe { fc_test_parallel_booleans(session.raw) }
}

#[test]
fn parallel_validation_rejects_a_displaced_curve_on_a_connected_solid() -> Result<()> {
    let mut session = Session::new()?;
    let shape = make_box(&mut session, 60., 40., 10.);
    // SAFETY: this test alone owns the box. The helper also runs the topology-only check.
    assert_eq!(unsafe { fc_test_shift_edge_curve(session.raw, shape) }, 1);
    let (count, _, valid, free, null) = session.solid_properties(shape)?;
    assert_eq!((count, valid, free, null), (1, false, false, false));
    session.release(shape);
    Ok(())
}

#[test]
fn the_eighth_tool_enables_parallel_execution() {
    // SAFETY: a pure predicate on the number of tools.
    let decisions = [7, 8, 9].map(|n| unsafe { fc_test_parallel_boolean(n) });
    assert_eq!(decisions, [0, 1, 1]);
}

#[test]
fn cancel_a_parallel_cut_then_reuse_and_empty_the_session() -> Result<()> {
    const COPIES: u16 = 16;
    extern "C" fn cancel_in_build(context: *mut c_void) -> i32 {
        // SAFETY: the atomic lives through Build, including progress polls on worker threads.
        let polls = unsafe { &*context.cast::<AtomicUsize>() };
        // Allow the entry poll and one per transform. Cancel on the first progress poll.
        i32::from(polls.fetch_add(1, Ordering::Relaxed) > usize::from(COPIES))
    }

    let mut session = Session::new()?;
    let plate = make_box(&mut session, 200., 40., 10.);
    let tool = make_cylinder(&mut session, [10., 20.], 3., -2., 12., true);
    let row = PatternLayout::Linear {
        count: COPIES + 1,
        direction: Vec3::X,
        pitch: 10.,
    };
    let pattern = RawPattern::from(row);
    let polls = AtomicUsize::new(0);
    let (mut result, mut removed, mut error) = (0, 0., RawError::empty());
    // SAFETY: all inputs, the counter and the distinct writable outputs outlive the call.
    let status = unsafe {
        fc_occt_boolean(
            session.raw,
            0,
            plate,
            &tool,
            1,
            0,
            &pattern,
            Some(cancel_in_build),
            std::ptr::from_ref(&polls).cast_mut().cast(),
            &mut result,
            &mut removed,
            &mut error,
        )
    };
    assert_eq!(parallel_count(&session), 1);
    assert_eq!(status, STATUS_CANCELLED);
    // Entry, transforms and the post-Build check alone cannot satisfy this.
    assert!(polls.load(Ordering::Relaxed) > usize::from(COPIES) + 2);
    assert_eq!(result, 0);
    assert_eq!(session.live_shape_count(), 2);
    let (cut, _) = session.boolean(
        BooleanKind::Cut,
        plate,
        tool,
        Some(row),
        &CancelToken::new(),
    )?;
    assert_eq!(parallel_count(&session), 2);
    for handle in [cut, tool, plate] {
        session.release(handle);
    }
    assert_eq!(session.live_shape_count(), 0);
    Ok(())
}

fn compare_rebuilds(doc: &Document, expected_parallel: usize) -> Result<()> {
    let mut serial = OcctKernel::new()?;
    let mut normal = OcctKernel::new()?;
    // SAFETY: only this test uses the live reference session.
    unsafe { fc_test_set_booleans_serial(serial.native_session().0.raw, 1) };
    let ctx = OperationContext::default();
    let a = rebuild_cold(doc, &mut serial, &ctx)?;
    let b = rebuild_cold(doc, &mut normal, &ctx)?;
    assert!(a.all_built(), "{:?}", a.report());
    assert!(b.all_built(), "{:?}", b.report());
    assert_eq!(parallel_count(serial.native_session().0), 0);
    assert_eq!(parallel_count(normal.native_session().0), expected_parallel);
    assert!(
        a.topology()
            .features
            .keys()
            .eq(b.topology().features.keys())
    );
    for &feature in a.topology().features.keys() {
        let left = a.shape(feature).expect("serial result");
        let right = b.shape(feature).expect("normal result");
        let (faces, volume) = serial.shape_stats(left)?;
        let (other_faces, other_volume) = normal.shape_stats(right)?;
        assert_eq!(
            (faces, volume.to_bits()),
            (other_faces, other_volume.to_bits())
        );
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            assert_eq!(
                serial.projected_bounds(left, axis)?.map(f64::to_bits),
                normal.projected_bounds(right, axis)?.map(f64::to_bits)
            );
        }
        assert!(
            serial.encode_shape(left)? == normal.encode_shape(right)?,
            "{feature}"
        );
        // archive_feature calls encode_shape_with and binds names, ancestry and
        // incidence to archive slots, eliminating only session-local handles.
        let reference = archive_feature(&mut serial, a.topology(), feature)?;
        let current = archive_feature(&mut normal, b.topology(), feature)?;
        assert!(
            reference.blob().bytes() == current.blob().bytes(),
            "{feature}"
        );
        assert!(
            reference == current,
            "naming or incidence changed for {feature}"
        );
    }

    let mesh = |kernel: &mut OcctKernel, result: &ferritecad_eval::RebuildResult| {
        let body = result.shape(id(2)).expect("body");
        kernel
            .native_session()
            .0
            .tessellate(body.index(), 0.1, 0.5, false, &CancelToken::new())
    };
    assert_raw_mesh_bit_identical("body", &mesh(&mut serial, &a)?, &mesh(&mut normal, &b)?);
    a.release_all(&mut serial);
    b.release_all(&mut normal);
    assert_eq!(
        (serial.live_shape_count(), normal.live_shape_count()),
        (0, 0)
    );
    Ok(())
}

#[test]
fn the_source_does_not_count_towards_the_parallel_threshold() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for (count, expected) in [(8, 0), (9, 1)] {
        let mut plate = patterns::plate(&dir.path().join(format!("{count}.fcad")), 120.)?;
        plate.write_changes(&[patterns::row(f64::from(count), 10.)?])?;
        compare_rebuilds(&plate, expected)?;
    }
    Ok(())
}

#[test]
fn overlapping_cuts_match_serial_execution() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut plate = patterns::plate(&dir.path().join("overlap.fcad"), 120.)?;
    plate.write_changes(&[patterns::row(20., 4.)?])?;
    compare_rebuilds(&plate, 1)
}

#[test]
fn countersinks_and_drill_tips_match_serial_execution() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let points = (0..8)
        .map(|i| holes::centre(i, 9. + 14. * (i % 4) as f64, 10. + 20. * (i / 4) as f64))
        .collect::<Result<_>>()?;
    let mut plate = holes::plate(
        &dir.path().join("cones.fcad"),
        Unit::Millimeter,
        10.,
        points,
    )?;
    let mut hole = holes::hole("drill");
    let FeatureAddition::Hole { head, .. } = &mut hole else {
        unreachable!()
    };
    *head = HoleHead::Countersink {
        diameter: holes::number(12.),
        angle: holes::number(FRAC_PI_2),
    };
    plate.write_changes(&[holes::add(hole)])?;
    compare_rebuilds(&plate, 1)
}

// Revolve a section with a quarter-round shoulder to give every copy a toroidal face.
fn rounded_boss(doc: &mut Document) -> Result<()> {
    let point = Point2::new;
    let mut curves = Vec::new();
    for ((x, y), (u, v)) in [
        ((0., 3.), (1.8, 3.)),
        ((1.8, 3.), (1.8, 7.5)),
        ((1.3, 8.), (0., 8.)),
        ((0., 8.), (0., 3.)),
    ] {
        curves.push(SketchCurve {
            projection: None,
            id: StableEntityId::new(),
            construction: false,
            geometry: SketchGeometry::Line {
                start: point(x, y)?,
                end: point(u, v)?,
            },
        });
    }
    curves.insert(
        2,
        SketchCurve {
            projection: None,
            id: StableEntityId::new(),
            construction: false,
            geometry: SketchGeometry::Arc {
                center: point(1.3, 7.5)?,
                radius: 0.5,
                start_angle: 0.,
                end_angle: FRAC_PI_2,
            },
        },
    );
    let placement = Transform::from_rows([[1., 0., 0., 20.], [0., 0., -1., 0.], [0., 1., 0., 0.]])?;
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(9),
            name: None,
            plane: DatumPlane::Fixed { placement },
        },
        patterns::sketch(
            5,
            Sketch {
                plane: id(9),
                curves,
                constraints: vec![],
            },
        )?,
        patterns::add(
            6,
            FeatureAddition::Revolve {
                profile: id(5),
                axis: RevolveAxis::SketchY,
                regions: vec![],
                extent: RevolveExtent::FullTurn,
                operation: SolidOperation::Add,
            },
        ),
    ])?;
    Ok(())
}

fn circular_pattern(seed: impl FnOnce(&mut Document) -> Result<()>) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut disk = Document::create(dir.path().join("disk.fcad"))?;
    patterns::base(&mut disk, circle(id(1), [0., 0.], 30.)?, 5.)?;
    seed(&mut disk)?;
    let mut kernel = OcctKernel::new()?;
    let built = rebuild_cold(&disk, &mut kernel, &OperationContext::default())?;
    let stock = &built.topology().features[&id(3)];
    let rim = stock
        .topology
        .entities(SubShapeKind::Edge)
        .find(|e| kernel.pattern_axis(*e, false).is_err() && kernel.pattern_axis(*e, true).is_ok())
        .expect("circular stock edge");
    let reference = EntityReference::new(ReferenceMeaning {
        producer: id(3),
        kind: EntityKind::Edge,
        digest: stock.entities[&rim].digest,
        selection: Selection::One,
    });
    built.release_all(&mut kernel);
    let transform = PatternTransform::Circular {
        axis: PatternAxis::Edge { reference },
        reversed: false,
        count: Expression::constant(24.)?,
        angle: Expression::constant(TAU)?,
    };
    let source = PatternSource::Features {
        features: vec![id(6)],
    };
    disk.write_changes(&[patterns::pattern(transform, source)])?;
    compare_rebuilds(&disk, 1)
}

#[test]
fn circular_cuts_match_serial_execution() -> Result<()> {
    circular_pattern(|disk| patterns::drill(disk, [20., 0.], 1.8))
}

#[test]
fn circular_fusion_of_toroidal_bosses_matches_serial_execution() -> Result<()> {
    circular_pattern(rounded_boss)
}
