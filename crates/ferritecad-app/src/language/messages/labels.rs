// SPDX-License-Identifier: MIT
//! Human-readable references only. Stable names and stored object names stay intact.
use super::{Language, capture, render};
use std::borrow::Cow;

// SketchLabels uses generated curve numbers, point selectors and quantities.
// Keep entire constraint sentences together so that arguments can move.
const RULES: &[(&str, &str)] = &[
    ("Reference distance on {}", "Справочное расстояние · {0}"),
    ("Reference radius of {}", "Справочный радиус · {0}"),
    (
        "Reference distance from {} to {}",
        "Справочное расстояние · {0} – {1}",
    ),
    (
        "Reference radius difference on {} and {}",
        "Справочная разность радиусов · {0} и {1}",
    ),
    ("Coincident: {}, {}", "Совпадение · {0} и {1}"),
    ("Fixed {} at x {}, y {}", "Фиксация · {0} (X {1}, Y {2})"),
    (
        "Radius of {} is {} smaller than {}",
        "Радиус меньше на {1} · {0} и {2}",
    ),
    (
        "Radius of {} is {} larger than {}",
        "Радиус больше на {1} · {0} и {2}",
    ),
    ("Distance {} from {} to {}", "Расстояние {0} · {1} – {2}"),
    (
        "Distance {} between {} and {}",
        "Расстояние {0} · {1} – {2}",
    ),
    ("Horizontal on {}", "Горизонтальность · {0}"),
    ("Vertical on {}", "Вертикальность · {0}"),
    ("Radius {} on {}", "Радиус {0} · {1}"),
    (
        "Directed angle {} from {} to {}",
        "Направленный угол {0} · от {1} до {2}",
    ),
    ("Point on curve: {} on {}", "Точка на кривой · {0} и {1}"),
    ("Tangent: {} and {}", "Касание · {0} и {1}"),
    ("Tangent joint: {} and {}", "Касание в стыке · {0} и {1}"),
    (
        "Symmetric: {} and {} about {}",
        "Симметрия · {0} и {1}, ось – {2}",
    ),
    ("Midpoint: {} on {}", "Середина отрезка · {0} и {1}"),
    ("{kind} on {} and {}", "{0} · {1} и {2}"),
];

fn operand(label: &str) -> String {
    if let Some((a, b)) = label.split_once(" to ") {
        return format!("{} – {}", point(a), point(b));
    }
    if let Some((a, b)) = label.split_once(" and ") {
        return format!("{} и {}", point(a), point(b));
    }
    point(label)
}

fn point(text: &str) -> String {
    let (kind, rest) = if let Some(rest) = text.strip_prefix("Elliptical arc ") {
        ("Эллиптическая дуга", rest)
    } else {
        match text {
            "Parallel" => return "Параллельность".into(),
            "Perpendicular" => return "Перпендикулярность".into(),
            "Collinear" => return "Коллинеарность".into(),
            "Equal length" => return "Равная длина".into(),
            "Reference angle" => return "Справочный угол".into(),
            "missing curve" => return "кривая отсутствует".into(),
            "missing constraint" => return "ограничение отсутствует".into(),
            _ => {}
        }
        let Some((kind, rest)) = text.split_once(' ') else {
            return text.to_owned();
        };
        let kind = match kind {
            "Line" => "Отрезок",
            "Bezier" => "Кривая Безье",
            "Arc" => "Дуга",
            "Circle" => "Окружность",
            "Point" => "Точка",
            "Spline" => "Сплайн",
            "Ellipse" => "Эллипс",
            "Text" => "Текст",
            _ => return text.to_owned(),
        };
        (kind, rest)
    };
    let (number, at) = rest.split_once(' ').unwrap_or((rest, ""));
    if number.parse::<usize>().is_err() {
        return text.to_owned();
    }
    match at {
        "start" => format!("{kind} {number} · начало"),
        "end" => format!("{kind} {number} · конец"),
        "center" | "centre" => format!("{kind} {number} · центр"),
        "missing point" => format!("{kind} {number} · точка отсутствует"),
        "" => format!("{kind} {number}"),
        _ if at.starts_with("point ") => format!("{kind} {number} · точка {}", &at[6..]),
        _ => text.to_owned(),
    }
}

pub(crate) fn sketch(lang: Language, label: &str) -> String {
    if lang == Language::English {
        return label.to_owned();
    }
    for &(en, ru) in RULES {
        if let Some(values) = capture(en, label) {
            let values = values.into_iter().map(operand).collect::<Vec<_>>();
            return render(ru, &values.iter().map(String::as_str).collect::<Vec<_>>())
                .expect("rule fields");
        }
    }
    operand(label)
}

fn component(text: &str) -> String {
    if text == "missing input" {
        return "отсутствующий объект".into();
    }
    if text == "input" {
        return "исходный объект".into();
    }
    text.to_owned()
}

fn curve(text: &str) -> String {
    if let Some((owner, part)) = text.rsplit_once(" · ") {
        return format!("{owner} · {}", sketch(Language::Russian, part));
    }
    sketch(Language::Russian, text)
}

fn reference(text: &str, depth: usize) -> String {
    if depth > 12 {
        return text.to_owned();
    }
    let child = |s: &str| reference(s, depth + 1);
    if let Some((n, rest)) = text.split_once(". ")
        && n.parse::<usize>().is_ok()
    {
        return format!("{n}. {}", child(rest));
    }
    if let Some(base) = text.strip_suffix(" – missing") {
        return format!("{} – отсутствует", child(base));
    }
    if let Some((owner, tail)) = text.split_once(" · instance ") {
        let (n, rest) = tail.split_once(" · ").unwrap_or((tail, ""));
        if let Ok(n) = n.parse::<u32>() {
            if rest.is_empty() {
                return format!("{} · экземпляр {n}", child(owner));
            }
            return format!("{owner} · экземпляр {n} · {}", child(rest));
        }
    }
    if let Some((label, n)) = text.rsplit_once(" · part ")
        && n.parse::<u32>().is_ok()
    {
        return format!("{} · часть {n}", child(label));
    }
    if let Some((base, by)) = text.rsplit_once(" modified by ") {
        return format!("{} · изменено операцией «{by}»", child(base));
    }
    let list = |s: &str| s.split(" and ").map(child).collect::<Vec<_>>().join(" и ");
    for (en, ru) in [("Edge", "Ребро"), ("Face", "Грань"), ("Vertex", "Вершина")] {
        if let Some(rest) = text.strip_prefix(&format!("{en} between ")) {
            return format!("{ru} между {}", list(rest));
        }
        if let Some(rest) = text.strip_prefix(&format!("{en} on ")) {
            return format!("{ru} на {}", list(rest));
        }
    }
    if let Some((kind, body)) = text.split_once(" of ") {
        let name = match kind {
            "Top" => "Верхняя грань",
            "Bottom" => "Нижняя грань",
            "Side" => "Боковая грань",
            "Edge" => "Ребро",
            "Face" => "Грань",
            "Vertex" => "Вершина",
            "Cut face" => "Грань разреза",
            "Top edge" => "Верхнее ребро",
            "Bottom edge" => "Нижнее ребро",
            "Entry" => "Вход",
            "Wall" => "Стенка",
            "Tip" => "Остриё",
            "Counterbore" => "Цековка",
            "Floor" => "Дно",
            "Countersink" => "Зенковка",
            "Foot" => "Основание",
            "Outer" => "Наружная поверхность",
            "Root" => "Корень",
            "Rim" => "Кромка",
            "Bore" => "Отверстие",
            "Major" => "Вершина резьбы",
            "Minor" => "Впадина резьбы",
            "Rising" => "Подъём",
            "Falling" => "Спуск",
            "Chamfer" => "Фаска",
            "Runout" => "Сбег",
            "Split Face" => "Разделённая грань",
            "Split Vertex" => "Разделённая вершина",
            "Split Edge" => "Разделённое ребро",
            _ if kind.starts_with("STEP face ") => {
                return format!("Грань STEP {} · {body}", &kind[10..]);
            }
            _ if kind.starts_with("Section ") => return format!("Сечение {} · {body}", &kind[8..]),
            _ => return text.into(),
        };
        if let Some((owner, detail)) = body.split_once(" from ") {
            let detail = if kind == "Side" {
                curve(detail)
            } else {
                list(detail)
            };
            return format!("{name} · {} · {detail}", component(owner));
        }
        if let Some((owner, detail)) = body.split_once(" at ") {
            let detail = if kind.starts_with("Split ") {
                list(detail)
            } else {
                curve(detail)
            };
            return format!("{name} · {owner} · {detail}");
        }
        if let Some((owner, detail)) = body.split_once(" · ")
            && kind.ends_with("edge")
        {
            return format!("{name} · {owner} · {}", curve(detail));
        }
        if kind == "Edge"
            && let Some((owner, detail)) = body.split_once(" · ")
            && detail.contains(" and ")
        {
            return format!("{name} · {owner} · {}", curve(detail));
        }
        return format!("{name} · {}", component(body));
    }
    if let Some(n) = text.strip_suffix(" more")
        && n.parse::<u32>().is_ok()
    {
        return format!("ещё {n}");
    }
    if text == "Geometry" {
        return "Геометрия".into();
    }
    text.into()
}

pub(crate) fn geometry(lang: Language, text: &str) -> Cow<'_, str> {
    if lang == Language::English {
        return text.into();
    }
    reference(text, 0).into()
}

/// Operation captions and settings in a rebuild refusal. The quoted operand
/// is the label from the document and may itself contain English words.
pub(super) fn feature(text: &str) -> String {
    let (name, settings) = text
        .rsplit_once(" (")
        .filter(|_| text.ends_with(')'))
        .unwrap_or((text, ""));
    let translated = if let Some((op, label)) = name.split_once(" ‘") {
        format!(
            "{} «{}»",
            ferritecad_ui::i18n::model_kind(op, Language::Russian),
            label.trim_end_matches('’')
        )
    } else {
        name.to_owned()
    };
    if settings.is_empty() {
        return translated;
    }
    format!(
        "{translated} ({})",
        self::settings(settings.trim_end_matches(')'))
    )
}

fn settings(value: &str) -> String {
    for (en, ru) in [
        ("radius {}", "радиус {0}"),
        ("radii {} to {}", "радиусы от {0} до {1}"),
        ("distance {}", "расстояние {0}"),
        ("wall {}", "стенка {0}"),
        ("offset {}", "смещение {0}"),
        ("diameter {}", "диаметр {0}"),
        ("{} sections", "сечений – {0}"),
        ("pitch {}, {n} turn", "шаг {0}, {1} оборот"),
        ("pitch {}, {n} turns", "шаг {0}, число оборотов – {1}"),
        ("{} instances, spacing {}", "экземпляров – {0}, шаг {1}"),
        ("{} instances, {}", "экземпляров – {0}, угол {1}"),
        ("along curve, offset {}", "по кривой, смещение {0}"),
    ] {
        if let Some(fields) = capture(en, value) {
            return render(ru, &fields).expect("setting fields");
        }
    }
    match value {
        "through all" => "насквозь",
        "up to next" => "до ближайшей",
        "up to vertex" => "до вершины",
        "full turn" => "полный оборот",
        "mirror" => "зеркало",
        _ => value,
    }
    .into()
}
