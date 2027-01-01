// SPDX-License-Identifier: MIT
//! Display projection for diagnostics that arrive as English text. Keep the
//! original for logs, picking, retry decisions and the English window.

mod catalog;
mod labels;
use super::{Language, Localized};
use ferritecad_types::{CadError, ErrorKind};
pub(crate) use labels::{geometry, sketch};
use std::borrow::Cow;

/// A format field consumes only the span between its two literal neighbours.
/// Never substitute inside a previously inserted file or object name.
fn capture<'a>(mut pattern: &str, mut text: &'a str) -> Option<Vec<&'a str>> {
    let (start, fields) = pattern.split_once('{')?;
    text = text.strip_prefix(start)?;
    pattern = fields;
    let mut values = Vec::new();
    loop {
        let (_, rest) = pattern.split_once('}')?;
        let Some((literal, next)) = rest.split_once('{') else {
            values.push(text.strip_suffix(rest)?);
            return Some(values);
        };
        let (value, tail) = text.split_once(literal)?;
        values.push(value);
        pattern = next;
        text = tail;
    }
}

fn render(mut template: &str, values: &[&str]) -> Option<String> {
    let mut result = String::with_capacity(template.len());
    while let Some((words, rest)) = template.split_once('{') {
        let (index, tail) = rest.split_once('}')?;
        result.push_str(words);
        result.push_str(values.get(index.parse::<usize>().ok()?)?);
        template = tail;
    }
    result.push_str(template);
    Some(result)
}

fn lookup(text: &str) -> Option<Cow<'static, str>> {
    use ferritecad_jobs as jobs;
    let output = match text {
        jobs::SOURCE_IS_DESTINATION => Some("FBX"),
        jobs::STEP_EXPORT_SOURCE_IS_DESTINATION => Some("STEP"),
        jobs::STL_SOURCE_IS_DESTINATION => Some("STL"),
        jobs::DXF_EXPORT_SOURCE_IS_DESTINATION => Some("DXF"),
        jobs::STEP_SOURCE_IS_DESTINATION => {
            return Some(
                "Выберите для документа другой файл, чтобы сохранить исходный STEP.".into(),
            );
        }
        _ => None,
    };
    if let Some(format) = output {
        return Some(
            format!(
                "Для экспорта {format} выберите другой файл. Нельзя перезаписать исходный документ."
            )
            .into(),
        );
    }
    if let Ok(i) = super::ru::CATALOG.binary_search_by_key(&text, |&(key, _)| key) {
        return Some(super::ru::CATALOG[i].1.into());
    }
    if let Some(value) = ferritecad_ui::i18n::try_lookup(text) {
        return Some(value.into());
    }
    for group in catalog::GROUPS {
        for &(en, ru) in group.messages {
            if en == text && !en.contains('{') {
                return Some(ru.into());
            }
        }
    }
    // Prefer the most specific wording. For example, "reading {}" must
    // not hide the more precise "reading the recovery folder {}".
    catalog::GROUPS
        .iter()
        .flat_map(|group| group.messages)
        .filter_map(|&(en, ru)| capture(en, text).map(|fields| (ru, fields)))
        .min_by_key(|(_, fields)| fields.iter().map(|field| field.len()).sum::<usize>())
        .and_then(|(ru, fields)| render(ru, &fields))
        .map(Cow::Owned)
}

// The document renders structured Refusal quantities in the active display
// units before they reach the window. Keep the spelling and precision intact.
fn amount(text: &str) -> Option<String> {
    use ferritecad_types::Unit;
    if let Some((what, unit)) = text.rsplit_once(" in ") {
        if unit == "radians" && what == "this nonzero directed angle is too small to represent" {
            return Some("Угол слишком мал для записи в радианах".into());
        }
        if unit == Unit::Millimeter.symbol() {
            if what == "use a finite, nonnegative join gap" {
                return Some(format!(
                    "Укажите конечный неотрицательный зазор для соединения ({unit})"
                ));
            }
            if let Some(label) = lookup(what) {
                return Some(format!("{label} ({unit})"));
            }
        }
    }
    if let Some((what, tail)) = text.rsplit_once(" (")
        && let Some(symbol) = tail.strip_suffix(')')
        && [Unit::Inch, Unit::Foot, Unit::Meter, Unit::Centimeter]
            .iter()
            .any(|u| u.symbol() == symbol)
        && let Some(label) = lookup(what)
    {
        return Some(format!("{label} ({symbol})"));
    }
    if text.starts_with("a directed angle is a counter-clockwise turn ") {
        return Some("Задайте угол против часовой стрелки от −180° до 180°. Значение −180° сохраняется как 180°.".into());
    }
    if let Some((field, value)) = text.split_once(" must be positive, found ") {
        let caption = match field {
            "circle radius" => "Радиус окружности",
            "arc radius" => "Радиус дуги",
            "radius difference" => "Разность радиусов",
            "constraint distance" => "Расстояние в ограничении",
            "constraint radius" => "Радиус в ограничении",
            "extrude distance" => "Расстояние вытягивания",
            "a fillet radius" => "Радиус скругления",
            "a fillet end radius" => "Конечный радиус скругления",
            "a chamfer distance" => "Расстояние фаски",
            "pitch" => "Шаг",
            "a wall thickness" => "Толщина стенки",
            _ => return None,
        };
        return Some(format!(
            "{caption} – укажите значение больше нуля. Введено {value}"
        ));
    }
    if let Some(limit) = text.strip_prefix("draft angle must be greater than 0 and less than ") {
        return Some(format!(
            "Задайте угол уклона больше нуля и меньше {}",
            limit.replace(" degrees", "°")
        ));
    }
    if let Some(limit) = text.strip_prefix("pattern angle must be greater than 0 and at most ") {
        return Some(format!(
            "Задайте угол массива больше нуля и не больше {}",
            limit.replace(" degrees", "°")
        ));
    }
    None
}

fn dimension(name: &str) -> &'static str {
    match name {
        "length" => "длина",
        "angle" => "угол",
        _ => "безразмерное число",
    }
}

fn reason(text: &str, depth: usize) -> Option<String> {
    if depth > 8 {
        return None;
    }
    let inner = |s: &str| reason(s, depth + 1);
    if let Some((label, detail)) = text.split_once(": invalid input: ") {
        return Some(format!("{}: {}", labels::feature(label), inner(detail)?));
    }
    if let Some(what) = text.strip_suffix(" – pick a replacement") {
        return Some(format!(
            "{} – выберите замену",
            geometry(Language::Russian, what)
        ));
    }
    if let Some(what) = text.strip_prefix("cannot close the gap left by ") {
        return Some(format!(
            "Не удаётся закрыть проём после удаления граней. {}",
            geometry(Language::Russian, what)
        ));
    }
    if let Some(text) = text.strip_prefix("invalid input: ") {
        return inner(text);
    }
    if let Some(rest) = text.strip_prefix("Cannot print ") {
        // The part name can itself contain a full stop. Match the mesh
        // validator's complete sentence before splitting off the name.
        for (end, _) in rest.match_indices(". ") {
            if let Some(why) = lookup(&rest[end + 2..]) {
                return Some(format!("Не удаётся напечатать «{}». {why}", &rest[..end]));
            }
        }
    }
    if text.starts_with("this build did not link planegcs") {
        return Some(
            "В этой сборке нет решателя эскизов. Для расчёта ограничений нужна сборка с PlaneGCS."
                .into(),
        );
    }
    if let Some(rest) = text.strip_prefix("expression at byte ")
        && let Some((n, why)) = rest.split_once(": ")
    {
        return Some(format!("Ошибка в выражении (байт {n}). {}", inner(why)?));
    }
    if let Some(name) = text.strip_prefix("expression must have dimension ") {
        return Some(format!(
            "Требуемая размерность выражения – {}",
            dimension(name)
        ));
    }
    if let Some(rest) = text.strip_prefix("Sizes row ")
        && let Some((row, tail)) = rest.split_once(", column ")
        && let Some((column, why)) = tail.split_once(": ")
    {
        return Some(format!(
            "Таблица размеров, строка {row}, столбец {column}. {}",
            inner(why)?
        ));
    }
    if let Some(tail) = text.strip_prefix("Size ‘")
        && let Some((name, why)) = tail.split_once("’: ")
    {
        return Some(format!("Размер «{name}». {}", inner(why)?));
    }
    if let Some((label, why)) = text.split_once(" gives no profile: ") {
        return Some(format!("В «{label}» нет профиля. {}", inner(why)?));
    }
    if let Some(tail) = text.strip_prefix("in ")
        && let Some((name, why)) = tail.rsplit_once(", ")
    {
        return Some(format!("В «{name}» {}", inner(why)?));
    }
    if let Some((head, why)) = text.split_once(": ")
        && head.contains(" ‘")
    {
        return Some(format!("{}: {}", labels::feature(head), inner(why)?));
    }
    if let Some(value) = amount(text) {
        return Some(value);
    }
    if let Some(result) = lookup(text) {
        return Some(result.into_owned());
    }
    if let Some(why) = text.strip_suffix('.')
        && let Some(result) = inner(why)
    {
        return Some(format!("{}.", result.trim_end_matches('.')));
    }
    if let Some((subject, why)) = text.split_once(": ")
        && let Some(result) = inner(why)
    {
        let subject = labels::feature(subject);
        return Some(format!("{subject}: {result}"));
    }
    if let Some((head, tail)) = text.split_once(" · ")
        && let Some(result) = inner(tail)
    {
        return Some(format!("{head} · {result}"));
    }
    if text
        .chars()
        .next()
        .is_some_and(|ch| ('А'..='я').contains(&ch) || matches!(ch, 'ё' | 'Ё' | '«' | '⚠'))
    {
        return Some(text.to_owned());
    }
    None
}

fn category(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::Input => "Проверьте исходные данные и значения полей.",
        ErrorKind::Constraint => "Не удалось рассчитать эскиз. Проверьте ограничения.",
        ErrorKind::Topology => "Не удалось найти выбранный элемент. Выберите его заново.",
        ErrorKind::Kernel => {
            "Не удалось построить геометрию. Проверьте размеры и выбранные элементы."
        }
        ErrorKind::Rendering => "Не удалось отобразить модель.",
        ErrorKind::Io => "Не удалось прочитать или записать файл. Проверьте путь и права доступа.",
        ErrorKind::Cancellation => "Операция отменена.",
        ErrorKind::Unsupported => "В этой сборке операция недоступна.",
        _ => "Не удалось завершить операцию.",
    }
}

pub(crate) fn reader_note(lang: Language, note: &ferritecad_exchange::Diagnostic) -> String {
    use ferritecad_exchange::{Severity, Stage};
    if lang == Language::English {
        return note.to_string();
    }
    let stage = match note.stage {
        Stage::Load => "при чтении STEP",
        Stage::Transfer => "при построении геометрии STEP",
        Stage::Identity => "при определении элементов STEP",
        Stage::Validation => "при проверке тел STEP",
        _ => "при импорте STEP",
    };
    let severity = match note.severity {
        Severity::Warning => "Предупреждение",
        Severity::Fail => "Ошибка",
        _ => "Сообщение",
    };
    let subject = if note.entity.is_empty() {
        format!("{severity} {stage}")
    } else {
        format!("{severity} {stage} · {}", note.entity)
    };
    if let Some(details) = ferritecad_ui::i18n::step_validation(&note.message) {
        return format!("{subject}. {details}");
    }
    // A reader can supply free-form notes in the source file's language.
    // Retain the severity, stage and entity even for an unknown reader.
    match reason(&note.message, 0) {
        Some(text) => format!("{subject}. {text}"),
        None => subject,
    }
}

fn line(text: &str, fallback: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let prefixes = [
        ("invalid input: ", ErrorKind::Input),
        ("constraint problem: ", ErrorKind::Constraint),
        ("unresolved topology reference: ", ErrorKind::Topology),
        ("geometry kernel failure: ", ErrorKind::Kernel),
        ("rendering failure: ", ErrorKind::Rendering),
        ("unsupported: ", ErrorKind::Unsupported),
    ];
    let (body, fallback) = prefixes
        .into_iter()
        .find_map(|(prefix, kind)| text.strip_prefix(prefix).map(|body| (body, category(kind))))
        .unwrap_or((text, fallback));
    if let Some(translated) = reason(body, 0) {
        return translated;
    }
    if let Some(hint) = crate::operation::direction_refusal(Language::Russian, body) {
        return hint.to_owned();
    }
    if let Some((name, _)) = body.split_once(": ")
        && (name.contains('‘') || name.contains(" (") || name.starts_with("Эскиз "))
    {
        return format!("{}: {fallback}", labels::feature(name));
    }
    fallback.to_owned()
}

pub(crate) fn diagnostic(lang: Language, text: &str) -> Cow<'_, str> {
    if lang == Language::English || text.is_empty() {
        return text.into();
    }
    text.lines()
        .map(|s| line(s, category(ErrorKind::Input)))
        .collect::<Vec<_>>()
        .join("\n")
        .into()
}

pub(crate) fn localized(error: &CadError) -> Localized {
    let en = error.to_string();
    let ru = line(&en, category(error.kind()));
    Localized::pair(en, ru)
}

pub(crate) fn error(lang: Language, error: &CadError) -> String {
    localized(error).as_str(lang).to_owned()
}

pub(crate) fn identifiers(lang: Language, text: &str) -> String {
    if lang == Language::English {
        return text.to_owned();
    }
    text.lines()
        .map(|line| {
            if let Some((id, why)) = line.split_once(": ") {
                if let Some(cause) = why.strip_prefix("depends on ") {
                    return format!("{id}: зависит от {cause}");
                }
                return format!("{id}: {}", diagnostic(lang, why));
            }
            line.to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests;
