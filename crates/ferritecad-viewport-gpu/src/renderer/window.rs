// SPDX-License-Identifier: MIT
//! Colour and depth for the visible pass. Picking owns separate targets.

use super::{DEPTH_FORMAT, Texture, owned_texture};
use wgpu::{TextureFormat, TextureFormatFeatureFlags as Flags};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Target {
    pub format: TextureFormat,
    pub samples: u32,
    // Only presentation on plain targets needs an explicit transfer. The
    // identity and inspection passes still read linear bytes.
    pub encode_into: Option<TextureFormat>,
}

impl Target {
    pub fn single(format: TextureFormat) -> Self {
        Self {
            format,
            samples: 1,
            encode_into: None,
        }
    }

    pub fn window(adapter: &wgpu::Adapter, format: TextureFormat) -> Self {
        let flags = |f| adapter.get_texture_format_features(f).flags;
        // Preserve dark shades with eight bits per channel even on the
        // fallback path. A sampled sRGB attachment returns linear values.
        let storage = if format.is_srgb() {
            format
        } else {
            TextureFormat::Rgba8UnormSrgb
        };
        let colour = flags(storage) & flags(format);
        let mut target = Self::choose(storage, colour, flags(DEPTH_FORMAT));
        target.encode_into = (!format.is_srgb()).then_some(format);
        target
    }

    fn choose(format: TextureFormat, colour: Flags, depth: Flags) -> Self {
        if colour.contains(Flags::MULTISAMPLE_X4 | Flags::MULTISAMPLE_RESOLVE)
            && depth.contains(Flags::MULTISAMPLE_X4)
        {
            Self {
                format,
                samples: 4,
                encode_into: None,
            }
        } else {
            Self::single(format)
        }
    }

    pub fn sampling(self) -> wgpu::MultisampleState {
        wgpu::MultisampleState {
            count: self.samples,
            ..Default::default()
        }
    }
}

#[derive(Debug)]
pub(super) struct Attachments {
    target: Target,
    pub depth: Texture,
    pub colour: Option<Texture>,
    pub resolved: Option<Texture>,
    source: Option<wgpu::BindGroup>,
}

impl Attachments {
    pub fn matches(&self, target: Target, size: wgpu::Extent3d) -> bool {
        self.target == target && self.depth.size() == size
    }

    pub fn new(
        device: &wgpu::Device,
        target: Target,
        size: wgpu::Extent3d,
        transfer: Option<&wgpu::RenderPipeline>,
    ) -> Self {
        let create = |label, format, sample_count, usage| {
            owned_texture(device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                view_formats: &[],
            }))
        };
        let transient = wgpu::TextureUsages::TRANSIENT_ATTACHMENT;
        // Only the single-sample result is sampled. The GL backend can
        // resolve a renderbuffer even when it cannot read an MSAA texture.
        let colour = (target.samples > 1)
            .then(|| create("window colour", target.format, target.samples, transient));
        let resolved = transfer.map(|_| {
            create(
                "resolved window colour",
                target.format,
                1,
                wgpu::TextureUsages::TEXTURE_BINDING,
            )
        });
        let source = transfer.zip(resolved.as_ref()).map(|(pipeline, texture)| {
            let view = texture.create_view(&Default::default());
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("resolved window colour"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                }],
            })
        });
        Self {
            target,
            depth: create("window depth", DEPTH_FORMAT, target.samples, transient),
            colour,
            resolved,
            source,
        }
    }

    pub fn present(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        view: &wgpu::TextureView,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("window colour transfer"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, self.source.as_ref().expect("window samples"), &[]);
        pass.draw(0..3, 0..1);
    }
}

pub(super) fn pipeline(device: &wgpu::Device, output: TextureFormat) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("window colour transfer"),
        source: wgpu::ShaderSource::Wgsl(include_str!("../display.wgsl").into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("window colour transfer"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("triangle"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("present"),
            compilation_options: Default::default(),
            targets: &[Some(output.into())],
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

#[test]
fn four_samples_need_both_formats_and_a_colour_resolve() {
    let format = TextureFormat::Bgra8Unorm;
    let four = Flags::MULTISAMPLE_X4;
    let resolve = Flags::MULTISAMPLE_RESOLVE;
    for (colour, depth, samples) in [
        (four | resolve, four, 4),
        (resolve, four, 1),
        (four, four, 1),
        (four | resolve, Flags::empty(), 1),
    ] {
        assert_eq!(Target::choose(format, colour, depth).samples, samples);
    }
}
