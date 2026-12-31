// SPDX-License-Identifier: MIT
//! Offscreen screenshot capture for Russian interface verification (opt-in via env var).
use super::*;
use crate::language::{Language, LanguagePreference};

impl Lesson {
    fn compose_scaled(
        &mut self,
        events: Vec<Event>,
        size: (u32, u32),
        scale: f32,
    ) -> workspace::Answers {
        let (mut output, answers, ..) =
            self.frame
                .compose(events, size, scale, &mut self.exports, None);
        self.output.textures_delta.append(output.textures_delta);
        output.textures_delta = std::mem::take(&mut self.output.textures_delta);
        self.output = output;
        answers
    }

    fn save_raw_bgra(&mut self, dir: &Path, name: &str, logical: (u32, u32), scale: f32) {
        let width = (logical.0 as f32 * scale).round() as u32;
        let height = (logical.1 as f32 * scale).round() as u32;
        self.frame.window.input.resize(width, height);
        for _ in 0..3 {
            self.compose_scaled(vec![], (width, height), scale);
        }
        let r = &mut self.renderer;
        let f = &self.frame;
        let w = &f.window;
        let ctx = &f.ctx;
        let model = r.prepare(f.snapshot.clone()).expect("prepare model");
        let drawings = w
            .scene
            .sketches
            .drawings_except(w.creates.sketch.viewport.filter().flatten())
            .expect("sketches");
        let model = r
            .prepare_sketches(model, &drawings)
            .expect("prepare drawings");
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
            format: capture::FORMAT,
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
            capture::FORMAT,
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
        let row_bytes = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_stride = row_bytes.div_ceil(align) * align;
        let buf = r.device().create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(padded_stride * height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = r.device().create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_stride),
                    rows_per_image: None,
                },
            },
            size,
        );
        r.queue().submit([enc.finish()]);
        buf.slice(..)
            .map_async(wgpu::MapMode::Read, |a| a.expect("read back window"));
        r.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("finish frame");
        let mapped = buf.slice(..).get_mapped_range().expect("map");
        let mut raw = Vec::with_capacity((row_bytes * height) as usize);
        for y in 0..height {
            let start = (y * padded_stride) as usize;
            raw.extend_from_slice(&mapped[start..start + row_bytes as usize]);
        }
        fs::write(dir.join(format!("{name}.{width}x{height}.bgra")), &raw)
            .expect("save screenshot");
    }
}

#[test]
fn capture_russian_interface_screenshots() {
    let Some(dir) = std::env::var_os("FCAD_CAPTURE_RU_BENCH") else {
        return;
    };
    let dir = PathBuf::from(dir);
    fs::create_dir_all(&dir).expect("capture dir");

    let Some(mut lesson) = Lesson::new() else {
        return;
    };
    Language::configure(
        &lesson.frame.ctx,
        LanguagePreference::Russian,
        Language::Russian,
    );

    // 1. Start page in Russian (Light and Dark at 1280x800).
    lesson.frame.ctx.set_theme(egui::Theme::Light);
    lesson.save_raw_bgra(&dir, "ru-start-1280-light", (1280, 800), 1.0);
    lesson.frame.ctx.set_theme(egui::Theme::Dark);
    lesson.save_raw_bgra(&dir, "ru-start-1280-dark", (1280, 800), 1.0);

    // 2. Open the Washer example from the start page.
    lesson.frame.ctx.set_theme(egui::Theme::Light);
    lesson.frame.window.input.resize(1280, 800);
    for _ in 0..3 {
        lesson.compose_scaled(vec![], (1280, 800), 1.0);
    }
    let at = crate::sketch_mode::tests::widgets::rect(&lesson.output, "Шайба", false).center();
    let answers = lesson.compose_scaled(
        crate::sketch_mode::tests::widgets::clicks(at),
        (1280, 800),
        1.0,
    );
    let example = answers.chosen.example.expect("Washer example");
    let w = &mut lesson.frame.window;
    let (_, candidate) = creates::tests::run_to_completion(
        &mut w.creates,
        &mut w.input,
        w.private.path(),
        example.content(),
    );
    let creates::Candidate { scene, session } = candidate.expect("new example");
    let path = session.current().path().to_owned();
    lesson.frame.snapshot = install(w, &path, scene, sessions::Bind::Open(Box::new(session)));
    creates::finish_shown(&mut w.creates, &mut w.input, Ok(()));
    lesson.frame.viewport_ready = false;

    // 3. Model ribbon at 988, 1280, 1792 (Light 1x), plus 1280 Dark 1x and 1280 Light 2x.
    lesson.save_raw_bgra(&dir, "ru-model-988-light", (988, 720), 1.0);
    lesson.save_raw_bgra(&dir, "ru-model-1280-light", (1280, 800), 1.0);
    lesson.save_raw_bgra(&dir, "ru-model-1792-light", (1792, 900), 1.0);
    lesson.frame.ctx.set_theme(egui::Theme::Dark);
    lesson.save_raw_bgra(&dir, "ru-model-1280-dark", (1280, 800), 1.0);
    lesson.frame.ctx.set_theme(egui::Theme::Light);
    lesson.save_raw_bgra(&dir, "ru-model-1280-light-2x", (1280, 800), 2.0);

    // 4. Switch to View tab at 988 and 1280 (Light) and open Language / Язык menu.
    lesson.frame.window.input.resize(1280, 800);
    for _ in 0..3 {
        lesson.compose_scaled(vec![], (1280, 800), 1.0);
    }
    let view_tab = crate::sketch_mode::tests::widgets::rect(&lesson.output, "Вид", false).center();
    lesson.compose_scaled(
        crate::sketch_mode::tests::widgets::clicks(view_tab),
        (1280, 800),
        1.0,
    );
    lesson.save_raw_bgra(&dir, "ru-view-988-light", (988, 720), 1.0);
    lesson.save_raw_bgra(&dir, "ru-view-1280-light", (1280, 800), 1.0);

    // 5. Switch to Inspect tab at 1280 (Light).
    let inspect_tab =
        crate::sketch_mode::tests::widgets::rect(&lesson.output, "Проверка", false).center();
    lesson.compose_scaled(
        crate::sketch_mode::tests::widgets::clicks(inspect_tab),
        (1280, 800),
        1.0,
    );
    lesson.save_raw_bgra(&dir, "ru-inspect-1280-light", (1280, 800), 1.0);
}
