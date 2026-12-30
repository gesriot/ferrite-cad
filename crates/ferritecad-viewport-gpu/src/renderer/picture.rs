// SPDX-License-Identifier: MIT
//! Presentation only. No extra identity attachment, geometry upload or pick draw.
use super::*;
use ferritecad_types::Unit;

/// The window and its readbacks share a palette, scale and document unit.
/// A renderer without a window style keeps the plain inspection output.
#[derive(Debug, Clone, Copy)]
pub struct WindowStyle {
    pub light: bool,
    pub pixels_per_point: f32,
    pub unit: Unit,
}

impl Renderer {
    pub fn set_window_style(&mut self, style: WindowStyle) {
        self.style = Some(style);
    }

    pub(super) fn write_floor(
        &self,
        camera: &Camera,
        snapshot: &RenderSnapshot,
        visibility: &Visibility,
    ) -> bool {
        let incidence = camera.direction()[2];
        let (plan, light, bounds) = if let Some(style) = self.style {
            let plan = ferritecad_viewport::window_grid(camera, style.unit).map(|p| p.0);
            let bounds = if visibility.anything_hidden() {
                visibility.bounds(snapshot)
            } else {
                snapshot.bounds()
            };
            (plan, if style.light { 1. } else { -1. }, bounds)
        } else {
            (
                ferritecad_viewport::grid_plan(camera),
                0.,
                snapshot.bounds(),
            )
        };
        let lines = snapshot.bounds().is_some() && plan.is_some() && incidence.abs() > 0.06;
        if !lines && self.style.is_none() {
            return false;
        }
        let [x, y, _] = camera.target();
        let mut uniform = GridUniform {
            view_projection: camera.view_projection(),
            minor: plan.map_or(0., |p| p.minor),
            major: plan.map_or(0., |p| p.major),
            extent: plan.map_or(0., |p| p.extent),
            half_lines: ferritecad_viewport::HALF_LINES,
            fade: [
                x,
                y,
                camera.world_per_pixel() * camera.height() as f32,
                incidence.abs(),
            ],
            floor: [0.; 4],
            theme: light,
            bottom: 0.,
            padding: [0.; 2],
        };
        // Project a feathered contact patch on the underside of the visible
        // bounds. Looking up through the floor must never place it on top.
        if incidence > 0.06
            && let Some(([x0, y0, z0], [x1, y1, _])) = bounds
        {
            uniform.floor = [
                (x0 + x1) * 0.5,
                (y0 + y1) * 0.5,
                (x1 - x0) * 0.63,
                (y1 - y0) * 0.63,
            ];
            uniform.bottom = z0;
        }
        self.queue
            .write_buffer(&self.grid_globals, 0, bytemuck::bytes_of(&uniform));
        lines
    }
}

#[derive(Debug)]
pub(super) struct Marks {
    face: wgpu::RenderPipeline,
    edge: [wgpu::RenderPipeline; 2],
    corner: [wgpu::RenderPipeline; 2],
}

impl Marks {
    pub(super) fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        layout: &wgpu::PipelineLayout,
        target: Target,
        targets: &[Option<wgpu::ColorTargetState>],
    ) -> Self {
        let mut colours = targets.to_vec();
        for channel in colours.iter_mut().skip(1).flatten() {
            channel.write_mask = wgpu::ColorWrites::empty();
        }
        colours[0].as_mut().expect("colour target").blend = Some(wgpu::BlendState::ALPHA_BLENDING);
        let build = |vertex, fragment, buffers: &[Option<wgpu::VertexBufferLayout<'_>>], hidden| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("window selection overlay"),
                layout: Some(layout),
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
                    targets: &colours,
                }),
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(if hidden {
                        wgpu::CompareFunction::Greater
                    } else {
                        wgpu::CompareFunction::LessEqual
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: target.sampling(),
                multiview_mask: None,
                cache: None,
            })
        };
        // Two consecutive vertices of the existing edge stream form one
        // instance. Only the colour pass widens it to two triangles.
        let segments = [Some(wgpu::VertexBufferLayout {
            array_stride: 2 * std::mem::size_of::<EdgeVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint32, 2 => Float32x3],
        })];
        Self {
            face: build("vertex_main", "hidden_face", &vertex_buffer_layouts(), true),
            edge: [
                build("wide_edge", "hidden_mark", &segments, true),
                build("wide_edge", "visible_mark", &segments, false),
            ],
            corner: [
                build(
                    "wide_corner",
                    "hidden_mark",
                    &corner_vertex_buffer_layout(),
                    true,
                ),
                build(
                    "wide_corner",
                    "visible_mark",
                    &corner_vertex_buffer_layout(),
                    false,
                ),
            ],
        }
    }

    pub(super) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        prepared: &PreparedSnapshot,
        visibility: &Visibility,
        stride: u64,
        selected: Marked,
        hovered: Hovered,
    ) {
        let s = prepared.snapshot();
        let selected = selected.known_to(s);
        let hovered = hovered.known_to(s);
        let draw = |pass: &mut wgpu::RenderPass<'_>,
                    definitions: [Option<usize>; 2],
                    kind: Kind| {
            if definitions == [None, None] {
                return;
            }
            for (index, item) in s.draws().iter().enumerate() {
                if !definitions.contains(&Some(item.mesh)) || !visibility.shows(item.mesh, s) {
                    continue;
                }
                let Some(mesh) = prepared.mesh(index, item.mesh) else {
                    continue;
                };
                pass.set_bind_group(0, &prepared.bindings, &[(index as u64 * stride) as u32]);
                match kind {
                    Kind::Face if mesh.index_count > 0 => {
                        pass.set_pipeline(&self.face);
                        pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                        pass.set_vertex_buffer(1, mesh.faces.slice(..));
                        pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..mesh.index_count, 0, 0..1);
                    }
                    Kind::Edge if mesh.edge_vertex_count > 0 => {
                        pass.set_vertex_buffer(0, mesh.edges.slice(..));
                        for pipeline in &self.edge[usize::from(definitions[0].is_none())..] {
                            pass.set_pipeline(pipeline);
                            pass.draw(0..6, 0..mesh.edge_vertex_count / 2);
                        }
                    }
                    Kind::Corner if mesh.corner_vertex_count > 0 => {
                        pass.set_vertex_buffer(0, mesh.corners.slice(..));
                        for pipeline in &self.corner[usize::from(definitions[0].is_none())..] {
                            pass.set_pipeline(pipeline);
                            pass.draw(0..mesh.corner_vertex_count, 0..1);
                        }
                    }
                    _ => {}
                }
            }
        };
        let face = match selected {
            Marked::Face(f) => s.definition_of_face(f),
            Marked::Definition(d) => s.definition(d),
            _ => None,
        };
        draw(pass, [face, None], Kind::Face);
        draw(
            pass,
            [
                Renderer::chosen_edge(s, selected).and_then(|e| s.definition_of_edge(e)),
                Renderer::marked_edge(s, selected, hovered).and_then(|e| s.definition_of_edge(e)),
            ],
            Kind::Edge,
        );
        draw(
            pass,
            [
                Renderer::chosen_vertex(s, selected).and_then(|v| s.definition_of_vertex(v)),
                Renderer::marked_vertex(s, selected, hovered)
                    .and_then(|v| s.definition_of_vertex(v)),
            ],
            Kind::Corner,
        );
    }
}

enum Kind {
    Face,
    Edge,
    Corner,
}
