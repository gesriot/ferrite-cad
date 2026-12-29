// SPDX-License-Identifier: MIT
//! Clip once when the plane moves. The window (including MSAA), readback,
//! marks and pointer all submit the very same triangles and segments.

use super::*;
use ferritecad_viewport::{PackedMesh, SectionPlane};

type Vertex = [f32; 6];
type Point = [f32; 3];

#[derive(Debug)]
pub(super) struct Section {
    plane: SectionPlane,
    placements: Vec<Option<Arc<GpuMesh>>>,
    caps: Vec<(usize, u32)>,
    bindings: wgpu::BindGroup,
    pub(super) uniforms: Buffer,
}

impl PreparedSnapshot {
    pub(super) fn mesh(&self, index: usize, definition: usize) -> Option<&GpuMesh> {
        match &self.section {
            Some(section) => section.placements[index].as_deref(),
            None => Some(&self.meshes[definition]),
        }
    }
}

impl Section {
    // Caps go first, writing real depth, the placement's definition and face zero.
    pub(super) fn draw_caps(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        prepared: &PreparedSnapshot,
        visibility: &Visibility,
        stride: u64,
    ) {
        let hidden = visibility.hidden_in(prepared.snapshot());
        for &(index, count) in &self.caps {
            let definition = prepared.snapshot.draws()[index].mesh;
            if hidden.get(definition).copied().unwrap_or(false) {
                continue;
            }
            let Some(mesh) = &self.placements[index] else {
                continue;
            };
            pass.set_bind_group(0, &self.bindings, &[(index as u64 * stride) as u32]);
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_vertex_buffer(1, mesh.faces.slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(
                mesh.index_count..mesh.index_count + count,
                0,
                index as u32..index as u32 + 1,
            );
        }
    }
}

// Advance by the golden angle from amber. A short repeating palette can
// give two adjoining placements in different assembly rows the same colour.
fn cap_colour(index: usize) -> [f32; 4] {
    let hue = ((0.065 + index as f64 * 0.38196601125).fract() * 6.) as f32;
    let channel = |phase: f32| 0.045 + 0.955 * (((hue + phase) % 6. - 3.).abs() - 1.).clamp(0., 1.);
    [channel(0.), channel(4.), channel(2.), 1.]
}

impl Renderer {
    /// Change only presentation. Never replace the identity tables or the
    /// immutable definition buffers shared by different windows and previews.
    pub fn set_section(
        &self,
        prepared: &mut PreparedSnapshot,
        plane: Option<SectionPlane>,
    ) -> Result<()> {
        self.require_own(prepared)?;
        if prepared.section.as_ref().map(|s| s.plane) == plane {
            return Ok(());
        }
        prepared.section = None;
        let Some(plane) = plane else { return Ok(()) };
        let snapshot = prepared.snapshot();
        let bytes = self.validate_snapshot(snapshot)?;
        let (bindings, uniforms) =
            self.draw_bindings(snapshot, bytes, |index, _| cap_colour(index))?;
        let mut section = Section {
            plane,
            bindings,
            uniforms,
            placements: Vec::new(),
            caps: Vec::new(),
        };
        for (i, item) in snapshot.draws().iter().enumerate() {
            let mesh = &snapshot.meshes()[item.mesh];
            let local = plane.local(item.transform);
            let [min, max] = local.range(mesh.bounds());
            let buffers = if max <= 0. {
                Some(prepared.meshes[item.mesh].clone())
            } else if min >= 0. {
                None
            } else {
                let (buffers, cap) = self.clip(mesh, local)?;
                if cap > 0 {
                    section.caps.push((i, cap));
                }
                Some(Arc::new(buffers))
            };
            section.placements.push(buffers);
        }
        // Draw smaller bodies last so a nested tool remains visible even
        // when it was created first. Equal sizes keep their placement order.
        let size = |i: usize| {
            let (lo, hi) = snapshot.meshes()[snapshot.draws()[i].mesh].bounds();
            (0..3)
                .map(|axis| f64::from(hi[axis]) - f64::from(lo[axis]))
                .product::<f64>()
        };
        section.caps.sort_by(|a, b| size(b.0).total_cmp(&size(a.0)));
        prepared.section = Some(section);
        Ok(())
    }

    fn clip(&self, mesh: &PackedMesh, plane: SectionPlane) -> Result<(GpuMesh, u32)> {
        let mut cut = Cut::new(mesh, plane);
        for &tri in mesh.indices().as_chunks::<3>().0 {
            cut.triangle(tri);
        }
        let mut lines = Vec::new();
        for &[a, b] in mesh.line_indices().as_chunks::<2>().0 {
            match (cut.inside(a), cut.inside(b)) {
                (true, true) => lines.extend([a, b]),
                (true, false) => lines.extend([a, cut.crossing(a, b)]),
                (false, true) => lines.extend([cut.crossing(b, a), b]),
                _ => {}
            }
        }
        let mut edges = Vec::new();
        for &[mut a, mut b] in edge_stream(mesh)?.as_chunks::<2>().0 {
            if let Some([p, q]) =
                plane.segment(a.position.map(f64::from), b.position.map(f64::from))
            {
                a.position = p.map(|x| x as f32);
                b.position = q.map(|x| x as f32);
                edges.extend([a, b]);
            }
        }
        let mut corners = corner_stream(mesh)?;
        corners.retain(|v| plane.distance(v.position.map(f64::from)) <= 0.);
        let surface = cut.indices.len();
        cut.fill(plane)?;
        let buffer = |data: &[u8], usage| {
            if data.len() as u64 > self.device.limits().max_buffer_size {
                return Err(CadError::rendering(
                    "Section exceeds the device buffer limit",
                ));
            }
            Ok(owned_buffer(self.device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("section"),
                    contents: if data.is_empty() { &[0; 4] } else { data },
                    usage,
                },
            )))
        };
        use wgpu::BufferUsages as U;
        Ok((
            GpuMesh {
                vertices: buffer(bytemuck::cast_slice(&cut.vertices), U::VERTEX)?,
                faces: buffer(bytemuck::cast_slice(&cut.faces), U::VERTEX)?,
                indices: buffer(bytemuck::cast_slice(&cut.indices), U::INDEX)?,
                index_count: surface as u32,
                line_index_count: lines.len() as u32,
                lines: buffer(bytemuck::cast_slice(&lines), U::INDEX)?,
                edge_vertex_count: edges.len() as u32,
                edges: buffer(bytemuck::cast_slice(&edges), U::VERTEX)?,
                corner_vertex_count: corners.len() as u32,
                corners: buffer(bytemuck::cast_slice(&corners), U::VERTEX)?,
            },
            (cut.indices.len() - surface) as u32,
        ))
    }
}

struct Cut {
    distance: Vec<f64>,
    vertices: Vec<Vertex>,
    faces: Vec<u32>,
    indices: Vec<u32>,
    segments: Vec<[Point; 2]>,
}

fn position([x, y, z, ..]: Vertex) -> Point {
    [x, y, z]
}

impl Cut {
    fn new(mesh: &PackedMesh, plane: SectionPlane) -> Self {
        let vertices = mesh.vertices().as_chunks::<6>().0.to_vec();
        let distance = vertices
            .iter()
            .map(|&v| plane.distance(position(v).map(f64::from)))
            .collect();
        let base = mesh.pick_bases()[0];
        let faces = mesh
            .faces_of_vertices()
            .iter()
            .map(|f| f.saturating_sub(base))
            .collect();
        Self {
            vertices,
            faces,
            distance,
            indices: Vec::with_capacity(mesh.indices().len()),
            segments: Vec::new(),
        }
    }

    fn inside(&self, i: u32) -> bool {
        self.distance[i as usize] < 0.
    }

    // Always interpolate in the same direction on both sides of a seam.
    fn crossing(&mut self, a: u32, b: u32) -> u32 {
        let (a, b) = (a as usize, b as usize);
        if self.distance[b] == 0. {
            return b as u32;
        }
        let t = self.distance[a] / (self.distance[a] - self.distance[b]);
        let index = self.vertices.len() as u32;
        self.vertices
            .push(interpolate(self.vertices[a], self.vertices[b], t));
        self.faces.push(self.faces[a]);
        index
    }

    fn triangle(&mut self, tri: [u32; 3]) {
        let inside = tri.map(|i| self.inside(i));
        if inside == [true; 3] {
            self.indices.extend(tri);
            return;
        }
        if inside == [false; 3] {
            return;
        }
        // Rotate so the isolated vertex comes first. One triangle survives
        // on its side, two on the other side. Winding never decides the fill.
        let i = if inside[1] == inside[2] {
            0
        } else if inside[0] == inside[2] {
            1
        } else {
            2
        };
        let [a, b, c] = [tri[i], tri[(i + 1) % 3], tri[(i + 2) % 3]];
        let (p, q) = if inside[i] {
            let (p, q) = (self.crossing(a, b), self.crossing(a, c));
            self.indices.extend([a, p, q]);
            (p, q)
        } else {
            let (p, q) = (self.crossing(b, a), self.crossing(c, a));
            self.indices.extend([p, b, c, p, c, q]);
            (p, q)
        };
        self.segments
            .push([p, q].map(|j| position(self.vertices[j as usize])));
    }

    // Even-odd fill per placement. Between consecutive vertex heights the
    // order of a closed solid's boundaries cannot change. Each pair spans
    // one trapezoid, so holes, islands and disconnected pieces need neither
    // winding conventions nor a camera-dependent depth correction. A pair
    // that stays adjacent over several heights is one trapezoid, otherwise
    // a plate would repeat all its other holes at every vertex of each hole.
    fn fill(&mut self, plane: SectionPlane) -> Result<()> {
        let n = plane.normal.map(f64::abs);
        let drop = if n[0] >= n[1].max(n[2]) {
            0
        } else if n[1] >= n[2] {
            1
        } else {
            2
        };
        let (x, y) = ((drop + 1) % 3, (drop + 2) % 3);
        let mut heights = Vec::new();
        for s in &mut self.segments {
            if s[0][y] > s[1][y] {
                s.swap(0, 1);
            }
            heights.extend([s[0][y], s[1][y]]);
        }
        heights.sort_unstable_by(f32::total_cmp);
        heights.dedup();
        self.segments
            .sort_unstable_by(|a, b| a[0][y].total_cmp(&b[0][y]));
        let segments = std::mem::take(&mut self.segments);
        let at = |s: usize, h: usize| {
            let [a, b] = segments[s];
            interpolate(
                a,
                b,
                (f64::from(heights[h]) - f64::from(a[y])) / (f64::from(b[y]) - f64::from(a[y])),
            )
        };
        let mut next = 0;
        let mut active: Vec<(f32, usize)> = Vec::new();
        // By left boundary, the index of its trapezoid that may still grow.
        let mut open = vec![usize::MAX; segments.len()];
        let mut trapezoids: Vec<([usize; 2], [usize; 2])> = Vec::new();
        for (lo, pair) in heights.windows(2).enumerate() {
            let hi = lo + 1;
            while next < segments.len() && segments[next][0][y] <= pair[0] {
                active.push((0., next));
                next += 1;
            }
            active.retain(|&(_, s)| segments[s][1][y] > pair[0]);
            for (mid, s) in &mut active {
                *mid = at(*s, lo)[x] + at(*s, hi)[x];
            }
            active.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            for &[(_, left), (_, right)] in active.as_chunks::<2>().0 {
                match trapezoids.get_mut(open[left]) {
                    Some((sides, span)) if sides[1] == right && span[1] == lo => span[1] = hi,
                    _ => {
                        open[left] = trapezoids.len();
                        trapezoids.push(([left, right], [lo, hi]));
                    }
                }
            }
        }
        trapezoids.retain(|(s, span)| span.iter().any(|&h| at(s[0], h) != at(s[1], h)));

        // Neighbours above and below share every corner between them. A
        // corner on the inside of a longer edge would leave a crack there.
        let mut corners: Vec<(usize, Point)> = trapezoids
            .iter()
            .flat_map(|&(s, span)| s.map(|s| span.map(|h| (h, at(s, h)))))
            .flatten()
            .collect();
        let order =
            |a: &(usize, Point), b: &(usize, Point)| a.0.cmp(&b.0).then(a.1[x].total_cmp(&b.1[x]));
        corners.sort_unstable_by(order);
        corners.dedup_by(|a, b| order(a, b).is_eq());
        let base = self.vertices.len();
        if base + corners.len() > u32::MAX as usize {
            return Err(CadError::rendering("Too many section vertices"));
        }
        for &(_, [x, y, z]) in &corners {
            self.vertices.push([x, y, z, 0., 0., 0.]);
            self.faces.push(0);
        }
        for (s, span) in trapezoids {
            let [mut a, mut b] = span.map(|h| {
                s.map(|s| {
                    let key = (h, at(s, h));
                    corners.partition_point(|c| order(c, &key).is_lt())
                })
            });
            while a[0] < a[1] || b[0] < b[1] {
                let lower =
                    b[0] == b[1] || a[0] < a[1] && corners[a[0] + 1].1[x] <= corners[b[0] + 1].1[x];
                let from = [a[0], b[0]];
                let side = if lower { &mut a } else { &mut b };
                side[0] += 1;
                self.indices
                    .extend([from[0], from[1], side[0]].map(|i| (base + i) as u32));
            }
        }
        Ok(())
    }
}

fn interpolate<const N: usize>(a: [f32; N], b: [f32; N], t: f64) -> [f32; N] {
    std::array::from_fn(|i| {
        let start = f64::from(a[i]);
        (start + (f64::from(b[i]) - start) * t) as f32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_perforated_cap_grows_with_its_boundary_and_has_no_cracks() {
        const SIDE: u32 = 12;
        const RIM: usize = 24;
        let mut cut = Cut {
            distance: vec![],
            vertices: vec![],
            faces: vec![],
            indices: vec![],
            segments: vec![],
        };
        let size = SIDE as f32 * 10.;
        let mut area = f64::from(size).powi(2);
        let mut rings = vec![vec![[0., 0.], [size, 0.], [size, size], [0., size]]];
        for n in 0..SIDE * SIDE {
            // No two holes share a height, unlike a regular grid.
            let shift = (f64::from(n) * 0.61803).fract() - 0.5;
            let (cx, cy) = (n % SIDE * 10 + 5, n / SIDE * 10 + 5);
            let r = 2.5 + shift;
            area -= 0.5 * RIM as f64 * r * r * (std::f64::consts::TAU / RIM as f64).sin();
            rings.push(
                (0..RIM)
                    .map(|i| {
                        let t = std::f64::consts::TAU * (i as f64 + 0.3) / RIM as f64;
                        [
                            (f64::from(cx) + shift + r * t.cos()) as f32,
                            (f64::from(cy) - shift + r * t.sin()) as f32,
                        ]
                    })
                    .collect(),
            );
        }
        for ring in &rings {
            for (i, &[x, y]) in ring.iter().enumerate() {
                let [u, v] = ring[(i + 1) % ring.len()];
                cut.segments.push([[x, y, 0.], [u, v, 0.]]);
            }
        }
        let boundary = cut.segments.len();
        cut.fill(SectionPlane {
            normal: [0., 0., 1.],
            offset: 0.,
        })
        .expect("cap");
        assert!(cut.vertices.len() < 3 * boundary, "{}", cut.vertices.len());

        let at = |i: u32| position(cut.vertices[i as usize]).map(f64::from);
        let mut filled = 0.;
        let mut uses = std::collections::HashMap::new();
        for &tri in cut.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(at);
            filled += ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.;
            for [a, b] in [[tri[0], tri[1]], [tri[1], tri[2]], [tri[2], tri[0]]] {
                *uses.entry([a.min(b), a.max(b)]).or_insert(0) += 1;
            }
        }
        assert!((filled / area - 1.).abs() < 1e-6, "{filled} vs {area}");
        // A level edge inside the material always joins two triangles.
        for ([a, b], count) in uses {
            let (a, b) = (at(a), at(b));
            if a[1] == b[1] && a[1] != 0. && a[1] != f64::from(size) {
                assert_eq!(count, 2, "{a:?} {b:?}");
            }
        }
    }
}

/// A window-only overlay. No cap, edges or pick IDs are submitted for it.
#[derive(Debug)]
pub(super) struct Ghost {
    source: std::sync::Weak<RenderSnapshot>,
    side: (usize, SectionPlane),
    index: usize,
    bindings: wgpu::BindGroup,
    mesh: GpuMesh,
}

impl Ghost {
    pub(super) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stride: u64,
        pipelines: &[wgpu::RenderPipeline; 2],
    ) {
        let i = self.index;
        pass.set_blend_constant(wgpu::Color {
            r: 0.34,
            g: 0.34,
            b: 0.34,
            a: 1.,
        });
        for pipeline in pipelines {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.bindings, &[(i as u64 * stride) as u32]);
            pass.set_vertex_buffer(0, self.mesh.vertices.slice(..));
            pass.set_vertex_buffer(1, self.mesh.faces.slice(..));
            pass.set_index_buffer(self.mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.mesh.index_count, 0, i as u32..i as u32 + 1);
        }
    }
}

impl Renderer {
    /// Draw one half of the original mesh behind the split controls. Cache
    /// by input picture as well as plane since indices are picture-local.
    pub fn set_ghost(
        &self,
        preview: &mut PreparedSnapshot,
        input: &PreparedSnapshot,
        side: Option<(usize, SectionPlane)>,
    ) -> Result<()> {
        self.require_own(preview)?;
        self.require_own(input)?;
        let snapshot = input.snapshot();
        let source = Arc::downgrade(snapshot);
        if preview
            .ghost
            .as_ref()
            .is_some_and(|g| g.source.ptr_eq(&source) && Some(g.side) == side)
        {
            return Ok(());
        }
        preview.ghost = None;
        let Some((definition, plane)) = side else {
            return Ok(());
        };
        let (index, draw) = snapshot
            .draws()
            .iter()
            .enumerate()
            .find(|(_, d)| d.mesh == definition)
            .ok_or_else(|| CadError::rendering("Missing split input body"))?;
        let (mesh, _) = self.clip(&snapshot.meshes()[definition], plane.local(draw.transform))?;
        let (bindings, _) =
            self.draw_bindings(snapshot, self.validate_snapshot(snapshot)?, |_, _| {
                [1., 0.35, 0.05, 1.]
            })?;
        preview.ghost = Some(Ghost {
            source,
            side: (definition, plane),
            index,
            bindings,
            mesh,
        });
        Ok(())
    }
}
