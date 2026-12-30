// SPDX-License-Identifier: MIT
//! Validate the indexed surface actually sent to the slicer.

use super::*;
use std::collections::HashMap;

pub(super) struct Surface {
    pub vertices: Vec<[f32; 3]>,
    pub faces: Vec<[usize; 3]>,
}

type Point = [f64; 3];
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

impl Surface {
    pub fn checked(mesh: &ExportMesh, name: &str) -> Result<Self> {
        // Tessellation splits points at face boundaries for shading. Join
        // coincident corners before testing edges, including signed zeros.
        let mut indices = HashMap::new();
        let mut vertices = Vec::new();
        let mut faces = Vec::new();
        for triangle in mesh.triangles() {
            let face = triangle.map(|index| {
                let p = mesh.positions()[index as usize];
                let key = p.map(|x| if x == 0. { 0 } else { x.to_bits() });
                *indices.entry(key).or_insert_with(|| {
                    vertices.push(p);
                    vertices.len() - 1
                })
            });
            faces.push(face);
        }
        let surface = Self { vertices, faces };
        surface
            .validate()
            .map_err(|why| CadError::input(format!("Cannot print {name}. {why}")))?;
        Ok(surface)
    }

    fn points(&self, face: usize, origin: Point) -> [Point; 3] {
        self.faces[face].map(|i| sub(self.vertices[i].map(f64::from), origin))
    }

    fn validate(&self) -> std::result::Result<(), &'static str> {
        let mut edges = HashMap::new();
        let mut neighbors = vec![Vec::new(); self.faces.len()];
        for (i, &[a, b, c]) in self.faces.iter().enumerate() {
            let [_, u, v] = self.points(i, self.vertices[a].map(f64::from));
            if cross(u, v) == [0.; 3] {
                return Err("The mesh has a zero-area triangle.");
            }
            for (p, q) in [(a, b), (b, c), (c, a)] {
                let edge = edges.entry((p.min(q), p.max(q))).or_insert(None);
                match *edge {
                    None => *edge = Some((i, p)),
                    Some((j, from)) if from == q => {
                        neighbors[i].push(j);
                        neighbors[j].push(i);
                        *edge = Some((j, usize::MAX));
                    }
                    _ => {
                        return Err("An edge has inconsistent winding or more than two triangles.");
                    }
                }
            }
        }
        if neighbors.iter().any(|n| n.len() != 3) {
            return Err("The mesh is open. Each edge must join two triangles.");
        }
        // A large outward shell must not mask a smaller reversed solid.
        let mut seen = vec![false; self.faces.len()];
        let mut shells = Vec::new();
        for first in 0..self.faces.len() {
            if seen[first] {
                continue;
            }
            let mut stack = vec![first];
            let mut shell = Vec::new();
            while let Some(i) = stack.pop() {
                if std::mem::replace(&mut seen[i], true) {
                    continue;
                }
                shell.push(i);
                stack.extend(&neighbors[i]);
            }
            shells.push(shell);
        }
        for shell in &shells {
            let origin = self.vertices[self.faces[shell[0]][0]].map(f64::from);
            let volume6 = shell
                .iter()
                .map(|&i| {
                    let [a, b, c] = self.points(i, origin);
                    dot(a, cross(b, c))
                })
                .sum::<f64>();
            // A cavity's outward direction points into the void. Count
            // enclosing shells by their solid angle at this shell's vertex.
            let depth = shells
                .iter()
                .filter(|other| other[0] != shell[0] && self.contains(other, origin))
                .count();
            if volume6 == 0. || (volume6 < 0.) != (depth % 2 == 1) {
                return Err("The mesh does not face outward.");
            }
        }
        Ok(())
    }

    fn contains(&self, shell: &[usize], origin: Point) -> bool {
        let angle = shell
            .iter()
            .map(|&i| {
                let [a, b, c] = self.points(i, origin);
                let [x, y, z] = [a, b, c].map(|p| dot(p, p).sqrt());
                2. * dot(a, cross(b, c))
                    .atan2(x * y * z + dot(a, b) * z + dot(b, c) * x + dot(c, a) * y)
            })
            .sum::<f64>();
        angle.abs() > std::f64::consts::TAU
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ExportColourOrigin, ExportMaterial};

    #[test]
    fn rejects_open_reversed_and_inconsistent_faces_by_name() -> Result<()> {
        let faces = vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];
        let check = |faces: Vec<[u32; 3]>| {
            let mesh = ExportMesh::new(
                vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                vec![[1., 0., 0.]; 4],
                faces.clone(),
                vec![0; faces.len()],
                vec![ExportMaterial::new(
                    "ABS",
                    [0.; 3],
                    ExportColourOrigin::Source,
                )?],
            )?;
            Surface::checked(&mesh, "Крышка").map(|_| ())
        };
        check(faces.clone())?;
        let mut flipped = faces.clone();
        flipped[0].swap(1, 2);
        let mut reversed = faces.clone();
        for f in &mut reversed {
            f.swap(1, 2);
        }
        for (invalid, why) in [
            (faces[..3].to_vec(), "open"),
            (flipped, "winding"),
            (reversed, "outward"),
        ] {
            let error = check(invalid).expect_err("invalid mesh").to_string();
            assert!(error.contains("Крышка") && error.contains(why), "{error}");
        }
        Ok(())
    }
}
