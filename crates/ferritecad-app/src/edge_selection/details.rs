// SPDX-License-Identifier: MIT
//! Suggestions in one displayed Body. Only topological edges join faces.
//! Mesh coordinates help classify a join but never establish adjacency or a name.

use ferritecad_viewport::{PackedMesh, VERTEX_FLOATS};
use std::collections::{BTreeMap, BTreeSet};

type Point = [f32; 3];

fn vertex(mesh: &PackedMesh, i: u32) -> (Point, Point) {
    let v = &mesh.vertices()[i as usize * VERTEX_FLOATS..];
    ([v[0], v[1], v[2]], [v[3], v[4], v[5]])
}

fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

fn squared(a: Point) -> f32 {
    dot(a, a)
}

#[derive(Default)]
struct Face {
    normal: Option<Point>,
    bends: bool,
    point: Option<Point>,
    wires: Vec<Wire>,
}

#[derive(Default)]
struct Wire {
    vertices: BTreeSet<u32>,
    edges: Vec<usize>,
}

impl Face {
    // The outside wire of a plane encloses the boxes of all its inner wires.
    // Keep islands and shoulders: their outside edges belong to the detail.
    fn cuts(&mut self, mesh: &PackedMesh) -> Vec<usize> {
        if self.bends {
            return Vec::new();
        }
        let mut wires = Vec::<Wire>::new();
        for mut run in self.wires.drain(..) {
            for other in wires
                .extract_if(.., |w| !w.vertices.is_disjoint(&run.vertices))
                .collect::<Vec<_>>()
            {
                run.vertices.extend(other.vertices);
                run.edges.extend(other.edges);
            }
            wires.push(run);
        }
        let span = |w: &Wire| {
            let mut lo = [f32::INFINITY; 3];
            let mut hi = [f32::NEG_INFINITY; 3];
            for v in &w.vertices {
                let p = vertex(mesh, *v).0;
                for i in 0..3 {
                    lo[i] = lo[i].min(p[i]);
                    hi[i] = hi[i].max(p[i]);
                }
            }
            squared(sub(hi, lo))
        };
        if let Some((i, _)) = wires
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| span(a).total_cmp(&span(b)))
        {
            wires.swap_remove(i);
        }
        wires.into_iter().flat_map(|w| w.edges).collect()
    }
}

struct Link {
    faces: [usize; 2],
    tangent: bool,
    cut: bool,
}

fn components(links: &[Link], n: usize, join: impl Fn(&Link) -> bool) -> Vec<usize> {
    let mut neighbours = vec![Vec::new(); n];
    for l in links.iter().filter(|l| join(l)) {
        let [a, b] = l.faces;
        neighbours[a].push(b);
        neighbours[b].push(a);
    }
    let mut root = vec![n; n];
    for first in 0..n {
        if root[first] != n {
            continue;
        }
        root[first] = first;
        let mut stack = vec![first];
        while let Some(i) = stack.pop() {
            for &next in &neighbours[i] {
                if root[next] == n {
                    root[next] = first;
                    stack.push(next);
                }
            }
        }
    }
    root
}

fn links(mesh: &PackedMesh, faces: &mut [Face]) -> Vec<Link> {
    let base = mesh.pick_bases()[0] + 1;
    let face = |i: u32| (mesh.faces_of_vertices()[i as usize] - base) as usize;
    for &i in mesh.indices() {
        let f = &mut faces[face(i)];
        let (point, normal) = vertex(mesh, i);
        f.point.get_or_insert(point);
        if squared(normal) > 0. {
            f.bends |= dot(*f.normal.get_or_insert(normal), normal) < 0.99999;
        }
    }
    let mut links = Vec::new();
    for run in mesh.edge_runs() {
        let Some(&first) = run.first() else { continue };
        let a = face(first);
        let pivot = run.partition_point(|&i| face(i) == a);
        let (left, right) = run.split_at(pivot);
        let Some(&second) = right.first() else {
            continue;
        };
        let b = face(second);
        if right.iter().any(|&v| face(v) != b) {
            continue;
        }
        for (f, side) in [(a, left), (b, right)] {
            if !faces[f].bends {
                faces[f].wires.push(Wire {
                    edges: vec![links.len()],
                    vertices: side.iter().copied().collect(),
                });
            }
        }
        // Each side carries its own copy of the edge polyline, possibly
        // reversed. A rendered normal at the boundary averages triangles on
        // just one side. Allow for half a facet on each side.
        let l = left[left.len() / 2];
        let r = right[right.len() / 2];
        links.push(Link {
            faces: [a, b],
            tangent: dot(vertex(mesh, l).1, vertex(mesh, r).1) > 0.98,
            cut: false,
        });
    }
    links
}

pub(super) struct Group {
    pub faces: Vec<usize>,
    pub recessed: bool,
}

pub(super) fn groups(mesh: &PackedMesh) -> Vec<Group> {
    let n = mesh.face_count();
    let mut faces: Vec<Face> = (0..n).map(|_| Face::default()).collect();
    let mut links = links(mesh, &mut faces);
    let mut inside = Vec::new();
    for (i, f) in faces.iter_mut().enumerate() {
        for edge in f.cuts(mesh) {
            let link = &mut links[edge];
            link.cut = true;
            let [a, b] = link.faces;
            inside.push((i, if i == a { b } else { a }));
        }
    }
    let part = components(&links, n, |l| !l.cut);
    let detail: BTreeSet<_> = inside
        .iter()
        .copied()
        .filter(|(a, b)| part[*a] != part[*b])
        .map(|(_, b)| part[b])
        .collect();

    // A round has tangent supports. A spherical corner connects the
    // neighbouring rounds without touching a support plane along an edge.
    let mut supports = vec![BTreeSet::new(); n];
    let mut curved = vec![BTreeSet::new(); n];
    for l in links.iter().filter(|l| l.tangent) {
        let [a, b] = l.faces;
        for (i, j) in [(a, b), (b, a)] {
            if faces[i].bends {
                if faces[j].bends {
                    curved[i].insert(j);
                } else {
                    supports[i].insert(j);
                }
            }
        }
    }
    let round = |i: usize| {
        supports[i].len() >= 2
            || curved[i]
                .iter()
                .filter(|&&j| supports[j].len() >= 2)
                .count()
                >= 3
    };
    let block = |i: usize| detail.contains(&part[i]);
    let roots = components(&links, n, |l| {
        let [a, b] = l.faces;
        (block(a) && block(b)) || (!block(a) && !block(b) && round(a) && round(b))
    });
    let mut groups = BTreeMap::<usize, Vec<usize>>::new();
    for (i, root) in roots.iter().copied().enumerate() {
        if block(i) || round(i) {
            groups.entry(root).or_default().push(i);
        }
    }
    // A boss also has an inner wire on its support. Classify the side
    // of that plane using the wall triangles, independently of provenance.
    let mut openings = BTreeMap::<_, Vec<_>>::new();
    for (support, wall) in inside {
        let f = &faces[support];
        if roots[support] != roots[wall]
            && let (Some(p), Some(n)) = (f.point, f.normal)
        {
            openings.entry(wall).or_default().push((p, n));
        }
    }
    let mut recessed = BTreeSet::new();
    let base = mesh.pick_bases()[0] + 1;
    for &v in mesh.indices() {
        let wall = (mesh.faces_of_vertices()[v as usize] - base) as usize;
        if let Some(planes) = openings.get(&wall)
            && planes
                .iter()
                .any(|&(p, n)| dot(sub(vertex(mesh, v).0, p), n) < -1e-5)
        {
            recessed.insert(roots[wall]);
        }
    }
    groups
        .into_iter()
        .map(|(root, faces)| Group {
            faces,
            recessed: recessed.contains(&root),
        })
        .collect()
}
