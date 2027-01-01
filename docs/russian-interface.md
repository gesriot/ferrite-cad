# Russian interface

FerriteCAD can display its window in English or Russian. Open **Language / Язык**
on the start page or in the **View** tab (**Вид**) and choose:

- **System** (**Системный**) – follow the display language of macOS or Windows,
  or the locale on Linux. Any language other than Russian gives English.
- **English** – always show English.
- **Русский** – always show Russian.

The switch takes effect immediately without restarting and applies to all open
tabs. The choice is saved in `interface-language` inside the same user folder as
the window layout and last tabs, using the same atomic writes, link checks and
forward-version guard.

## What changes and what stays unchanged

- **Translated**: window controls, menus, ribbons, tooltips, forms, dialogs,
  3D feature editors, sketch mode, refusals, tabs, start page, model tree labels
  and notes, status bar, dates and newly created default object names across all
  creation forms (for example `Эскиз 1`, `Плоскость 1`, `Вытягивание 1`, `Блок 1`
  when created in Russian).
- **Unchanged**: existing object names stored in a document, file paths, native
  `.fcad` files, CLI arguments and output, JSON output, launch journals,
  keyboard shortcuts and expression units (`mm`, `in`, `ft`, `deg`, `rad`).
- **Command search**: typing into command search (`S`) matches both Russian and
  English command names when Russian is active.

## Plural forms

Russian counts use whole-phrase formatting with three grammatical forms
(`n % 10 == 1 && n % 100 != 11`, `2..=4` excluding `12..=14`, and everything
else):

- Bodies: `1 тело`, `2 тела`, `5 тел`, `21 тело`
- Solids: `1 твёрдое тело`, `2 твёрдых тела`, `5 твёрдых тел`
- Sketches: `1 эскиз`, `2 эскиза`, `5 эскизов`
- Unbuilt features: `1 операция не строится`, `2 операции не строятся`,
  `5 операций не строятся`
- Objects: `Удалить 1 объект?`, `Удалить 2 объекта?`, `Удалить 5 объектов?`

## English–Russian glossary

### Window, menus and start page

| English | Russian | Notes |
| --- | --- | --- |
| Language / Язык | Language / Язык | Kept bilingual so the menu is always findable |
| System (Language) | Системный | Masculine agreement with «язык» |
| System (Theme) | Системная | Feminine agreement with «тема» |
| Light / Dark | Светлая / Тёмная | Theme options |
| File | Файл | Top-bar menu |
| Model / Sketch / Inspect / View | Модель / Эскиз / Проверка / Вид | Ribbon tabs |
| New / New… | Новый / Новый… | Start page / File menu |
| Open | Открыть | |
| Save / Save As… | Сохранить / Сохранить как… | |
| Undo / Redo | Отменить / Вернуть | |
| Export STEP… / STL… / FBX… / DXF… / 3MF… | Экспорт STEP… / STL… / FBX… / DXF… / 3MF… | |
| Drawing… | Чертёж… | |
| Import STEP… | Импорт STEP… | |
| Recent files | Недавние файлы | |
| Examples | Примеры | |
| Plate / Washer / Angle bracket | Пластина / Шайба / Уголок | Built-in examples |
| Untitled | Без имени | Display name for unsaved tabs |
| 3D model / Sheet 1 | 3D-модель / Лист 1 | Document sheet switcher |
| Ready / No document | Готово / Нет документа | Status bar |
| Reopen / Recovery / Checkpoints | Открыть снова / Восстановление / Контрольные точки | Start page and right panel |

### Model ribbon groups and commands

| English | Russian | Ribbon caption (Russian) |
| --- | --- | --- |
| Sketches | Эскизы | Group |
| New sketch… | Новый эскиз… | Эскиз |
| Edit sketch… | Правка эскиза… | Правка / эскиза (2 lines) |
| Plane… | Плоскость… | Плоскость |
| Create | Создать | Group |
| Extrude… | Вытянуть… | Вытянуть |
| Revolve… | Вращение… | Вращение |
| Rib… | Ребро… | Ребро |
| Boss… | Стойка… | Стойка |
| Text… | Текст… | Текст |
| Hole… | Отверстие… | Отверстие |
| Sweep… | По пути… | По / пути (2 lines) |
| Pipe… | Труба… | Труба |
| Loft… | По сечениям… | По / сечениям (2 lines) |
| Helix… | Спираль… | Спираль |
| Modify | Изменить | Group |
| Fillet… | Скругление… | Скругление |
| Chamfer… | Фаска… | Фаска |
| Shell… | Оболочка… | Оболочка |
| Draft… | Уклон… | Уклон |
| Cut… | Вырез… | Вырез |
| Repeat | Повторить | Group |
| Pattern… | Массив… | Массив |
| Mirror… | Зеркало… | Зеркало |
| Bodies | Тела | Group |
| Combine… | Булева… | Булева |
| Move… | Сдвиг… | Сдвиг |
| Scale… | Масштаб… | Масштаб |
| Copy… | Копия… | Копия |
| Split… | Разрезать… | Разрезать |
| Keep solid pieces | Оставить части | Оставить |
| Faces | Грани | Group |
| Thread… | Резьба… | Резьба |
| Lip… | Бортик… | Бортик |
| Snap… | Защёлка… | Защёлка |
| Joint… | Шипы… | Шипы |
| Grid… | Решётка… | Решётка |
| Move faces… | Сдвиг граней… | Сдвиг / граней (2 lines) |
| Delete faces… | Удалить грани… | Удалить / грани (2 lines) |
| Reference (Model group) | Опоры | Group |
| Axis… | Ось… | Ось |
| Point… | Точка… | Точка |
| Data | Данные | Group |
| Parameters… | Параметры… | Параметры |
| Shapes | Фигуры | Group |
| Box… | Блок… | Блок |
| Cylinder… | Цилиндр… | Цилиндр |
| Sphere… | Сфера… | Сфера |
| Cone… | Конус… | Конус |
| Torus… | Тор… | Тор |

### Inspect and View ribbons

| English | Russian | Notes |
| --- | --- | --- |
| Measure | Измерить | Inspect |
| Size | Габариты | Inspect |
| Mass | Масса | Inspect |
| Section | Разрез | Inspect |
| Orientation | Виды | View group |
| Front / Back / Left / Right / Top / Bottom / Iso | Спереди / Сзади / Слева / Справа / Сверху / Снизу / Изо | Standard views |
| Frame (View group) / Frame (command) / Fit all | Кадр / В кадр / Всё в кадр | Group vs action |
| Camera / Projection | Камера / Проекция | View group and projection command |
| Perspective / Orthographic | Перспектива / Ортогональная | |
| Visibility | Видимость | View group and inspector header |
| Hide / Isolate / Restore / Show all | Скрыть / Изолировать / Вернуть / Показать все | Visibility commands |
| Theme | Тема | View menu |

### Sketch ribbon

| English | Russian | Notes |
| --- | --- | --- |
| Draw / Edit / Rules / Dimensions | Рисовать / Правка / Ограничения / Размеры | Sketch groups |
| Select / Project | Выбор / Проекция | |
| Point / Line / Midpoint line / Centerline | Точка / Отрезок / От середины / Осевая | |
| Rectangle / Center rectangle / 3-point rectangle | Прямоугольник / От центра / По 3 точкам | |
| Circle / 2-point circle / 3-point circle | Окружность / По диаметру / По 3 точкам | |
| 2 tangents / 3 tangents / Ellipse | По 2 касательным / По 3 касательным / Эллипс | |
| 3-point arc / Center arc / Tangent arc | Дуга / Дуга от центра / Касательная дуга | |
| Spline / Text / Slot / Polygon | Сплайн / Текст / Паз / Многоугольник | |
| Trim / Extend / Offset / Fillet / Chamfer / Mirror | Обрезать / Удлинить / Смещение / Скругление / Фаска / Зеркало | |
| Patterns / Delete / Construction / Icons / Look at sketch | Массивы / Удалить / Вспомогательная / Значки / На эскиз | |
| Coincident / Horizontal / Vertical | Совпадение / Горизонтально / Вертикально | Constraints |
| Parallel / Perpendicular / Equal / Collinear / Fix | Параллельно / Перпендикулярно / Равенство / Коллинеарно / Фиксация | Constraints |
| Tangent / Symmetric / Midpoint / Point on curve | Касание / Симметрия / Середина / Точка на кривой | Constraints |
| Distance / Radius / Diameter / Angle | Расстояние / Радиус / Диаметр / Угол | Dimensions |
| Reference (Sketch) / Make reference / Make driving | Справочный / Сделать справочным / Сделать управляющим | Reference dimensions |
| Finish / Stop / Cancel | Готово / Стоп / Отмена | Sketch completion |

### Model tree, inspector and core CAD terms

| English | Russian | Notes |
| --- | --- | --- |
| Assembly / Instance / Mate | Сборка / Экземпляр / Сопряжение | Read-only assembly rows |
| Grounded / Ungrounded | Закреплён / Не закреплён | Instance mobility |
| Rigid / Revolute / Slider / Cylindrical / Planar | Жёсткое / Вращательное / Поступательное / Цилиндрическое / Плоское | Mate types |
| Body | Тело (tree kind: тело) | |
| solid | твёрдое тело | |
| Sketch | Эскиз (tree kind: эскиз) | |
| datum plane / datum axis / datum point | плоскость / ось / точка | Tree kinds |
| Face / Edge / Vertex | Грань / Ребро / Вершина | Selection inspector |
| Part | Деталь | Right panel summary |
| Material / Custom / Apply material / Clear | Материал / Свой / Применить материал / Очистить | Body material block in Details |
| Details / Model details | Сведения / Сведения о модели | |
| Identifiers / Copy UUID | Идентификаторы / Копировать UUID | |
| Actions | Действия | |
| Other objects | Другие объекты | Tree section |
| Rename… / Delete / Delete with dependents… | Переименовать… / Удалить / Удалить с зависимыми… | Tree context menu |
| Suppress / Unsuppress | Отключить / Включить | Feature suppression |
| Roll back to here / Roll to end | Откатить сюда / Вернуть в конец | History rollback |
| Groove / Hook / Catch / Fingers / Sockets | Паз / Крючок / Ответная часть / Шипы / Гнёзда | Print-detail tree kinds |
| Extrude / Split / Combine / Delete faces | Вытягивание / Разделение / Булева операция / Удаление граней | Names in the tree. Their buttons are verbs or short forms |
| Edit `<Operation>`… | Правка: `<Операция>`… | Tree edit actions |
| Consumed by `<Name>` | Использовано в «`<Name>`» | Consumer link |
| Grid (viewport step) | Сетка | Separate from Faces «Решётка» |
| Selection filter / Select other | Фильтр выбора / Выбрать другое | Viewport overlay |
| Restore (checkpoint) | Восстановить | Separate from Visibility «Вернуть» |

### Forms, dialogs and 3D feature controls

| English | Russian | Notes |
| --- | --- | --- |
| Apply / Cancel / Close | Применить / Отмена / Закрыть | Common form buttons |
| Blind / Symmetric / Through all / Up to next | На глубину / Симметрично / Насквозь / До ближайшей | Extrude and hole extents |
| Up to face / Up to vertex | До грани / До вершины | Referenced end conditions |
| New body / Add / Cut / Intersect | Новое тело / Добавить / Вырезать / Пересечение | Solid operations |
| Flip direction / Into part / Out of part | Сменить сторону / Внутрь детали / Из детали | Direction controls |
| Along normal / Against normal | По нормали / Против нормали | Datum-plane directions |
| Inward / Outward / Both sides / Whole part | Внутрь / Наружу / Обе стороны / Вся деталь | Shell, offset and rib modes |
| Custom / Clearance for M… / Tapped M… | Свой / Под винт M… / Резьбовое M… | Hole presets (ISO designations stay M…) |
| Simple / Counterbore / Countersink | Простое / Цековка / Зенковка | Hole head types |
| Flat / Drill | Плоское / Сверло | Blind hole bottom |
| Shaft / Hole / Modeled / Designation only | Вал / Отверстие / Модельная / Условная | Thread options |
| Left-handed / Other end / Gap per side | Левая / С другого конца / Зазор на сторону | Thread options |
| Linear / Circular / Along curve / Mirror | Линейный / Круговой / По кривой / Зеркало | Pattern types |
| Translate / Rotate / Align / Compensate for shrinkage | Перенос / Поворот / Совместить / Учёт усадки | Move / Copy / Scale options |
| Parameters / Expression / Value / Consumers / Sizes | Параметры / Выражение / Значение / Используется в / Размеры | Parameter and size-table dialog |
| Export STL… / Separate files by body name / Open in slicer | Экспорт STL… / Отдельные файлы по именам тел / Открыть в слайсере | Mesh export dialog |
| New document / Empty document / Sample plate | Новый документ / Пустой документ / Учебная пластина | Document creation dialog |
| Degrees of freedom / Fully constrained | Степени свободы / Полностью определено | Sketch solver status |
| Open ends / Import outline… / Lost projections | Открытые концы / Импорт контура… / Потерянные проекции | Sketch diagnostics and outline import |

## Messages and first parts

Window messages are translated after the model has resolved object names and
formatted the values in the document's units. Identifiers in expanded error
details remain available for copying. The command line, diagnostics in logs,
drawing sheets and exported PDF content keep their original wording.

Open the Russian lessons for the [box](first-parts/ru/box.md),
[bracket](first-parts/ru/bracket.md) and [shaft](first-parts/ru/shaft.md).
A sample's existing names, such as `Plate`, also appear in the Russian window.

| English | Russian |
| --- | --- |
| Missing reference | Отсутствующая ссылка |
| Constraint | Ограничение |
| Reference dimension | Справочный размер |
| Profile | Профиль |
| Coincident | Совпадение |
| Tangent | Касание |
| Preview unavailable | Предпросмотр недоступен |
| Identifiers | Идентификаторы |
