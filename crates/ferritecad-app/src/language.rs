// SPDX-License-Identifier: MIT
//! Interface language detection, persistence and switcher widget.

pub(crate) mod phrases;
pub(crate) mod ru;
#[cfg(test)]
mod window_tests;

use crate::last_tabs::{Folder, LastTabsError};
pub(crate) use ferritecad_ui::{Language, LanguagePreference, Text};
use std::sync::OnceLock;

/// Menu button label kept bilingual so a user can always find the language menu.
pub(crate) const MENU_LABEL: &str = "Language / Язык";

macro_rules! tr {
    ($lang:expr, $en:literal) => {{
        const RU: &str = ferritecad_ui::i18n::lookup($crate::language::ru::CATALOG, $en);
        ferritecad_ui::i18n::pick($lang, $en, RU)
    }};
}
pub(crate) use tr;

macro_rules! text {
    ($en:literal) => {{
        const RU: &str = ferritecad_ui::i18n::lookup($crate::language::ru::CATALOG, $en);
        ferritecad_ui::Text::new($en, RU)
    }};
}
pub(crate) use text;

fn folder_id() -> egui::Id {
    egui::Id::new("ferritecad language settings folder")
}

/// Parse a POSIX or BCP-47 locale tag (`ru_RU.UTF-8`, `ru-RU`, `en_US`, `C`, etc.).
pub(crate) fn parse_locale(tag: &str) -> Option<Language> {
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        return None;
    }
    let primary = trimmed
        .split(['.', '@', '_', '-'])
        .next()
        .unwrap_or_default();
    if primary.eq_ignore_ascii_case("ru") {
        Some(Language::Russian)
    } else if primary.is_empty() {
        None
    } else {
        Some(Language::English)
    }
}

/// Resolve system language from standard POSIX locale environment variables.
pub(crate) fn detect_from_env(mut get: impl FnMut(&str) -> Option<String>) -> Option<Language> {
    if let Some(value) = get("LC_ALL").filter(|v| !v.trim().is_empty()) {
        return parse_locale(&value);
    }
    if let Some(value) = get("LANGUAGE").filter(|v| !v.trim().is_empty()) {
        for part in value.split(':') {
            if let Some(lang) = parse_locale(part) {
                return Some(lang);
            }
        }
    }
    for name in ["LC_MESSAGES", "LANG"] {
        if let Some(value) = get(name).filter(|v| !v.trim().is_empty()) {
            return parse_locale(&value);
        }
    }
    None
}

/// Parse the output of `/usr/bin/defaults read -g AppleLanguages`.
pub(crate) fn parse_apple_languages(output: &str) -> Option<Language> {
    for line in output.lines() {
        let token = line
            .trim()
            .trim_matches(|c| matches!(c, '(' | ')' | ',' | '"'));
        if !token.is_empty() {
            return parse_locale(token);
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn detect_macos_defaults() -> Option<Language> {
    let output = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = std::str::from_utf8(&output.stdout).ok()?;
    parse_apple_languages(text)
}

#[cfg(not(target_os = "macos"))]
fn detect_macos_defaults() -> Option<Language> {
    None
}

/// Detect the system language once without external crates.
pub(crate) fn detect_system() -> Language {
    static DETECTED: OnceLock<Language> = OnceLock::new();
    *DETECTED.get_or_init(|| {
        detect_from_env(|name| std::env::var(name).ok())
            .or_else(detect_macos_defaults)
            .unwrap_or(Language::English)
    })
}

pub(crate) fn encode(preference: LanguagePreference) -> String {
    format!("v1 {}\n", preference.encode())
}

pub(crate) fn decode(bytes: &[u8]) -> Option<LanguagePreference> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.lines();
    let line = lines.next()?;
    if lines.next().is_some() {
        return None;
    }
    let value = line.strip_prefix("v1 ")?;
    LanguagePreference::decode(value)
}

pub(crate) fn load(folder: &Folder) -> Option<LanguagePreference> {
    decode(&folder.read_language().ok()??)
}

pub(crate) fn save(folder: &Folder, preference: LanguagePreference) -> Result<(), LastTabsError> {
    folder.publish_language(encode(preference).as_bytes())
}

/// Restore the saved language preference for a live window and remember its folder.
pub(crate) fn restore(ctx: &egui::Context, folder: Option<Folder>) {
    restore_with(ctx, folder, detect_system());
}

pub(crate) fn restore_with(ctx: &egui::Context, folder: Option<Folder>, system: Language) {
    let preference = folder
        .as_ref()
        .and_then(load)
        .unwrap_or(LanguagePreference::System);
    Language::configure(ctx, preference, system);
    if let Some(folder) = folder {
        ctx.data_mut(|data| data.insert_temp(folder_id(), folder));
    }
}

/// Language switcher menu (`Language / Язык`: System, English, Русский).
pub(crate) fn menu(ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let lang = Language::of(&ctx);
    let current = Language::preference(&ctx);
    let system_label = Text::new("System", "Системный").get(lang);
    ui.menu_button(MENU_LABEL, |ui| {
        for (preference, label) in [
            (LanguagePreference::System, system_label),
            (LanguagePreference::English, "English"),
            (LanguagePreference::Russian, "Русский"),
        ] {
            if ui.selectable_label(current == preference, label).clicked() {
                Language::set_preference(&ctx, preference);
                if let Some(folder) = ctx.data(|data| data.get_temp::<Folder>(folder_id()))
                    && let Err(error) = save(&folder, preference)
                {
                    crate::journal::report(format_args!(
                        "ferritecad: could not save the interface language – {error}"
                    ));
                }
                ui.close();
            }
        }
    })
    .response
    .on_hover_text(tr!(
        lang,
        "Choose the interface language or follow the system setting."
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sketch_mode::tests::widgets::{clicks, rect};

    #[test]
    fn locale_and_env_parsing_resolve_russian_and_fallback_to_english() {
        assert_eq!(parse_locale("ru"), Some(Language::Russian));
        assert_eq!(parse_locale("ru_RU.UTF-8"), Some(Language::Russian));
        assert_eq!(parse_locale("ru-RU"), Some(Language::Russian));
        assert_eq!(parse_locale("RU_UA@euro"), Some(Language::Russian));
        assert_eq!(parse_locale("en_US.UTF-8"), Some(Language::English));
        assert_eq!(parse_locale("C"), Some(Language::English));
        assert_eq!(parse_locale("POSIX"), Some(Language::English));
        assert_eq!(parse_locale("de_DE.UTF-8"), Some(Language::English));
        assert_eq!(parse_locale("   "), None);

        let from = |pairs: &[(&str, &str)]| {
            detect_from_env(|key| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| (*v).to_owned())
            })
        };
        assert_eq!(from(&[("LANG", "ru_RU.UTF-8")]), Some(Language::Russian));
        assert_eq!(
            from(&[("LC_ALL", "C"), ("LANG", "ru_RU.UTF-8")]),
            Some(Language::English)
        );
        assert_eq!(
            from(&[("LANGUAGE", "ru:en"), ("LANG", "en_US.UTF-8")]),
            Some(Language::Russian)
        );
        assert_eq!(
            from(&[("LC_MESSAGES", "ru_RU.UTF-8"), ("LANG", "en_US.UTF-8")]),
            Some(Language::Russian)
        );
        assert_eq!(from(&[]), None);

        assert_eq!(
            parse_apple_languages("(\n    \"ru-RU\",\n    \"en-US\"\n)\n"),
            Some(Language::Russian)
        );
        assert_eq!(
            parse_apple_languages("(\n    \"en-US\",\n    \"ru-RU\"\n)\n"),
            Some(Language::English)
        );
        assert_eq!(parse_apple_languages("(\n)\n"), None);
    }

    #[test]
    fn language_preference_survives_restart_repairs_damage_and_preserves_newer_versions() {
        let temp = tempfile::tempdir().expect("settings");
        let folder = Folder::at(temp.path()).expect("folder");
        let file = temp.path().join("interface-language");

        // Fresh folder follows the system language.
        let ctx = egui::Context::default();
        restore_with(&ctx, Some(folder.clone()), Language::Russian);
        assert_eq!(Language::preference(&ctx), LanguagePreference::System);
        assert_eq!(Language::of(&ctx), Language::Russian);

        // Selecting via menu switches immediately and writes the setting.
        let frame = |ctx: &egui::Context, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                menu,
            );
            out.textures_delta.clear();
            out
        };
        let at = rect(&frame(&ctx, vec![]), MENU_LABEL, false).center();
        frame(&ctx, clicks(at));
        let out = frame(&ctx, vec![]);
        frame(&ctx, clicks(rect(&out, "English", false).center()));
        frame(&ctx, vec![]);
        assert_eq!(Language::of(&ctx), Language::English);
        assert_eq!(Language::preference(&ctx), LanguagePreference::English);

        // Restart into a new context remembers English even when system is Russian.
        let restarted = egui::Context::default();
        restore_with(&restarted, Some(folder.clone()), Language::Russian);
        assert_eq!(
            Language::preference(&restarted),
            LanguagePreference::English
        );
        assert_eq!(Language::of(&restarted), Language::English);

        // Switch to Russian via menu and verify restart remembers Russian when system is English.
        let at = rect(&frame(&restarted, vec![]), MENU_LABEL, false).center();
        frame(&restarted, clicks(at));
        let out = frame(&restarted, vec![]);
        frame(&restarted, clicks(rect(&out, "Русский", false).center()));
        frame(&restarted, vec![]);
        assert_eq!(Language::of(&restarted), Language::Russian);
        let third = egui::Context::default();
        restore_with(&third, Some(folder.clone()), Language::English);
        assert_eq!(Language::preference(&third), LanguagePreference::Russian);
        assert_eq!(Language::of(&third), Language::Russian);

        // Damaged settings fall back to System and are repaired on save.
        for damaged in [b"garbage".as_slice(), b"v1 xx\n", b"\xff", b""] {
            std::fs::write(&file, damaged).expect("damage");
            assert_eq!(load(&folder), None);
            save(&folder, LanguagePreference::Russian).expect("repair");
            assert_eq!(load(&folder), Some(LanguagePreference::Russian));
        }

        // Newer format versions are never overwritten.
        for newer in [b"v2 ru\n".as_slice(), b"v10 future\n"] {
            std::fs::write(&file, newer).expect("newer");
            assert_eq!(load(&folder), None);
            assert!(save(&folder, LanguagePreference::English).is_err());
            assert_eq!(std::fs::read(&file).expect("preserved"), newer);
        }
    }

    #[cfg(unix)]
    #[test]
    fn language_setting_is_never_read_or_written_through_a_link() {
        let temp = tempfile::tempdir().expect("settings");
        let folder = Folder::at(temp.path()).expect("folder");
        let external = temp.path().join("other");
        std::fs::write(&external, "v1 ru\n").expect("other");
        std::os::unix::fs::symlink(&external, temp.path().join("interface-language"))
            .expect("link");
        assert!(folder.read_language().is_err());
        assert!(save(&folder, LanguagePreference::English).is_err());
        assert_eq!(
            std::fs::read_to_string(external).expect("unchanged"),
            "v1 ru\n"
        );
    }

    #[test]
    fn app_catalog_is_sorted_non_empty_and_uses_short_dashes() {
        ferritecad_ui::i18n::assert_valid_catalog(ru::CATALOG);
    }
}
