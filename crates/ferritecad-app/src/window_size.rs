// SPDX-License-Identifier: MIT
//! Restore the usable parts of the last window, even if a screen has gone away.
use crate::last_tabs::Folder;
use winit::{
    dpi::{LogicalSize, PhysicalPosition},
    event_loop::ActiveEventLoop,
    monitor::MonitorHandle,
    window::{Window, WindowAttributes},
};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    size: LogicalSize<f64>,
    // Winit reports the desktop origin and window position in physical pixels.
    position: Option<PhysicalPosition<i32>>,
    panels: [f32; 2],
}

impl Layout {
    fn encode(self) -> String {
        let [left, right] = self.panels;
        let position = self
            .position
            .map_or_else(|| "auto".to_owned(), |p| format!("{},{}", p.x, p.y));
        format!(
            "v1 {} {} {position} {left} {right}\n",
            self.size.width, self.size.height
        )
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let mut fields = std::str::from_utf8(bytes).ok()?.split_ascii_whitespace();
        if fields.next()? != "v1" {
            return None;
        }
        let width = fields.next()?.parse().ok()?;
        let height = fields.next()?.parse().ok()?;
        let position = match fields.next()? {
            "auto" => None,
            pair => {
                let (x, y) = pair.split_once(',')?;
                Some(PhysicalPosition::new(x.parse().ok()?, y.parse().ok()?))
            }
        };
        let panels = [fields.next()?.parse().ok()?, fields.next()?.parse().ok()?];
        if fields.next().is_some()
            || !(320.0..=65536.0).contains(&width)
            || !(240.0..=65536.0).contains(&height)
            || !panels.iter().all(|v| (1.0..=4096.0).contains(v))
        {
            return None;
        }
        Some(Self {
            size: LogicalSize::new(width, height),
            position,
            panels,
        })
    }
}

#[derive(Clone, Copy)]
struct Screen {
    origin: PhysicalPosition<i32>,
    size: LogicalSize<f64>,
    scale: f64,
}

impl From<MonitorHandle> for Screen {
    fn from(monitor: MonitorHandle) -> Self {
        let scale = monitor.scale_factor();
        Self {
            origin: monitor.position(),
            size: monitor.size().to_logical(scale),
            scale,
        }
    }
}

impl Screen {
    fn contains(self, p: PhysicalPosition<i32>) -> bool {
        let offset = |x: i32, start: i32| (f64::from(x) - f64::from(start)) / self.scale;
        (0.0..self.size.width).contains(&offset(p.x, self.origin.x))
            && (0.0..self.size.height).contains(&offset(p.y, self.origin.y))
    }
}

fn fit(
    saved: Option<Layout>,
    screens: &[Screen],
) -> (LogicalSize<f64>, Option<PhysicalPosition<i32>>) {
    let position = saved.and_then(|s| s.position);
    let matching = position.and_then(|p| screens.iter().find(|s| s.contains(p)));
    let Some(screen) = matching.or_else(|| screens.first()) else {
        return (
            saved.map_or(LogicalSize::new(1024., 768.), |s| s.size),
            None,
        );
    };
    // Leave space for the title bar and desktop controls on a small screen.
    let max = LogicalSize::new(screen.size.width, (screen.size.height - 64.).max(1.));
    let wanted = saved.map_or_else(
        || {
            LogicalSize::new(
                (screen.size.width * 0.85).max(988.),
                (screen.size.height * 0.82).max(768.),
            )
        },
        |s| s.size,
    );
    let size = LogicalSize::new(wanted.width.min(max.width), wanted.height.min(max.height));
    let axis = |origin: i32, free: f64, old: Option<i32>| {
        let start = f64::from(origin);
        let span = free.max(0.) * screen.scale;
        old.map_or(start + span / 2., f64::from)
            .clamp(start, start + span)
            .round() as i32
    };
    let old = position.filter(|_| matching.is_some());
    let at = PhysicalPosition::new(
        axis(
            screen.origin.x,
            screen.size.width - size.width,
            old.map(|p| p.x),
        ),
        axis(
            screen.origin.y,
            screen.size.height - size.height - 32.,
            old.map(|p| p.y),
        ),
    );
    (size, Some(at))
}

fn load(folder: &Folder) -> Option<Layout> {
    Layout::decode(&folder.read_layout().ok()??)
}

fn restore(folder: Option<&Folder>, screens: &[Screen], ctx: &egui::Context) -> WindowAttributes {
    let saved = folder.and_then(load);
    if let Some(layout) = saved {
        crate::workspace::restore_widths(ctx, layout.panels);
    }
    let (size, position) = fit(saved, screens);
    let attrs = Window::default_attributes().with_inner_size(size);
    if let Some(at) = position {
        attrs.with_position(at)
    } else {
        attrs
    }
}

pub(crate) fn create(
    event_loop: &ActiveEventLoop,
    ctx: &egui::Context,
    title: &str,
) -> Result<Window, winit::error::OsError> {
    let screens: Vec<_> = event_loop
        .primary_monitor()
        .into_iter()
        .chain(event_loop.available_monitors())
        .map(Screen::from)
        .collect();
    let attrs = restore(Folder::default_place().ok().as_ref(), &screens, ctx).with_title(title);
    // AppKit constructs the content rectangle first. Position the complete
    // frame before showing it so that the title bar cannot shift each launch.
    #[cfg(target_os = "macos")]
    if let Some(position) = attrs.position {
        let window = event_loop.create_window(attrs.with_visible(false))?;
        window.set_outer_position(position);
        window.set_visible(true);
        return Ok(window);
    }
    event_loop.create_window(attrs)
}

pub(crate) fn remember(window: &Window, ctx: &egui::Context) {
    let Some(panels) = crate::workspace::panel_widths(ctx) else {
        return;
    };
    let size = window.inner_size().to_logical(window.scale_factor());
    let layout = Layout {
        size,
        position: window.outer_position().ok(),
        panels,
    };
    let bytes = layout.encode();
    if Layout::decode(bytes.as_bytes()).is_none() {
        return;
    }
    if let Err(error) =
        Folder::default_place().and_then(|folder| folder.publish_layout(bytes.as_bytes()))
    {
        crate::journal::report(format_args!(
            "ferritecad: could not save the window layout – {error}"
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen() -> Screen {
        Screen {
            origin: PhysicalPosition::new(0, 0),
            size: LogicalSize::new(1470., 956.),
            scale: 2.,
        }
    }
    fn layout() -> Layout {
        Layout {
            size: LogicalSize::new(1024., 768.),
            position: Some(PhysicalPosition::new(80, 100)),
            panels: [184., 320.],
        }
    }

    #[test]
    fn window_preferences_survive_restart_beside_the_tab_list() {
        let temp = tempfile::tempdir().expect("settings");
        let folder = Folder::at(temp.path()).expect("folder");
        folder
            .publish(&crate::last_tabs::LastTabs::default())
            .expect("tab list");
        let list = std::fs::read(folder.descriptor()).expect("list");
        let saved = layout();
        folder
            .publish_layout(saved.encode().as_bytes())
            .expect("publish");
        let folder = Folder::at(temp.path()).expect("restart");
        let ctx = egui::Context::default();
        let attrs = restore(Some(&folder), &[screen()], &ctx);
        assert_eq!(attrs.inner_size, Some(saved.size.into()));
        assert_eq!(attrs.position, saved.position.map(Into::into));
        assert_eq!(crate::workspace::panel_widths(&ctx), Some(saved.panels));
        assert_eq!(std::fs::read(folder.descriptor()).expect("unchanged"), list);
    }

    #[test]
    fn missing_or_damaged_settings_use_the_screen() {
        let temp = tempfile::tempdir().expect("settings");
        let folder = Folder::at(temp.path()).expect("folder");
        let small = Screen {
            size: LogicalSize::new(960., 720.),
            ..screen()
        };
        let default = fit(None, &[screen()]).0;
        assert!(default.width > 1024. && default.height > 768.);
        assert!(fit(None, &[small]).0.width <= 960.);
        let ctx = egui::Context::default();
        let attrs = restore(Some(&folder), &[screen()], &ctx);
        assert_eq!(attrs.inner_size, Some(default.into()));
        for bytes in [
            b"\xff".as_slice(),
            b"v2 988 768 auto 200 320",
            b"v1 0 0 auto 200 320",
            b"v1 988 768 0,x 200 320",
            b"v1 988 768 auto NaN 320",
            b"v1 1024 768 auto 230",
        ] {
            std::fs::write(temp.path().join("window-layout"), bytes).expect("damaged");
            let attrs = restore(Some(&folder), &[screen()], &ctx);
            assert_eq!(attrs.inner_size, Some(default.into()));
            assert_eq!(crate::workspace::panel_widths(&ctx), None);
        }
    }

    #[cfg(unix)]
    #[test]
    fn layout_is_never_read_or_written_through_a_link() {
        let temp = tempfile::tempdir().expect("settings");
        let folder = Folder::at(temp.path()).expect("folder");
        let external = temp.path().join("other");
        let text = layout().encode();
        std::fs::write(&external, &text).expect("other");
        std::os::unix::fs::symlink(&external, temp.path().join("window-layout")).expect("link");
        assert!(folder.read_layout().is_err());
        assert!(folder.publish_layout(b"test").is_err());
        assert_eq!(std::fs::read_to_string(external).expect("unchanged"), text);
    }

    #[test]
    fn a_missing_monitor_rehomes_the_title_bar_and_clamps_the_size() {
        let left = Screen {
            origin: PhysicalPosition::new(-1920, 0),
            size: LogicalSize::new(1920., 1080.),
            scale: 1.,
        };
        let mut saved = layout();
        saved.position = Some(PhysicalPosition::new(-1800, 50));
        assert_eq!(
            fit(Some(saved), &[screen(), left]),
            (saved.size, saved.position)
        );
        saved.size = LogicalSize::new(1850., 1000.);
        let (size, pos) = fit(Some(saved), &[screen()]);
        assert!(screen().contains(pos.expect("visible")));
        assert!(size.width <= 1470. && size.height < 956.);
        assert_eq!(fit(Some(saved), &[]).1, None);
    }
}
