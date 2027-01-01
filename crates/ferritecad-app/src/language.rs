// SPDX-License-Identifier: MIT
//! Interface language detection, persistence and switcher widget.

pub(crate) mod messages;
pub(crate) mod phrases;
pub(crate) mod ru;
#[cfg(test)]
mod source_tests;
#[cfg(test)]
pub(crate) mod window_tests;

use crate::last_tabs::{Folder, LastTabsError};
pub(crate) use ferritecad_ui::{Language, LanguagePreference, Text};
use std::borrow::Cow;
use std::fmt;
use std::ops::Deref;
use std::sync::OnceLock;

/// Menu button label kept bilingual so a user can always find the language menu.
pub(crate) const MENU_LABEL: &str = "Language / Язык";

/// Status or feedback text that carries both English and Russian when stored across
/// frames, so switching the interface language updates it immediately without matching
/// English strings at runtime.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Localized {
    #[default]
    Empty,
    Static(Text),
    Pair {
        en: String,
        ru: String,
    },
    Raw(String),
}

impl Localized {
    pub(crate) fn pair(en: impl Into<String>, ru: impl Into<String>) -> Self {
        Self::Pair {
            en: en.into(),
            ru: ru.into(),
        }
    }

    pub(crate) fn from_phrase(make: impl Fn(Language) -> String) -> Self {
        Self::Pair {
            en: make(Language::English),
            ru: make(Language::Russian),
        }
    }

    pub(crate) fn as_str(&self, lang: Language) -> &str {
        match self {
            Self::Empty => "",
            Self::Static(text) => text.get(lang),
            Self::Pair { en, ru } => match lang {
                Language::English => en,
                Language::Russian => ru,
            },
            Self::Raw(text) => text,
        }
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::Empty;
    }
}

impl Deref for Localized {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str(Language::English)
    }
}

impl fmt::Display for Localized {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str(Language::English))
    }
}

impl From<Text> for Localized {
    fn from(text: Text) -> Self {
        Self::Static(text)
    }
}

impl From<String> for Localized {
    fn from(text: String) -> Self {
        if text.is_empty() {
            Self::Empty
        } else {
            Self::Raw(text)
        }
    }
}

impl From<&str> for Localized {
    fn from(text: &str) -> Self {
        if text.is_empty() {
            Self::Empty
        } else {
            Self::Raw(text.to_owned())
        }
    }
}

impl From<Cow<'_, str>> for Localized {
    fn from(text: Cow<'_, str>) -> Self {
        if text.is_empty() {
            Self::Empty
        } else {
            Self::Raw(text.into_owned())
        }
    }
}

impl PartialEq<str> for Localized {
    fn eq(&self, other: &str) -> bool {
        self.as_str(Language::English) == other
    }
}

impl PartialEq<&str> for Localized {
    fn eq(&self, other: &&str) -> bool {
        self.as_str(Language::English) == *other
    }
}

impl PartialEq<String> for Localized {
    fn eq(&self, other: &String) -> bool {
        self.as_str(Language::English) == other.as_str()
    }
}

impl PartialEq<Localized> for String {
    fn eq(&self, other: &Localized) -> bool {
        self.as_str() == other.as_str(Language::English)
    }
}

impl PartialEq<Localized> for &str {
    fn eq(&self, other: &Localized) -> bool {
        *self == other.as_str(Language::English)
    }
}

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
#[cfg(any(target_os = "macos", test))]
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

/// Parse the value line of `reg query`. A list of names stays on that line.
#[cfg(any(windows, test))]
pub(crate) fn parse_registry(output: &str) -> Option<Language> {
    let mut value = output
        .lines()
        .find_map(|line| line.split_once("REG_"))?
        .1
        .split_whitespace()
        .skip(1);
    match value.next()? {
        // InstallLanguage holds a language identifier in place of a name.
        "0419" => Some(Language::Russian),
        other => parse_locale(other),
    }
}

#[cfg(target_os = "macos")]
fn detect_settings() -> Option<Language> {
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

/// The display language chosen by the user, then the one of the machine, then
/// the one Windows was installed in. The regional format says nothing about it.
#[cfg(windows)]
fn detect_settings() -> Option<Language> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let tool = std::path::Path::new(&std::env::var_os("SystemRoot")?).join("System32\\reg.exe");
    [
        ("HKCU\\Control Panel\\Desktop", "PreferredUILanguages"),
        (
            "HKCU\\Control Panel\\Desktop\\MuiCached",
            "MachinePreferredUILanguages",
        ),
        (
            "HKLM\\SYSTEM\\CurrentControlSet\\Control\\Nls\\Language",
            "InstallLanguage",
        ),
    ]
    .into_iter()
    .find_map(|(key, value)| {
        let output = std::process::Command::new(&tool)
            .args(["query", key, "/v", value])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        parse_registry(&String::from_utf8_lossy(&output.stdout))
    })
}

#[cfg(not(any(target_os = "macos", windows)))]
fn detect_settings() -> Option<Language> {
    None
}

/// Detect the system language once without external crates. Asking the system
/// starts a process, so only the System preference does it.
pub(crate) fn detect_system() -> Language {
    static DETECTED: OnceLock<Language> = OnceLock::new();
    *DETECTED.get_or_init(|| {
        detect_from_env(|name| std::env::var(name).ok())
            .or_else(detect_settings)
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
    restore_with(ctx, folder, detect_system);
}

pub(crate) fn restore_with(ctx: &egui::Context, folder: Option<Folder>, system: fn() -> Language) {
    let preference = folder
        .as_ref()
        .and_then(load)
        .unwrap_or(LanguagePreference::System);
    let system = if preference == LanguagePreference::System {
        system()
    } else {
        Language::default()
    };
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
                if preference == LanguagePreference::System {
                    Language::configure(&ctx, preference, detect_system());
                }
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

        // The words around the value are in the language of Windows.
        for (kind, value, expected) in [
            ("REG_MULTI_SZ", "ru-RU\\0en-US", Some(Language::Russian)),
            ("REG_MULTI_SZ", "en-US\\0ru-RU", Some(Language::English)),
            ("REG_SZ", "0419", Some(Language::Russian)),
            ("REG_SZ", "0409", Some(Language::English)),
            ("REG_MULTI_SZ", "", None),
        ] {
            let output =
                format!("\r\nHKEY_CURRENT_USER\\Desktop\r\n    Name    {kind}    {value}\r\n\r\n");
            assert_eq!(parse_registry(&output), expected, "{kind} {value}");
        }
        assert_eq!(parse_registry("ERROR: no such key\r\n"), None);
        #[cfg(any(target_os = "macos", windows))]
        assert!(detect_settings().is_some(), "the system names its language");
    }

    #[test]
    fn language_preference_survives_restart_repairs_damage_and_preserves_newer_versions() {
        let temp = tempfile::tempdir().expect("settings");
        let folder = Folder::at(temp.path()).expect("folder");
        let file = temp.path().join("interface-language");

        // Fresh folder follows the system language.
        let ctx = egui::Context::default();
        restore_with(&ctx, Some(folder.clone()), || Language::Russian);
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
        restore_with(&restarted, Some(folder.clone()), || Language::Russian);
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
        restore_with(&third, Some(folder.clone()), || Language::English);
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
