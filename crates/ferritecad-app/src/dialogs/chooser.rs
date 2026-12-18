// SPDX-License-Identifier: MIT
//! The Linux chooser preflight reads only the search paths supplied by its caller.
use std::ffi::OsStr;
use std::path::Path;

const DEFAULT_DATA: &str = "/usr/local/share:/usr/share";

fn data_dirs(data: Option<&OsStr>) -> &OsStr {
    data.filter(|s| !s.is_empty())
        .unwrap_or_else(|| OsStr::new(DEFAULT_DATA))
}

fn file_chooser(contents: &str) -> bool {
    let mut portal = false;
    for line in contents.lines().map(str::trim) {
        if line.starts_with('[') {
            portal = line == "[portal]";
        } else if portal
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "Interfaces"
            && value
                .split(';')
                .any(|s| s.trim() == "org.freedesktop.impl.portal.FileChooser")
        {
            return true;
        }
    }
    false
}

fn zenity(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn portal(dir: &Path) -> bool {
    let Ok(files) = std::fs::read_dir(dir) else {
        return false;
    };
    files.flatten().map(|entry| entry.path()).any(|p| {
        p.extension() == Some(OsStr::new("portal"))
            && p.is_file()
            && std::fs::read_to_string(p).is_ok_and(|contents| file_chooser(&contents))
    })
}

/// Resolve the two search paths independently of the running desktop.
fn available(
    path: Option<&OsStr>,
    data: Option<&OsStr>,
    executable: impl Fn(&Path) -> bool,
    descriptors: impl Fn(&Path) -> bool,
) -> bool {
    path.is_some_and(|paths| {
        std::env::split_paths(paths).any(|dir| executable(&dir.join("zenity")))
    }) || std::env::split_paths(data_dirs(data))
        .filter(|dir| dir.is_absolute())
        .any(|dir| descriptors(&dir.join("xdg-desktop-portal/portals")))
}

pub(super) fn installed(path: Option<&OsStr>, data: Option<&OsStr>) -> bool {
    available(path, data, zenity, portal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn installed_backends_depend_on_search_paths_and_interfaces() {
        let root = tempfile::tempdir().expect("temporary root");
        let path = root.path();
        let missing = path.join("empty");
        for (data, expected) in [
            (None, DEFAULT_DATA),
            (Some(OsStr::new("")), DEFAULT_DATA),
            (Some(path.as_os_str()), path.to_str().expect("temp path")),
        ] {
            assert_eq!(data_dirs(data), OsStr::new(expected));
        }
        for data in [None, Some(OsStr::new(""))] {
            for dir in ["/usr/share", "/usr/local/share"] {
                let expected = Path::new(dir).join("xdg-desktop-portal/portals");
                assert!(available(
                    None,
                    data,
                    |_| false,
                    |folder| folder == expected
                ));
            }
        }
        let bin = path.join("bin");
        fs::create_dir(&bin).expect("bin");
        let exe = bin.join("zenity");
        fs::write(&exe, "").expect("placeholder");
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o644)).expect("regular file");
        assert!(!installed(Some(bin.as_os_str()), Some(missing.as_os_str())));
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).expect("executable");
        let portals = path.join("xdg-desktop-portal/portals");
        fs::create_dir_all(&portals).expect("portal directory");
        let interface = "org.freedesktop.impl.portal.FileChooser";
        for (available, extension, body, want) in [
            (
                false,
                "txt",
                format!("[portal]\nInterfaces={interface};"),
                false,
            ),
            (true, "txt", String::new(), true),
            (
                false,
                "portal",
                "[portal]\nInterfaces=org.freedesktop.impl.portal.Settings;".into(),
                false,
            ),
            (
                false,
                "portal",
                format!("[portal]\nInterfaces={interface}Other;"),
                false,
            ),
            (
                false,
                "portal",
                format!("[portal]\n#Interfaces={interface};"),
                false,
            ),
            (
                false,
                "portal",
                format!("[portal]\nInterfaces=other;{interface};"),
                true,
            ),
        ] {
            fs::write(portals.join(format!("test.{extension}")), &body).expect("descriptor");
            let paths = std::env::join_paths([&missing, if available { &bin } else { &missing }])
                .expect("path");
            let dirs = std::env::join_paths([&missing, path]).expect("data");
            assert_eq!(installed(Some(&paths), Some(&dirs)), want, "{body}");
        }
    }
}
