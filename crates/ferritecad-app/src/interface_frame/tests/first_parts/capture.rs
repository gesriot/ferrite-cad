// SPDX-License-Identifier: MIT
//! Draw a book illustration into a copyable window-sized target.
use super::*;

pub(super) const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

impl Lesson {
    pub(super) fn draw_frame(&mut self, size: (u32, u32)) -> wgpu::Texture {
        self.draw_scaled(size, 1.)
    }

    /// `size` is in physical pixels.
    pub(super) fn draw_scaled(&mut self, size: (u32, u32), scale: f32) -> wgpu::Texture {
        let r = &mut self.renderer;
        let f = &self.frame;
        let w = &f.window;
        let ctx = &f.ctx;
        let mut model = r.prepare(f.snapshot.clone()).expect("prepare model");
        let edit = w
            .creates
            .sketch
            .assembly
            .view(&w.scene, &f.snapshot)
            .expect("view");
        r.edit_in_place(&mut model, edit).expect("edit view");
        let drawings = w
            .scene
            .sketches
            .drawings_except(w.creates.sketch.viewport.filter().flatten())
            .expect("sketches");
        let model = r
            .prepare_sketches(model, &drawings)
            .expect("prepare drawings");
        let (width, height) = size;
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = r.device().create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        r.set_window_style(theme::picture(
            ctx,
            theme::unit(w.scene.edit_source.as_ref()),
        ));
        r.draw_into(
            &model,
            w.input.camera(),
            w.scene.selection.marked(),
            w.scene.hovered,
            &w.scene.visibility,
            &view,
            FORMAT,
            width,
            height,
            w.input.region(),
        )
        .expect("draw model");
        let primitives = ctx.tessellate(self.output.shapes.clone(), scale);
        paint(
            &mut self.interface,
            r.device(),
            r.queue(),
            &view,
            &egui_wgpu::ScreenDescriptor {
                size_in_pixels: [width, height],
                pixels_per_point: scale,
            },
            &primitives,
            &mut self.output.textures_delta,
        );
        texture
    }

    pub(super) fn capture(&mut self, name: &str) {
        let Some(dir) = std::env::var_os("FCAD_FIRST_PARTS") else {
            return;
        };
        assert!(name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'));
        let window = self.frame.ctx.viewport_rect();
        let (width, height) = (window.width() as u32, window.height() as u32);
        let texture = self.draw_frame((width, height));
        let r = &mut self.renderer;
        // Read just the viewport detail for intermediate steps. Keep the
        // full command strip and both panels for each finished part.
        let (x, y, width, height) = match name {
            "box-open" | "bracket-rib" => (414, 160, 896, 704),
            "shaft-thread" => (542, 150, 640, 704),
            _ => (0, 0, width, height),
        };
        let stride = width * 4;
        assert_eq!(stride % wgpu::COPY_BYTES_PER_ROW_ALIGNMENT, 0);
        let buf = r.device().create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(stride * height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = r.device().create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                origin: wgpu::Origin3d { x, y, z: 0 },
                ..texture.as_image_copy()
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        r.queue().submit([enc.finish()]);
        buf.slice(..)
            .map_async(wgpu::MapMode::Read, |a| a.expect("read back window"));
        r.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("finish frame");
        fs::write(
            Path::new(&dir).join(format!("{name}.{width}.bgra")),
            buf.slice(..).get_mapped_range().expect("map").as_ref(),
        )
        .expect("save window");
    }
}
