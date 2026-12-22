// SPDX-License-Identifier: MIT
//! Transient colour and depth for the visible pass. Picking owns separate targets.

use super::{DEPTH_FORMAT, Texture, owned_texture};
use wgpu::{TextureFormat, TextureFormatFeatureFlags as Flags};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Target {
    pub format: TextureFormat,
    pub samples: u32,
}

impl Target {
    pub fn single(format: TextureFormat) -> Self {
        Self { format, samples: 1 }
    }

    pub fn window(adapter: &wgpu::Adapter, format: TextureFormat) -> Self {
        let flags = |f| adapter.get_texture_format_features(f).flags;
        Self::choose(format, flags(format), flags(DEPTH_FORMAT))
    }

    fn choose(format: TextureFormat, colour: Flags, depth: Flags) -> Self {
        if colour.contains(Flags::MULTISAMPLE_X4 | Flags::MULTISAMPLE_RESOLVE)
            && depth.contains(Flags::MULTISAMPLE_X4)
        {
            Self { format, samples: 4 }
        } else {
            Self::single(format)
        }
    }

    pub fn fragment_options(self) -> wgpu::PipelineCompilationOptions<'static> {
        wgpu::PipelineCompilationOptions {
            constants: if self.format.is_srgb() {
                &[("srgb_target", 1.)]
            } else {
                &[]
            },
            ..Default::default()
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
}

impl Attachments {
    pub fn matches(&self, target: Target, size: wgpu::Extent3d) -> bool {
        self.target == target && self.depth.size() == size
    }

    pub fn new(device: &wgpu::Device, target: Target, size: wgpu::Extent3d) -> Self {
        let create = |label, format| {
            owned_texture(device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: target.samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                // Both are cleared on entry and discarded on exit. On Apple GPUs
                // they can live entirely in tile memory.
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TRANSIENT_ATTACHMENT,
                view_formats: &[],
            }))
        };
        Self {
            target,
            depth: create("window depth", DEPTH_FORMAT),
            colour: (target.samples > 1).then(|| create("window colour", target.format)),
        }
    }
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
