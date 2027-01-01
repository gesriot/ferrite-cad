// SPDX-License-Identifier: MIT
//! Whole-phrase translations with numbers, names and window-boundary messages.

use ferritecad_document::{SketchPattern, SketchUnits, SnapDimensions};
use ferritecad_eval::{MassProperties, ProfileMark};
use ferritecad_jobs::{basic_shapes::Shape, outline::Report as OutlineReport};
use ferritecad_types::{Material, Unit};
use ferritecad_ui::{Language, PluralRu, plural_ru};
use std::borrow::Cow;

pub(crate) fn stl_bodies_files(lang: Language, bodies: usize, files: usize) -> String {
    match lang {
        Language::English => format!("{bodies} bodies · {files} files"),
        Language::Russian => {
            let files_word = match plural_ru(files as u64) {
                PluralRu::One => "файл",
                PluralRu::Few => "файла",
                PluralRu::Many => "файлов",
            };
            format!("{} · {files} {files_word}", bodies_count(lang, bodies))
        }
    }
}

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

pub(crate) fn consumed_in_tree_name(lang: Language, base: &str, names: &str) -> String {
    match lang {
        Language::English => format!("{base} · in {names}"),
        Language::Russian => format!("{base} · в {names}"),
    }
}

pub(crate) fn consumed_in_tree_note(lang: Language, names: &str) -> String {
    match lang {
        Language::English => format!("Consumed by {names}. Select the body to go to Combine."),
        Language::Russian => {
            format!("Использовано в «{names}». Выберите тело, чтобы перейти к булевой операции.")
        }
    }
}

pub(crate) fn constraint_conflict_note(lang: Language, summary: &str) -> String {
    match lang {
        Language::English => format!("Constraint conflict: {summary}"),
        Language::Russian => format!("Конфликт ограничений: {summary}"),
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
    let message = super::messages::diagnostic(lang, message);
    match lang {
        Language::English => format!("Could not open {file}: {message}"),
        Language::Russian => format!("Не удалось открыть {file}: {message}"),
    }
}

pub(crate) fn saved_document(lang: Language, name: &str) -> String {
    match lang {
        Language::English => format!("Saved {name}."),
        Language::Russian => format!("Сохранено: {}.", display_tab_name(lang, name)),
    }
}

pub(crate) fn showing_tab(lang: Language, name: &str) -> String {
    match lang {
        Language::English => format!("Showing {name}…"),
        Language::Russian => format!("Переключение на {}…", display_tab_name(lang, name)),
    }
}

pub(crate) fn tab_not_closed(lang: Language, error: &str) -> String {
    let error = super::messages::diagnostic(lang, error);
    match lang {
        Language::English => format!("The tab was not closed: {error}"),
        Language::Russian => format!("Вкладка не закрыта: {error}"),
    }
}

pub(crate) fn elapsed_seconds(lang: Language, text: &str, seconds: u64) -> String {
    match lang {
        Language::English => format!("{text} {seconds} s"),
        Language::Russian => format!("{text} {seconds} с"),
    }
}

pub(crate) fn grid_step(lang: Language, step: f32, unit: Unit) -> String {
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

pub(crate) fn closed_cut_warning(lang: Language, name: &str) -> String {
    match lang {
        Language::English => format!(
            "⚠ {name} no longer opens to the outside. The cut now forms a closed cavity. Check the sketch plane and depth."
        ),
        Language::Russian => format!(
            "⚠ «{name}» больше не выходит наружу. Вырез образует замкнутую полость. Проверьте плоскость эскиза и глубину."
        ),
    }
}

/// Translate model tree row name annotations (` · rolled back`, ` · not shown`, ` · suppressed`)
/// generated by `ferritecad-document` and `ferritecad-scene` while leaving stored object names unchanged.
pub(crate) fn model_tree_name<'a>(lang: Language, name: &'a str) -> Cow<'a, str> {
    if lang == Language::English {
        return Cow::Borrowed(name);
    }
    if let Some(base) = name.strip_suffix(" · suppressed") {
        return Cow::Owned(format!("{} · отключено", model_tree_name(lang, base)));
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

/// Translate standard model tree notes generated by `ferritecad-document` and `ferritecad-scene`
/// at the window boundary.
pub(crate) fn model_tree_note<'a>(lang: Language, note: &'a str) -> Cow<'a, str> {
    if lang == Language::English {
        return Cow::Borrowed(match note {
            "Profile reference; also listed in Objects" => "Profile reference",
            "Path reference, also listed in Objects" => "Path reference",
            other => other,
        });
    }
    if let Some(rest) = note.strip_prefix("History unavailable: ")
        && let Some((reason, tail)) = rest.split_once(". ")
    {
        return Cow::Owned(format!(
            "История недоступна: {}. {}",
            super::messages::diagnostic(lang, reason).trim_end_matches('.'),
            model_tree_note(lang, tail)
        ));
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
        if target == "no built feature" {
            return Cow::Owned(format!("Откат до исходного состояния из-за «{reason}»"));
        }
        return Cow::Owned(format!("Откат к «{target}» из-за «{reason}»"));
    }
    if let Some(cause) = note.strip_prefix("not built: depends on ") {
        return Cow::Owned(format!("не построено: зависит от «{cause}»"));
    }
    if let Some(reason) = note.strip_prefix("Failed: ") {
        return Cow::Owned(format!(
            "Ошибка: {}",
            super::messages::diagnostic(lang, reason)
        ));
    }
    match note {
        "Suppressed; passes through the predecessor result" => {
            return Cow::Borrowed("Отключено; передаётся результат предыдущей операции");
        }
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
    if let Some((comp, rest)) = note.rsplit_once(" · ") {
        if rest == "6 DOF (ungrounded)" {
            return Cow::Owned(format!("{comp} · 6 ст. своб. (не закреплён)"));
        }
        if matches!(rest, "Grounded" | "Grounded (0 DOF)") {
            return Cow::Owned(format!("{comp} · Закреплён (0 ст. своб.)"));
        }
        if let Some(dof_str) = rest.strip_suffix(" DOF")
            && dof_str.parse::<u8>().is_ok()
        {
            return Cow::Owned(format!("{comp} · {dof_str} ст. своб."));
        }
    }
    if let Some((comp, rest)) = note.split_once(" · ") {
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

pub(crate) fn checkpoint_list_error(lang: Language, error: &str) -> String {
    let error = super::messages::diagnostic(lang, error);
    match lang {
        Language::English => format!("The checkpoint list cannot be read: {error}"),
        Language::Russian => format!("Не удалось прочитать список контрольных точек: {error}"),
    }
}

pub(crate) fn density_label(lang: Language, symbol: &str) -> String {
    match lang {
        Language::English => format!("Density ({symbol})"),
        Language::Russian => format!("Плотность ({symbol})"),
    }
}

pub(crate) fn material_description(lang: Language, material: &Material, length: Unit) -> String {
    if lang == Language::English {
        return material.description(length);
    }
    let name = match material.name() {
        "Aluminium" => "Алюминий",
        "Steel" => "Сталь",
        "Copper" => "Медь",
        "Brass" => "Латунь",
        other => other,
    };
    let (unit, factor) = Material::density_unit(length);
    let density = material.density_kg_m3() / factor;
    let number = if density < 0.000001 {
        format!("{density:e}")
    } else {
        format!("{density:.8}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    };
    format!("{name} · {number} {unit}")
}

pub(crate) fn mass_properties_description(
    lang: Language,
    props: MassProperties,
    unit: Unit,
) -> String {
    if lang == Language::English {
        return props.description(unit);
    }
    fn number(x: f64) -> String {
        if x == 0. {
            return "0".into();
        }
        if !(1e-5..1e7).contains(&x.abs()) {
            return format!("{x:.5e}");
        }
        format!("{x:.7}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .into()
    }
    let length = unit.per_base_unit();
    let (weight, kg) = if matches!(unit, Unit::Inch | Unit::Foot) {
        ("lb", 0.45359237)
    } else {
        ("kg", 1.)
    };
    let xyz = props.centre_mm.map(|v| number(v / length)).join(", ");
    let moments = props
        .moments_kg_mm2
        .map(|v| number(v / (kg * length * length)))
        .join(", ");
    format!(
        "Масса {} {weight}\nЦентр масс (X, Y, Z)\n{xyz} {unit}\nМоменты инерции (X, Y, Z)\n{moments} {weight}·{unit}²",
        number(props.mass_kg / kg)
    )
}

pub(crate) fn profile_mark_label(lang: Language, mark: ProfileMark, units: SketchUnits) -> String {
    if lang == Language::English {
        return mark.label(units);
    }
    match mark {
        ProfileMark::Gap(a, b) => {
            format!("Разрыв · {}", units.length((a.x - b.x).hypot(a.y - b.y)))
        }
        ProfileMark::Branch(_) => "Лишнее ответвление · обрежьте хвост".into(),
        ProfileMark::Intersection(_) => "Пересечение · обрежьте или разведите линии".into(),
    }
}

pub(crate) fn sketch_pattern_label(lang: Language, pattern: &SketchPattern) -> String {
    if lang == Language::English {
        return pattern.label();
    }
    match pattern {
        SketchPattern::Rectangular { columns, rows, .. } => {
            format!(
                "Прямоугольный массив · {} × {}",
                columns.value(),
                rows.value()
            )
        }
        SketchPattern::Circular { count, .. } => {
            format!("Круговой массив · {}", count.value())
        }
        SketchPattern::BoltCircle { count, .. } => {
            let n = count.value();
            let word = if n.fract() == 0. && n >= 0. {
                match plural_ru(n as u64) {
                    PluralRu::One => "точка",
                    PluralRu::Few => "точки",
                    PluralRu::Many => "точек",
                }
            } else {
                "точек"
            };
            format!("Массив по окружности · {n} {word}")
        }
    }
}

pub(crate) fn snap_strain_note(
    lang: Language,
    dims: &SnapDimensions,
    material: Option<&Material>,
) -> String {
    if lang == Language::English {
        return dims.strain_note(material);
    }
    let raw_name = material.map(Material::name);
    let shown_name = match raw_name {
        None => "без материала",
        Some("Aluminium") => "Алюминий",
        Some("Steel") => "Сталь",
        Some("Copper") => "Медь",
        Some("Brass") => "Латунь",
        Some(other) => other,
    };
    let limit = raw_name.and_then(|name| match name.to_ascii_lowercase().as_str() {
        "pc" | "polycarbonate" | "makrolon" | "apec" => Some(4.0),
        "pc/abs" | "pc-abs" | "bayblend" => Some(2.5),
        "makroblend" => Some(3.5),
        _ => None,
    });
    let strain = dims.strain() * 100.;
    let Some(limit) = limit else {
        return format!(
            "Деформация у основания {strain:.2}% · {shown_name}. Проверьте предел материала."
        );
    };
    let status = if strain > limit {
        "Предупреждение – удлините рычаг. "
    } else {
        ""
    };
    format!("{status}Деформация у основания {strain:.2}% · {shown_name}, ориентир до {limit:.1}%")
}

pub(crate) fn outline_contents(lang: Language, report: &OutlineReport, count: usize) -> String {
    if lang == Language::English {
        return report.contents(count);
    }
    let mut s = match plural_ru(count as u64) {
        PluralRu::One => format!("{count} кривая"),
        PluralRu::Few => format!("{count} кривые"),
        PluralRu::Many => format!("{count} кривых"),
    };
    for (k, v) in &report.layers {
        s.push_str(&format!(" · слой {k:?}: {v}"));
    }
    for (k, v) in &report.notices {
        let note = if k.ends_with(" joins left open") {
            "оставлено разомкнутых стыков".into()
        } else {
            super::messages::diagnostic(lang, k)
        };
        s.push_str(&format!(" · {note}: {v}"));
    }
    s
}

pub(crate) fn outline_join_summary(lang: Language, report: &OutlineReport) -> String {
    if lang == Language::English {
        return report.join_summary();
    }
    let gap = format!("{:.7}", report.largest_gap_mm);
    let gap = gap.trim_end_matches('0').trim_end_matches('.');
    let joined = match plural_ru(report.joined_ends as u64) {
        PluralRu::One => format!("соединена {} пара концов", report.joined_ends),
        PluralRu::Few => format!("соединены {} пары концов", report.joined_ends),
        PluralRu::Many => format!("соединено {} пар концов", report.joined_ends),
    };
    format!("{joined} · макс. разрыв {gap} {}", Unit::Millimeter)
}

pub(crate) fn outline_open_ends(lang: Language, count: usize) -> String {
    match lang {
        Language::English => format!("{count} open ends"),
        Language::Russian => match plural_ru(count as u64) {
            PluralRu::One => format!("{count} открытый конец"),
            PluralRu::Few => format!("{count} открытых конца"),
            PluralRu::Many => format!("{count} открытых концов"),
        },
    }
}

pub(crate) fn outline_open_ends_zoom(lang: Language, count: usize) -> String {
    match lang {
        Language::English => format!("{count} open ends · Zoom"),
        Language::Russian => format!("{} · Показать", outline_open_ends(lang, count)),
    }
}

pub(crate) fn outline_summary(lang: Language, report: &OutlineReport, count: usize) -> String {
    if lang == Language::English {
        return report.summary(count);
    }
    let mut s = outline_contents(lang, report, count);
    if report.join_mm > 0. {
        s.push_str(&format!(
            " · сшивка до {} {} · {} · {}",
            report.join_mm,
            Unit::Millimeter,
            outline_join_summary(lang, report),
            outline_open_ends(lang, report.open_ends.len())
        ));
    }
    s
}

pub(crate) fn basic_shape_name(lang: Language, shape: Shape) -> &'static str {
    match lang {
        Language::English => shape.name(),
        Language::Russian => match shape {
            Shape::Box => "Блок",
            Shape::Cylinder => "Цилиндр",
            Shape::Sphere => "Сфера",
            Shape::Cone => "Конус",
            Shape::Torus => "Тор",
        },
    }
}

pub(crate) fn basic_shape_profile_name(lang: Language, shape: Shape) -> String {
    match lang {
        Language::English => format!("{} profile", shape.name()),
        Language::Russian => match shape {
            Shape::Box => "Профиль блока".into(),
            Shape::Cylinder => "Профиль цилиндра".into(),
            Shape::Sphere => "Профиль сферы".into(),
            Shape::Cone => "Профиль конуса".into(),
            Shape::Torus => "Профиль тора".into(),
        },
    }
}

pub(crate) fn size_row_name(lang: Language, index: usize) -> String {
    match lang {
        Language::English => format!("Size {index}"),
        Language::Russian => format!("Размер {index}"),
    }
}

pub(crate) fn face_of_body(lang: Language, body_name: &str) -> String {
    match lang {
        Language::English => format!("Face of {body_name}"),
        Language::Russian => format!("Грань тела «{body_name}»"),
    }
}

pub(crate) fn no_profile_reason(lang: Language, label: &str, reason: &str) -> String {
    let reason = super::messages::diagnostic(lang, reason);
    match lang {
        Language::English => format!("{label} gives no profile: {reason}"),
        Language::Russian => format!("«{label}» не даёт профиля: {reason}"),
    }
}

pub(crate) fn repair_sketch_first(lang: Language, label: &str) -> String {
    match lang {
        Language::English => {
            format!("Repair {label} with Edit sketch first: it has no accepted drawing.")
        }
        Language::Russian => {
            format!("Сначала исправьте «{label}» командой «Правка эскиза»: его контур не построен.")
        }
    }
}

pub(crate) fn not_a_number(lang: Language, field: &str, typed: &str) -> String {
    match lang {
        Language::English => format!("{field} is not a number: {typed:?}"),
        Language::Russian => format!("Поле «{field}» не является числом: {typed:?}"),
    }
}

pub(crate) fn reopen_progress(lang: Language, open: usize, total: usize, running: bool) -> String {
    match (lang, running) {
        (Language::English, true) => {
            format!("Reopening the saved files: {open} of {total} open so far…")
        }
        (Language::English, false) => {
            format!("{open} of {total} saved files are open, each as it is saved on disk now.")
        }
        (Language::Russian, true) => {
            format!("Открытие прежних файлов: открыто {open} из {total}…")
        }
        (Language::Russian, false) => {
            format!("Открыто {open} из {total} прежних файлов в состоянии на диске.")
        }
    }
}

pub(crate) fn reopen_not_opened(lang: Language, name: &str, why: &str) -> String {
    let why = super::messages::diagnostic(lang, why);
    match lang {
        Language::English => format!("{name} – not opened: {why}"),
        Language::Russian => format!("{name} – не открыт: {why}"),
    }
}

pub(crate) fn reopen_unavailable(lang: Language, error: &str) -> String {
    let error = super::messages::diagnostic(lang, error);
    match lang {
        Language::English => format!(
            "Reopening files on the next start is off: {error}. Documents still open and save normally."
        ),
        Language::Russian => format!(
            "Восстановление вкладок при следующем запуске отключено: {error}. Документы открываются и сохраняются как обычно."
        ),
    }
}

pub(crate) fn reopen_list_refused(lang: Language, kind: &str, error: &str) -> String {
    let error = super::messages::diagnostic(lang, error);
    match lang {
        Language::English => format!(
            "The list of files open when FerriteCAD was last quit was not used ({kind}): {error}. Nothing was opened or changed."
        ),
        Language::Russian => format!(
            "Список файлов из прошлого сеанса не использован ({kind}): {error}. Ничего не открыто и не изменено."
        ),
    }
}

pub(crate) fn recovery_unavailable(lang: Language, error: &str) -> String {
    let error = super::messages::diagnostic(lang, error);
    match lang {
        Language::English => {
            format!("Recovery copies are off: {error}. Documents still open and save normally.")
        }
        Language::Russian => format!(
            "Копии восстановления отключены: {error}. Документы открываются и сохраняются как обычно."
        ),
    }
}

pub(crate) fn recovery_refused(lang: Language, kind: &str, error: &str) -> String {
    let error = super::messages::diagnostic(lang, error);
    match lang {
        Language::English => format!("A recovery copy could not be used ({kind}): {error}"),
        Language::Russian => {
            format!("Не удалось использовать копию восстановления ({kind}): {error}")
        }
    }
}

pub(crate) fn recovery_folder_error(lang: Language, error: &str) -> String {
    let error = super::messages::diagnostic(lang, error);
    match lang {
        Language::English => format!("The recovery folder could not be read: {error}"),
        Language::Russian => format!("Не удалось прочитать папку восстановления: {error}"),
    }
}

pub(crate) fn recovered_document(lang: Language, name: &str) -> String {
    let shown = display_tab_name(lang, name);
    match lang {
        Language::English => format!("Recovered {shown}."),
        Language::Russian => format!("Восстановлен документ «{shown}»."),
    }
}

pub(crate) fn recovery_failed(lang: Language, message: &str) -> String {
    let message = super::messages::diagnostic(lang, message);
    match lang {
        Language::English => format!(
            "Could not recover the copy; it is still listed and nothing else changed: {message}"
        ),
        Language::Russian => format!(
            "Не удалось восстановить копию; она осталась в списке, ничего не изменилось: {message}"
        ),
    }
}

pub(crate) fn points_count(lang: Language, count: usize) -> String {
    match lang {
        Language::English => match count {
            1 => "1 point".to_owned(),
            n => format!("{n} points"),
        },
        Language::Russian => match plural_ru(count as u64) {
            PluralRu::One => format!("{count} точка"),
            PluralRu::Few => format!("{count} точки"),
            PluralRu::Many => format!("{count} точек"),
        },
    }
}

pub(crate) fn curves_count(lang: Language, count: usize) -> String {
    match lang {
        Language::English => match count {
            1 => "1 curve".to_owned(),
            n => format!("{n} curves"),
        },
        Language::Russian => match plural_ru(count as u64) {
            PluralRu::One => format!("{count} кривая"),
            PluralRu::Few => format!("{count} кривые"),
            PluralRu::Many => format!("{count} кривых"),
        },
    }
}

pub(crate) fn constraints_count(lang: Language, count: usize) -> String {
    match lang {
        Language::English => match count {
            1 => "1 rule".to_owned(),
            n => format!("{n} rules"),
        },
        Language::Russian => match plural_ru(count as u64) {
            PluralRu::One => format!("{count} ограничение"),
            PluralRu::Few => format!("{count} ограничения"),
            PluralRu::Many => format!("{count} ограничений"),
        },
    }
}

pub(crate) fn positions_count(lang: Language, count: usize) -> String {
    match lang {
        Language::English => match count {
            1 => "1 position".to_owned(),
            n => format!("{n} positions"),
        },
        Language::Russian => match plural_ru(count as u64) {
            PluralRu::One => format!("{count} позиция"),
            PluralRu::Few => format!("{count} позиции"),
            PluralRu::Many => format!("{count} позиций"),
        },
    }
}

pub(crate) fn skipped_positions(lang: Language, count: usize) -> String {
    match lang {
        Language::English => match count {
            1 => "1 skipped".to_owned(),
            n => format!("{n} skipped"),
        },
        Language::Russian => match plural_ru(count as u64) {
            PluralRu::One => format!("{count} пропущена"),
            PluralRu::Few => format!("{count} пропущены"),
            PluralRu::Many => format!("{count} пропущено"),
        },
    }
}

pub(crate) fn plane_label(lang: Language, name: &str) -> String {
    match lang {
        Language::English => format!("Plane: {name}"),
        Language::Russian => format!("Плоскость: {name}"),
    }
}

pub(crate) fn sketch_grid_step(lang: Language, step: f64, unit: Unit) -> String {
    match lang {
        Language::English => format!("Step {step} {unit}"),
        Language::Russian => format!("Шаг {step} {unit}"),
    }
}

pub(crate) fn sketch_curves_summary(
    lang: Language,
    count: usize,
    added: usize,
    removed: usize,
    changed: usize,
) -> String {
    match lang {
        Language::English => {
            let noun = if count == 1 { "curve" } else { "curves" };
            format!("{count} {noun}: {added} added, {removed} removed, {changed} changed")
        }
        Language::Russian => format!(
            "{}: добавлено {added}, удалено {removed}, изменено {changed}",
            curves_count(lang, count)
        ),
    }
}

pub(crate) fn sketch_constraints_summary(
    lang: Language,
    count: usize,
    added: usize,
    removed: usize,
    changed: usize,
) -> String {
    match lang {
        Language::English => {
            let noun = if count == 1 {
                "constraint"
            } else {
                "constraints"
            };
            format!("{count} {noun}: {added} added, {removed} removed, {changed} changed")
        }
        Language::Russian => format!(
            "{}: добавлено {added}, удалено {removed}, изменено {changed}",
            constraints_count(lang, count)
        ),
    }
}

pub(crate) fn sketch_removes_saved_constraints(lang: Language, count: usize) -> String {
    match lang {
        Language::English => {
            let noun = if count == 1 {
                "constraint"
            } else {
                "constraints"
            };
            format!("Removes {count} saved {noun}.")
        }
        Language::Russian => match plural_ru(count as u64) {
            PluralRu::One => format!("Удалит {count} сохранённое ограничение."),
            PluralRu::Few => format!("Удалит {count} сохранённых ограничения."),
            PluralRu::Many => format!("Удалит {count} сохранённых ограничений."),
        },
    }
}

pub(crate) fn sketch_removes_deleted_curve_constraints(lang: Language, count: usize) -> String {
    match lang {
        Language::English => {
            let noun = if count == 1 {
                "constraint"
            } else {
                "constraints"
            };
            format!("Removes {count} {noun} of deleted curves.")
        }
        Language::Russian => match plural_ru(count as u64) {
            PluralRu::One => format!("Удалит {count} ограничение удалённых кривых."),
            PluralRu::Few => format!("Удалит {count} ограничения удалённых кривых."),
            PluralRu::Many => format!("Удалит {count} ограничений удалённых кривых."),
        },
    }
}

pub(crate) fn degrees_of_freedom(lang: Language, n: usize) -> String {
    match (lang, n) {
        (Language::English, 0) => "Fully constrained".into(),
        (Language::English, 1) => "1 degree of freedom".into(),
        (Language::English, n) => format!("{n} degrees of freedom"),
        (Language::Russian, 0) => "Полностью определено".into(),
        (Language::Russian, n) => match plural_ru(n as u64) {
            PluralRu::One => format!("{n} степень свободы"),
            PluralRu::Few => format!("{n} степени свободы"),
            PluralRu::Many => format!("{n} степеней свободы"),
        },
    }
}

pub(crate) fn edit_in_parameters_param(lang: Language, name: &str) -> String {
    match lang {
        Language::English => format!("{name} · Edit in Parameters"),
        Language::Russian => format!("{name} · Править в параметрах"),
    }
}

pub(crate) fn creates_parameter(lang: Language, name: &str) -> String {
    match lang {
        Language::English => format!("Creates {name}"),
        Language::Russian => format!("Создаст {name}"),
    }
}

pub(crate) fn curve_tool_cannot_use_spline(lang: Language, tool: &str) -> String {
    match lang {
        Language::English => format!("{tool} cannot use a spline."),
        Language::Russian => format!("Инструмент «{tool}» не работает со сплайном."),
    }
}

pub(crate) fn removed_constraints(lang: Language, names: &str) -> String {
    match lang {
        Language::English => format!("Removed: {names}"),
        Language::Russian => format!("Удалено: {names}"),
    }
}

pub(crate) fn not_added_constraint(lang: Language, label: &str) -> String {
    match lang {
        Language::English => format!("{label} (not added)"),
        Language::Russian => format!("{label} (не добавлено)"),
    }
}

pub(crate) fn redundant_constraint(lang: Language, label: &str) -> String {
    match lang {
        Language::English => format!("Redundant: {label}"),
        Language::Russian => format!("Избыточно: {label}"),
    }
}

pub(crate) fn font_built_in(lang: Language, name: &str) -> String {
    match lang {
        Language::English => format!("{name} (built-in)"),
        Language::Russian => format!("{name} (встроенный)"),
    }
}

pub(crate) fn font_saved_outlines(lang: Language, name: &str) -> String {
    match lang {
        Language::English => format!("{name} (saved outlines)"),
        Language::Russian => format!("{name} (сохранённые контуры)"),
    }
}

pub(crate) fn selected_count(lang: Language, count: usize) -> String {
    match lang {
        Language::English => format!("Selected: {count}"),
        Language::Russian => format!("Выбрано: {count}"),
    }
}

pub(crate) fn shift_click_selected(lang: Language, count: usize) -> String {
    match lang {
        Language::English => format!("Shift-click points or curves · {count} selected"),
        Language::Russian => format!("Shift+клик по точкам или кривым · выбрано: {count}"),
    }
}

pub(crate) fn depends_on_sketch(lang: Language, name: &str) -> String {
    match lang {
        Language::English => format!("{name} depends on this sketch."),
        Language::Russian => format!("«{name}» зависит от этого эскиза."),
    }
}

pub(crate) fn lost_projections(lang: Language, count: usize) -> String {
    match lang {
        Language::English => format!("Lost projections ({count})"),
        Language::Russian => format!("Потерянные проекции ({count})"),
    }
}

pub(crate) fn spline_points_hint(lang: Language, count: usize) -> String {
    match lang {
        Language::English => {
            let noun = if count == 1 { "point" } else { "points" };
            format!("{count} {noun}. Press Enter to end or pick the first point to close.")
        }
        Language::Russian => format!(
            "{}. Нажмите Enter, чтобы завершить, или выберите первую точку, чтобы замкнуть.",
            points_count(lang, count)
        ),
    }
}

pub(crate) fn remove_before_deleting_point(lang: Language, label: &str) -> String {
    match lang {
        Language::English => format!("Remove {label} before deleting this point."),
        Language::Russian => format!("Удалите «{label}», прежде чем удалять эту точку."),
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
        "Box" => "Блок",
        "Cylinder" => "Цилиндр",
        "Sphere" => "Сфера",
        "Cone" => "Конус",
        "Torus" => "Тор",
        "Face plane" => "Плоскость грани",
        "Section plane" => "Плоскость сечения",
        "Section axis" => "Ось сечения",
        "Extrude" => "Вытягивание",
        "Revolve" => "Вращение",
        "Sweep" => "По пути",
        "Loft" => "По сечениям",
        "Helix" => "Спираль",
        "Pipe" => "Труба",
        "Rib" => "Ребро",
        "Boss" => "Стойка",
        "Hole" => "Отверстие",
        "Cut" => "Вырез",
        "Cut tool" => "Профиль выреза",
        "Fillet" => "Скругление",
        "Chamfer" => "Фаска",
        "Shell" => "Оболочка",
        "Draft" => "Уклон",
        "Move faces" => "Сдвиг граней",
        "Delete faces" => "Удаление граней",
        "Thread" => "Резьба",
        "Lip" => "Бортик",
        "Groove" => "Паз",
        "Hook" => "Крючок",
        "Catch" => "Ответная часть",
        "Fingers" => "Шипы",
        "Sockets" => "Гнёзда",
        "Grid" => "Решётка",
        "Pattern" => "Массив",
        "Mirror" => "Зеркало",
        "Combine" => "Булева операция",
        "Move" => "Сдвиг",
        "Copy" => "Копия",
        "Scale" => "Масштаб",
        "Split" => "Разделение",
        "Keep solids" => "Выбор частей",
        "Emboss" => "Рельеф",
        "Engrave" => "Гравировка",
        other => other,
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
