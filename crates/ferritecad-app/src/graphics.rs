// SPDX-License-Identifier: MIT
//! Recovery is driven by the event loop, never by a loop inside a frame.
use super::*;
use ferritecad_ui::Language;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Configure,
    Surface,
    Device,
    Adapter,
    Ask,
}

#[derive(Default)]
pub(super) struct Recovery {
    next: Option<Step>,
    pub(super) deadline: Option<Instant>,
    timeouts: u32,
    repaired: bool,
    pub(super) destroyed: bool,
}

impl Recovery {
    fn failed(&mut self, now: Instant) -> Instant {
        let (step, ms) = match self.next {
            None => (Step::Configure, 100),
            Some(Step::Configure) => (Step::Surface, 250),
            Some(Step::Surface) => (Step::Device, 500),
            Some(Step::Device) => (Step::Adapter, 1000),
            Some(Step::Adapter | Step::Ask) => (Step::Ask, 2000),
        };
        self.repaired = false;
        self.next = Some(step);
        let deadline = now + Duration::from_millis(ms);
        self.deadline = Some(deadline);
        deadline
    }

    fn timeout(&mut self, now: Instant) -> Instant {
        let at = now + Duration::from_millis(16 << self.timeouts.min(2));
        self.timeouts += 1;
        self.deadline = Some(at);
        at
    }

    pub(super) fn can_resize(&self) -> bool {
        self.next.is_none() || self.repaired
    }

    pub(super) fn presented(&mut self) {
        if self.next.is_some() {
            journal::graphics(format_args!("presentation restored after {:?}", self.next));
        }
        *self = Self::default();
    }
}

/// Keep one complete image per live texture. The font atlas in particular
/// arrives in small patches after the first frame, even across device loss.
#[derive(Default)]
pub(crate) struct Images(std::collections::HashMap<egui::TextureId, egui::epaint::ImageDelta>);

impl Images {
    pub(crate) fn remember(&mut self, textures: &egui::TexturesDelta) {
        for (&id, changes) in &textures.set {
            for change in changes {
                let Some([x, y]) = change.pos else {
                    self.0.insert(id, change.clone());
                    continue;
                };
                if let Some(whole) = self.0.get_mut(&id) {
                    let egui::ImageData::Color(base) = &mut whole.image;
                    let egui::ImageData::Color(patch) = &change.image;
                    let base = Arc::make_mut(base);
                    for row in 0..patch.height() {
                        let to = (y + row) * base.width() + x;
                        let from = row * patch.width();
                        base.pixels[to..to + patch.width()]
                            .copy_from_slice(&patch.pixels[from..from + patch.width()]);
                    }
                    whole.options = change.options;
                }
            }
        }
        for id in &textures.free {
            self.0.remove(id);
        }
    }

    pub(crate) fn upload(
        &self,
        r: &Renderer,
        format: wgpu::TextureFormat,
    ) -> Result<egui_wgpu::Renderer> {
        let mut painter = egui_wgpu::Renderer::new(
            r.device(),
            format,
            egui_wgpu::RendererOptions {
                depth_stencil_format: None,
                msaa_samples: 1,
                ..Default::default()
            },
        );
        for (&id, image) in &self.0 {
            painter.update_texture(r.device(), r.queue(), id, image);
        }
        r.check_device()?;
        Ok(painter)
    }
}

fn surface(instance: &wgpu::Instance, window: &Arc<Window>) -> Result<wgpu::Surface<'static>> {
    instance
        .create_surface(window.clone())
        .map_err(|e| CadError::rendering_because("creating a window surface", e))
}

fn configure(
    window: &Window,
    renderer: &Renderer,
    raw: wgpu::Surface<'static>,
) -> Result<WindowSurface> {
    let size = window.inner_size();
    let surface = WindowSurface::new(renderer, raw, size.width, size.height)?;
    journal::graphics(format_args!(
        "configured {:?} Fifo {}x{} on {:?}",
        surface.format(),
        size.width,
        size.height,
        renderer.adapter().get_info()
    ));
    Ok(surface)
}

pub(super) fn open(
    window: &Arc<Window>,
    proxy: &EventLoopProxy<AppEvent>,
    previous: Option<(&wgpu::AdapterInfo, bool)>,
) -> Result<(wgpu::Instance, Renderer, WindowSurface)> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let mut adapters = Renderer::adapters(&instance);
    if let Some((old, switch)) = previous {
        adapters.retain(|a| {
            let info = a.get_info();
            let same =
                (old.vendor, old.device, &old.name) == (info.vendor, info.device, &info.name);
            if switch {
                !same
            } else {
                same && info.backend == old.backend
            }
        });
    }
    if previous.is_none() {
        let raw = surface(&instance, window)?;
        if let Ok(first) = Renderer::preferred(&instance, &raw) {
            adapters.retain(|other| other.get_info() != first.get_info());
            adapters.insert(0, first);
        }
    }
    for adapter in adapters {
        let raw = surface(&instance, window)?;
        if !adapter.is_surface_supported(&raw) {
            continue;
        }
        journal::graphics(format_args!("opening {:?}", adapter.get_info()));
        let proxy = proxy.clone();
        let result = Renderer::for_window(adapter, move || {
            let _ = proxy.send_event(AppEvent::RepaintAt(Instant::now()));
        })
        .and_then(|r| configure(window, &r, raw).map(|s| (r, s)));
        match result {
            Ok((r, s)) => return Ok((instance, r, s)),
            Err(e) => journal::report(format_args!("graphics adapter refused: {e}")),
        }
    }
    Err(CadError::rendering(
        "no suitable graphics adapter for this window",
    ))
}

pub(super) fn state(egui: &egui::Context, window: &Window) -> egui_winit::State {
    egui_winit::State::new(
        egui.clone(),
        egui.viewport_id(),
        window,
        Some(window.scale_factor() as f32),
        window.theme(),
        None,
    )
}

impl Live {
    fn hidden(&self) -> bool {
        let size = self.window.inner_size();
        self.occluded
            || size.width == 0
            || size.height == 0
            || self.window.is_visible() == Some(false)
            || self.window.is_minimized() == Some(true)
    }

    fn repair(&mut self, step: Step, proxy: &EventLoopProxy<AppEvent>) -> Result<()> {
        let size = self.window.inner_size();
        let _ = self.renderer.device().poll(wgpu::PollType::Poll);
        let old = self.renderer.adapter().get_info();
        journal::graphics(format_args!(
            "trying {step:?} {}x{} on {old:?}",
            size.width, size.height
        ));
        match step {
            Step::Configure => {
                let s = self
                    .surface
                    .as_mut()
                    .ok_or_else(|| CadError::rendering("surface unavailable"))?;
                s.resize(&self.renderer, size.width, size.height)?;
                self.egui_renderer = self.images.upload(&self.renderer, s.format())?;
            }
            Step::Surface => {
                self.renderer.check_device()?;
                // Only one DXGI swap chain may own the native window.
                self.surface.take();
                let s = configure(
                    &self.window,
                    &self.renderer,
                    surface(&self.instance, &self.window)?,
                )?;
                self.egui_renderer = self.images.upload(&self.renderer, s.format())?;
                self.surface = Some(s);
            }
            Step::Device | Step::Adapter => {
                self.surface.take();
                self.renderer.release_targets();
                let (instance, mut r, s) =
                    open(&self.window, proxy, Some((&old, step == Step::Adapter)))?;
                // Stage every resident picture before publishing any of them.
                let model = r.prepare(self.scene.prepared.snapshot().clone())?;
                let sketches = &self.scene.sketches;
                let model = r.prepare_sketches(
                    model,
                    &sketches.drawings_except(sketches.mode_filter.flatten())?,
                )?;
                let preview = self
                    .preview
                    .as_ref()
                    .map(|(p, _)| r.prepare(p.snapshot().clone()))
                    .transpose()?;
                let interface = self.images.upload(&r, s.format())?;
                self.feature_input.rebuild(&mut r)?;
                if let (Some((p, _)), Some(next)) = (&mut self.preview, preview) {
                    *p = next;
                }
                self.scene.prepared = model;
                self.renderer = r;
                self.instance = instance;
                self.surface = Some(s);
                self.egui_renderer = interface;
            }
            Step::Ask => unreachable!("dialog handled before rendering"),
        }
        Ok(())
    }
}

impl App {
    pub(super) fn graphics_failed(&mut self, event_loop: &ActiveEventLoop, error: CadError) {
        let at = self.graphics.failed(Instant::now());
        journal::report(format_args!(
            "graphics: {error}, next {:?}",
            self.graphics.next
        ));
        self.frames = FrameScheduler::default();
        event_loop.set_control_flow(ControlFlow::WaitUntil(at));
    }

    pub(super) fn skipped(&mut self, event_loop: &ActiveEventLoop) {
        if self
            .live
            .as_ref()
            .and_then(|l| l.surface.as_ref())
            .is_some_and(WindowSurface::timed_out)
        {
            if self.graphics.timeouts >= 3 {
                self.graphics_failed(
                    event_loop,
                    CadError::rendering("surface acquisition timed out repeatedly"),
                );
                return;
            }
            let at = self.graphics.timeout(Instant::now());
            self.frames = FrameScheduler::default();
            event_loop.set_control_flow(ControlFlow::WaitUntil(at));
        }
    }

    pub(super) fn copies_changed(&mut self, event_loop: &ActiveEventLoop) {
        if self.graphics.next == Some(Step::Ask) && self.graphics.deadline.is_none() {
            self.graphics.deadline = Some(Instant::now());
            self.graphics_timer(event_loop);
        }
    }

    pub(super) fn graphics_timer(&mut self, event_loop: &ActiveEventLoop) {
        if !self
            .graphics
            .deadline
            .is_some_and(|at| at <= Instant::now())
        {
            return;
        }
        self.graphics.deadline = None;
        event_loop.set_control_flow(ControlFlow::Wait);
        if self.graphics.next == Some(Step::Ask) {
            if !self.graphics.destroyed && self.live.as_ref().is_some_and(Live::hidden) {
                return;
            }
            if self.tabs.copies_pending(&self.sessions) {
                // A recovery lane sends RecoveryChanged on completion.
                return;
            }
            let lang = self.live.as_ref().map_or_else(
                || {
                    self.starting
                        .as_ref()
                        .map_or(Language::English, |(_, _, ctx)| Language::of(ctx))
                },
                |live| Language::of(&live.egui),
            );
            let ready = self.tabs.copies_ready(&self.sessions);
            if ask(lang, ready) && ready {
                // Do not call decide_exit: the next launch needs these copies.
                event_loop.exit();
                return;
            }
            if !ready {
                self.tabs.retry_copies(&mut self.sessions);
            }
            self.graphics.next = None;
            self.graphics_failed(event_loop, CadError::rendering("retry requested"));
            return;
        }
        if self.live.is_none() {
            self.resumed(event_loop);
            return;
        }
        if self.graphics.destroyed
            && let Some(live) = &mut self.live
        {
            match window_size::create(event_loop, &live.egui, PRODUCT_NAME) {
                Ok((window, bounds)) => {
                    live.window = Arc::new(window);
                    live.normal_bounds = bounds;
                    live.egui_state = state(&live.egui, &live.window);
                    live.occluded = false;
                    self.graphics.destroyed = false;
                    self.refresh_title();
                }
                Err(e) => {
                    self.graphics_failed(
                        event_loop,
                        CadError::rendering_because("reopening the window", e),
                    );
                    return;
                }
            }
        }
        self.request_frame_now(event_loop);
    }

    pub(super) fn before_frame(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let Some(live) = self.live.as_mut() else {
            return false;
        };
        if self.graphics.deadline.is_some() || self.graphics.destroyed || live.hidden() {
            return false;
        }
        if self.graphics.next == Some(Step::Ask) {
            self.copies_changed(event_loop);
            return false;
        }
        let result = match self.graphics.next.filter(|_| !self.graphics.repaired) {
            Some(step) => live.repair(step, &self.proxy),
            None => live.renderer.check_device(),
        };
        if let Err(error) = result {
            self.graphics_failed(event_loop, error);
            return false;
        }
        self.graphics.repaired = self.graphics.next.is_some();
        true
    }
}

fn ask(lang: Language, ready: bool) -> bool {
    let (retry, close, problem, copies, failed) = match lang {
        Language::English => (
            "Try again",
            "Save copies and close",
            "The graphics device cannot draw this window.",
            "Recovery copies of unsaved documents are ready. Reopen them at the next start. Unapplied form edits are not included.",
            "Some recovery copies could not be written. Check free disk space and try again.",
        ),
        Language::Russian => (
            "Попробовать ещё",
            "Сохранить копии и закрыть",
            "Не удалось восстановить отрисовку окна.",
            "Копии несохранённых документов записаны. Их можно восстановить при следующем запуске. Неприменённые правки в формах в копии не входят.",
            "Не удалось записать все копии восстановления. Проверьте свободное место и попробуйте ещё раз.",
        ),
    };
    let message = rfd::MessageDialog::new()
        .set_title(PRODUCT_NAME)
        .set_level(rfd::MessageLevel::Error)
        .set_description(format!(
            "{problem}\n{}",
            if ready { copies } else { failed }
        ));
    let buttons = if ready {
        rfd::MessageButtons::OkCancelCustom(retry.into(), close.into())
    } else {
        rfd::MessageButtons::OkCustom(retry.into())
    };
    message.set_buttons(buttons).show() == rfd::MessageDialogResult::Custom(close.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphics_recovery_waits_longer_and_stops_at_the_question() {
        let mut route = Recovery::default();
        let mut now = Instant::now();
        let mut delay = Duration::ZERO;
        for step in [
            Step::Configure,
            Step::Surface,
            Step::Device,
            Step::Adapter,
            Step::Ask,
        ] {
            let due = route.failed(now);
            assert!(due - now > delay);
            assert_eq!(route.next, Some(step));
            assert_eq!(route.deadline, Some(due));
            delay = due - now;
            now = due;
        }
        route.presented();
        assert!(route.can_resize());
        for _ in 0..3 {
            let due = route.timeout(now);
            assert!(due > now && due - now <= Duration::from_secs(2));
            assert_eq!(route.next, None);
            now = due;
        }
    }

    #[test]
    fn graphics_recovery_coalesces_font_patches_and_retires_images() {
        let mut images = Images::default();
        let mut updates = egui::TexturesDelta::default();
        let id = egui::TextureId::default();
        updates.push(
            id,
            egui::epaint::ImageDelta::full(
                egui::ColorImage::filled([4, 4], egui::Color32::BLACK),
                Default::default(),
            ),
        );
        images.remember(&updates);
        updates.clear();
        updates.push(
            id,
            egui::epaint::ImageDelta::partial(
                [1, 2],
                egui::ColorImage::filled([2, 2], egui::Color32::WHITE),
                Default::default(),
            ),
        );
        images.remember(&updates);
        let egui::ImageData::Color(image) = &images.0[&id].image;
        for (i, &pixel) in image.pixels.iter().enumerate() {
            assert_eq!(pixel == egui::Color32::WHITE, matches!(i, 9 | 10 | 13 | 14));
        }
        updates.free(id);
        images.remember(&updates);
        assert!(images.0.is_empty());
        updates.clear();
    }
}
