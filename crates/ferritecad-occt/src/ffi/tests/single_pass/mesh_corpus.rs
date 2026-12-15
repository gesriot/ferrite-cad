// SPDX-License-Identifier: MIT
//! Compare both algorithms on the same shapes, then compare their raw meshes across platforms.
use super::*;
use ferritecad_types::{CanonicalHasher, ContentHash};
use std::fmt::Write;

unsafe extern "C" {
    fn fc_test_set_mesh_watson(session: *mut RawSession, watson: i32);
}

fn solids(s: &mut Session) -> Vec<(&'static str, u64)> {
    let mut cases = build_corpus(s);
    cases.push(("cylinder", make_cylinder(s, [0., 0.], 20., 0., 15., false)));
    let turn = |s: &mut Session, segments: &[Segment], angle| {
        s.revolve(
            &xy_plane(),
            segments,
            ProfilePartition {
                loops: &[segments.len()],
                regions: &[1],
            },
            ([0., 0., 0.], [0., 1., 0.]),
            angle,
            &CancelToken::new(),
        )
        .expect("revolve")
    };
    // Same on-axis apex and partial angles as the CLI partial revolve test.
    let cone = [
        line([0., 0.], [10., 0.]),
        line([10., 0.], [0., 15.]),
        line([0., 15.], [0., 0.]),
    ];
    for (label, degrees) in [
        ("cone90", 90.0_f64),
        ("cone180", 180.),
        ("cone270", 270.),
        ("cone137.5", 137.5),
    ] {
        cases.push((label, turn(s, &cone, degrees.to_radians())));
    }
    let mut arc = Segment::zeroed();
    arc.kind = SEGMENT_ARC;
    arc.start_y = -10.;
    arc.end_y = 10.;
    arc.radius = 10.;
    arc.start_angle = -TAU / 4.;
    arc.end_angle = TAU / 4.;
    cases.push(("sphere", turn(s, &[arc, line([0., 10.], [0., -10.])], TAU)));
    cases.push(("torus", turn(s, &[circle_segment([20., 0.], 5.)], TAU)));
    cases.push(("row100", row_of_holes(s, 100)));
    cases
}

// Hash the exact f32 bits (including signed zero). Keep the counts and ownership of all
// three kinds of sub-shape separate from the normals and triangle connectivity.
fn digests(m: &RawMesh) -> (ContentHash, ContentHash) {
    let mut h = CanonicalHasher::new("raw.mesh");
    h.algorithm_version(1);
    let mut bytes = Vec::new();
    macro_rules! fields {
        ($($name:ident),+) => {$(
            bytes.clear();
            for value in &m.$name {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            h.field(stringify!($name)).bytes(&bytes);
        )+};
    }
    fields!(
        positions,
        face_shapes,
        face_first,
        face_index_count,
        edge_segments,
        edge_shapes,
        edge_first_segment,
        edge_segment_count,
        vertex_occurrences,
        vertex_shapes,
        vertex_first,
        vertex_occurrence_count
    );
    let boundary = h.finish();
    fields!(normals, indices);
    (boundary, h.finish())
}

fn measure(
    s: &mut Session,
    shape: u64,
    label: &str,
    watson: bool,
    refused: bool,
) -> Option<([usize; 5], ContentHash, ContentHash)> {
    // SAFETY: the switch is private to this test's live session.
    unsafe { fc_test_set_mesh_watson(s.raw, i32::from(watson)) };
    reset_pass_counts(s);
    let result = s.tessellate(shape, 0.01, 0.5, false, &CancelToken::new());
    assert_eq!(pass_counts(s).mesh_performs, 1, "{label}");
    assert_eq!(pass_counts(s).mesh_in_parallel, 1, "{label}");
    assert!(!has_triangulation(s, shape), "{label} retained a mesh");
    if refused {
        let err = result.err().expect("incomplete STEP definition");
        assert_eq!(
            TessellationRefusal::of(&err),
            Some(&TessellationRefusal::IncompleteFace)
        );
        assert_eq!(
            err.to_string(),
            concat!(
                "geometry kernel failure: tessellating a shape: ",
                "Open CASCADE could not tessellate every face; status 6"
            ),
            "{label}"
        );
        return None;
    }
    let m = result.expect("complete mesh");
    let (boundary, full) = digests(&m);
    Some((
        [
            m.positions.len() / 3,
            m.indices.len() / 3,
            m.face_shapes.len(),
            m.edge_segments.len() / 2,
            m.vertex_occurrences.len(),
        ],
        boundary,
        full,
    ))
}

fn pair(s: &mut Session, label: &str, shape: u64, refused: bool, table: &mut String) -> [usize; 5] {
    let hybrid = measure(s, shape, label, false, refused);
    let reference = measure(s, shape, label, true, refused);
    s.release(shape);
    let Some((counts, boundary, hash)) = hybrid else {
        assert!(reference.is_none());
        return [0; 5];
    };
    let (expected, original, watson) = reference.expect("Watson mesh");
    assert_eq!(counts, expected, "{label} counts");
    assert_eq!(boundary, original, "{label} nodes or sub-shape ranges");
    if label == "row_of_20_holes" {
        assert_ne!(hash, watson, "the planar faces still use Watson");
    }
    let [v, t, f, e, o] = counts;
    writeln!(table, "{label}\t{v}\t{t}\t{f}\t{e}\t{o}\t{hash}\t{watson}").expect("row");
    counts
}

#[test]
fn planar_diagonals_preserve_counts_and_ownership() {
    // Watson on 6411fe62, OCCT 8.0.2, 0.01 mm, 0.5 rad, absolute deflection.
    // Packed nodes, triangles, faces, edge segments and vertex occurrences.
    let expected = [
        ("box", [24, 12, 6, 24, 24]),
        ("fillet", [224, 204, 10, 224, 48]),
        ("shell", [48, 28, 11, 48, 48]),
        ("row_of_20_holes", [4464, 4492, 26, 4444, 144]),
        ("circular_pattern", [1786, 1792, 9, 1779, 42]),
        ("mirror_body", [484, 468, 12, 482, 52]),
        ("step_01_single_part", [24, 12, 6, 24, 24]),
        ("step_03_nested_assembly", [96, 48, 24, 96, 96]),
        ("step_03_nested_assembly", [48, 24, 12, 48, 48]),
        ("step_03_nested_assembly", [24, 12, 6, 24, 24]),
        ("cylinder", [566, 560, 3, 565, 6]),
        ("cone90", [197, 324, 4, 61, 13]),
        ("cone180", [387, 654, 4, 111, 13]),
        ("cone270", [575, 980, 4, 161, 13]),
        ("cone137.5", [295, 494, 4, 87, 13]),
        ("sphere", [5127, 10149, 1, 52, 4]),
        ("torus", [11340, 22220, 1, 229, 4]),
        ("row100", [22224, 22412, 106, 22124, 624]),
    ];
    let s = &mut Session::new().expect("native session");
    let mut table =
        String::from("case\tnodes\ttriangles\tfaces\tsegments\toccurrences\thybrid\twatson\n");
    let mut actual = Vec::new();
    for (label, shape) in solids(s) {
        let key = if label == "step_03_nested_assembly" {
            format!("{label}_{}", actual.len())
        } else {
            label.to_owned()
        };
        let counts = pair(s, &key, shape, false, &mut table);
        actual.push((label, counts));
    }

    // Include assembly definitions as well as leaves. Compare each to Watson on this
    // platform since curved STEP faces already have different counts across compilers.
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step/interoperability/c3d-ap203-complex-assembly.stp");
    let report = s
        .import_step(&std::fs::read(path).expect("complex STEP"))
        .expect("import");
    let import = ferritecad_exchange::decode(&report, SessionId::new()).expect("decode");
    let defs = &import.scene().expect("scene").definitions;
    assert_eq!(defs.len(), 46);
    let mut refused = Vec::new();
    for d in defs {
        let key = d.key.to_string();
        let id: u32 = key
            .strip_prefix("step.product_definition#")
            .expect("definition key")
            .parse()
            .expect("number");
        let incomplete = matches!(id, 1 | 1764 | 2033 | 2554 | 2583 | 2927);
        pair(s, &key, d.shape.index(), incomplete, &mut table);
        if incomplete {
            refused.push(id);
        }
    }
    assert_eq!(refused, [1, 1764, 2033, 2554, 2583, 2927]);
    assert_eq!(s.live_shape_count(), 0);
    eprintln!("{table}");
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        std::fs::write(Path::new(&dir).join("mesh.tsv"), table).expect("mesh corpus");
    }
    assert_eq!(actual, expected);
}
