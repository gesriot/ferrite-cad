// SPDX-License-Identifier: MIT
use super::*;

type Point = [f32; 3];

fn normal([a, b, c]: [Point; 3]) -> [f64; 3] {
    let [a, b, c] = [a, b, c].map(|p| p.map(f64::from));
    std::array::from_fn(|i| {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        (b[j] - a[j]) * (c[k] - a[k]) - (b[k] - a[k]) * (c[j] - a[j])
    })
}

fn aligned(a: [f64; 3], b: [f64; 3]) -> bool {
    let dot = |a: [f64; 3], b: [f64; 3]| a.into_iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let product = dot(a, b);
    product > 0. && product * product >= 0.9999 * dot(a, a) * dot(b, b)
}

// Enlarging a rim can move one sample across an interior diagonal near
// a corner. Swap only that diagonal, within one plane. Both replacement
// triangles must agree with the original winding. The four outer links,
// all named boundaries and the number of triangles per face stay fixed.
fn repair(
    triangles: &mut [[u32; 3]],
    i: usize,
    original: &[[u32; 3]],
    before: impl Fn(u32) -> Point + Copy,
    after: impl Fn(u32) -> Point + Copy,
) -> Option<()> {
    let mut tri = triangles[i];
    let n = normal(tri.map(before));
    for _ in 0..3 {
        let [a, b, c] = tri;
        tri.rotate_left(1);
        for j in 0..triangles.len() {
            let other = triangles[j];
            let Some(k) = other.iter().position(|&v| v == b) else {
                continue;
            };
            if other[(k + 1) % 3] != a
                || other != original[j]
                || !aligned(n, normal(other.map(before)))
            {
                continue;
            }
            let d = other[(k + 2) % 3];
            let left = [a, d, c];
            let right = [d, b, c];
            if aligned(n, normal(left.map(after))) && aligned(n, normal(right.map(after))) {
                triangles[i] = left;
                triangles[j] = right;
                return Some(());
            }
        }
    }
    None
}

impl RenderSnapshot {
    /// Make a transient picture for a change that preserves the face normals
    /// and all face boundaries. Refuse folded triangles, including collapsed
    /// ones after rounding. Edge and corner occurrences follow the same
    /// vertices. The resulting picture has its own bounds and pick identities.
    pub fn preview_positions(&self, definition: usize, positions: &[Point]) -> Option<Self> {
        let original = self.meshes.get(definition)?;
        if positions.len() != original.vertex_count() || positions.is_empty() {
            return None;
        }
        let vertices = original.vertices.as_chunks::<VERTEX_FLOATS>().0;
        let old = |i: u32| {
            let [x, y, z, ..] = vertices[i as usize];
            [x, y, z]
        };
        let new = |i: u32| positions[i as usize];
        let mut next = self.clone();
        let mesh = &mut std::sync::Arc::make_mut(&mut next.meshes)[definition];
        let original = original.indices.as_chunks::<3>().0;
        let triangles = mesh.indices.as_chunks_mut::<3>().0;
        let mut repairs = 0;
        for i in 0..triangles.len() {
            if triangles[i] != original[i] {
                continue;
            }
            let before = triangles[i].map(old);
            let after = triangles[i].map(new);
            if before == after || aligned(normal(before), normal(after)) {
                continue;
            }
            // Bound neighbour searches on the event thread. Large changes
            // always have the ordinary, cancellable evaluation to fall back on.
            repairs += 1;
            if repairs > 16 {
                return None;
            }
            repair(triangles, i, original, old, new)?;
        }
        mesh.min = [f32::INFINITY; 3];
        mesh.max = [f32::NEG_INFINITY; 3];
        for (v, p) in mesh
            .vertices
            .as_chunks_mut::<VERTEX_FLOATS>()
            .0
            .iter_mut()
            .zip(positions)
        {
            for i in 0..3 {
                if !p[i].is_finite() {
                    return None;
                }
                v[i] = p[i];
                mesh.min[i] = mesh.min[i].min(p[i]);
                mesh.max[i] = mesh.max[i].max(p[i]);
            }
        }
        for item in next.items.iter().filter(|item| item.mesh == definition) {
            ensure_placeable(&item.transform, mesh).ok()?;
        }
        // The accepted identity already covers every placement, partition,
        // normal and unchanged mesh. Bind just the replacement data to it,
        // in blocks so even a large array stays cheap during a drag.
        let mut identity = CanonicalHasher::new("ferritecad.preview-positions");
        identity
            .algorithm_version(1)
            .hash(&self.identity)
            .u64(definition as u64);
        for block in positions.chunks(256) {
            let bytes: Vec<_> = block
                .iter()
                .flatten()
                .flat_map(|&x| canonical_f32_bits(x).to_be_bytes())
                .collect();
            identity.bytes(&bytes);
        }
        if repairs > 0 {
            identity.field("triangles");
            for block in mesh.indices.chunks(768) {
                let bytes: Vec<_> = block.iter().flat_map(|x| x.to_be_bytes()).collect();
                identity.bytes(&bytes);
            }
        }
        next.identity = identity.finish();
        let mut extent = Extent::default();
        for item in &mut next.items {
            item.pick.snapshot = next.identity;
            extent.include(&next.meshes[item.mesh], item);
        }
        (next.min, next.max) = extent.bounds()?;
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_repairs_only_shared_interior_links() {
        let square = [[0., 0., 0.], [2., 2., 0.], [0., 2., 0.], [2., 0., 0.]];
        let mut moved = square;
        moved[2] = [1.2, 1., 0.];
        let before = |i: u32| square[i as usize];
        let after = |i: u32| moved[i as usize];
        let original = [[0, 1, 2], [1, 0, 3]];
        let mut triangles = original;
        assert!(repair(&mut triangles[..1], 0, &original, before, after).is_none());
        repair(&mut triangles, 0, &original, before, after).expect("shared diagonal");
        let mut links = std::collections::HashSet::new();
        let mut area = 0.;
        for t in triangles {
            let z = normal(t.map(after))[2];
            assert!(z > 0.);
            area += z * 0.5;
            for i in 0..3 {
                let (a, b) = (t[i], t[(i + 1) % 3]);
                if !links.remove(&(b, a)) {
                    assert!(links.insert((a, b)));
                }
            }
        }
        assert!((area - 1.8).abs() < 1e-6);
        assert_eq!(
            links,
            [(0, 3), (3, 1), (1, 2), (2, 0)].into_iter().collect()
        );
    }
}
