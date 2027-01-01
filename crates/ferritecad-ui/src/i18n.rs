// SPDX-License-Identifier: MIT
//! Interface language state, compile-time checked lookup and Russian plural forms.

use std::cmp::Ordering;

/// Active display language of the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Language {
    #[default]
    English,
    Russian,
}

/// User-selected language preference, persisted between launches.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LanguagePreference {
    #[default]
    System,
    English,
    Russian,
}

impl LanguagePreference {
    pub const fn resolve(self, system: Language) -> Language {
        match self {
            Self::System => system,
            Self::English => Language::English,
            Self::Russian => Language::Russian,
        }
    }

    pub const fn encode(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::English => "en",
            Self::Russian => "ru",
        }
    }

    pub fn decode(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "en" => Some(Self::English),
            "ru" => Some(Self::Russian),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct State {
    preference: LanguagePreference,
    system: Language,
}

impl State {
    const fn active(self) -> Language {
        self.preference.resolve(self.system)
    }
}

fn state_id() -> egui::Id {
    egui::Id::new("ferritecad interface language")
}

impl Language {
    /// Active language of `ctx`. Defaults to English when not configured so
    /// headless unit tests remain independent of the host locale.
    pub fn of(ctx: &egui::Context) -> Self {
        ctx.data(|data| {
            data.get_temp::<State>(state_id())
                .map_or(Self::English, State::active)
        })
    }

    /// Active language of `ui`.
    pub fn from_ui(ui: &egui::Ui) -> Self {
        Self::of(ui.ctx())
    }

    /// Current user preference of `ctx`.
    pub fn preference(ctx: &egui::Context) -> LanguagePreference {
        ctx.data(|data| {
            data.get_temp::<State>(state_id())
                .map_or(LanguagePreference::System, |state| state.preference)
        })
    }

    /// Detected system language stored in `ctx`.
    pub fn system(ctx: &egui::Context) -> Self {
        ctx.data(|data| {
            data.get_temp::<State>(state_id())
                .map_or(Self::English, |state| state.system)
        })
    }

    /// Configure both preference and detected system language at startup or in tests.
    pub fn configure(ctx: &egui::Context, preference: LanguagePreference, system: Self) {
        ctx.data_mut(|data| data.insert_temp(state_id(), State { preference, system }));
    }

    /// Switch the active language explicitly (for tests and direct selection).
    pub fn set(ctx: &egui::Context, language: Self) {
        let preference = match language {
            Self::English => LanguagePreference::English,
            Self::Russian => LanguagePreference::Russian,
        };
        Self::set_preference(ctx, preference);
    }

    /// Update the user preference in place and request an immediate redraw.
    pub fn set_preference(ctx: &egui::Context, preference: LanguagePreference) {
        let system = Self::system(ctx);
        ctx.data_mut(|data| data.insert_temp(state_id(), State { preference, system }));
        ctx.request_discard("refresh interface language");
        ctx.request_repaint();
    }
}

/// Static pair of English and Russian text verified at compile time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Text {
    pub en: &'static str,
    pub ru: &'static str,
}

impl Text {
    pub const fn new(en: &'static str, ru: &'static str) -> Self {
        assert!(!en.is_empty(), "empty English text");
        assert!(!ru.is_empty(), "empty Russian text");
        Self { en, ru }
    }

    pub const fn get(self, lang: Language) -> &'static str {
        match lang {
            Language::English => self.en,
            Language::Russian => self.ru,
        }
    }
}

/// Select the text for `lang` from compile-time resolved English and Russian literals.
#[inline]
pub const fn pick(lang: Language, en: &'static str, ru: &'static str) -> &'static str {
    match lang {
        Language::English => en,
        Language::Russian => ru,
    }
}

/// Russian cardinal plural categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluralRu {
    /// 1, 21, 31, ..., 101 (ends in 1, not 11).
    One,
    /// 2..=4, 22..=24, ..., 102..=104 (ends in 2..=4, not 12..=14).
    Few,
    /// 0, 5..=20, 25..=30, ..., 111..=114.
    Many,
}

/// Classify a non-negative integer into its Russian plural category.
pub const fn plural_ru(n: u64) -> PluralRu {
    let mod100 = n % 100;
    let mod10 = n % 10;
    if mod10 == 1 && mod100 != 11 {
        PluralRu::One
    } else if mod10 >= 2 && mod10 <= 4 && !(mod100 >= 12 && mod100 <= 14) {
        PluralRu::Few
    } else {
        PluralRu::Many
    }
}

const fn cmp_str(a: &str, b: &str) -> Ordering {
    let a = a.as_bytes();
    let b = b.as_bytes();
    let len = if a.len() < b.len() { a.len() } else { b.len() };
    let mut i = 0;
    while i < len {
        if a[i] < b[i] {
            return Ordering::Less;
        }
        if a[i] > b[i] {
            return Ordering::Greater;
        }
        i += 1;
    }
    if a.len() < b.len() {
        Ordering::Less
    } else if a.len() > b.len() {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// Compile-time binary search in a byte-sorted `(English, Russian)` catalog.
/// Panics during const evaluation when a key is missing or its translation is empty.
#[allow(
    clippy::panic,
    reason = "const evaluation fails the build when a Russian translation is missing"
)]
pub const fn lookup(catalog: &[(&'static str, &'static str)], en: &'static str) -> &'static str {
    let mut lo = 0;
    let mut hi = catalog.len();
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match cmp_str(catalog[mid].0, en) {
            Ordering::Equal => {
                let ru = catalog[mid].1;
                assert!(!ru.is_empty(), "empty Russian translation in catalog");
                return ru;
            }
            Ordering::Less => lo = mid + 1,
            Ordering::Greater => hi = mid,
        }
    }
    panic!("missing Russian translation in catalog")
}

/// Compile-time check that a translation catalog is strictly sorted, unique and non-empty.
pub const fn verify_sorted(catalog: &[(&'static str, &'static str)]) {
    let mut i = 0;
    while i < catalog.len() {
        assert!(!catalog[i].0.is_empty(), "empty English key in catalog");
        assert!(!catalog[i].1.is_empty(), "empty Russian value in catalog");
        if i > 0 {
            assert!(
                matches!(cmp_str(catalog[i - 1].0, catalog[i].0), Ordering::Less),
                "translation catalog must be strictly sorted by English key"
            );
        }
        i += 1;
    }
}

/// Shared catalog invariants checked in crate tests.
pub fn assert_valid_catalog(catalog: &[(&str, &str)]) {
    for (i, &(en, ru)) in catalog.iter().enumerate() {
        assert!(!en.is_empty(), "empty English key at {i}");
        assert!(!ru.is_empty(), "empty Russian value for {en:?}");
        assert!(
            !ru.contains('\u{2014}'),
            "em-dash in Russian translation for {en:?}: {ru:?}"
        );
        if i > 0 {
            assert!(
                catalog[i - 1].0 < en,
                "catalog out of order at {i}: {:?} >= {en:?}",
                catalog[i - 1].0
            );
        }
    }
}

/// Retain both counts supplied by the STEP reader for a partially imported definition.
pub fn step_validation(message: &str) -> Option<String> {
    let tail = message.strip_prefix("Open CASCADE reports ")?;
    let (invalid, tail) = tail.split_once(" of ")?;
    let (total, _) = tail.split_once(" solid(s) invalid")?;
    let invalid = invalid.parse::<u32>().ok()?;
    let total = total.parse::<u32>().ok()?;
    Some(format!(
        "Повреждено тел: {invalid} из {total}. Деталь сохранена в частично импортированной модели."
    ))
}

/// Pluralized solid count shown on Body rows in the model tree.
pub fn solids_count(lang: Language, count: u32) -> String {
    match lang {
        Language::English => {
            if count == 1 {
                "1 solid".to_owned()
            } else {
                format!("{count} solids")
            }
        }
        Language::Russian => match plural_ru(u64::from(count)) {
            PluralRu::One => format!("{count} твёрдое тело"),
            PluralRu::Few => format!("{count} твёрдых тела"),
            PluralRu::Many => format!("{count} твёрдых тел"),
        },
    }
}

/// Model object kind label shown beside an object name in the model tree.
pub fn model_kind(kind: &str, lang: Language) -> &str {
    if lang == Language::English {
        return kind;
    }
    match kind {
        "parameter" => "параметр",
        "datum axis" => "ось",
        "datum point" => "точка",
        "datum plane" => "плоскость",
        "sketch" => "эскиз",
        "body" => "тело",
        "Extrude" => "Вытягивание",
        "Cut" => "Вырез",
        "imported STEP" => "импорт STEP",
        "Revolve" => "Вращение",
        "Loft" => "По сечениям",
        "Sweep" => "По пути",
        "Pipe" => "Труба",
        "Helix" => "Спираль",
        "Fillet" => "Скругление",
        "Chamfer" => "Фаска",
        "Hole" => "Отверстие",
        "Rib" => "Ребро",
        "Boss" => "Стойка",
        "Move faces" => "Сдвиг граней",
        "Thread" => "Резьба",
        "Lip" => "Бортик",
        "Hook" => "Крючок",
        "Fingers" => "Шипы",
        "Grid" => "Решётка",
        "Groove" => "Паз",
        "Catch" => "Ответная часть",
        "Sockets" => "Гнёзда",
        "Delete faces" => "Удаление граней",
        "Draft" => "Уклон",
        "Pattern" => "Массив",
        "Shell" => "Оболочка",
        "Combine" => "Булева операция",
        "Move" => "Сдвиг",
        "Scale" => "Масштаб",
        "STEP part" => "деталь STEP",
        "Copy" => "Копия",
        "Split" => "Разделение",
        "KeepSolids" => "Выбор частей",
        "Assembly" => "Сборка",
        "Instance" => "Экземпляр",
        "Mate" => "Сопряжение",
        "object" => "объект",
        other => other,
    }
}

/// Look up a Russian translation in the `ferritecad-ui` catalog at runtime.
pub fn try_lookup(en: &str) -> Option<&'static str> {
    CATALOG
        .binary_search_by_key(&en, |&(k, _)| k)
        .ok()
        .map(|i| CATALOG[i].1)
}

/// Strictly byte-sorted catalog for `ferritecad-ui`.
pub(crate) const CATALOG: &[(&str, &str)] = &[
    ("Angular deflection", "Угловое отклонение"),
    ("Back to New", "Вернуться к созданию"),
    ("Back to form", "Вернуться к форме"),
    ("Body", "Тело"),
    ("Bytes", "Байты"),
    ("Cancel", "Отмена"),
    ("Cancel 3MF", "Отменить 3MF"),
    ("Cancel STL", "Отменить STL"),
    ("Cancel creation", "Отменить создание"),
    ("Cancel export", "Отменить экспорт"),
    ("Cancel operation", "Отменить операцию"),
    ("Checkpoint name", "Имя контрольной точки"),
    ("Checkpoints", "Контрольные точки"),
    ("Choose bodies", "Выберите тела"),
    ("Choose folder…", "Выбрать папку…"),
    ("Collapse", "Свернуть"),
    ("Copy", "Копировать"),
    ("Copy definition", "Копировать описание"),
    ("Counting triangles…", "Подсчёт треугольников…"),
    ("Create checkpoint", "Создать точку"),
    ("Create document", "Создать документ"),
    ("Custom accuracy", "Точность вручную"),
    ("Definition", "Определение"),
    ("Degrees of freedom", "Степени свободы"),
    ("Delete faces…", "Удалить грани…"),
    ("Delete…", "Удалить…"),
    ("Depth", "Глубина"),
    ("Derivation", "Происхождение"),
    ("Digest", "Хеш"),
    (
        "Discard New and continue Quit",
        "Отбросить создание и выйти",
    ),
    ("Discard New and open", "Отбросить создание и открыть"),
    (
        "Discard form and continue Close",
        "Отбросить форму и закрыть",
    ),
    ("Discard form and continue Quit", "Отбросить форму и выйти"),
    ("Draft", "Черновое"),
    ("Draft…", "Уклон…"),
    ("Edge", "Ребро"),
    ("Edit Boss…", "Правка: Стойка…"),
    ("Edit Catch…", "Правка: Ответная часть…"),
    ("Edit Chamfer distance…", "Размер фаски…"),
    ("Edit Combine…", "Правка: Булева операция…"),
    ("Edit Copy…", "Правка: Копия…"),
    ("Edit Cut…", "Правка: Вырез…"),
    ("Edit Draft…", "Правка: Уклон…"),
    ("Edit Extrude…", "Правка: Вытягивание…"),
    ("Edit Fillet radius…", "Радиус скругления…"),
    ("Edit Fingers…", "Правка: Шипы…"),
    ("Edit Grid…", "Правка: Решётка…"),
    ("Edit Groove…", "Правка: Паз…"),
    ("Edit Helix…", "Правка: Спираль…"),
    ("Edit Hole…", "Правка: Отверстие…"),
    ("Edit Hook…", "Правка: Крючок…"),
    ("Edit Lip…", "Правка: Бортик…"),
    ("Edit Loft…", "Правка: По сечениям…"),
    ("Edit Mirror…", "Правка: Зеркало…"),
    ("Edit Move…", "Правка: Сдвиг…"),
    ("Edit Pattern…", "Правка: Массив…"),
    ("Edit Pipe…", "Правка: Труба…"),
    ("Edit Revolve…", "Правка: Вращение…"),
    ("Edit Rib…", "Правка: Ребро…"),
    ("Edit Scale…", "Правка: Масштаб…"),
    ("Edit Shell…", "Правка: Оболочка…"),
    ("Edit Sockets…", "Правка: Гнёзда…"),
    ("Edit Split…", "Правка: Разделение…"),
    ("Edit Sweep…", "Правка: По пути…"),
    ("Edit Thread…", "Правка: Резьба…"),
    ("Edit delete faces…", "Правка: Удаление граней…"),
    ("Edit kept solids…", "Выбор частей…"),
    ("Edit move faces…", "Правка: Сдвиг граней…"),
    ("Edit plane…", "Правка плоскости…"),
    ("Edit sketch…", "Правка эскиза…"),
    ("Edit…", "Правка…"),
    ("Empty document", "Пустой документ"),
    ("Entity", "Элемент"),
    ("Expand", "Развернуть"),
    ("Export", "Экспорт"),
    ("Export 3MF", "Экспорт 3MF"),
    ("Export STL", "Экспорт STL"),
    (
        "Exports the current model's selected bodies, including hidden geometry and unsaved changes.",
        "Экспортируются выбранные тела текущей модели, включая скрытую геометрию и несохранённые изменения.",
    ),
    ("Extrude…", "Вытянуть…"),
    ("Face", "Грань"),
    ("Feature", "Операция"),
    (
        "FerriteCAD ended without these documents being saved. Recovering one opens its last recovery copy as a new unsaved document; your files are not changed.",
        "FerriteCAD завершился до сохранения этих документов. Восстановление откроет последнюю копию как новый несохранённый документ; исходные файлы не изменятся.",
    ),
    ("File", "Файл"),
    (
        "Files open when FerriteCAD was last quit",
        "Файлы, открытые перед прошлым выходом",
    ),
    ("Finding", "Замечание"),
    ("Finding entity", "Элемент замечания"),
    ("Fine", "Точное"),
    ("Fully constrained", "Полностью определён"),
    ("Geometries", "Геометрии"),
    ("Geometry", "Геометрия"),
    ("Grid…", "Решётка…"),
    ("Height", "Высота"),
    ("Helix…", "Спираль…"),
    ("Hide", "Скрыть"),
    ("Identifiers", "Идентификаторы"),
    ("Imported definition", "Импортированный объект"),
    (
        "Imported geometry unavailable",
        "Импортированная геометрия недоступна",
    ),
    ("Joint…", "Шипы…"),
    ("Kind", "Тип"),
    ("Later", "Позже"),
    ("Linear deflection", "Линейное отклонение"),
    ("Lip…", "Бортик…"),
    ("Loft…", "По сечениям…"),
    (
        "Make a new Untitled document. Nothing is written to disk until you Save; Save asks where.",
        "Создаёт новый документ «Без имени». На диск ничего не записывается до сохранения; «Сохранить» спросит путь.",
    ),
    ("Materials", "Материалы"),
    ("Mirror…", "Зеркало…"),
    ("Missing geometry", "Отсутствующая геометрия"),
    ("Move faces…", "Сдвиг граней…"),
    ("Name", "Имя"),
    (
        "New can be given up once the current operation has finished.",
        "Отменить создание можно после завершения текущей операции.",
    ),
    ("New document", "Новый документ"),
    ("New is not finished", "Создание документа не завершено"),
    ("New sketch…", "Новый эскиз…"),
    ("No definitions", "Нет объектов"),
    (
        "No solved constrained sketches",
        "Нет решённых эскизов с ограничениями",
    ),
    ("No stored model objects", "Нет объектов модели"),
    ("Nodes", "Узлы"),
    ("None", "Нет"),
    ("Normal", "Обычное"),
    ("Not now", "Не сейчас"),
    ("Nothing selected", "Ничего не выбрано"),
    ("Object", "Объект"),
    ("One combined STL", "Один общий STL"),
    ("Open in slicer", "Открыть в слайсере"),
    (
        "Open the saved file with the system's default 3MF application.",
        "Открыть сохранённый файл в программе для 3MF по умолчанию.",
    ),
    ("Other objects", "Другие объекты"),
    ("Pattern…", "Массив…"),
    ("Placement", "Размещение"),
    ("Recover", "Восстановить"),
    ("Recover unsaved work", "Восстановить несохранённую работу"),
    ("Redundant", "Избыточные"),
    ("Refusal", "Отказ"),
    ("Reopen saved files", "Открыть сохранённые файлы"),
    (
        "Reopening opens each file as it is saved on disk now. Changes that were discarded or never saved are not part of it; work a crash interrupted is offered under Recover unsaved work.",
        "Каждый файл откроется в том виде, в каком он сейчас сохранён на диске. Несохранённые или отклонённые изменения сюда не входят; аварийные копии показаны в разделе «Восстановить несохранённую работу».",
    ),
    ("Replace", "Заменить"),
    ("Replace existing file?", "Заменить существующий файл?"),
    ("Restore", "Восстановить"),
    ("Revolve…", "Вращение…"),
    (
        "Sample dimensions take numbers only.",
        "Размеры шаблона принимают только числа.",
    ),
    (
        "Sample plate (a template with a fixed shape)",
        "Учебная пластина (шаблон с заданной формой)",
    ),
    ("Save 3MF…", "Сохранить 3MF…"),
    ("Save STL…", "Сохранить STL…"),
    (
        "Separate files by body name",
        "Отдельные файлы по именам тел",
    ),
    ("Shell…", "Оболочка…"),
    ("Show", "Показать"),
    ("Sketch", "Эскиз"),
    ("Sketch solves", "Решение эскизов"),
    ("Snap…", "Защёлка…"),
    ("Solids", "Твёрдые тела"),
    ("Source", "Источник"),
    ("Status", "Состояние"),
    ("Sweep…", "По пути…"),
    ("Tessellation", "Триангуляция"),
    (
        "This tab has an unfinished form",
        "В этой вкладке есть незавершённая форма",
    ),
    ("Thread…", "Резьба…"),
    ("Tree row", "Строка дерева"),
    ("Triangles", "Треугольники"),
    ("Under-constrained", "Недоопределён"),
    ("Unnamed sketch", "Эскиз без имени"),
    (
        "Unsaved changes: the file on disk is unchanged until you Save.",
        "Есть несохранённые изменения: файл на диске не обновится до сохранения.",
    ),
    ("Validation", "Проверка"),
    ("Vertex", "Вершина"),
    ("Width", "Ширина"),
];

const _: () = verify_sorted(CATALOG);

macro_rules! ui_tr {
    ($lang:expr, $en:literal) => {{
        const RU: &str = $crate::i18n::lookup($crate::i18n::CATALOG, $en);
        $crate::i18n::pick($lang, $en, RU)
    }};
}
pub(crate) use ui_tr;

macro_rules! ui_text {
    ($en:literal) => {{
        const RU: &str = $crate::i18n::lookup($crate::i18n::CATALOG, $en);
        $crate::i18n::Text::new($en, RU)
    }};
}
pub(crate) use ui_text;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_sorted_non_empty_and_uses_short_dashes() {
        assert_valid_catalog(CATALOG);
    }

    #[test]
    fn russian_plural_categories_cover_units_teens_and_hundreds() {
        use PluralRu::{Few, Many, One};
        for (n, expected) in [
            (0, Many),
            (1, One),
            (2, Few),
            (3, Few),
            (4, Few),
            (5, Many),
            (10, Many),
            (11, Many),
            (12, Many),
            (13, Many),
            (14, Many),
            (19, Many),
            (20, Many),
            (21, One),
            (22, Few),
            (24, Few),
            (25, Many),
            (101, One),
            (102, Few),
            (111, Many),
            (112, Many),
            (114, Many),
            (121, One),
        ] {
            assert_eq!(plural_ru(n), expected, "n={n}");
        }
    }

    #[test]
    fn solids_count_uses_whole_russian_phrases() {
        assert_eq!(solids_count(Language::English, 1), "1 solid");
        assert_eq!(solids_count(Language::English, 2), "2 solids");
        assert_eq!(solids_count(Language::Russian, 1), "1 твёрдое тело");
        assert_eq!(solids_count(Language::Russian, 2), "2 твёрдых тела");
        assert_eq!(solids_count(Language::Russian, 5), "5 твёрдых тел");
        assert_eq!(solids_count(Language::Russian, 11), "11 твёрдых тел");
        assert_eq!(solids_count(Language::Russian, 21), "21 твёрдое тело");
    }

    #[test]
    fn context_defaults_to_english_and_switches_live() {
        let ctx = egui::Context::default();
        assert_eq!(Language::of(&ctx), Language::English);
        assert_eq!(Language::preference(&ctx), LanguagePreference::System);
        Language::configure(&ctx, LanguagePreference::System, Language::Russian);
        assert_eq!(Language::of(&ctx), Language::Russian);
        Language::set_preference(&ctx, LanguagePreference::English);
        assert_eq!(Language::of(&ctx), Language::English);
        Language::set_preference(&ctx, LanguagePreference::System);
        assert_eq!(Language::of(&ctx), Language::Russian);
    }

    #[test]
    fn language_preference_round_trips_wire_encoding() {
        for pref in [
            LanguagePreference::System,
            LanguagePreference::English,
            LanguagePreference::Russian,
        ] {
            assert_eq!(LanguagePreference::decode(pref.encode()), Some(pref));
        }
        assert_eq!(LanguagePreference::decode("de"), None);
    }
}
