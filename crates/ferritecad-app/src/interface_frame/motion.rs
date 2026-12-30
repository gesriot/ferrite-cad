// SPDX-License-Identifier: MIT
//! Respect the desktop animation preference without changing it.
#[cfg(target_os = "macos")]
pub(super) use crate::macos_quit::reduce_motion;

#[cfg(windows)]
#[allow(unsafe_code)]
pub(super) fn reduce_motion() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, value: *mut i32, flags: u32) -> i32;
    }
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
    let mut enabled = 1;
    // SAFETY: this read-only action writes one BOOL to the supplied pointer.
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut enabled, 0) != 0 && enabled == 0
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(super) fn reduce_motion() -> bool {
    use std::process::Command;
    // Read once per process, never on a frame tick.
    static REDUCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REDUCED.get_or_init(|| {
        Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "enable-animations"])
            .output()
            .is_ok_and(|o| o.status.success() && o.stdout.trim_ascii() == b"false")
    })
}
