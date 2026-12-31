// SPDX-License-Identifier: MIT
use std::f64::consts::TAU;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use ferritecad_kernel::{BooleanKind, PatternLayout, SessionId, SketchPlane, TessellationRefusal};
use ferritecad_types::{ErrorKind, Point3, Vec3};

use super::*;

unsafe extern "C" {
    fn fc_test_break_rim(session: *mut RawSession);
    fn fc_test_reset_pass_counts(session: *mut RawSession);
    fn fc_test_pass_counts(
        session: *const RawSession,
        mesh_performs: *mut usize,
        mesh_in_parallel: *mut usize,
        bintools_writes: *mut usize,
        step_transfers: *mut usize,
    );
    fn fc_test_set_mesh_serial(session: *mut RawSession, serial: i32);
    fn fc_test_live_buffers() -> i64;
    fn fc_test_replace_shape(session: *mut RawSession, shape: u64, replacement: u64) -> i32;
    fn fc_test_has_triangulation(session: *const RawSession, shape: u64) -> i32;
    fn fc_test_unmeshable_face(session: *mut RawSession, open_wire: i32) -> u64;
    fn fc_test_legacy_encode_shape(
        session: *mut RawSession,
        shape: u64,
        out_bytes: *mut *mut RawBytes,
    ) -> i32;
    fn fc_test_legacy_encode_shape_named(
        session: *mut RawSession,
        shape: u64,
        sub_shapes: *const u64,
        sub_shape_count: usize,
        out_slots: *mut u32,
        out_bytes: *mut *mut RawBytes,
    ) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PassCounts {
    mesh_performs: usize,
    mesh_in_parallel: usize,
    bintools_writes: usize,
    step_transfers: usize,
}

fn reset_pass_counts(session: &mut Session) {
    // SAFETY: `session.raw` is a live session handle.
    unsafe { fc_test_reset_pass_counts(session.raw) };
}

fn pass_counts(session: &Session) -> PassCounts {
    let mut mesh_performs = 0;
    let mut mesh_in_parallel = 0;
    let mut bintools_writes = 0;
    let mut step_transfers = 0;
    // SAFETY: `session.raw` is live and each output pointer is distinct and writable.
    unsafe {
        fc_test_pass_counts(
            session.raw,
            &mut mesh_performs,
            &mut mesh_in_parallel,
            &mut bintools_writes,
            &mut step_transfers,
        );
    }
    PassCounts {
        mesh_performs,
        mesh_in_parallel,
        bintools_writes,
        step_transfers,
    }
}

fn set_mesh_serial(session: &mut Session, serial: bool) {
    // SAFETY: `session.raw` is a live session handle.
    unsafe { fc_test_set_mesh_serial(session.raw, i32::from(serial)) };
}

fn live_buffers() -> i64 {
    // SAFETY: reads the calling thread's live bridge-buffer count.
    unsafe { fc_test_live_buffers() }
}

fn has_triangulation(session: &Session, shape: u64) -> bool {
    // SAFETY: `session.raw` is a live session handle.
    let status = unsafe { fc_test_has_triangulation(session.raw, shape) };
    assert!(
        status == 0 || status == 1,
        "unexpected triangulation probe {status}"
    );
    status == 1
}

fn legacy_encode_shape(session: &mut Session, shape: u64) -> Vec<u8> {
    let mut handle: *mut RawBytes = std::ptr::null_mut();
    // SAFETY: `session.raw` is live and `handle` is writable; `OwnedBytes` releases it.
    let status = unsafe { fc_test_legacy_encode_shape(session.raw, shape, &mut handle) };
    let owned = OwnedBytes(handle);
    assert_eq!(status, STATUS_OK, "legacy encode_shape failed");
    owned.to_vec("legacy encode_shape").expect("legacy bytes")
}

fn legacy_encode_shape_named(
    session: &mut Session,
    shape: u64,
    sub_shapes: &[u64],
) -> (Vec<u8>, Vec<u32>) {
    let mut slots = vec![0u32; sub_shapes.len()];
    let mut handle: *mut RawBytes = std::ptr::null_mut();
    // SAFETY: slices and `session.raw` live through the call; `OwnedBytes` releases `handle`.
    let status = unsafe {
        fc_test_legacy_encode_shape_named(
            session.raw,
            shape,
            sub_shapes.as_ptr(),
            sub_shapes.len(),
            slots.as_mut_ptr(),
            &mut handle,
        )
    };
    let owned = OwnedBytes(handle);
    assert_eq!(status, STATUS_OK, "legacy encode_shape_named failed");
    (
        owned
            .to_vec("legacy encode_shape_named")
            .expect("legacy archive"),
        slots,
    )
}

pub(super) fn assert_raw_mesh_bit_identical(label: &str, left: &RawMesh, right: &RawMesh) {
    let f32_bits = |values: &[f32]| -> Vec<u32> { values.iter().map(|v| v.to_bits()).collect() };
    assert_eq!(
        f32_bits(&left.positions),
        f32_bits(&right.positions),
        "{label}: positions differ"
    );
    assert_eq!(
        f32_bits(&left.normals),
        f32_bits(&right.normals),
        "{label}: normals differ"
    );
    assert_eq!(left.indices, right.indices, "{label}: indices differ");
    assert_eq!(
        left.face_shapes, right.face_shapes,
        "{label}: face_shapes differ"
    );
    assert_eq!(
        left.face_first, right.face_first,
        "{label}: face_first differ"
    );
    assert_eq!(
        left.face_index_count, right.face_index_count,
        "{label}: face_index_count differ"
    );
    assert_eq!(
        left.edge_segments, right.edge_segments,
        "{label}: edge_segments differ"
    );
    assert_eq!(
        left.edge_shapes, right.edge_shapes,
        "{label}: edge_shapes differ"
    );
    assert_eq!(
        left.edge_first_segment, right.edge_first_segment,
        "{label}: edge_first_segment differ"
    );
    assert_eq!(
        left.edge_segment_count, right.edge_segment_count,
        "{label}: edge_segment_count differ"
    );
    assert_eq!(
        left.vertex_occurrences, right.vertex_occurrences,
        "{label}: vertex_occurrences differ"
    );
    assert_eq!(
        left.vertex_shapes, right.vertex_shapes,
        "{label}: vertex_shapes differ"
    );
    assert_eq!(
        left.vertex_first, right.vertex_first,
        "{label}: vertex_first differ"
    );
    assert_eq!(
        left.vertex_occurrence_count, right.vertex_occurrence_count,
        "{label}: vertex_occurrence_count differ"
    );
}

fn xy_plane() -> Plane {
    Plane {
        origin: [0.0, 0.0, 0.0],
        x_axis: [1.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
    }
}

fn rect_segments(width: f64, height: f64) -> [Segment; 4] {
    let corners = [[0.0, 0.0], [width, 0.0], [width, height], [0.0, height]];
    std::array::from_fn(|i| line(corners[i], corners[(i + 1) % 4]))
}

fn circle_segment(center: [f64; 2], radius: f64) -> Segment {
    let mut seg = Segment::zeroed();
    seg.kind = SEGMENT_CIRCLE;
    seg.center_x = center[0];
    seg.center_y = center[1];
    seg.radius = radius;
    seg
}

pub(super) fn make_box(session: &mut Session, w: f64, d: f64, h: f64) -> u64 {
    session
        .extrude(
            &xy_plane(),
            &rect_segments(w, d),
            ProfilePartition {
                loops: &[4],
                regions: &[1],
            },
            0.0,
            h,
            false,
            &CancelToken::new(),
        )
        .expect("box")
}

pub(super) fn make_cylinder(
    session: &mut Session,
    center: [f64; 2],
    radius: f64,
    base: f64,
    top: f64,
    boolean_tool: bool,
) -> u64 {
    session
        .extrude(
            &xy_plane(),
            &[circle_segment(center, radius)],
            ProfilePartition {
                loops: &[1],
                regions: &[1],
            },
            base,
            top,
            boolean_tool,
            &CancelToken::new(),
        )
        .expect("cylinder")
}

fn all_sub_shape_ids(session: &mut Session, shape: u64) -> Vec<u64> {
    let count = session.sub_shape_count(shape).expect("sub_shape_count");
    if count == 0 {
        let _ = session.naming_data(shape, false).expect("inventory");
    }
    let count = session.sub_shape_count(shape).expect("sub_shape_count");
    (0..count as u64).collect()
}

/// Builds the full corpus required by the single-pass and parallel determinism
/// checks: box, Fillet, Shell, row of 20 holes, circular pattern, whole-body
/// mirror, and STEP fixtures from the CI corpus.
fn build_corpus(session: &mut Session) -> Vec<(&'static str, u64)> {
    let never = CancelToken::new();
    let mut cases = Vec::new();

    // 1. Box
    let plate = make_box(session, 60.0, 40.0, 10.0);
    cases.push(("box", plate));

    // 2. Fillet (4 vertical edges)
    let fillet_base = make_box(session, 60.0, 40.0, 10.0);
    let edges: Vec<u64> = (0..4).map(|i| corner(session, fillet_base, i)[0]).collect();
    let (filleted, _) = session
        .fillet_edges(fillet_base, &edges, 2.0, None, &never)
        .expect("fillet");
    session.release(fillet_base);
    cases.push(("fillet", filleted));

    // 3. Shell (top face open)
    let shell_base = make_box(session, 40.0, 30.0, 20.0);
    let top = cap(session, shell_base, true)[0];
    let (shelled, _) = session
        .shell(shell_base, 2.0, false, &[top], &never)
        .expect("shell");
    session.release(shell_base);
    cases.push(("shell", shelled));

    // 4. Row of 20 holes
    let row_plate = make_box(session, 240.0, 40.0, 10.0);
    let hole_tool = make_cylinder(session, [20.0, 20.0], 3.0, -2.0, 12.0, true);
    let (first_hole, _) = session
        .boolean(BooleanKind::Cut, row_plate, hole_tool, None, &never)
        .expect("first hole");
    let (row_20, _) = session
        .boolean(
            BooleanKind::Cut,
            first_hole,
            hole_tool,
            Some(PatternLayout::Linear {
                count: 20,
                direction: Vec3::new(1.0, 0.0, 0.0).expect("unit x"),
                pitch: 10.0,
            }),
            &never,
        )
        .expect("row of 20 holes");
    session.release(row_plate);
    session.release(first_hole);
    session.release(hole_tool);
    cases.push(("row_of_20_holes", row_20));

    // 5. Circular pattern (6 holes around disk)
    let disk = make_cylinder(session, [0.0, 0.0], 30.0, 0.0, 5.0, false);
    let circ_tool = make_cylinder(session, [20.0, 0.0], 2.0, -2.0, 7.0, true);
    let (disk_first, _) = session
        .boolean(BooleanKind::Cut, disk, circ_tool, None, &never)
        .expect("first circular hole");
    let (circular, _) = session
        .boolean(
            BooleanKind::Cut,
            disk_first,
            circ_tool,
            Some(PatternLayout::Circular {
                origin: Point3::ORIGIN,
                direction: Vec3::new(0.0, 0.0, 1.0).expect("unit z"),
                count: 6,
                span: TAU,
            }),
            &never,
        )
        .expect("circular pattern");
    session.release(disk);
    session.release(disk_first);
    session.release(circ_tool);
    cases.push(("circular_pattern", circular));

    // 6. Whole-body mirror (plate with off-centre hole mirrored across x = 30)
    let half = make_box(session, 30.0, 40.0, 10.0);
    let m_hole = make_cylinder(session, [10.0, 20.0], 3.0, -2.0, 12.0, true);
    let (half_cut, _) = session
        .boolean(BooleanKind::Cut, half, m_hole, None, &never)
        .expect("asymmetric hole");
    let mirror_plane = SketchPlane::new(
        Point3::new(30.0, 0.0, 0.0).expect("origin"),
        Vec3::new(0.0, 1.0, 0.0).expect("y axis"),
        Vec3::new(1.0, 0.0, 0.0).expect("x normal"),
    )
    .expect("mirror plane");
    let (mirrored, _) = session
        .boolean(
            BooleanKind::Fuse,
            half_cut,
            half_cut,
            Some(PatternLayout::Mirror(mirror_plane)),
            &never,
        )
        .expect("mirror body");
    session.release(half);
    session.release(m_hole);
    session.release(half_cut);
    cases.push(("mirror_body", mirrored));

    // 7. STEP fixtures from the CI corpus
    for (label, rel) in [
        (
            "step_01_single_part",
            "../../fixtures/step/canonical/01-single-part.step",
        ),
        (
            "step_03_nested_assembly",
            "../../fixtures/step/canonical/03-nested-assembly.step",
        ),
    ] {
        let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
            .expect("canonical STEP fixture");
        let report = session.import_step(&bytes).expect("import STEP");
        let import = ferritecad_exchange::decode(&report, SessionId::new()).expect("decode STEP");
        for def in &import.scene().expect("STEP scene").definitions {
            cases.push((label, def.shape.index()));
        }
    }

    cases
}

#[test]
fn single_pass_counts_one_perform_one_write_and_one_step_transfer() {
    let mut session = Session::new().expect("native session");
    let shape = make_box(&mut session, 60.0, 40.0, 10.0);
    let sub_shapes = all_sub_shape_ids(&mut session, shape);
    assert!(!sub_shapes.is_empty());

    // 1. One tessellate -> exactly 1 BRepMesh_IncrementalMesh::Perform, with InParallel = true.
    reset_pass_counts(&mut session);
    let mesh = session
        .tessellate(shape, 0.1, 0.5, false, &CancelToken::new())
        .expect("tessellate");
    assert!(!mesh.indices.is_empty());
    assert_eq!(
        pass_counts(&session),
        PassCounts {
            mesh_performs: 1,
            mesh_in_parallel: 1,
            bintools_writes: 0,
            step_transfers: 0,
        },
        "tessellate must perform once with InParallel enabled"
    );
    assert_eq!(live_buffers(), 0);

    // 2. One encode_shape -> exactly 1 BinTools::Write.
    reset_pass_counts(&mut session);
    let plain = session.encode_shape(shape).expect("encode_shape");
    assert!(!plain.is_empty());
    assert_eq!(
        pass_counts(&session),
        PassCounts {
            mesh_performs: 0,
            mesh_in_parallel: 0,
            bintools_writes: 1,
            step_transfers: 0,
        },
        "encode_shape must run BinTools::Write once"
    );
    assert_eq!(live_buffers(), 0);

    // 3. One encode_shape_named -> exactly 1 BinTools::Write.
    reset_pass_counts(&mut session);
    let (named, slots) = session
        .encode_shape_named(shape, &sub_shapes)
        .expect("encode_shape_named");
    assert!(!named.is_empty());
    assert_eq!(slots.len(), sub_shapes.len());
    assert_eq!(
        pass_counts(&session),
        PassCounts {
            mesh_performs: 0,
            mesh_in_parallel: 0,
            bintools_writes: 1,
            step_transfers: 0,
        },
        "encode_shape_named must run BinTools::Write once"
    );
    assert_eq!(live_buffers(), 0);

    // 4. One import_step -> exactly 1 STEP transfer.
    let step = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/step/canonical/01-single-part.step"),
    )
    .expect("canonical STEP fixture");
    reset_pass_counts(&mut session);
    let report = session.import_step(&step).expect("import_step");
    assert!(!report.is_empty());
    assert_eq!(
        pass_counts(&session),
        PassCounts {
            mesh_performs: 0,
            mesh_in_parallel: 0,
            bintools_writes: 0,
            step_transfers: 1,
        },
        "import_step must transfer once"
    );
    assert_eq!(live_buffers(), 0);

    let import = ferritecad_exchange::decode(&report, SessionId::new()).expect("decode");
    for def in &import.scene().expect("scene").definitions {
        session.release(def.shape.index());
    }
    session.release(shape);
    assert_eq!(session.live_shape_count(), 0);
}

#[test]
fn single_pass_mesh_and_archives_match_legacy_two_pass_serial_bit_for_bit() {
    let mut session = Session::new().expect("native session");
    let never = CancelToken::new();
    let cases = build_corpus(&mut session);

    for &(label, shape) in &cases {
        // Plain archive: single-pass vs legacy two-pass BinTools::Write.
        let single_plain = session.encode_shape(shape).expect("single encode_shape");
        let legacy_plain = legacy_encode_shape(&mut session, shape);
        assert_eq!(
            single_plain, legacy_plain,
            "{label}: plain archive differs from legacy two-pass path"
        );

        // Single-pass parallel mesh vs legacy two-pass serial mesh
        // (two clean+Perform passes with InParallel = false, keeping the second).
        set_mesh_serial(&mut session, false);
        reset_pass_counts(&mut session);
        let parallel_mesh = session
            .tessellate(shape, 0.1, 0.5, false, &never)
            .expect("parallel tessellate");
        let parallel_counts = pass_counts(&session);
        assert_eq!(parallel_counts.mesh_performs, 1, "{label}");
        assert_eq!(parallel_counts.mesh_in_parallel, 1, "{label}");

        set_mesh_serial(&mut session, true);
        let _measure_pass = session
            .tessellate(shape, 0.1, 0.5, false, &never)
            .expect("legacy serial measure pass");
        let legacy_mesh = session
            .tessellate(shape, 0.1, 0.5, false, &never)
            .expect("legacy serial fill pass");
        set_mesh_serial(&mut session, false);

        assert_raw_mesh_bit_identical(label, &parallel_mesh, &legacy_mesh);

        // Named archive (every registered sub-shape): single-pass O(1) vs legacy
        // two-pass TopExp_Explorer scan.
        let sub_shapes = all_sub_shape_ids(&mut session, shape);
        if !sub_shapes.is_empty() {
            let (single_named, single_slots) = session
                .encode_shape_named(shape, &sub_shapes)
                .expect("single encode_shape_named");
            let (legacy_named, legacy_slots) =
                legacy_encode_shape_named(&mut session, shape, &sub_shapes);
            assert_eq!(
                single_slots, legacy_slots,
                "{label}: named archive slots differ"
            );
            assert_eq!(
                single_named, legacy_named,
                "{label}: named archive bytes differ from legacy two-pass path"
            );
        }
    }

    assert_eq!(live_buffers(), 0);
    for (_, shape) in cases {
        session.release(shape);
    }
    assert_eq!(session.live_shape_count(), 0);
}

#[test]
fn parallel_and_serial_mesher_are_bit_identical_across_the_corpus() {
    let mut session = Session::new().expect("native session");
    let never = CancelToken::new();
    let cases = build_corpus(&mut session);

    for &(label, shape) in &cases {
        set_mesh_serial(&mut session, false);
        reset_pass_counts(&mut session);
        let parallel = session
            .tessellate(shape, 0.1, 0.5, false, &never)
            .expect("parallel mesh");
        assert_eq!(
            pass_counts(&session).mesh_in_parallel,
            1,
            "{label}: parallel run did not enable InParallel"
        );

        set_mesh_serial(&mut session, true);
        reset_pass_counts(&mut session);
        let serial = session
            .tessellate(shape, 0.1, 0.5, false, &never)
            .expect("serial mesh");
        assert_eq!(
            pass_counts(&session).mesh_in_parallel,
            0,
            "{label}: serial control run unexpectedly enabled InParallel"
        );

        assert_raw_mesh_bit_identical(label, &parallel, &serial);
    }

    set_mesh_serial(&mut session, false);
    assert_eq!(live_buffers(), 0);
    for (_, shape) in cases {
        session.release(shape);
    }
    assert_eq!(session.live_shape_count(), 0);
}

#[test]
fn repeated_tessellations_are_order_independent_and_preserve_archive() {
    let mut session = Session::new().expect("native session");
    let never = CancelToken::new();

    // Use a cylinder so coarse vs fine deflections yield markedly different triangle counts.
    let shape_fc = make_cylinder(&mut session, [0.0, 0.0], 20.0, 0.0, 15.0, false);
    let shape_fresh_coarse = make_cylinder(&mut session, [0.0, 0.0], 20.0, 0.0, 15.0, false);
    let shape_cf = make_cylinder(&mut session, [0.0, 0.0], 20.0, 0.0, 15.0, false);
    let shape_fresh_fine = make_cylinder(&mut session, [0.0, 0.0], 20.0, 0.0, 15.0, false);

    let archive_before = session.encode_shape(shape_fc).expect("archive before");

    // Fine -> coarse on one handle vs fresh coarse on an untouched handle.
    let fine_first = session
        .tessellate(shape_fc, 0.02, 0.2, false, &never)
        .expect("fine");
    let coarse_after_fine = session
        .tessellate(shape_fc, 0.5, 0.8, false, &never)
        .expect("coarse after fine");
    let fresh_coarse = session
        .tessellate(shape_fresh_coarse, 0.5, 0.8, false, &never)
        .expect("fresh coarse");
    assert!(
        fine_first.indices.len() > fresh_coarse.indices.len(),
        "fine deflection must produce more triangles than coarse"
    );
    assert_raw_mesh_bit_identical(
        "fine->coarse vs fresh coarse",
        &coarse_after_fine,
        &fresh_coarse,
    );

    // Coarse -> fine on one handle vs fresh fine on an untouched handle.
    let _coarse_first = session
        .tessellate(shape_cf, 0.5, 0.8, false, &never)
        .expect("coarse first");
    let fine_after_coarse = session
        .tessellate(shape_cf, 0.02, 0.2, false, &never)
        .expect("fine after coarse");
    let fresh_fine = session
        .tessellate(shape_fresh_fine, 0.02, 0.2, false, &never)
        .expect("fresh fine");
    assert_raw_mesh_bit_identical(
        "coarse->fine vs fresh fine",
        &fine_after_coarse,
        &fresh_fine,
    );

    // Archiving after repeated tessellations must match the pre-tessellation B-Rep byte-for-byte,
    // and no transient triangulation may remain attached to the shape.
    assert!(
        !has_triangulation(&session, shape_fc),
        "tessellation left transient triangulation attached to the shape"
    );
    let archive_after = session.encode_shape(shape_fc).expect("archive after");
    assert_eq!(
        archive_before, archive_after,
        "tessellation left transient state that changed the B-Rep archive"
    );

    assert_eq!(live_buffers(), 0);
    for shape in [shape_fc, shape_fresh_coarse, shape_cf, shape_fresh_fine] {
        session.release(shape);
    }
    assert_eq!(session.live_shape_count(), 0);
}

#[test]
fn cancellation_and_incomplete_face_refusal_preserve_status_and_leak_nothing() {
    extern "C" fn cancel_on_third_poll(context: *mut c_void) -> i32 {
        // SAFETY: `context` points to the `AtomicUsize` on the stack below.
        let polls = unsafe { &*(context as *const AtomicUsize) };
        let seen = polls.fetch_add(1, Ordering::SeqCst) + 1;
        i32::from(seen >= 3)
    }

    let mut session = Session::new().expect("native session");
    let never = CancelToken::new();

    // 1. Mid-meshing cancellation: exact STATUS_CANCELLED, null output, no leaked shapes/buffers,
    //    and no partial fine triangulation left on the shape (a subsequent coarse mesh matches
    //    a fresh cylinder bit-for-bit and restores the exact pre-tessellation archive).
    let cylinder = make_cylinder(&mut session, [0.0, 0.0], 20.0, 0.0, 15.0, false);
    let fresh_cylinder = make_cylinder(&mut session, [0.0, 0.0], 20.0, 0.0, 15.0, false);
    let archive_before = session
        .encode_shape(cylinder)
        .expect("archive before cancel");
    let live_before = session.live_shape_count();
    let polls = AtomicUsize::new(0);
    let mut handle: *mut RawMeshHandle = std::ptr::null_mut();
    let mut error = RawError::empty();
    // SAFETY: all pointers live for the synchronous call.
    let status = unsafe {
        fc_occt_tessellate(
            session.raw,
            cylinder,
            0.01,
            0.2,
            0,
            0,
            Some(cancel_on_third_poll),
            &polls as *const AtomicUsize as *mut c_void,
            &mut handle,
            &mut error,
        )
    };
    assert_eq!(status, STATUS_CANCELLED);
    assert!(
        handle.is_null(),
        "cancelled call returned a non-null handle"
    );
    assert!(polls.load(Ordering::SeqCst) >= 3);
    assert_eq!(session.live_shape_count(), live_before);
    assert_eq!(live_buffers(), 0);
    assert!(
        !has_triangulation(&session, cylinder),
        "cancelled tessellation left transient triangulation attached to the shape"
    );
    let coarse_after_cancel = session
        .tessellate(cylinder, 0.5, 0.8, false, &never)
        .expect("coarse mesh after cancelled fine mesh");
    let fresh_coarse = session
        .tessellate(fresh_cylinder, 0.5, 0.8, false, &never)
        .expect("fresh coarse mesh");
    assert_raw_mesh_bit_identical(
        "coarse after cancelled fine vs fresh coarse",
        &coarse_after_cancel,
        &fresh_coarse,
    );
    assert_eq!(
        session
            .encode_shape(cylinder)
            .expect("archive after cancel"),
        archive_before,
        "cancelled tessellation altered the persisted B-Rep"
    );
    session.release(cylinder);
    session.release(fresh_cylinder);

    // 2. Incomplete-face tessellation on both bridge refusal paths (no triangles and open wire):
    //    exact TessellationRefusal::IncompleteFace, no leaked shapes or buffers.
    for open_wire in [0, 1] {
        // SAFETY: registers one test-only degenerate face in this live session.
        let bad = unsafe { fc_test_unmeshable_face(session.raw, open_wire) };
        assert_ne!(bad, 0);
        let shapes_before = session.live_shape_count();
        let err = session
            .tessellate(bad, 0.1, 0.5, false, &never)
            .err()
            .expect("unmeshable face must be refused");
        assert_eq!(
            TessellationRefusal::of(&err),
            Some(&TessellationRefusal::IncompleteFace),
            "open_wire={open_wire}: unexpected error {err}"
        );
        assert_eq!(session.live_shape_count(), shapes_before);
        assert_eq!(live_buffers(), 0);
        session.release(bad);
    }

    assert_eq!(session.live_shape_count(), 0);
    assert_eq!(live_buffers(), 0);
}

#[test]
fn encode_shape_named_refuses_foreign_and_unknown_sub_shapes() {
    let mut session = Session::new().expect("native session");
    let shape_a = make_box(&mut session, 20.0, 20.0, 10.0);
    let shape_b = make_box(&mut session, 30.0, 15.0, 5.0);

    // Populate shape_a's sub-shape table, then replace its underlying B-Rep
    // with shape_b's solid so shape_a's remembered sub-shape IDs are now foreign
    // to the shape being archived.
    let stale_face = cap(&mut session, shape_a, true)[0];
    // SAFETY: both handles belong to this session.
    assert_eq!(
        unsafe { fc_test_replace_shape(session.raw, shape_a, shape_b) },
        STATUS_OK
    );

    let err = session
        .encode_shape_named(shape_a, &[stale_face])
        .expect_err("foreign sub-shape must be refused");
    assert_eq!(err.kind(), ErrorKind::Input);
    assert!(
        err.to_string()
            .contains("is not part of the shape being archived"),
        "unexpected error wording: {err}"
    );
    assert_eq!(live_buffers(), 0);

    // Out-of-range sub-shape identifier must also be refused with zero leaked buffers.
    let err = session
        .encode_shape_named(shape_b, &[999_999])
        .expect_err("out-of-range sub-shape must be refused");
    assert_eq!(err.kind(), ErrorKind::Kernel);
    assert!(
        err.to_string().contains("does not belong to shape"),
        "unexpected error wording: {err}"
    );
    assert_eq!(live_buffers(), 0);

    session.release(shape_a);
    session.release(shape_b);
    assert_eq!(session.live_shape_count(), 0);
}

#[test]
fn a_broken_perforated_view_retries_on_a_clean_shape_and_leaves_export_alone() -> Result<()> {
    let mut session = Session::new()?;
    let mut segments = rect_segments(100., 40.).to_vec();
    segments.extend((0..16).map(|i| circle_segment([5. + 5. * f64::from(i), 20.], 1.)));
    let mut loops = [1; 17];
    loops[0] = 4;
    let never = CancelToken::new();
    let shape = session.extrude(
        &xy_plane(),
        &segments,
        ProfilePartition {
            loops: &loops,
            regions: &[17],
        },
        0.,
        3.,
        false,
        &never,
    )?;
    let params = ferritecad_kernel::TessellationParams::default();
    let export = session.mesh(shape, params, false, &never)?;
    // SAFETY: this test owns the session and the observer runs inside Perform's caller.
    unsafe { fc_test_break_rim(session.raw) };
    reset_pass_counts(&mut session);
    let view = session.mesh(shape, params, true, &never)?;
    assert_eq!(pass_counts(&session).mesh_performs, 2);
    assert!(!has_triangulation(&session, shape));
    assert_raw_mesh_bit_identical("clean retry", &export, &view);
    reset_pass_counts(&mut session);
    let again = session.mesh(shape, params, false, &never)?;
    assert_eq!(pass_counts(&session).mesh_performs, 1);
    assert_raw_mesh_bit_identical("unchanged export", &export, &again);
    session.release(shape);
    Ok(())
}
