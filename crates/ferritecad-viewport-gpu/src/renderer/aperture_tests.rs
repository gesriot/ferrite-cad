// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_kernel::{
    Mesh, MeshEdgeRange, MeshEdges, MeshFaceRange, MeshVertexRange, MeshVertices, SessionId,
    ShapeHandle, SubShapeHandle, SubShapeKind,
};
use ferritecad_types::Transform;
use ferritecad_viewport::SnapshotBuilder;

const CENTRE: usize = 20 * 41 + 20;

fn sample_frame() -> Frame {
    let mut builder = SnapshotBuilder::new();
    for part in 1..=2 {
        let shape = ShapeHandle::new(SessionId::new(), part);
        let mesh = Mesh {
            positions: vec![0., 0., 0., 1., 0., 0., 0., 1., 0.],
            normals: vec![0., 0., 1., 0., 0., 1., 0., 0., 1.],
            indices: vec![0, 1, 2],
            faces: vec![MeshFaceRange {
                face: SubShapeHandle::new(shape, SubShapeKind::Face, 0),
                first_index: 0,
                index_count: 3,
            }],
            edges: Some(MeshEdges {
                segments: vec![0, 1, 1, 2],
                ranges: (0..2)
                    .map(|i| MeshEdgeRange {
                        edge: SubShapeHandle::new(shape, SubShapeKind::Edge, i),
                        first_segment: i as u32,
                        segment_count: 1,
                    })
                    .collect(),
            }),
            topological_vertices: Some(MeshVertices {
                occurrences: vec![0, 1, 2],
                ranges: (0..3)
                    .map(|i| MeshVertexRange {
                        vertex: SubShapeHandle::new(shape, SubShapeKind::Vertex, i),
                        first_occurrence: i as u32,
                        occurrence_count: 1,
                    })
                    .collect(),
            }),
        };
        let index = builder.add_mesh(&mesh).expect("valid triangle");
        builder
            .place(index, None, &Transform::IDENTITY, [1.; 3])
            .expect("places triangle");
    }
    let mut f = Frame {
        sectioned: false,
        snapshot: Arc::new(builder.build()),
        width: 41,
        height: 41,
        colour: Vec::new(),
        picks: vec![0; 1681],
        faces: vec![0; 1681],
        edges: vec![0; 1681],
        vertices: vec![0; 1681],
    };
    f.picks[CENTRE] = 1;
    f.faces[CENTRE] = 1;
    f
}

#[test]
fn aperture_open_disks_scale_with_the_window() {
    for scale in [1, 2] {
        let mut f = sample_frame();
        let hit = |f: &Frame| f.pointer_hit(20, 20, scale as f32);
        f.edges[CENTRE + 6 * scale] = 1;
        f.vertices[CENTRE + 7 * scale] = 1;
        f.edges[CENTRE - 5 * scale * 42] = 1;
        f.vertices[CENTRE - 5 * scale * 42] = 1;
        assert_eq!(hit(&f).face().to_raw(), 1);
        assert_eq!(hit(&f).edge(), EdgePickId::NOTHING);
        assert_eq!(hit(&f).vertex(), VertexPickId::NOTHING);
        f.edges[CENTRE + 6 * scale - 1] = 1;
        assert_eq!(hit(&f).edge().to_raw(), 1);
        f.vertices[CENTRE + 7 * scale - 1] = 1;
        assert_eq!(hit(&f).vertex().to_raw(), 1);
        assert_eq!(f.pointer_hit(41, 20, scale as f32), Hit::NOTHING);
    }
}

#[test]
fn aperture_silhouette_requires_its_own_surface_inside_the_disk() {
    let mut f = sample_frame();
    f.edges[2] = 1;
    f.faces[1] = 2;
    f.picks[1] = 2;
    f.faces[6] = 1;
    f.picks[6] = 1;
    assert_eq!(f.pointer_hit(0, 0, 1.), Hit::NOTHING);
    f.faces[5] = 1;
    f.picks[5] = 2;
    assert_eq!(f.pointer_hit(0, 0, 1.), Hit::NOTHING);
    f.picks[5] = 1;
    let hit = f.pointer_hit(0, 0, 1.);
    assert_eq!(hit.edge().to_raw(), 1);
    assert_eq!(hit.face().to_raw(), 1);
    assert_eq!(hit.definition().to_raw(), 1);
}

#[test]
fn aperture_nearest_incident_candidate_wins_then_draw_order() {
    let mut f = sample_frame();
    let hit = |f: &Frame| f.pointer_hit(20, 20, 1.);
    f.edges[CENTRE] = 3;
    f.edges[CENTRE - 2] = 1;
    f.edges[CENTRE + 3] = 2;
    assert_eq!(hit(&f).edge().to_raw(), 1);
    f.edges[CENTRE + 2] = 2;
    assert_eq!(hit(&f).edge().to_raw(), 2);
    f.vertices[CENTRE] = 1;
    assert_eq!(hit(&f).vertex(), VertexPickId::NOTHING);
    f.vertices[CENTRE + 4] = 2;
    f.vertices[CENTRE - 5] = 3;
    assert_eq!(hit(&f).vertex().to_raw(), 2);
    f.vertices[CENTRE - 4] = 3;
    assert_eq!(hit(&f).vertex().to_raw(), 3);
    f.edges.fill(0);
    f.vertices.fill(0);
    f.vertices[CENTRE] = 4;
    assert_eq!(hit(&f).vertex(), VertexPickId::NOTHING);
    f.faces[CENTRE] = 0;
    assert_eq!(hit(&f).face(), FacePickId::NOTHING);
    assert_eq!(hit(&f).definition().to_raw(), 1);
}
