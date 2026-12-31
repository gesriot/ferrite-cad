// SPDX-License-Identifier: MIT
//! Smallest unused numbered object name, shared by creation forms.
use ferritecad_document::ObjectRecord;
use ferritecad_ui::Language;

pub(crate) fn next(objects: &[ObjectRecord], prefix: &str) -> String {
    next_in(objects, prefix, Language::English)
}

pub(crate) fn next_in(objects: &[ObjectRecord], prefix: &str, lang: Language) -> String {
    let prefix = crate::language::phrases::object_prefix(lang, prefix);
    (1..)
        .map(|n| format!("{prefix} {n}"))
        .find(|name| !objects.iter().any(|o| o.name.as_ref() == Some(name)))
        .expect("a finite document has an unused name")
}
