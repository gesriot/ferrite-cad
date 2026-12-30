// SPDX-License-Identifier: MIT
//! Synchronous hover and click. Preserve the viewport and vertex stages
//! exactly: translating clip coordinates for a smaller attachment can round
//! a silhouette onto the neighbouring pixel. Only shade and copy the aperture.

use super::*;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Uint;
const PIXEL_BYTES: usize = 16;

#[derive(Debug)]
pub(super) struct Pipelines {
    reset: wgpu::RenderPipeline,
    model: super::ModelPipelines,
    corner: wgpu::RenderPipeline,
    edge: wgpu::RenderPipeline,
}

impl Pipelines {
    pub(super) fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        layout: &wgpu::PipelineLayout,
    ) -> Self {
        use wgpu::{
            ColorWrites as Mask, CompareFunction as Compare, PrimitiveTopology as Topology,
        };
        let pipeline = |vertex,
                        fragment,
                        buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
                        topology,
                        write_mask,
                        compare| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: (!buffers.is_empty()).then_some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers,
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: FORMAT,
                        blend: None,
                        write_mask,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(compare != Compare::LessEqual),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    // The one model pass that ignores depth draws the caps.
                    bias: if compare == Compare::Always && !buffers.is_empty() {
                        super::CAP_BIAS
                    } else {
                        Default::default()
                    },
                }),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            reset: pipeline(
                "vertex_reset",
                "fragment_reset",
                &[],
                Topology::TriangleList,
                Mask::ALL,
                Compare::Always,
            ),
            model: super::ModelPipelines {
                marks: None,
                ghost: None,
                surface: pipeline(
                    "vertex_main",
                    "pointer_model",
                    &vertex_buffer_layouts(),
                    Topology::TriangleList,
                    Mask::RED | Mask::GREEN,
                    Compare::Less,
                ),
                cap: pipeline(
                    "vertex_main",
                    "pointer_model",
                    &vertex_buffer_layouts(),
                    Topology::TriangleList,
                    Mask::RED | Mask::GREEN,
                    Compare::Always,
                ),
            },
            corner: pipeline(
                "vertex_corner",
                "pointer_corner",
                &corner_vertex_buffer_layout(),
                Topology::TriangleList,
                Mask::ALPHA,
                Compare::LessEqual,
            ),
            edge: pipeline(
                "vertex_edge",
                "pointer_edge",
                &edge_vertex_buffer_layout(),
                Topology::LineList,
                Mask::BLUE,
                Compare::LessEqual,
            ),
        }
    }
}

/// One set per renderer, independent of document, camera pose and cursor.
/// Border clipping never changes the stride or allocates another buffer.
#[derive(Debug)]
pub(super) struct Targets {
    ids: Texture,
    view: wgpu::TextureView,
    _depth: Texture,
    depth_view: wgpu::TextureView,
    staging: Buffer,
    stride: u32,
}

impl Renderer {
    fn ensure_pointer_targets(&mut self, width: u32, height: u32, reach: u32) -> Result<()> {
        let diameter = reach.saturating_mul(2).saturating_add(1);
        let layout = self.readback_layout(
            width.min(diameter),
            height.min(diameter),
            PIXEL_BYTES as u64,
        )?;
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        if self.pointer_targets.as_ref().is_some_and(|t| {
            t.ids.size() == extent
                && t.stride == layout.padded
                && t.staging.size() == layout.buffer_size
        }) {
            return Ok(());
        }
        self.validate_extent(width, height)?;
        self.pointer_targets = None;
        let ids = self.target("pointer identities", extent, FORMAT);
        let depth = Self::depth_target(&self.device, extent);
        self.pointer_targets = Some(Targets {
            view: ids.create_view(&Default::default()),
            ids,
            depth_view: depth.create_view(&Default::default()),
            _depth: depth,
            staging: owned_buffer(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("pointer readback"),
                size: layout.buffer_size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })),
            stride: layout.padded,
        });
        Ok(())
    }

    /// Resolve this request against the current scene, with the same samples
    /// and tie breaks as [Frame::pointer_hit] on [Self::render_for_picking].
    pub fn pointer_hit(
        &mut self,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        visibility: &Visibility,
        x: u32,
        y: u32,
        pixels_per_point: f32,
    ) -> Result<Hit> {
        self.placed_hit(prepared, camera, visibility, x, y, pixels_per_point)
            .map(|(hit, _)| hit)
    }

    /// The ordinary aperture hit plus the draw behind its supporting sample.
    /// Copies of one definition share pick IDs but have distinct placements.
    pub fn placed_hit(
        &mut self,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        visibility: &Visibility,
        x: u32,
        y: u32,
        pixels_per_point: f32,
    ) -> Result<(Hit, Option<usize>)> {
        self.require_own(prepared)?;
        let (width, height) = (camera.width(), camera.height());
        if !camera.is_drawable() {
            self.release_targets();
            return Ok((Hit::NOTHING, None));
        }
        if prepared.snapshot().draws().is_empty() {
            self.pointer_targets = None;
            return Ok((Hit::NOTHING, None));
        }
        if x >= width || y >= height || !pixels_per_point.is_finite() || pixels_per_point <= 0.0 {
            return Ok((Hit::NOTHING, None));
        }
        let reach = (VERTEX_PICK_RADIUS_POINTS.max(EDGE_PICK_RADIUS_POINTS) * pixels_per_point)
            .ceil() as u32;
        let left = x.saturating_sub(reach);
        let top = y.saturating_sub(reach);
        let area = wgpu::Extent3d {
            width: x.saturating_add(reach).min(width - 1) - left + 1,
            height: y.saturating_add(reach).min(height - 1) - top + 1,
            depth_or_array_layers: 1,
        };
        self.ensure_pointer_targets(width, height, reach)?;
        let targets = self
            .pointer_targets
            .as_ref()
            .expect("pointer targets were ensured");
        self.write_globals(
            camera,
            prepared,
            Marked::Nothing,
            Hovered::Nothing,
            [width as f32, height as f32],
            1.0,
        );
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pointer identities"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            // Attachment clears ignore the scissor. Reset both depth and all
            // channels here so an old scene can never contribute a sample.
            pass.set_scissor_rect(left, top, area.width, area.height);
            pass.set_pipeline(&self.pointer_pipelines.reset);
            pass.draw(0..3, 0..1);
            Self::draw_model(
                &mut pass,
                prepared,
                visibility,
                self.draw_stride,
                &self.pointer_pipelines.model,
            );
            pass.set_pipeline(&self.pointer_pipelines.corner);
            Self::draw_corners(&mut pass, prepared, visibility, self.draw_stride);
            pass.set_pipeline(&self.pointer_pipelines.edge);
            Self::draw_edges(&mut pass, prepared, visibility, self.draw_stride);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &targets.ids,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: left,
                    y: top,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &targets.staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(targets.stride),
                    rows_per_image: None,
                },
            },
            area,
        );
        self.queue.submit(Some(encoder.finish()));
        self.with_readback(&targets.staging, |bytes| {
            let count = (area.width * area.height) as usize;
            let mut placements = Vec::with_capacity(count);
            let mut frame = Frame {
                sectioned: prepared.section.is_some(),
                snapshot: Arc::clone(&prepared.snapshot),
                width: area.width,
                height: area.height,
                colour: Vec::new(),
                picks: Vec::with_capacity(count),
                faces: Vec::with_capacity(count),
                edges: Vec::with_capacity(count),
                vertices: Vec::with_capacity(count),
            };
            for row in bytes
                .chunks_exact(targets.stride as usize)
                .take(area.height as usize)
            {
                let (pixels, _) = row.as_chunks::<PIXEL_BYTES>();
                for pixel in &pixels[..area.width as usize] {
                    let [pick, face, edge, vertex] =
                        bytemuck::pod_read_unaligned::<[u32; 4]>(pixel).map(u32::from_le);
                    let draw = (pick as usize).checked_sub(1);
                    placements.push(draw);
                    frame.picks.push(
                        draw.and_then(|i| frame.snapshot.draws().get(i))
                            .map_or(0, |item| item.pick.to_raw()),
                    );
                    frame.faces.push(face);
                    frame.edges.push(edge);
                    frame.vertices.push(vertex);
                }
            }
            let (cx, cy) = (x - left, y - top);
            let hit = frame.pointer_hit(cx, cy, pixels_per_point);
            let placement = if hit.definition == PickId::NOTHING {
                None
            } else {
                // A silhouette hit can be supported by a neighbouring pixel.
                // Pick the nearest sample of the winning face within this patch.
                let width = area.width as usize;
                let centre = cy as usize * width + cx as usize;
                let matches = |i: usize| {
                    frame.faces[i] == hit.face.to_raw() && frame.picks[i] == hit.definition.to_raw()
                };
                if matches(centre) {
                    placements[centre]
                } else {
                    (0..count)
                        .filter(|&i| matches(i))
                        .min_by_key(|&i| {
                            (i % width).abs_diff(cx as usize).pow(2)
                                + (i / width).abs_diff(cy as usize).pow(2)
                        })
                        .and_then(|i| placements[i])
                }
            };
            Ok((hit, placement))
        })
    }
}

#[cfg(test)]
#[allow(clippy::panic)]
mod tests {
    use super::super::tests::one_quad;
    use super::*;
    use ferritecad_types::ErrorKind;
    #[test]
    fn pointer_readback_reuses_one_set_until_resize_or_minimise() {
        let mut renderer = match Renderer::new() {
            Ok(renderer) => renderer,
            Err(error) if error.kind() == ErrorKind::Unsupported => {
                ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
                return;
            }
            Err(error) => panic!("a renderer failed after adapter discovery: {error}"),
        };

        let (snapshot, mut camera) = one_quad(80, 60);
        let prepared = renderer.prepare(snapshot).expect("quad");
        let visibility = Visibility::default();
        let draw = |renderer: &mut Renderer, camera: &Camera, x, y| {
            let size = (camera.width(), camera.height());
            renderer
                .draw_window_image(
                    &prepared,
                    camera,
                    Marked::Nothing,
                    Hovered::Nothing,
                    &visibility,
                    size,
                    PixelRect::sized(size.0, size.1),
                )
                .expect("window image");
            let hit = renderer
                .pointer_hit(&prepared, camera, &visibility, x, y, 2.)
                .expect("pointer");
            let depth = &renderer
                .window_targets
                .as_ref()
                .expect("window targets")
                .depth;
            let targets = renderer.pointer_targets.as_ref().expect("pointer storage");
            assert_eq!((depth.width(), depth.height()), size);
            assert_eq!(targets.ids.size(), depth.size());
            assert_eq!(targets.staging.size(), 29 * 512);
            (
                hit,
                depth.clone(),
                targets.ids.clone(),
                targets.staging.clone(),
            )
        };
        let (centre, depth, ids, staging) = draw(&mut renderer, &camera, 40, 30);
        assert_ne!(centre, Hit::NOTHING);
        let (border, depth2, ids2, staging2) = draw(&mut renderer, &camera, 0, 0);
        assert_eq!(border, Hit::NOTHING);
        assert_eq!(depth, depth2);
        assert_eq!(ids, ids2);
        assert_eq!(staging, staging2);
        camera.resize(93, 61);
        let (_, depth3, ids3, _) = draw(&mut renderer, &camera, 46, 30);
        assert_ne!(depth, depth3);
        assert_ne!(ids, ids3);
        let empty = renderer
            .prepare(Arc::new(
                ferritecad_viewport::SnapshotBuilder::new().build(),
            ))
            .expect("empty scene");
        renderer
            .draw_window_image(
                &empty,
                &camera,
                Marked::Nothing,
                Hovered::Nothing,
                &visibility,
                (93, 61),
                PixelRect::sized(93, 61),
            )
            .expect("last document closed");
        assert!(renderer.pointer_targets.is_none());
        assert_eq!(
            renderer
                .pointer_hit(&empty, &camera, &visibility, 46, 30, 2.)
                .expect("empty"),
            Hit::NOTHING
        );
        assert!(renderer.pointer_targets.is_none());
        assert_eq!(
            renderer
                .window_targets
                .as_ref()
                .expect("still visible")
                .depth
                .size(),
            depth3.size()
        );
        draw(&mut renderer, &camera, 46, 30);
        camera.resize(0, 0);
        assert_eq!(
            renderer
                .pointer_hit(&prepared, &camera, &visibility, 0, 0, 2.)
                .expect("minimised"),
            Hit::NOTHING
        );
        assert!(renderer.pointer_targets.is_none() && renderer.window_targets.is_none());
    }
}
