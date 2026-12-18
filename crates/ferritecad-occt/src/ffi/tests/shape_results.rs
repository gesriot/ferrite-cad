// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_kernel::{
    BooleanKind, GeometryKernel, SessionId, ShapeHandle, SubShapeHandle, SubShapeKind,
};

unsafe extern "C" {
    fn fc_test_planar_uses(
        session: *const RawSession,
        shape: u64,
        stored: *mut usize,
        total: *mut usize,
    ) -> i32;
    fn fc_test_placed_parts(session: *const RawSession, assembly: u64, part: u64) -> i32;
    fn fc_test_restore_unprepared_prism(session: *mut RawSession) -> u64;
    fn fc_test_count_input_integrals(session: *mut RawSession);
    fn fc_test_input_integrals() -> usize;
    fn fc_test_replace_shape(session: *mut RawSession, shape: u64, replacement: u64) -> i32;
}

fn planar_uses(session: &Session, shape: u64) -> (usize, usize) {
    let (mut stored, mut total) = (0, 0);
    // SAFETY: the session and the two distinct output counters live through the call.
    let status = unsafe { fc_test_planar_uses(session.raw, shape, &mut stored, &mut total) };
    assert_eq!(status, STATUS_OK);
    (stored, total)
}

fn all_stored(session: &Session, shape: u64) {
    let (stored, total) = planar_uses(session, shape);
    assert!(total > 0, "fixture must contain a planar face with an edge");
    assert_eq!(stored, total, "missing planar pcurve before archiving");
}

fn plane(x: f64) -> Plane {
    Plane {
        origin: [x, 0.0, 0.0],
        x_axis: [1.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
    }
}

fn rectangle() -> ProfilePartition<'static> {
    ProfilePartition {
        loops: &[4],
        regions: &[1],
    }
}

fn plate(session: &mut Session, x: f64, height: f64) -> u64 {
    session
        .extrude(
            &plane(x),
            &rectangle_segments(),
            rectangle(),
            0.0,
            height,
            false,
            &CancelToken::new(),
        )
        .expect("rectangular prism")
}

#[test]
fn extrusion_stores_every_planar_edge_before_any_archive_or_naming_query() {
    let mut s = Session::new().expect("native session");
    let shape = plate(&mut s, 0.0, 4.0);
    assert_eq!(planar_uses(&s, shape), (24, 24));
}

#[test]
fn partial_revolution_stores_its_planar_edges() {
    let mut s = Session::new().expect("native session");
    let shape = s
        .revolve(
            &plane(2.0),
            &rectangle_segments(),
            rectangle(),
            ([0.0; 3], [0.0, 1.0, 0.0]),
            std::f64::consts::FRAC_PI_2,
            &CancelToken::new(),
        )
        .expect("partial revolution");
    all_stored(&s, shape);
}

#[test]
fn boolean_results_store_planar_edges_and_leave_both_input_archives_intact() {
    let mut s = Session::new().expect("native session");
    let a = plate(&mut s, 0.0, 5.0);
    let b = plate(&mut s, 7.0, 4.0);
    let input_a = s.encode_shape(a).expect("input A");
    let input_b = s.encode_shape(b).expect("input B");
    for kind in [BooleanKind::Cut, BooleanKind::Fuse, BooleanKind::Common] {
        let (result, _) = s
            .boolean(kind, a, b, None, &CancelToken::new())
            .expect("overlap");
        all_stored(&s, result);
        assert_eq!(s.encode_shape(a).expect("input A"), input_a);
        assert_eq!(s.encode_shape(b).expect("input B"), input_b);
    }
}

#[test]
fn fillet_chamfer_and_shell_return_prepared_planar_faces() {
    let mut s = Session::new().expect("native session");
    let a = plate(&mut s, 0.0, 5.0);
    let edge = corner(&mut s, a, 0)[0];
    let face = cap(&mut s, a, true)[0];
    let token = CancelToken::new();
    for shape in [
        s.fillet_edges(a, &[edge], 0.5, None, &token)
            .expect("round")
            .0,
        s.chamfer_edges(a, &[edge], 0.5, &token).expect("bevel").0,
        s.fillet_all(a, 0.5, &token).expect("round all edges"),
        s.shell(a, 0.5, &[face], &token).expect("open shell").0,
        s.keep_solids(a, &[vec![face]]).expect("kept member").0,
    ] {
        all_stored(&s, shape);
    }
}

#[test]
fn imported_part_has_planar_pcurves_when_the_session_registers_it() {
    let mut s = Session::new().expect("native session");
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step/canonical/01-single-part.step");
    let step = std::fs::read(fixture).expect("canonical STEP part");
    let report = s.import_step(&step).expect("read part");
    let import = ferritecad_exchange::decode(&report, SessionId::new()).expect("import");
    let definitions = &import.scene().expect("scene").definitions;
    assert_eq!(definitions.len(), 1);
    all_stored(&s, definitions[0].shape.index());
}

#[test]
fn named_archive_restores_the_same_stored_planar_edges_as_the_cold_shape() {
    let mut cold = crate::OcctKernel::new().expect("native kernel");
    let (s, session_id) = cold.native_session();
    let id = plate(s, 0.0, 4.0);
    let face = cap(s, id, false)[0];
    let shape = ShapeHandle::new(session_id, id);
    let named = SubShapeHandle::new(shape, SubShapeKind::Face, face);
    let (blob, slots) = cold
        .encode_shape_with(shape, &[named])
        .expect("framed archive");
    let mut fresh = crate::OcctKernel::new().expect("independent native kernel");
    let (hit, named) = fresh.decode_shape_with(&blob, &slots).expect("cache hit");
    assert_eq!(named[0].kind(), SubShapeKind::Face);
    let after = planar_uses(fresh.native_session().0, hit.index());
    assert_eq!(after, planar_uses(cold.native_session().0, id));
    assert_eq!(after, (24, 24));
}

fn count_input_integrals(session: &mut Session) {
    // SAFETY: the observer is local to this session and counts on the calling thread.
    unsafe { fc_test_count_input_integrals(session.raw) }
}

fn integrals() -> usize {
    // SAFETY: the observer reads its thread-local counter without touching a session.
    unsafe { fc_test_input_integrals() }
}

#[test]
fn fillet_reuses_validated_input_volume() {
    let mut s = Session::new().expect("native session");
    let a = plate(&mut s, 0.0, 4.0);
    let edge = corner(&mut s, a, 0)[0];
    count_input_integrals(&mut s);
    s.fillet_edges(a, &[edge], 0.5, None, &CancelToken::new())
        .expect("fillet");
    assert_eq!(integrals(), 0, "fillet integrated the validated input");
}

#[test]
fn cut_reuses_validated_input_volume_and_measures_a_restored_input_only_once() {
    let mut s = Session::new().expect("native session");
    let a = plate(&mut s, 0.0, 4.0);
    let b = plate(&mut s, 7.0, 6.0);
    let bytes = s.encode_shape(a).expect("plain archive");
    let restored = s.decode_shape(&bytes).expect("fresh shape");
    count_input_integrals(&mut s);
    for (target, expected) in [(a, 0), (restored, 1), (restored, 1)] {
        s.boolean(BooleanKind::Cut, target, b, None, &CancelToken::new())
            .expect("cut");
        assert_eq!(integrals(), expected, "input integrals after Cut");
    }
}

#[test]
fn replacing_the_underlying_shape_invalidates_its_volume_and_validity() {
    let mut s = Session::new().expect("native session");
    let a = plate(&mut s, 0.0, 4.0);
    let b = plate(&mut s, 0.0, 8.0);
    let old = s.solid_properties(a).expect("old volume");
    let new = s.solid_properties(b).expect("new volume");
    assert_ne!(old, new);
    // SAFETY: both handles belong to this disposable session.
    assert_eq!(unsafe { fc_test_replace_shape(s.raw, a, b) }, STATUS_OK);
    assert_eq!(s.solid_properties(a).expect("replaced volume"), new);
}

#[test]
fn preparation_detaches_shared_edges_and_leaves_an_already_prepared_result_alone() {
    let mut s = Session::new().expect("native session");
    // SAFETY: the call registers one decoded shape in this live session.
    let input = unsafe { fc_test_restore_unprepared_prism(s.raw) };
    assert_ne!(input, 0);
    assert_eq!(planar_uses(&s, input), (0, 24));
    let original = s.encode_shape(input).expect("original archive");
    let prepared = s.keep_solids(input, &[]).expect("keep complete prism").0;
    assert_eq!(planar_uses(&s, prepared), (24, 24));
    assert_eq!(planar_uses(&s, input), (0, 24));
    assert_eq!(s.encode_shape(input).expect("unchanged archive"), original);
    let bytes = s.encode_shape(prepared).expect("prepared archive");
    let again = s.keep_solids(prepared, &[]).expect("already prepared").0;
    assert_eq!(s.encode_shape(again).expect("idempotent archive"), bytes);
}

#[test]
fn preparing_a_nested_step_assembly_preserves_its_four_placements_of_one_part() {
    let mut s = Session::new().expect("native session");
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step/canonical/03-nested-assembly.step");
    let step = std::fs::read(fixture).expect("nested STEP assembly");
    let report = s.import_step(&step).expect("read assembly");
    let import = ferritecad_exchange::decode(&report, SessionId::new()).expect("import");
    let definitions = &import.scene().expect("scene").definitions;
    let handle = |count| {
        definitions
            .iter()
            .find(|d| d.solids == count)
            .expect("definition")
            .shape
            .index()
    };
    let root = handle(4);
    let part = handle(1);
    all_stored(&s, root);
    all_stored(&s, part);
    // SAFETY: both handles were decoded from this session's own import report.
    assert_eq!(unsafe { fc_test_placed_parts(s.raw, root, part) }, 4);
}
