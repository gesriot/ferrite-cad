// SPDX-License-Identifier: MIT
//! Respect the desktop animation preference without changing it.
#[cfg(target_os = "macos")]
pub(super) use crate::macos_quit::reduce_motion;

#[cfg(windows)]
pub(super) fn reduce_motion() -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Read once per process, never on a frame tick.
    static REDUCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REDUCED.get_or_init(|| {
        Command::new("reg")
            .args(["query", r"HKCU\Control Panel\Desktop"])
            .args(["/v", "UserPreferencesMask"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| still(&String::from_utf8_lossy(&o.stdout)))
    })
}

/// Whether the mask turns off animation inside windows: bit 33, written as the
/// second bit of the fifth byte. Anything else read leaves animation on.
#[cfg(any(windows, test))]
fn still(answer: &str) -> bool {
    answer
        .split_whitespace()
        .skip_while(|word| *word != "REG_BINARY")
        .nth(1)
        .and_then(|mask| mask.get(8..10))
        .and_then(|byte| u8::from_str_radix(byte, 16).ok())
        .is_some_and(|byte| byte & 2 == 0)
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

#[cfg(test)]
mod tests {
    use super::still;
    #[test]
    fn the_windows_mask_says_whether_controls_move() {
        let answer = |mask| {
            format!(
                "\r\nHKEY_CURRENT_USER\\Control Panel\\Desktop\r\n    \
                 UserPreferencesMask    REG_BINARY    {mask}\r\n\r\n"
            )
        };
        assert!(!still(&answer("9E1E078012000000")));
        assert!(still(&answer("9012078010000000")));
        for unreadable in [
            "",
            "ERROR: no such value",
            &answer("9E1E"),
            &answer("9E1E0780"),
        ] {
            assert!(!still(unreadable));
        }
    }
}
