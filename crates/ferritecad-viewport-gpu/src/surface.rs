// SPDX-License-Identifier: MIT
//! Drawing into a window's surface, and surviving what happens to one.
//!
//! A surface is the one part of a renderer that the operating system can take
//! away. Windows are resized, minimised, dragged between monitors of different
//! scale factors, and lost outright when a device is reset or a compositor
//! restarts. None of that is exceptional; all of it arrives as an error from
//! the same call.
//!
//! So the decisions are written down here as ordinary functions over ordinary
//! values, and tested without a window: what each surface error means, what a
//! size of zero implies, and what happens to a size larger than the device can
//! hold. A window is needed to *have* one of these problems, and not to decide
//! what to do about it.

use ferritecad_types::{CadError, Result};

use crate::renderer::{PreparedSnapshot, Renderer, RendererId};
use ferritecad_viewport::{Camera, Hovered, Marked, PixelRect, Visibility};

/// Whether a frame reached the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Presented {
    Drawn,
    /// Nothing was drawn, and nothing is wrong.
    Skipped,
}

/// The event loop owns the retry deadline, including for validation
/// errors. On native backends a lost device can also return Validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SurfaceRecovery {
    Draw,
    Reconfigure,
    Skip,
}

pub fn recovery_for(outcome: &wgpu::CurrentSurfaceTexture) -> SurfaceRecovery {
    SurfaceOutcome::without_texture(outcome).recovery()
}

/// The part of an acquisition result that does not require a GPU texture.
///
/// Kept separate from [`SurfaceRecovery`] because `Suboptimal` has two
/// consequences: draw this texture *and* reconfigure after presenting it. A
/// single `Draw` value loses the second half of that decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceOutcome<T> {
    Optimal(T),
    Suboptimal(T),
    Lost,
    Outdated,
    Timeout,
    Occluded,
    Validation,
}

impl<T> SurfaceOutcome<T> {
    pub fn recovery(&self) -> SurfaceRecovery {
        use SurfaceOutcome::*;
        match self {
            Optimal(_) | Suboptimal(_) => SurfaceRecovery::Draw,
            Timeout | Occluded => SurfaceRecovery::Skip,
            Lost | Outdated | Validation => SurfaceRecovery::Reconfigure,
        }
    }

    /// Return a drawable frame and whether the surface needs a refresh
    /// after presentation. Scheduling a retry belongs to the event loop.
    pub fn acquire(self) -> std::result::Result<Option<(T, bool)>, Self> {
        if self.recovery() == SurfaceRecovery::Skip {
            return Ok(None);
        }
        match self {
            Self::Optimal(texture) => Ok(Some((texture, false))),
            Self::Suboptimal(texture) => Ok(Some((texture, true))),
            failure => Err(failure),
        }
    }
}

impl SurfaceOutcome<()> {
    /// Projects out the texture so callers asking only for policy cannot keep
    /// it alive or accidentally present it.
    fn without_texture(outcome: &wgpu::CurrentSurfaceTexture) -> Self {
        match outcome {
            wgpu::CurrentSurfaceTexture::Success(_) => Self::Optimal(()),
            wgpu::CurrentSurfaceTexture::Suboptimal(_) => Self::Suboptimal(()),
            wgpu::CurrentSurfaceTexture::Lost => Self::Lost,
            wgpu::CurrentSurfaceTexture::Outdated => Self::Outdated,
            wgpu::CurrentSurfaceTexture::Timeout => Self::Timeout,
            wgpu::CurrentSurfaceTexture::Occluded => Self::Occluded,
            wgpu::CurrentSurfaceTexture::Validation => Self::Validation,
        }
    }
}

impl SurfaceOutcome<wgpu::SurfaceTexture> {
    fn from_wgpu(outcome: wgpu::CurrentSurfaceTexture) -> Self {
        match outcome {
            wgpu::CurrentSurfaceTexture::Success(texture) => Self::Optimal(texture),
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => Self::Suboptimal(texture),
            wgpu::CurrentSurfaceTexture::Lost => Self::Lost,
            wgpu::CurrentSurfaceTexture::Outdated => Self::Outdated,
            wgpu::CurrentSurfaceTexture::Timeout => Self::Timeout,
            wgpu::CurrentSurfaceTexture::Occluded => Self::Occluded,
            wgpu::CurrentSurfaceTexture::Validation => Self::Validation,
        }
    }
}

/// The size a surface may actually be configured at, or `None` for no size.
///
/// Zero is not an error. A minimised window and a pane dragged shut both report
/// it, and both are ordinary. What must not happen is configuring a surface
/// with it: every backend rejects a zero extent, and the message it produces
/// names neither the window nor the user action that caused it.
///
/// A size beyond what the device can hold is clamped rather than refused. The
/// window is as large as it is; refusing to draw would leave a blank window on
/// a display the device merely cannot address in full.
pub fn usable_size(width: u32, height: u32, limit: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 || limit == 0 {
        return None;
    }
    Some((width.min(limit), height.min(limit)))
}

/// A window's surface, and the configuration it was last given.
#[derive(Debug)]
pub struct WindowSurface {
    surface: wgpu::Surface<'static>,
    /// The device that configured this surface. A surface texture cannot be
    /// drawn by an arbitrary second device even when that device also happens
    /// to support the window.
    renderer: RendererId,
    format: wgpu::TextureFormat,
    alpha_mode: wgpu::CompositeAlphaMode,
    present_mode: wgpu::PresentMode,
    /// The last size that was actually configured, or `None` while the window
    /// has no area. Kept so a reconfigure after a loss does not need the
    /// caller to remember it.
    configured: Option<(u32, u32)>,
    limit: u32,
    timed_out: bool,
}

// Prefer a hardware sRGB store for linear scene colours. The interface
// renderer selects its matching output path from the same format.
fn surface_format(offered: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
    use wgpu::TextureFormat::{Bgra8Unorm, Bgra8UnormSrgb, Rgba8Unorm, Rgba8UnormSrgb};
    [Bgra8UnormSrgb, Rgba8UnormSrgb, Bgra8Unorm, Rgba8Unorm]
        .into_iter()
        .find(|f| offered.contains(f))
        .or_else(|| offered.first().copied())
}

impl WindowSurface {
    /// Takes ownership of a surface and configures it for `renderer`.
    ///
    /// The renderer must have been opened for this surface – see
    /// [`Renderer::for_surface`] – or the adapter is not known to be able to
    /// present to it.
    pub fn new(
        renderer: &Renderer,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let capabilities = surface.get_capabilities(renderer.adapter());
        let format = surface_format(&capabilities.formats).ok_or_else(|| {
            CadError::rendering(
                "this surface offers no texture format, so there is nothing to draw into it with",
            )
        })?;
        let alpha_mode = capabilities
            .alpha_modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Auto);

        let mut window = Self {
            surface,
            renderer: renderer.id(),
            format,
            alpha_mode,
            // Fifo is the only mode every backend guarantees, and a viewport
            // that tore while a user dragged a model would be blamed on the
            // geometry.
            present_mode: wgpu::PresentMode::Fifo,
            configured: None,
            limit: renderer.max_texture_dimension(),
            timed_out: false,
        };
        window.resize(renderer, width, height)?;
        Ok(window)
    }

    /// The format this surface is drawn into.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// The size last configured, or `None` when the window has no area.
    pub fn configured_size(&self) -> Option<(u32, u32)> {
        self.configured
    }

    /// Whether there is any area to present into.
    pub fn is_drawable(&self) -> bool {
        self.configured.is_some()
    }

    /// Records a new window size and reconfigures if there is one to use.
    ///
    /// A zero size deconfigures rather than failing: the window still exists
    /// and will come back, and the caller should go on running its event loop.
    pub fn resize(&mut self, renderer: &Renderer, width: u32, height: u32) -> Result<()> {
        require_renderer(self.renderer, renderer.id())?;
        renderer.check_device()?;
        self.configured = usable_size(width, height, self.limit);
        self.reconfigure(renderer);
        renderer.check_device()
    }

    /// Only a timeout needs a delayed redraw. Occlusion waits for exposure.
    pub fn timed_out(&self) -> bool {
        self.timed_out
    }

    /// Applies the current configuration to the surface.
    fn reconfigure(&mut self, renderer: &Renderer) {
        let Some((width, height)) = self.configured else {
            return;
        };
        self.surface.configure(
            renderer.device(),
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: self.format,
                // Whatever the surface already means by its own format. This
                // viewport does not manage a colour pipeline, and choosing a
                // space here would be choosing one on the display's behalf.
                color_space: wgpu::SurfaceColorSpace::Auto,
                width,
                height,
                present_mode: self.present_mode,
                desired_maximum_frame_latency: 2,
                alpha_mode: self.alpha_mode,
                view_formats: Vec::new(),
            },
        );
    }

    /// Takes the frame's one texture, so several things can draw into it.
    ///
    /// A window frame is composed, not drawn once: the model goes in, then the
    /// interface on top of it, and only then is the whole thing published. A
    /// surface hands out one texture per frame, so that sequence has to share
    /// one – an overlay that acquired its own would be asking for a second
    /// frame, and one that ran after `present` would be drawing into something
    /// already on screen.
    ///
    /// Returns `None` when there is nothing to draw into: a window with no
    /// area, one nobody can see, or a frame the compositor was not ready to
    /// hand over. None of those is an error.
    ///
    /// The returned frame borrows this surface for as long as it lives, which
    /// is what stops the window being reconfigured underneath an outstanding
    /// texture. That is not tidiness: wgpu documents `configure` as panicking
    /// while a surface texture is alive, so the borrow turns a crash into a
    /// compile error.
    ///
    /// ```compile_fail
    /// # use ferritecad_viewport_gpu::{Renderer, WindowSurface};
    /// fn resize_while_a_frame_is_open(surface: &mut WindowSurface, renderer: &mut Renderer) {
    ///     let frame = surface.begin(renderer);
    ///     // The surface is borrowed by the frame, so this does not compile.
    ///     let _ = surface.resize(renderer, 800, 600);
    ///     drop(frame);
    /// }
    /// ```
    ///
    /// The same code without the resize does compile, which is what says the
    /// refusal above is about the borrow and not about a typo:
    ///
    /// ```no_run
    /// # use ferritecad_viewport_gpu::{PreparedSnapshot, Renderer, WindowSurface};
    /// # use ferritecad_viewport::{Camera, Hovered, Marked, PixelRect, Visibility};
    /// fn compose(
    ///     surface: &mut WindowSurface,
    ///     renderer: &mut Renderer,
    ///     prepared: &PreparedSnapshot,
    ///     camera: &Camera,
    ///     visibility: &Visibility,
    /// ) -> ferritecad_types::Result<()> {
    ///     let Some(frame) = surface.begin(renderer)? else {
    ///         return Ok(()); // Nothing to draw into, and nothing wrong.
    ///     };
    ///     let region = PixelRect::sized(camera.width(), camera.height());
    ///     let frame = frame.draw_scene(
    ///         prepared,
    ///         camera,
    ///         Marked::Nothing,
    ///         Hovered::Nothing,
    ///         visibility,
    ///         region,
    ///     )?;
    ///     // An interface would draw into `frame.view()` here, on top of the
    ///     // model and before anything is published.
    ///     frame.present();
    ///     Ok(())
    /// }
    /// ```
    pub fn begin<'a>(&'a mut self, renderer: &'a mut Renderer) -> Result<Option<SurfaceFrame<'a>>> {
        require_renderer(self.renderer, renderer.id())?;
        if !self.is_drawable() {
            return Ok(None);
        }

        renderer.check_device()?;
        let outcome = SurfaceOutcome::from_wgpu(self.surface.get_current_texture());
        self.timed_out = matches!(outcome, SurfaceOutcome::Timeout);
        let (texture, reconfigure_after) = match outcome.acquire() {
            Ok(Some(frame)) => frame,
            Ok(None) => return Ok(None),
            Err(failure) => {
                let detail = renderer.check_device().err();
                return Err(CadError::rendering(format!(
                    "surface acquisition {failure:?}, device error {detail:?}"
                )));
            }
        };

        let (width, height) = self
            .configured
            .expect("a drawable surface has a configured size");
        let view = texture.texture.create_view(&Default::default());
        Ok(Some(SurfaceFrame {
            translation: None,
            surface: self,
            renderer,
            texture: Some(texture),
            view,
            reconfigure_after,
            width,
            height,
        }))
    }

    /// Draws a prepared snapshot into the window and presents it.
    ///
    /// The whole of a frame when there is nothing above the model. Composed
    /// from [`Self::begin`] rather than beside it, so a window with an
    /// interface and one without take the same path through the same
    /// acquisition and the same reconfiguration.
    ///
    /// Returns [`Presented::Skipped`] when there was nothing to draw into – a
    /// window with no area, or a frame the compositor was not ready to hand
    /// over. Neither is an error, and treating them as one would make an
    /// ordinary minimise look like a fault.
    // One more than a frame with nothing above it needs, and the same one as
    // `draw_scene`: where in the window the model goes is never implied.
    #[expect(clippy::too_many_arguments, reason = "see above")]
    pub fn present(
        &mut self,
        renderer: &mut Renderer,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        selected: Marked,
        hovered: Hovered,
        visibility: &Visibility,
        region: PixelRect,
    ) -> Result<Presented> {
        let Some(frame) = self.begin(renderer)? else {
            return Ok(Presented::Skipped);
        };
        let frame = frame.draw_scene(prepared, camera, selected, hovered, visibility, region)?;
        frame.present();
        Ok(Presented::Drawn)
    }
}

/// One frame's texture, before its clearing scene pass.
///
/// Holds both the window's surface and its renderer for as long as it lives:
/// nothing can resize the surface or substitute another device while a texture
/// is outstanding. It intentionally exposes no texture view; only
/// [`Self::draw_scene`] advances it into the state an overlay may use.
///
/// ```compile_fail
/// # use ferritecad_viewport_gpu::SurfaceFrame;
/// fn overlay_before_the_scene(frame: &SurfaceFrame<'_>) {
///     let _ = frame.view();
/// }
/// ```
#[derive(Debug)]
pub struct SurfaceFrame<'a> {
    translation: Option<(usize, [f32; 3])>,
    surface: &'a mut WindowSurface,
    renderer: &'a mut Renderer,
    /// Taken by [`Self::present`]. Dropping it without presenting discards the
    /// frame, which is what a caller that gave up part way through means.
    texture: Option<wgpu::SurfaceTexture>,
    view: wgpu::TextureView,
    reconfigure_after: bool,
    width: u32,
    height: u32,
}

impl<'a> SurfaceFrame<'a> {
    /// Apply the layout's resolved theme to the same frame, including previews.
    pub fn with_style(self, style: crate::WindowStyle) -> Self {
        self.renderer.set_window_style(style);
        self
    }

    /// Move the resident mesh for one frame while an axis handle is dragged.
    pub fn with_translation(mut self, translation: Option<(usize, [f32; 3])>) -> Self {
        self.translation = translation;
        self
    }

    /// Show the discarded side of one input body in a result preview.
    pub fn set_ghost(
        &self,
        preview: &mut PreparedSnapshot,
        input: &PreparedSnapshot,
        side: Option<(usize, ferritecad_viewport::SectionPlane)>,
    ) -> Result<()> {
        self.renderer.set_ghost(preview, input, side)
    }

    /// Apply changes from this frame's controls before drawing or picking.
    pub fn set_section(
        &self,
        prepared: &mut PreparedSnapshot,
        plane: Option<ferritecad_viewport::SectionPlane>,
    ) -> Result<()> {
        self.renderer.set_section(prepared, plane)
    }

    /// The size of the texture this frame draws into, which is the window's.
    ///
    /// Known before anything is drawn, because where the model goes in it is
    /// decided by an interface that has to be laid out against this size.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Draws the model, clearing first.
    ///
    /// Consumes the uncomposed frame and returns the only type that exposes its
    /// texture view. This makes "scene first and once" a type property rather
    /// than a call-order convention: an overlay cannot see the view before the
    /// clearing pass, and there is no `draw_scene` on the composed result with
    /// which to erase it later.
    /// `selected` is drawn as chosen and `hovered` as merely pointed at, each
    /// covering all of its placements. A pick from another snapshot is neither:
    /// see `Renderer::write_globals`.
    ///
    /// The model goes into `region`, a part of the texture; the rest of it is
    /// cleared for the interface to cover. The camera has to be the size of
    /// that region, which is how the same rectangle that places the picture
    /// also shapes it.
    pub fn draw_scene(
        self,
        prepared: &PreparedSnapshot,
        camera: &Camera,
        selected: Marked,
        hovered: Hovered,
        visibility: &Visibility,
        region: PixelRect,
    ) -> Result<ComposedSurfaceFrame<'a>> {
        if let Some((index, offset)) = self.translation {
            self.renderer.translate_draw(prepared, index, offset)?;
        }
        let result = self.renderer.draw_into(
            prepared,
            camera,
            selected,
            hovered,
            visibility,
            &self.view,
            self.surface.format,
            self.width,
            self.height,
            region,
        );
        if let Some((index, _)) = self.translation {
            self.renderer.translate_draw(prepared, index, [0.; 3])?;
        }
        result?;
        Ok(ComposedSurfaceFrame { frame: self })
    }
}

/// A surface frame after its clearing scene pass and before publication.
///
/// This is the only state that exposes the target to overlays, so drawing an
/// interface before the scene or clearing it away afterwards cannot be
/// expressed through the public API.
#[derive(Debug)]
pub struct ComposedSurfaceFrame<'a> {
    frame: SurfaceFrame<'a>,
}

impl ComposedSurfaceFrame<'_> {
    /// What to draw an overlay into, after the model and before publication.
    pub fn view(&self) -> &wgpu::TextureView {
        &self.frame.view
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.frame.surface.format
    }

    pub fn size(&self) -> (u32, u32) {
        (self.frame.width, self.frame.height)
    }

    /// The device that owns the target, for an overlay renderer.
    pub fn device(&self) -> &wgpu::Device {
        self.frame.renderer.device()
    }

    /// The queue that presents the target, for an overlay renderer.
    pub fn queue(&self) -> &wgpu::Queue {
        self.frame.renderer.queue()
    }

    /// Publishes the composed frame.
    ///
    /// Consuming, because a surface texture is presented exactly once. The
    /// reconfiguration a suboptimal acquisition asked for happens here, after
    /// the texture has gone: reconfiguring while it was still alive is the
    /// panic the borrow above exists to prevent.
    pub fn present(mut self) {
        if let Some(texture) = self.frame.texture.take() {
            self.frame.renderer.present(texture);
        }
        if self.frame.reconfigure_after {
            self.frame.surface.reconfigure(self.frame.renderer);
        }
    }
}

/// A surface texture belongs to the device that configured its surface.
///
/// Checked before resize changes remembered state and before present acquires a
/// texture. A late driver validation error would name neither renderer and
/// would make the ownership mistake much harder to find than it was to make.
fn require_renderer(expected: RendererId, actual: RendererId) -> Result<()> {
    if expected != actual {
        return Err(CadError::rendering(format!(
            "this window surface belongs to {expected} and cannot be used by {actual}: its \
             textures belong to the other device"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefer_srgb_eight_bit_targets_in_either_driver_order() {
        use wgpu::TextureFormat::{Bgra8Unorm, Bgra8UnormSrgb, Rgba8Unorm, Rgba16Float};
        assert_eq!(
            surface_format(&[Bgra8UnormSrgb, Bgra8Unorm]),
            Some(Bgra8UnormSrgb)
        );
        assert_eq!(
            surface_format(&[Bgra8Unorm, Bgra8UnormSrgb]),
            Some(Bgra8UnormSrgb)
        );
        assert_eq!(
            surface_format(&[Bgra8UnormSrgb, Rgba8Unorm]),
            Some(Bgra8UnormSrgb)
        );
        assert_eq!(
            surface_format(&[Rgba16Float, Bgra8UnormSrgb]),
            Some(Bgra8UnormSrgb)
        );
        assert_eq!(surface_format(&[Rgba8Unorm, Bgra8Unorm]), Some(Bgra8Unorm));
        assert_eq!(surface_format(&[Rgba16Float]), Some(Rgba16Float));
        assert_eq!(surface_format(&[]), None);
    }

    #[test]
    fn a_window_with_no_area_has_no_size_to_configure() {
        // Minimised windows, panes dragged shut, and the moment before a first
        // layout. Every backend rejects a zero extent, and the message names
        // neither the window nor what the user did.
        assert_eq!(usable_size(0, 600, 8192), None);
        assert_eq!(usable_size(800, 0, 8192), None);
        assert_eq!(usable_size(0, 0, 8192), None);
        assert_eq!(usable_size(800, 600, 8192), Some((800, 600)));
    }

    #[test]
    fn a_window_larger_than_the_device_is_clamped_rather_than_refused() {
        // The window is as large as it is. Refusing to draw would leave it
        // blank on a display the device merely cannot address in full.
        assert_eq!(usable_size(20_000, 600, 8192), Some((8192, 600)));
        assert_eq!(usable_size(800, 20_000, 8192), Some((800, 8192)));
        assert_eq!(usable_size(u32::MAX, u32::MAX, 8192), Some((8192, 8192)));

        // A device that can hold nothing is not a device to clamp against.
        assert_eq!(usable_size(800, 600, 0), None);
    }

    #[test]
    fn every_answer_a_surface_can_give_has_one_response() {
        // Stale: rebuild from what is already known.
        assert_eq!(
            recovery_for(&wgpu::CurrentSurfaceTexture::Lost),
            SurfaceRecovery::Reconfigure
        );
        assert_eq!(
            recovery_for(&wgpu::CurrentSurfaceTexture::Outdated),
            SurfaceRecovery::Reconfigure
        );

        // Busy, or not on screen. Both end by themselves, and redrawing the
        // last frame or blocking for the next both look worse than missing one.
        assert_eq!(
            recovery_for(&wgpu::CurrentSurfaceTexture::Timeout),
            SurfaceRecovery::Skip
        );
        assert_eq!(
            recovery_for(&wgpu::CurrentSurfaceTexture::Occluded),
            SurfaceRecovery::Skip
        );

        // A device loss can be reported as Validation on acquisition.
        assert_eq!(
            recovery_for(&wgpu::CurrentSurfaceTexture::Validation),
            SurfaceRecovery::Reconfigure
        );
    }

    #[test]
    fn a_window_surface_cannot_move_between_renderers() {
        let owner = RendererId::next();
        let other = RendererId::next();

        require_renderer(owner, owner).expect("its own renderer is accepted");
        let error = require_renderer(owner, other).expect_err("another renderer is refused");
        assert_eq!(error.kind(), ferritecad_types::ErrorKind::Rendering);
        let message = error.to_string();
        assert!(message.contains(&owner.to_string()), "{message}");
        assert!(message.contains(&other.to_string()), "{message}");
        assert!(!message.contains("  "), "broken whitespace: {message}");
    }
}
