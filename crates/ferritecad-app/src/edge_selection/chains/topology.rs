// SPDX-License-Identifier: MIT
//! Connectivity comes from face-local mesh indices and shared topological
//! corners. Directions are used only to decide which adjacent members to offer.
use super::Group;
use ferritecad_viewport::{
    EdgePickId as Edge, FacePickId as Face, Marked, PackedMesh, RenderSnapshot, VERTEX_FLOATS,
};
use std::collections::{BTreeMap, BTreeSet};

type Vector = [f64; 3];
fn dot(a: Vector, b: Vector) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}
fn unit(v: Vector) -> Option<Vector> {
    let d = dot(v, v).sqrt();
    (d > 0.).then(|| v.map(|x| x / d))
}

fn sample(mesh: &PackedMesh, index: u32, offset: usize) -> Vector {
    let a = index as usize * VERTEX_FLOATS + offset;
    std::array::from_fn(|i| f64::from(mesh.vertices()[a + i]))
}

fn direction(mesh: &PackedMesh, a: u32, b: u32) -> Option<Vector> {
    let (a, b) = (sample(mesh, a, 0), sample(mesh, b, 0));
    unit(std::array::from_fn(|i| b[i] - a[i]))
}

// The first chord of a circular fillet points half a segment away from
// the tangent. Rotate back by half the turn to the next chord.
fn tangent(mesh: &PackedMesh, segments: &[[u32; 2]], start: u32, next: u32) -> Option<Vector> {
    let a = direction(mesh, start, next)?;
    for &[i, j] in segments {
        let end = if i == next {
            j
        } else if j == next {
            i
        } else {
            continue;
        };
        if end == start {
            continue;
        }
        let b = direction(mesh, next, end)?;
        let mid = unit(std::array::from_fn(|k| a[k] + b[k]))?;
        return unit(std::array::from_fn(|k| 2. * dot(a, mid) * a[k] - mid[k]));
    }
    Some(a)
}

const MAX_ANGLE_DEGREES: f64 = 1.;
fn aligned(a: Vector, b: Vector) -> bool {
    dot(a, b) >= MAX_ANGLE_DEGREES.to_radians().cos()
}

fn continuation(directions: &BTreeMap<u32, Vector>, edge: u32) -> Option<u32> {
    let incoming = directions.get(&edge)?.map(|x| -x);
    let mut options = directions
        .iter()
        .filter(|(other, d)| **other != edge && aligned(incoming, **d));
    let first = *options.next()?.0;
    options.next().is_none().then_some(first)
}

#[derive(Default)]
struct Boundary {
    faces: BTreeSet<u32>,
    ends: BTreeSet<usize>,
}

pub(super) struct Topology<'a> {
    snapshot: &'a RenderSnapshot,
    mesh: &'a PackedMesh,
    edges: BTreeMap<u32, Boundary>,
    corners: Vec<BTreeMap<u32, Vector>>,
    rims: BTreeMap<u32, Vec<u32>>,
}

impl<'a> Topology<'a> {
    pub(super) fn new(snapshot: &'a RenderSnapshot, definition: usize) -> Self {
        let mesh = &snapshot.meshes()[definition];
        let mut topo = Self {
            snapshot,
            mesh,
            edges: BTreeMap::new(),
            corners: vec![BTreeMap::new(); mesh.corner_count().unwrap_or_default()],
            rims: BTreeMap::new(),
        };
        let mut ends = vec![None; mesh.vertex_count()];
        for (i, occurrences) in mesh.corner_runs().enumerate() {
            for &v in occurrences {
                ends[v as usize] = Some(i);
            }
        }
        for (i, run) in mesh.edge_runs().enumerate() {
            let Some(edge) = snapshot.edge_of(definition, i) else {
                continue;
            };
            let edge = edge.to_raw();
            let segments = run.as_chunks::<2>().0;
            let mut boundary = Boundary::default();
            for &[a, b] in segments {
                let face = mesh.faces_of_vertices()[a as usize];
                if boundary.faces.insert(face) {
                    topo.rims.entry(face).or_default().push(edge);
                }
                for (start, next) in [(a, b), (b, a)] {
                    if let Some(corner) = ends[start as usize]
                        && boundary.ends.insert(corner)
                        && let Some(d) = tangent(mesh, segments, start, next)
                    {
                        topo.corners[corner].insert(edge, d);
                    }
                }
            }
            topo.edges.insert(edge, boundary);
        }
        topo
    }

    pub(super) fn edges(&self, seed: Edge, face: Face, mode: Group) -> Vec<Marked> {
        let face = face.to_raw();
        let mark = |raw| Marked::Edge(Edge::from_raw(raw, self.snapshot));
        if mode == Group::All {
            return self
                .rims
                .get(&face)
                .into_iter()
                .flatten()
                .copied()
                .map(mark)
                .collect();
        }
        let mut seen = BTreeSet::new();
        let mut stack = vec![seed.to_raw()];
        while let Some(edge) = stack.pop() {
            if !seen.insert(edge) {
                continue;
            }
            let Some(boundary) = self.edges.get(&edge) else {
                continue;
            };
            for &i in &boundary.ends {
                let directions = &self.corners[i];
                if mode == Group::Loop {
                    stack.extend(
                        directions
                            .keys()
                            .filter(|e| self.edges[e].faces.contains(&face)),
                    );
                } else if let Some(other) = continuation(directions, edge)
                    && continuation(directions, other) == Some(edge)
                {
                    stack.push(other);
                }
            }
        }
        seen.into_iter().map(mark).collect()
    }

    // Lighting normals are averages of incident triangles. At the end of
    // a round the last chord tilts that average away from the support plane.
    // On a straight shared edge recover each tangent plane from its two
    // boundary directions at each end instead.
    fn end_planes(&self, edge: u32, corner: usize) -> Option<bool> {
        let directions = &self.corners[corner];
        let axis = *directions.get(&edge)?;
        let normal = |face: &u32| {
            let mut rim = directions
                .iter()
                .filter(|(other, _)| **other != edge && self.edges[other].faces.contains(face));
            let (_, d) = rim.next()?;
            if rim.next().is_some() {
                return None;
            }
            unit(std::array::from_fn(|i| {
                axis[(i + 1) % 3] * d[(i + 2) % 3] - axis[(i + 2) % 3] * d[(i + 1) % 3]
            }))
        };
        let mut faces = self.edges[&edge].faces.iter();
        let a = normal(faces.next()?)?;
        let b = normal(faces.next()?)?;
        Some(aligned(a, b) || aligned(a, b.map(|x| -x)))
    }

    // Test the normals at both ends of every face-local segment. A single
    // common tangent point does not make two patches tangent along a seam.
    fn smooth(&self, edge: u32) -> bool {
        let ordinal = (edge - self.mesh.pick_bases()[1] - 1) as usize;
        let Some(run) = self.mesh.segments_of_edge(ordinal) else {
            return false;
        };
        let ends = &self.edges[&edge].ends;
        if run.len() == 4
            && ends.len() == 2
            && self.edges[&edge].faces.len() == 2
            && let Some(matches) = ends
                .iter()
                .map(|&i| self.end_planes(edge, i))
                .collect::<Option<Vec<_>>>()
        {
            return matches.into_iter().all(|yes| yes);
        }
        let mut normals = BTreeMap::new();
        for &v in run {
            let at = sample(self.mesh, v, 0).map(f64::to_bits);
            let Some(n) = unit(sample(self.mesh, v, 3)) else {
                return false;
            };
            let face = self.mesh.faces_of_vertices()[v as usize];
            let (other, normal, paired) = normals.entry(at).or_insert((face, n, false));
            if face != *other {
                if !aligned(n, *normal) {
                    return false;
                }
                *paired = true;
            }
        }
        !normals.is_empty() && normals.values().all(|n| n.2)
    }

    pub(super) fn faces(
        &self,
        seed: Face,
        mode: Group,
        same_detail: impl Fn(Face) -> bool,
    ) -> Vec<Marked> {
        let mut seen = BTreeSet::new();
        let mut stack = vec![seed.to_raw()];
        while let Some(face) = stack.pop() {
            if !seen.insert(face) {
                continue;
            }
            for &edge in self.rims.get(&face).into_iter().flatten() {
                for &other in &self.edges[&edge].faces {
                    if !seen.contains(&other)
                        && if mode == Group::Detail {
                            same_detail(Face::from_raw(other, self.snapshot))
                        } else {
                            self.smooth(edge)
                        }
                    {
                        stack.push(other);
                    }
                }
            }
        }
        seen.into_iter()
            .map(|raw| Marked::Face(Face::from_raw(raw, self.snapshot)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve_fixtures::{Drawing, curve, line, point};
    use ferritecad_document::SketchGeometry;
    use ferritecad_kernel::{OperationContext, TessellationParams};

    #[test]
    fn one_degree_limit_stops_at_a_corner_and_at_a_fork() {
        let angle = |degrees: f64| [degrees.to_radians().cos(), degrees.to_radians().sin(), 0.];
        let mut branches = BTreeMap::from([(1, angle(180.)), (2, angle(90.))]);
        assert_eq!(continuation(&branches, 1), None);
        branches.insert(3, angle(1.01));
        assert_eq!(continuation(&branches, 1), None);
        branches.insert(3, angle(0.99));
        assert_eq!(continuation(&branches, 1), Some(3));
        branches.insert(4, angle(-0.2));
        assert_eq!(continuation(&branches, 1), None);
    }

    pub(crate) fn rounded() -> Drawing {
        let arc = |x, y, a: f64| {
            curve(SketchGeometry::Arc {
                center: point(x, y),
                radius: 2.,
                start_angle: a.to_radians(),
                end_angle: (a + 90.).to_radians(),
            })
        };
        Drawing::new(
            vec![
                line([2., 0.], [18., 0.]),
                arc(18., 2., -90.),
                line([20., 2.], [20., 12.]),
                arc(18., 12., 0.),
                line([18., 14.], [2., 14.]),
                arc(2., 12., 90.),
                line([0., 12.], [0., 2.]),
                arc(2., 2., 180.),
                curve(SketchGeometry::Circle {
                    center: point(10., 7.),
                    radius: 1.,
                }),
            ],
            true,
        )
    }

    #[test]
    fn rounded_lid_follows_eight_edges_without_crossing_to_the_hole_or_side() {
        if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
            return;
        }
        let fixture = rounded();
        let mut kernel = ferritecad_occt::OcctKernel::new().expect("OCCT");
        let scene = ferritecad_scene::snapshot_of(
            &fixture.path,
            &mut kernel,
            |_, _| unreachable!(),
            &TessellationParams::default(),
            &OperationContext::default(),
        )
        .expect("scene");
        let picture = &scene.snapshot;
        let topo = Topology::new(picture, 0);
        let (&cap, rim) = topo
            .rims
            .iter()
            .find(|(_, rim)| rim.len() == 9)
            .expect("eight sides and one hole");
        let seed = rim
            .iter()
            .find(|id| topo.edges[id].ends.len() == 2)
            .expect("line");
        let face = Face::from_raw(cap, picture);
        let edge = Edge::from_raw(*seed, picture);
        let chain = topo.edges(edge, face, Group::Tangent);
        assert_eq!(chain.len(), 8);
        assert_eq!(chain, topo.edges(edge, face, Group::Loop));
        assert_eq!(topo.edges(edge, face, Group::All).len(), 9);
        let side = topo.edges[seed]
            .faces
            .iter()
            .find(|&&id| id != cap)
            .expect("side");
        assert_eq!(
            topo.faces(Face::from_raw(*side, picture), Group::Tangent, |_| false)
                .len(),
            8
        );
        assert_eq!(topo.faces(face, Group::Tangent, |_| false).len(), 1);
        assert!(
            chain
                .iter()
                .all(|m| matches!(m,Marked::Edge(e) if scene.edges.of(*e,picture).len()==1))
        );
    }
}
