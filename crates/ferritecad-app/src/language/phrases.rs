// SPDX-License-Identifier: MIT
//! Whole-phrase translations with numbers, names and window-boundary messages.

use ferritecad_ui::{Language, PluralRu, plural_ru};
use std::borrow::Cow;

pub(crate) fn bodies_count(lang: Language, count: usize) -> String {
    match lang {
        Language::English => {
            if count == 1 {
                "1 body".to_owned()
            } else {
                format!("{count} bodies")
            }
        }
        Language::Russian => match plural_ru(count as u64) {
            PluralRu::One => format!("{count} тело"),
            PluralRu::Few => format!("{count} тела"),
            PluralRu::Many => format!("{count} тел"),
        },
    }
}

pub(crate) fn sketches_count(lang: Language, count: usize) -> String {
    match lang {
        Language::English => {
            if count == 1 {
                "1 sketch".to_owned()
            } else {
                format!("{count} sketches")
            }
        }
        Language::Russian => match plural_ru(count as u64) {
            PluralRu::One => format!("{count} эскиз"),
            PluralRu::Few => format!("{count} эскиза"),
            PluralRu::Many => format!("{count} эскизов"),
        },
    }
}

pub(crate) fn unbuilt_features(lang: Language, count: usize) -> String {
    match lang {
        Language::English => match count {
            1 => "1 feature does not build".to_owned(),
            n => format!("{n} features do not build"),
        },
        Language::Russian => match plural_ru(count as u64) {
            PluralRu::One => format!("{count} операция не строится"),
            PluralRu::Few => format!("{count} операции не строятся"),
            PluralRu::Many => format!("{count} операций не строятся"),
        },
    }
}

pub(crate) fn show_group_commands(lang: Language, title: &str) -> String {
    match lang {
        Language::English => format!("Show {title} commands"),
        Language::Russian => format!("Показать команды группы «{title}»"),
    }
}

pub(crate) fn close_tab(lang: Language, name: &str) -> String {
    match lang {
        Language::English => format!("Close {name}"),
        Language::Russian => format!("Закрыть «{name}»"),
    }
}

pub(crate) fn body_target(lang: Language, name: &str) -> String {
    match lang {
        Language::English => format!("Body {name}"),
        Language::Russian => format!("Тело {name}"),
    }
}

pub(crate) fn consumed_by(lang: Language, name: &str) -> String {
    match lang {
        Language::English => format!("Consumed by {name}"),
        Language::Russian => format!("Использовано в «{name}»"),
    }
}

pub(crate) fn opening_progress(lang: Language, file: &str, fraction: f32) -> String {
    let pct = fraction * 100.0;
    match lang {
        Language::English => format!("Opening {file}… {pct:.0}%"),
        Language::Russian => format!("Открытие {file}… {pct:.0}%"),
    }
}

pub(crate) fn could_not_open(lang: Language, file: &str, message: &str) -> String {
    match lang {
        Language::English => format!("Could not open {file}: {message}"),
        Language::Russian => format!("Не удалось открыть {file}: {message}"),
    }
}

pub(crate) fn elapsed_seconds(lang: Language, text: &str, seconds: u64) -> String {
    match lang {
        Language::English => format!("{text} {seconds} s"),
        Language::Russian => format!("{text} {seconds} с"),
    }
}

pub(crate) fn grid_step(lang: Language, step: f32, unit: ferritecad_types::Unit) -> String {
    match lang {
        Language::English => format!("Grid  {step} {unit}"),
        Language::Russian => format!("Сетка  {step} {unit}"),
    }
}

pub(crate) fn reader_notes(lang: Language, count: usize) -> String {
    match lang {
        Language::English => format!("Reader notes ({count})"),
        Language::Russian => format!("Замечания чтения ({count})"),
    }
}

pub(crate) fn step_parts_summary(lang: Language, total: usize, available: usize) -> String {
    match lang {
        Language::English => format!("Parts: {total} · Available: {available}"),
        Language::Russian => format!("Деталей: {total} · Доступно: {available}"),
    }
}

pub(crate) fn cannot_delete(lang: Language, name: &str) -> String {
    match lang {
        Language::English => format!("Cannot delete {name}"),
        Language::Russian => format!("Нельзя удалить «{name}»"),
    }
}

pub(crate) fn delete_objects_question(lang: Language, count: usize) -> String {
    match lang {
        Language::English => {
            if count == 1 {
                "Delete 1 object?".to_owned()
            } else {
                format!("Delete {count} objects?")
            }
        }
        Language::Russian => match plural_ru(count as u64) {
            PluralRu::One => format!("Удалить {count} объект?"),
            PluralRu::Few => format!("Удалить {count} объекта?"),
            PluralRu::Many => format!("Удалить {count} объектов?"),
        },
    }
}

pub(crate) fn spline_tool_refusal(lang: Language, tool: &str) -> String {
    match lang {
        Language::English => {
            format!("{tool} cannot use a spline. Clear the selection to edit other curves.")
        }
        Language::Russian => format!(
            "Инструмент «{tool}» не работает со сплайном. Снимите выделение, чтобы править другие кривые."
        ),
    }
}

pub(crate) fn drawing_progress(lang: Language, checking: bool, percent: usize) -> String {
    match (lang, checking) {
        (Language::English, true) => format!("Checking placement… {percent}%"),
        (Language::English, false) => format!("Building drawing… {percent}%"),
        (Language::Russian, true) => format!("Проверка размещения… {percent}%"),
        (Language::Russian, false) => format!("Построение чертежа… {percent}%"),
    }
}

/// Display name for a document tab, translating generated Untitled / recovered labels
/// without changing stored document or session identifiers.
pub(crate) fn display_tab_name(lang: Language, name: &str) -> Cow<'_, str> {
    if lang == Language::English {
        return Cow::Borrowed(name);
    }
    if let Some(base) = name.strip_suffix(" (recovered)") {
        let base = display_tab_name(lang, base);
        return Cow::Owned(format!("{base} (восстановлен)"));
    }
    if name == "Untitled" {
        return Cow::Borrowed("Без имени");
    }
    if let Some(rest) = name.strip_prefix("Untitled ")
        && !rest.is_empty()
        && rest.bytes().all(|b| b.is_ascii_digit())
    {
        return Cow::Owned(format!("Без имени {rest}"));
    }
    Cow::Borrowed(name)
}

/// Translate `Snapshot::contents` (`"1 body, 2 sketches · Last"`) at the window boundary.
pub(crate) fn translate_contents<'a>(lang: Language, contents: &'a str) -> Cow<'a, str> {
    if lang == Language::English {
        return Cow::Borrowed(contents);
    }
    if contents == "Contents unavailable" {
        return Cow::Borrowed("Содержимое недоступно");
    }
    let Some((counts, last)) = contents.split_once(" · ") else {
        return Cow::Borrowed(contents);
    };
    let Some((bodies_part, sketches_part)) = counts.split_once(", ") else {
        return Cow::Borrowed(contents);
    };
    let parse_count = |part: &str, singular: &str, plural: &str| -> Option<usize> {
        let (num, word) = part.split_once(' ')?;
        (word == singular || word == plural)
            .then(|| num.parse().ok())
            .flatten()
    };
    let Some(bodies) = parse_count(bodies_part, "body", "bodies") else {
        return Cow::Borrowed(contents);
    };
    let Some(sketches) = parse_count(sketches_part, "sketch", "sketches") else {
        return Cow::Borrowed(contents);
    };
    let last = if last == "No operations" {
        "Нет операций"
    } else {
        last
    };
    Cow::Owned(format!(
        "{}, {} · {last}",
        bodies_count(lang, bodies),
        sketches_count(lang, sketches)
    ))
}

pub(crate) fn tab_description(lang: Language, contents: &str, short_date: &str) -> String {
    match lang {
        Language::English => format!("{contents} · Loaded {short_date}"),
        Language::Russian => format!(
            "{} · Загружен {short_date}",
            translate_contents(lang, contents)
        ),
    }
}

/// Translate model tree row name annotations (` · rolled back`, ` · not shown`) while
/// leaving stored object names unchanged.
pub(crate) fn model_tree_name<'a>(lang: Language, name: &'a str) -> Cow<'a, str> {
    if lang == Language::English {
        return Cow::Borrowed(name);
    }
    if let Some(base) = name.strip_suffix(" · rolled back") {
        return Cow::Owned(format!("{base} · откат"));
    }
    if let Some(base) = name.strip_suffix(" · not shown") {
        return Cow::Owned(format!("{base} · скрыто"));
    }
    if let Some(base) = name.strip_suffix(" · source changed") {
        return Cow::Owned(format!(
            "{} · исходник изменился",
            model_tree_name(lang, base)
        ));
    }
    if let Some(base) = name.strip_suffix(" · hidden") {
        return Cow::Owned(format!("{} · скрыт", model_tree_name(lang, base)));
    }
    Cow::Borrowed(name)
}

/// Translate standard model tree notes generated by `ferritecad-document` at the window boundary.
pub(crate) fn model_tree_note<'a>(lang: Language, note: &'a str) -> Cow<'a, str> {
    if lang == Language::English {
        return Cow::Borrowed(match note {
            "Profile reference; also listed in Objects" => "Profile reference",
            "Path reference, also listed in Objects" => "Path reference",
            other => other,
        });
    }
    if let Some((head, tail)) = note.split_once("; ")
        && let Some((count_str, word)) = head.split_once(' ')
        && (word == "solid" || word == "solids")
        && let Ok(count) = count_str.parse::<u32>()
    {
        return Cow::Owned(format!(
            "{}; {}",
            ferritecad_ui::i18n::solids_count(lang, count),
            model_tree_note(lang, tail)
        ));
    }
    if let Some(rest) = note.strip_prefix("Rolled back to ")
        && let Some((target, reason)) = rest.split_once(" because of ")
    {
        return Cow::Owned(format!("Откат к «{target}» из-за «{reason}»"));
    }
    match note {
        "Body history references" => return Cow::Borrowed("История операций тела"),
        "History reference" => return Cow::Borrowed("Операция в истории"),
        "Profile reference; also listed in Objects" | "Profile reference" => {
            return Cow::Borrowed("Профиль эскиза");
        }
        "Path reference, also listed in Objects" | "Path reference" => {
            return Cow::Borrowed("Траектория эскиза");
        }
        "Stored object; references do not imply ownership" => {
            return Cow::Borrowed("Объект документа");
        }
        "Imported source; definitions and visibility remain in the viewport inspector" => {
            return Cow::Borrowed(
                "Импортированный источник; видимость объектов настраивается в панели справа",
            );
        }
        "History cycle; see Objects" => {
            return Cow::Borrowed("Цикл в истории; проверьте другие объекты");
        }
        "Branched history; see Objects and dependencies" => {
            return Cow::Borrowed("Ветвление истории; проверьте другие объекты и зависимости");
        }
        _ => {}
    }
    if let Some(rest) = note.strip_prefix("Failed: ") {
        return Cow::Owned(format!("Ошибка: {rest}"));
    }
    if let Some((left, right)) = note.split_once(", ")
        && let Some((inst_str, inst_word)) = left.split_once(' ')
        && (inst_word == "instance" || inst_word == "instances")
        && let Some((mate_str, mate_word)) = right.split_once(' ')
        && (mate_word == "mate" || mate_word == "mates")
        && let (Ok(insts), Ok(mates)) = (inst_str.parse::<u64>(), mate_str.parse::<u64>())
    {
        let inst_label = match plural_ru(insts) {
            PluralRu::One => format!("{insts} экземпляр"),
            PluralRu::Few => format!("{insts} экземпляра"),
            PluralRu::Many => format!("{insts} экземпляров"),
        };
        let mate_label = match plural_ru(mates) {
            PluralRu::One => format!("{mates} сопряжение"),
            PluralRu::Few => format!("{mates} сопряжения"),
            PluralRu::Many => format!("{mates} сопряжений"),
        };
        return Cow::Owned(format!("{inst_label}, {mate_label}"));
    }
    if let Some((comp, rest)) = note.split_once(" · ") {
        if rest == "Grounded (0 DOF)" {
            return Cow::Owned(format!("{comp} · Закреплён (0 ст. своб.)"));
        }
        if let Some(dof_str) = rest.strip_suffix(" DOF")
            && dof_str.parse::<u8>().is_ok()
        {
            return Cow::Owned(format!("{comp} · {dof_str} ст. своб."));
        }
        let ru_kind = match comp {
            "Rigid" => Some("Жёсткое"),
            "Revolute" => Some("Вращательное"),
            "Slider" => Some("Поступательное"),
            "Cylindrical" => Some("Цилиндрическое"),
            "Planar" => Some("Плоское"),
            _ => None,
        };
        if let Some(ru_kind) = ru_kind {
            return Cow::Owned(format!("{ru_kind} · {rest}"));
        }
    }
    if let Some(rest) = note.strip_prefix("Missing history reference ") {
        return Cow::Owned(format!("Отсутствует ссылка истории {rest}"));
    }
    if let Some(rest) = note.strip_prefix("Shows the result of ")
        && let Some((name, tail)) = rest.split_once("; ")
        && let Some(count_str) = tail.split_whitespace().next()
        && let Ok(count) = count_str.parse::<u64>()
    {
        return Cow::Owned(match plural_ru(count) {
            PluralRu::One => {
                format!("Показан результат «{name}»; {count} следующая операция скрыта.")
            }
            PluralRu::Few => {
                format!("Показан результат «{name}»; {count} следующие операции скрыты.")
            }
            PluralRu::Many => {
                format!("Показан результат «{name}»; {count} следующих операций скрыто.")
            }
        });
    }
    Cow::Borrowed(note)
}

/// Translate known session and activity status messages at display time so live
/// language switching updates the status bar immediately.
pub(crate) fn translate_status<'a>(lang: Language, text: &'a str) -> Cow<'a, str> {
    if lang == Language::English || text.is_empty() {
        return Cow::Borrowed(text);
    }
    match text {
        "Ready" => return Cow::Borrowed("Готово"),
        "No document" => return Cow::Borrowed("Нет документа"),
        "Applying the change…" => return Cow::Borrowed("Применение изменения…"),
        "Applied. Undo is available; Save writes the file." => {
            return Cow::Borrowed("Применено. Изменение можно отменить; «Сохранить» запишет файл.");
        }
        "Checkpoint created. It is kept in the document when you save; Undo removes it." => {
            return Cow::Borrowed(
                "Контрольная точка создана. Она сохранится вместе с документом; «Отменить» удалит её.",
            );
        }
        "Checkpoint restored as the working model. Undo returns to the previous one; Save writes the file." =>
        {
            return Cow::Borrowed(
                "Контрольная точка восстановлена как рабочая модель. «Отменить» вернёт прежнюю; «Сохранить» запишет файл.",
            );
        }
        "Checkpoint deleted from the working document. Undo brings it back; Save writes the file." =>
        {
            return Cow::Borrowed(
                "Контрольная точка удалена из рабочего документа. «Отменить» вернёт её; «Сохранить» запишет файл.",
            );
        }
        "Undoing…" => return Cow::Borrowed("Отмена изменения…"),
        "Redoing…" => return Cow::Borrowed("Возврат изменения…"),
        "Undone." => return Cow::Borrowed("Отменено."),
        "Redone." => return Cow::Borrowed("Возвращено."),
        "Saving…" => return Cow::Borrowed("Сохранение…"),
        "Stopping…" => return Cow::Borrowed("Остановка…"),
        "Cancelled; nothing was changed." => {
            return Cow::Borrowed("Отменено; ничего не изменилось.");
        }
        "No change: the model is already like that." => {
            return Cow::Borrowed("Без изменений: модель уже в этом состоянии.");
        }
        "Recovery cancelled; the copy is kept." => {
            return Cow::Borrowed("Восстановление отменено; копия сохранена.");
        }
        "Switching tabs cancelled; this document stays." => {
            return Cow::Borrowed("Переключение вкладок отменено; открыт текущий документ.");
        }
        "The open form was made on another version of this document; it cannot be applied. Cancel it and open it again." =>
        {
            return Cow::Borrowed(
                "Открытая форма относится к другой версии документа и не может быть применена. Отмените её и откройте снова.",
            );
        }
        "Wait for the current operation to finish." => {
            return Cow::Borrowed("Дождитесь завершения текущей операции.");
        }
        "Finish the current operation, New, dialog or gesture before editing." => {
            return Cow::Borrowed(
                "Сначала завершите текущую операцию, создание, диалог или перетаскивание.",
            );
        }
        "Apply or Cancel the open form before opening another editor." => {
            return Cow::Borrowed("Примените или отмените открытую форму перед новым действием.");
        }
        "Delete or Cancel the pending deletion before another command." => {
            return Cow::Borrowed("Подтвердите или отмените удаление перед другой командой.");
        }
        _ => {}
    }
    if let Some(reason) = text.strip_prefix("Not saved: ") {
        return match reason {
            "another program is using the file, or it is protected. Close it there or use Save As." => {
                Cow::Borrowed(
                    "Не сохранено: файл занят другой программой или защищён. Закройте его там или выберите «Сохранить как».",
                )
            }
            "the disk is full." => Cow::Borrowed("Не сохранено: на диске нет места."),
            other => Cow::Owned(format!("Не сохранено: {other}")),
        };
    }
    if let Some(name) = text
        .strip_prefix("Saved ")
        .and_then(|s| s.strip_suffix('.'))
    {
        return Cow::Owned(format!("Сохранено: {}.", display_tab_name(lang, name)));
    }
    if let Some(name) = text
        .strip_prefix("Showing ")
        .and_then(|s| s.strip_suffix('…'))
    {
        return Cow::Owned(format!("Переключение на {}…", display_tab_name(lang, name)));
    }
    Cow::Borrowed(text)
}

/// Translate refusal messages produced by shared validation helpers at display time.
pub(crate) fn translate_refusal<'a>(lang: Language, text: &'a str) -> Cow<'a, str> {
    if lang == Language::English || text.is_empty() {
        return Cow::Borrowed(text);
    }
    if let Ok(index) = crate::language::ru::CATALOG.binary_search_by_key(&text, |&(k, _)| k) {
        return Cow::Borrowed(crate::language::ru::CATALOG[index].1);
    }
    if let Some((label, reason)) = text.split_once(" gives no profile: ") {
        return Cow::Owned(format!("{label}: нет подходящего профиля ({reason})"));
    }
    if let Some(label) = text
        .strip_prefix("Repair ")
        .and_then(|s| s.strip_suffix(" with Edit sketch first: it has no accepted drawing."))
    {
        return Cow::Owned(format!(
            "Сначала исправьте «{label}» командой «Правка эскиза»: его контур не построен."
        ));
    }
    if let Some((prefix, reason)) = text.split_once(" · ") {
        let translated = translate_refusal(lang, reason);
        if translated.as_ref() != reason {
            return Cow::Owned(format!("{prefix} · {translated}"));
        }
    }
    Cow::Borrowed(text)
}

pub(crate) fn checkpoint_usage(
    lang: Language,
    count: usize,
    max_count: usize,
    mib: f64,
    max_mib: f64,
) -> String {
    match lang {
        Language::English => format!(
            "{count} of {max_count} checkpoints, {mib:.1} of {max_mib:.0} MiB. Saved with the document."
        ),
        Language::Russian => format!(
            "Контрольных точек: {count} из {max_count}, {mib:.1} из {max_mib:.0} МиБ. Сохраняются с документом."
        ),
    }
}

pub(crate) fn checkpoint_name_refusal(lang: Language, max_chars: usize) -> String {
    match lang {
        Language::English => {
            format!("Type a name of 1 to {max_chars} characters, without tabs or line breaks.")
        }
        Language::Russian => {
            format!("Введите имя от 1 до {max_chars} символов без табуляции и переносов строк.")
        }
    }
}

pub(crate) fn checkpoint_limit_refusal(lang: Language, max_count: usize) -> String {
    match lang {
        Language::English => {
            format!("This document keeps at most {max_count} checkpoints; delete one first.")
        }
        Language::Russian => {
            format!("Документ хранит не более {max_count} контрольных точек; сначала удалите одну.")
        }
    }
}

pub(crate) fn density_label(lang: Language, symbol: &str) -> String {
    match lang {
        Language::English => format!("Density ({symbol})"),
        Language::Russian => format!("Плотность ({symbol})"),
    }
}

/// Default prefix for newly created objects in the active window language.
pub(crate) fn object_prefix(lang: Language, prefix: &str) -> &str {
    if lang == Language::English {
        return prefix;
    }
    match prefix {
        "Sketch" => "Эскиз",
        "Plane" => "Плоскость",
        "Axis" => "Ось",
        "Point" => "Точка",
        "Body" => "Тело",
        "Extrude" => "Вытягивание",
        "Revolve" => "Вращение",
        "Sweep" => "По пути",
        "Loft" => "По сечениям",
        "Helix" => "Спираль",
        "Rib" => "Ребро",
        "Boss" => "Стойка",
        "Hole" => "Отверстие",
        "Pipe" => "Труба",
        "Combine" => "Булева операция",
        "Move" => "Сдвиг",
        "Copy" => "Копия",
        "Scale" => "Масштаб",
        "Split" => "Разделение",
        "Keep solids" => "Выбор частей",
        other => other,
    }
}

pub(crate) fn close_form_will_close(
    lang: Language,
    form: &str,
    document: Option<&str>,
) -> String {
    match (lang, document) {
        (Language::English, None) => format!("The {form} form will close without applying."),
        (Language::English, Some(doc)) => {
            format!("The {form} form in {doc} will close without applying.")
        }
        (Language::Russian, None) => format!("Форма «{form}» будет закрыта без применения."),
        (Language::Russian, Some(doc)) => {
            format!("Форма «{form}» ({doc}) будет закрыта без применения.")
        }
    }
}

pub(crate) fn close_new_document_will_close(lang: Language) -> String {
    match lang {
        Language::English => {
            "The New document form will close without creating a document.".to_owned()
        }
        Language::Russian => {
            "Форма «Новый документ» будет закрыта без создания документа.".to_owned()
        }
    }
}

pub(crate) fn close_drawing_window_will_close(lang: Language) -> String {
    match lang {
        Language::English => "The Drawing window will close without creating a sheet.".to_owned(),
        Language::Russian => "Окно «Чертёж» будет закрыто без создания листа.".to_owned(),
    }
}

pub(crate) fn close_new_sheet_will_close(lang: Language, document: Option<&str>) -> String {
    match (lang, document) {
        (Language::English, None) => "The new drawing sheet will close without saving.".to_owned(),
        (Language::English, Some(doc)) => {
            format!("The new drawing sheet in {doc} will close without saving.")
        }
        (Language::Russian, None) => "Новый лист чертежа будет закрыт без сохранения.".to_owned(),
        (Language::Russian, Some(doc)) => {
            format!("Новый лист чертежа ({doc}) будет закрыт без сохранения.")
        }
    }
}

pub(crate) fn close_drawing_sheet_will_close(lang: Language, document: Option<&str>) -> String {
    match (lang, document) {
        (Language::English, None) => {
            "Changes on the drawing sheet will close without applying.".to_owned()
        }
        (Language::English, Some(doc)) => {
            format!("Changes on the drawing sheet in {doc} will close without applying.")
        }
        (Language::Russian, None) => {
            "Изменения на листе чертежа будут закрыты без применения.".to_owned()
        }
        (Language::Russian, Some(doc)) => {
            format!("Изменения на листе чертежа ({doc}) будут закрыты без применения.")
        }
    }
}

pub(crate) fn close_operation_running(lang: Language, operation: &str) -> String {
    match lang {
        Language::English => format!("Operation \"{operation}\" is running."),
        Language::Russian => format!("Идёт операция «{operation}»."),
    }
}

pub(crate) fn close_operation_failed(lang: Language, operation: &str, detail: &str) -> String {
    match lang {
        Language::English => format!("Operation \"{operation}\" failed: {detail}"),
        Language::Russian => format!("Операция «{operation}» завершилась с ошибкой: {detail}"),
    }
}

pub(crate) fn close_saving_status(
    lang: Language,
    document: &str,
    progress: Option<(usize, usize)>,
) -> String {
    match (lang, progress) {
        (Language::English, Some((current, total))) if total > 1 => {
            format!("Saving {document} ({current} of {total})… closing when done.")
        }
        (Language::English, _) => format!("Saving {document}… closing when done."),
        (Language::Russian, Some((current, total))) if total > 1 => {
            format!("Сохранение «{document}» ({current} из {total})… окно закроется после завершения.")
        }
        (Language::Russian, _) => {
            format!("Сохранение «{document}»… окно закроется после завершения.")
        }
    }
}

pub(crate) fn close_save_failed(
    lang: Language,
    document: &str,
    kind: ferritecad_jobs::SaveFailureKind,
    detail: &str,
) -> String {
    use ferritecad_jobs::SaveFailureKind;
    match (lang, kind) {
        (Language::English, SaveFailureKind::Conflict(_)) => format!(
            "Could not save {document}: the file changed on disk since it was opened. Use Save As to keep your work."
        ),
        (Language::Russian, SaveFailureKind::Conflict(_)) => format!(
            "Не удалось сохранить «{document}»: файл на диске изменился после открытия. Используйте «Сохранить как…», чтобы не потерять работу."
        ),
        (Language::English, SaveFailureKind::Busy) => {
            format!("Could not save {document}: the file is busy in another process. Try again.")
        }
        (Language::Russian, SaveFailureKind::Busy) => {
            format!("Не удалось сохранить «{document}»: файл занят другим процессом. Попробуйте снова.")
        }
        (Language::English, SaveFailureKind::Occupied) => {
            format!("Could not save {document}: a file already exists at that path.")
        }
        (Language::Russian, SaveFailureKind::Occupied) => {
            format!("Не удалось сохранить «{document}»: по этому пути уже есть файл.")
        }
        (Language::English, SaveFailureKind::Unwritable) => format!(
            "Could not save {document}: the file is read-only or cannot be replaced."
        ),
        (Language::Russian, SaveFailureKind::Unwritable) => format!(
            "Не удалось сохранить «{document}»: файл доступен только для чтения или не может быть заменён."
        ),
        (Language::English, SaveFailureKind::Cancelled) => {
            format!("Saving {document} was cancelled.")
        }
        (Language::Russian, SaveFailureKind::Cancelled) => {
            format!("Сохранение «{document}» отменено.")
        }
        (Language::English, SaveFailureKind::Failed) => {
            format!("Could not save {document}: {detail}")
        }
        (Language::Russian, SaveFailureKind::Failed) => {
            format!("Не удалось сохранить «{document}»: {detail}")
        }
    }
}

pub(crate) fn close_last_tabs_failed(lang: Language, detail: &str) -> String {
    match lang {
        Language::English => format!(
            "Could not save the list of open tabs: {detail}. Choose Close to exit anyway."
        ),
        Language::Russian => format!(
            "Не удалось сохранить список открытых вкладок: {detail}. Нажмите «Закрыть», чтобы выйти всё равно."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_number_phrases_decline_correctly() {
        for (n, body, unbuilt, delete) in [
            (0, "0 тел", "0 операций не строятся", "Удалить 0 объектов?"),
            (1, "1 тело", "1 операция не строится", "Удалить 1 объект?"),
            (2, "2 тела", "2 операции не строятся", "Удалить 2 объекта?"),
            (4, "4 тела", "4 операции не строятся", "Удалить 4 объекта?"),
            (5, "5 тел", "5 операций не строятся", "Удалить 5 объектов?"),
            (
                11,
                "11 тел",
                "11 операций не строятся",
                "Удалить 11 объектов?",
            ),
            (
                14,
                "14 тел",
                "14 операций не строятся",
                "Удалить 14 объектов?",
            ),
            (
                21,
                "21 тело",
                "21 операция не строится",
                "Удалить 21 объект?",
            ),
            (
                22,
                "22 тела",
                "22 операции не строятся",
                "Удалить 22 объекта?",
            ),
            (
                25,
                "25 тел",
                "25 операций не строятся",
                "Удалить 25 объектов?",
            ),
        ] {
            assert_eq!(bodies_count(Language::Russian, n), body);
            assert_eq!(unbuilt_features(Language::Russian, n), unbuilt);
            assert_eq!(delete_objects_question(Language::Russian, n), delete);
        }
    }

    #[test]
    fn boundary_translators_handle_tabs_contents_and_tree_notes() {
        assert_eq!(
            display_tab_name(Language::Russian, "Untitled 3"),
            "Без имени 3"
        );
        assert_eq!(
            display_tab_name(Language::Russian, "Untitled (recovered)"),
            "Без имени (восстановлен)"
        );
        assert_eq!(
            display_tab_name(Language::Russian, "plate.fcad"),
            "plate.fcad"
        );
        assert_eq!(
            translate_contents(Language::Russian, "1 body, 2 sketches · No operations"),
            "1 тело, 2 эскиза · Нет операций"
        );
        assert_eq!(
            translate_contents(Language::Russian, "5 bodies, 1 sketch · Вытягивание 1"),
            "5 тел, 1 эскиз · Вытягивание 1"
        );
        assert_eq!(
            model_tree_note(
                Language::Russian,
                "Shows the result of Extrude 1; 2 later features are not shown."
            ),
            "Показан результат «Extrude 1»; 2 следующие операции скрыты."
        );
        assert_eq!(
            model_tree_name(Language::Russian, "Body 1 · rolled back"),
            "Body 1 · откат"
        );
        assert_eq!(
            model_tree_name(Language::Russian, "Screw 1 · hidden · source changed"),
            "Screw 1 · скрыт · исходник изменился"
        );
        assert_eq!(
            model_tree_note(Language::Russian, "2 instances, 1 mate"),
            "2 экземпляра, 1 сопряжение"
        );
        assert_eq!(
            model_tree_note(Language::Russian, "Box · Grounded (0 DOF)"),
            "Box · Закреплён (0 ст. своб.)"
        );
        assert_eq!(
            model_tree_note(Language::Russian, "Lid · 1 DOF"),
            "Lid · 1 ст. своб."
        );
        assert_eq!(
            model_tree_note(Language::Russian, "Revolute · Frame – Door"),
            "Вращательное · Frame – Door"
        );
    }
}
