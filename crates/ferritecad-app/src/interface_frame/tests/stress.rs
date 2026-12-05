// SPDX-License-Identifier: MIT
//! Run native ownership and frame lifetimes in a single device and process.
use super::*;
use ferritecad_types::ContentHash;
use ferritecad_viewport::SketchDrawing;
use ferritecad_viewport_gpu::{PreparedSnapshot, Renderer, memory};
use std::io::Write;

use crate::macos_quit::measurement as platform;
mod scenarios;

thread_local! {
    static DISTANCE: Cell<Option<egui::Pos2>> = const { Cell::new(None) };
}

pub(crate) fn distance_rect(ui: &egui::Ui, response: &egui::Response) {
    let rect = response.rect.intersect(ui.clip_rect());
    DISTANCE.set((rect.height() > 10.).then(|| rect.center()));
}

pub(crate) struct Gpu {
    pub(super) renderer: Renderer,
    pub(super) picture: PreparedSnapshot,
    interface: egui_wgpu::Renderer,
    target: memory::Texture,
    view: wgpu::TextureView,
    pub(super) size: (u32, u32),
}

impl Gpu {
    fn new(size: (u32, u32)) -> Self {
        let mut renderer = Renderer::new().expect("native Metal device");
        assert_eq!(renderer.adapter().get_info().backend, wgpu::Backend::Metal);
        let picture = renderer
            .prepare(Arc::new(SnapshotBuilder::new().build()))
            .expect("empty picture");
        let interface = egui_wgpu::Renderer::new(renderer.device(), FORMAT, Default::default());
        let (target, view) = target(&renderer, size);
        Self {
            renderer,
            picture,
            interface,
            target,
            view,
            size,
        }
    }

    pub(crate) fn upload(
        &mut self,
        picture: Arc<RenderSnapshot>,
        drawings: &[SketchDrawing],
        keys: &[Option<ContentHash>],
    ) -> Result<()> {
        let prepared = self.renderer.prepare_keyed(picture, keys)?;
        self.picture = self.renderer.prepare_sketches(prepared, drawings)?;
        Ok(())
    }

    fn resize(&mut self, size: (u32, u32)) {
        if self.size != size {
            (self.target, self.view) = target(&self.renderer, size);
            self.size = size;
        }
    }

    pub(super) fn model(&mut self, input: &ViewportInput, scene: &LiveScene<()>) {
        self.renderer
            .draw_into(
                &self.picture,
                input.camera(),
                scene.selection.marked(),
                scene.hovered,
                &scene.visibility,
                &self.view,
                FORMAT,
                self.size.0,
                self.size.1,
                input.region(),
            )
            .expect("model pass");
    }

    pub(super) fn interface(
        &mut self,
        scale: f32,
        primitives: &[egui::ClippedPrimitive],
        textures: &mut egui::TexturesDelta,
    ) {
        let size = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.size.0, self.size.1],
            pixels_per_point: scale,
        };
        paint(
            &mut self.interface,
            self.renderer.device(),
            self.renderer.queue(),
            &self.view,
            &size,
            primitives,
            textures,
        );
    }
}

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
fn target(
    renderer: &Renderer,
    (width, height): (u32, u32),
) -> (memory::Texture, wgpu::TextureView) {
    let texture =
        memory::owned_texture(renderer.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen window"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        }));
    let view = texture.create_view(&Default::default());
    (texture, view)
}

impl WindowFrame {
    fn empty_native() -> Self {
        let mut window = Window::new(Drawn::Native, None);
        let size = (1920, 1280);
        window.input.resize(size.0, size.1);
        let gpu = Gpu::new(size);
        let snapshot = Arc::clone(gpu.picture.snapshot());
        window.gpu = Some(gpu);
        Self {
            window,
            snapshot,
            ctx: Default::default(),
            viewport_ready: false,
            frame_number: 0,
        }
    }

    fn open_native(&mut self, source: &Path) {
        let w = &mut self.window;
        assert_eq!(
            w.tabs.opening(&w.sessions, source),
            crate::tabs::Opening::Load
        );
        let (scene, tab) =
            sessions::open_for_view(w.private.path(), source, &OperationContext::default())
                .expect("open and evaluate");
        assert!(
            scene.rebuild.all_built(),
            "fixture rebuild: {:?}",
            scene.rebuild
        );
        let path = tab.current().path().to_owned();
        self.snapshot = install(w, &path, scene, sessions::Bind::Open(Box::new(tab)));
    }

    fn close_active(&mut self) {
        let w = &mut self.window;
        let next = w.close(w.sessions.tab()).expect("close shown tab");
        if !w.sessions.has_session() {
            w.edits.cancel();
            w.creates.sketch.finish_session_change();
        }
        if let Some(next) = next {
            w.switch(next);
        }
        self.frame(vec![], None);
    }

    fn settle(&self) {
        self.window
            .gpu
            .as_ref()
            .expect("device")
            .renderer
            .device()
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("submitted frame finished");
    }
}

fn files(root: &Path) -> (usize, u64) {
    let mut count = 0;
    let mut bytes = 0;
    for item in std::fs::read_dir(root).expect("private directory") {
        let item = item.expect("private entry");
        let stat = item.metadata().expect("private metadata");
        if stat.is_dir() {
            let nested = files(&item.path());
            count += nested.0;
            bytes += nested.1;
        } else {
            count += 1;
            bytes += stat.len();
        }
    }
    (count, bytes)
}

fn record(
    out: &mut std::fs::File,
    frame: &WindowFrame,
    case: &str,
    phase: &str,
    i: usize,
    start: Instant,
) {
    let (buffers, textures) = memory::live_resources();
    let (files, bytes) = files(frame.window.private.path());
    let memory = platform::process_memory();
    let sample = json!({
        "case": case,
        "phase": phase,
        "iteration": i,
        "elapsed_s": start.elapsed().as_secs_f64(),
        "phys_footprint": memory.footprint,
        "ledger": {
            "graphics": memory.graphics,
            "internal": memory.internal,
            "compressed": memory.compressed,
            "reusable": memory.reusable,
            "purgeable_nonvolatile": memory.purgeable_nonvolatile,
        },
        "malloc": {
            "size_in_use": memory.malloc.size_in_use,
            "blocks_in_use": memory.malloc.blocks_in_use,
            "size_allocated": memory.malloc.size_allocated,
        },
        "occt_shapes": ferritecad_occt::process_shape_count(),
        "egui_textures": frame.ctx.tex_manager().read().num_allocated(),
        "buffers": buffers,
        "textures": textures,
        "sessions": ferritecad_jobs::DocumentSession::live_count(),
        "files": files,
        "file_bytes": bytes,
    });
    writeln!(out, "{sample}").expect("append measurement");
}

struct Measurements {
    out: std::fs::File,
    case: String,
    start: Instant,
}

impl Measurements {
    fn sample(&mut self, frame: &WindowFrame, phase: &str, i: usize) {
        record(&mut self.out, frame, &self.case, phase, i, self.start);
    }

    fn cycles(
        &mut self,
        frame: &mut WindowFrame,
        count: usize,
        mut action: impl FnMut(&mut WindowFrame, usize),
    ) {
        for i in 1..=count {
            platform::pooled(|| {
                action(frame, i);
                frame.settle();
            });
            self.sample(frame, "iteration", i);
        }
    }
}

#[test]
#[ignore = "long native viewer memory scenarios"]
fn measure_viewer_memory() {
    let Some(output) = std::env::var_os("FCAD_MEMORY_STRESS_OUTPUT") else {
        return;
    };
    let case = std::env::var("FCAD_MEMORY_STRESS_CASE").expect("scenario");
    let mut log = Measurements {
        out: std::fs::File::create_new(output).expect("new measurement file"),
        case: case.clone(),
        start: Instant::now(),
    };
    let dir = tempfile::tempdir().expect("scenario files");
    let mut frame = platform::pooled(WindowFrame::empty_native);
    let draw = |frame: &mut WindowFrame| {
        frame.frame(vec![], None);
        frame.settle();
    };
    platform::pooled(|| draw(&mut frame));
    log.sample(&frame, "empty", 0);
    platform::pooled(|| scenarios::run(&case, dir.path(), &mut frame, &mut log));
    platform::pooled(|| {
        while frame.window.sessions.has_session() {
            frame.close_active();
        }
        draw(&mut frame);
    });
    log.sample(&frame, "closed", 0);
}
