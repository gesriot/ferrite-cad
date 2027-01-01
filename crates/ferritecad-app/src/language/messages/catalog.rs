// SPDX-License-Identifier: MIT
//! Sentences owned by the model and job crates. Keep each format string in
//! its original spelling. Numbered slots in Russian may change the order.

pub(super) struct Group {
    #[cfg(test)]
    pub source: &'static str,
    pub messages: &'static [(&'static str, &'static str)],
}

#[rustfmt::skip]
pub(super) const GROUPS: &[Group] = &[
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/assembly.rs",
        messages: &[
            ("Closed mate loop is not supported: {} (via {}).", "Цепочка сопряжений замкнута через {1}. Разомкните её ({0})."),
            ("Grounded instances {} are connected by mates; unground one or remove a mate.", "Закреплённые экземпляры {0} связаны сопряжениями. Открепите один экземпляр или удалите сопряжение."),
            ("STEP definition {definition_key:?} of {import} is already registered as a component", "Деталь {0} из STEP {1} уже входит в сборку"),
            ("STEP import {import} has no definition {definition_key:?}", "В файле STEP {0} нет детали {1}"),
            ("assembly component '{}' references missing STEP import {import}", "У компонента «{0}» нет источника STEP {1}"),
            ("assembly component '{}' references missing or non-Body object {body}", "У компонента «{0}» нет тела {1}"),
            ("assembly placement cannot be orthonormalised to a proper rotation", "Не удалось восстановить поворот компонента"),
            ("assembly placement contains a non-finite value", "Положение сборки задано неконечным числом"),
            ("assembly placement must be a proper right-handed rigid motion without reflection", "Положение сборки не должно включать отражение"),
            ("assembly placement must be a rigid rotation and translation without scale or shear", "Для размещения сборки допустимы только поворот и перенос"),
            ("body {body} is already registered as an assembly component", "Тело {0} уже входит в сборку"),
            ("duplicate assembly component id {}", "Повторяется идентификатор компонента {0}"),
            ("duplicate assembly instance id {}", "Повторяется идентификатор экземпляра {0}"),
            ("duplicate assembly mate id {}", "Повторяется идентификатор сопряжения {0}"),
            ("external component '{}' has invalid snapshot length {source_byte_len}", "Недопустимый размер сохранённой копии компонента «{0}» ({1} байт)"),
            ("external component '{}' stores a non-canonical file name {name:?}", "В компоненте «{0}» неверно записано имя файла {1}"),
            ("external part body {body} from source {source} is already registered as a component", "Тело {0} из файла {1} уже входит в сборку"),
            ("instance '{}' references unknown component {}", "Экземпляр «{0}» ссылается на неизвестный компонент {1}"),
            ("invalid STEP face correspondence on assembly component", "Нарушено соответствие граней STEP в компоненте сборки"),
            ("invalid external component file name {raw:?}", "Недопустимое имя файла внешнего компонента {0}"),
            ("mate '{}' ({}) cannot use in-plane slide_x/slide_y offsets", "Сопряжение «{0}» не допускает сдвига в плоскости"),
            ("mate '{}' ({}) does not accept angular limits", "Для сопряжения «{0}» нельзя задать пределы угла"),
            ("mate '{}' ({}) does not accept linear limits", "Для сопряжения «{0}» нельзя задать пределы перемещения"),
            ("mate '{}' angle {:.6} deg is outside limits [{:.6}..{:.6} deg]", "Угол {1} deg в сопряжении «{0}» выходит за пределы от {2} до {3} deg"),
            ("mate '{}' cannot connect an instance to itself", "Нельзя соединить экземпляр с самим собой в сопряжении «{0}»"),
            ("mate '{}' offset {} mm is outside limits [{}..{} mm]", "Сдвиг {1} mm в сопряжении «{0}» выходит за пределы от {2} до {3} mm"),
            ("mate '{}' references unknown instance {}", "Сопряжение «{0}» ссылается на неизвестный экземпляр {1}"),
            ("mate anchor must select exactly one entity (selection: one)", "Выберите один элемент для привязки сопряжения"),
            ("mate anchor {} cannot reference a {}", "Выбранный элемент нельзя использовать как опору сопряжения {0}"),
            ("mate limits min ({min}) must not exceed max ({max})", "Нижний предел {0} не может быть больше верхнего {1}"),
            ("singular rotation matrix", "Вырожденная матрица поворота"),
            ("{what} name must be 1 to {MAX_NAME_CHARS} printable characters", "Длина имени должна быть от 1 до {1} печатных символов"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/boss.rs",
        messages: &[
            ("boss height must be positive", "Высота стойки должна быть положительной"),
            ("draft must be at least zero and less than 90 degrees", "Угол уклона должен быть от 0 до 90° без верхней границы"),
            ("select one face to limit the bosses", "Выберите одну грань, ограничивающую стойки"),
            ("the bore must be nonnegative and smaller than the outside diameter", "Диаметр отверстия должен быть неотрицательным и меньше наружного диаметра"),
            ("the root radius cannot be negative", "Радиус у основания не может быть отрицательным"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/candidate.rs",
        messages: &[
            ("Choose a different body for the catch.", "Для ответной части выберите другое тело."),
            ("Choose a different body for the groove.", "Для паза выберите другое тело."),
            ("Choose a different body for the sockets.", "Для гнёзд выберите другое тело."),
            ("Draft {} requires a datum plane, got {}", "Для уклона {0} нужна опорная плоскость"),
            ("Select a hook as the source of the catch.", "Выберите крючок для построения ответной части."),
            ("Select a lip as the source of the groove.", "Выберите бортик для построения паза."),
            ("Select the fingers that define the sockets.", "Выберите шипы для построения гнёзд."),
            ("The projection source operation is missing", "Исходная операция проекции не найдена"),
            ("duplicate parameter name '{name}'", "Имя параметра «{0}» уже занято"),
            ("enter a non-empty, single-line object name", "Введите непустое имя объекта в одну строку"),
            ("new object ordinal overflows", "Больше нельзя добавить объекты в этот документ"),
            ("object {id} already exists", "Объект {0} уже существует"),
            ("object {id} is not a parameter", "Объект {0} не является параметром"),
            ("object {id} {owner} depends on parameter {}, which failed", "Объект {0} зависит от параметра {2}, который не удалось вычислить"),
            ("object {id}'s saved payload cannot be rewritten losslessly by this build", "В этой сборке нельзя перезаписать данные объекта {0} без потерь"),
            ("object {} has the wrong kind for {}", "Объект {0} неподходящего типа"),
            ("the selected sketch is missing", "Не найден выбранный эскиз"),
            ("unknown object {}", "Объект {0} не найден"),
            ("{kind} {name:?} is not a sketch", "Для объекта {1} нужен эскиз"),
            ("{kind} {} requires a sketch, got {}", "Для операции {1} нужен эскиз"),
            ("{kind} ‘{name}’ has a missing support", "У объекта «{1}» нет опоры"),
            ("{kind} ‘{name}’ would create a cycle through ‘{via}’", "Объект «{1}» создаст циклическую зависимость через «{2}»"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/candidate/assembly.rs",
        messages: &[
            ("assembly instance {} collides with an imported STEP occurrence", "Идентификатор экземпляра сборки {0} уже занят экземпляром из STEP"),
            ("component '{}' is not an external .fcad part", "Компонент «{0}» не связан с внешней деталью .fcad"),
            ("object {body} is not a Body", "Объект {0} не является телом"),
            ("object {import} is not an imported STEP object", "Объект {0} не импортирован из STEP"),
            ("remove instance '{}' before removing component '{}'", "Прежде чем удалить компонент «{1}», удалите экземпляр «{0}»"),
            ("remove mate '{}' before removing instance '{}'", "Прежде чем удалить экземпляр «{1}», удалите сопряжение «{0}»"),
            ("specify either placement or delta, not both", "Задайте либо положение, либо смещение"),
            ("this document has no assembly", "В документе нет сборки"),
            ("unknown STEP import {import} for assembly component", "Источник STEP {0} для компонента сборки не найден"),
            ("unknown assembly component {component}", "Не найден компонент сборки {0}"),
            ("unknown assembly instance {instance}", "Не найден экземпляр сборки {0}"),
            ("unknown assembly mate {mate}", "Не найдено сопряжение {0}"),
            ("unknown assembly {id}", "Сборка {0} не найдена"),
            ("unknown body {body} for assembly component", "Тело {0} для компонента сборки не найдено"),
            ("updated external file does not contain the original Body {}", "В обновлённом внешнем файле нет исходного тела {0}"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/candidate/sizes.rs",
        messages: &[
            ("This size table is no longer present.", "Таблица размеров больше недоступна."),
            ("Unknown column {id}", "Столбец {0} не найден"),
            ("Use true or false for Enabled.", "В столбце включения введите true или false."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/candidate/tree.rs",
        messages: &[
            ("Combine needs a solid result in the empty target Body ‘{}’", "Булева операция должна создать твёрдое тело в пустом целевом теле «{0}»"),
            ("unknown object {id}", "Объект {0} не найден"),
            ("{} cannot be suppressed; only history features can be suppressed", "Отключить можно только операцию из истории. Выбран объект «{0}»"),
            ("{} is not a Body; only a Body can be rolled back.", "«{0}» не является телом. Откат доступен только для тел."),
            ("‘{name}’ is an imported STEP scene without a Body history", "«{0}» – модель из STEP без истории построения тела"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/combine.rs",
        messages: &[
            ("Combine needs one or more distinct tool Bodies", "Выберите хотя бы одно тело-инструмент без повторов"),
            ("Combine on {name} needs at least one tool Body", "Для булевой операции над «{0}» выберите хотя бы одно тело-инструмент"),
            ("Combine requires Add, Cut or Intersect", "Для булевой операции выберите добавление, вырез или пересечение"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/curve_edit/corners.rs",
        messages: &[
            ("Detach the projection before shortening it", "Сначала отсоедините проекцию"),
            ("Radius too large. Use less than {} and leave both sides above sketch tolerance.", "Слишком большой радиус. Введите значение меньше {0}. Обе стороны должны остаться длиннее допуска эскиза."),
            ("another curve is tangent to a side at this corner. Replace that Tangent with Coincident first", "В этом углу другая кривая касается стороны. Сначала замените «Касание» на «Совпадение»"),
            ("choose Fillet or Chamfer", "Выберите «Скругление» или «Фаска»"),
            ("choose a corner, not a smooth or overlapping joint", "Выберите угол без касания и наложения сторон"),
            ("choose a start or end of a line or arc", "Выберите начало или конец отрезка или дуги"),
            ("choose two different curves meeting at their ends", "Выберите две разные кривые с общей конечной точкой"),
            ("choose two ends in this drawing", "Выберите две конечные точки в этом эскизе"),
            ("enter a positive radius above sketch tolerance", "Введите положительный радиус больше допуска эскиза"),
            ("enter positive chamfer distances that leave both sides intact", "Введите положительные размеры фаски, при которых сохранятся обе стороны"),
            ("radius makes a detail smaller than sketch tolerance", "При таком радиусе размер элемента меньше допуска эскиза"),
            ("the chamfer would have zero length", "Длина фаски будет нулевой"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/curve_edit/cuts.rs",
        messages: &[
            ("extend needs the start or end of a line or arc", "Для удлинения выберите начало или конец отрезка или дуги"),
            ("no intersection divides this curve", "На этой кривой нет пересечений"),
            ("no intersection in the extension direction", "В направлении удлинения нет пересечений"),
            ("pick a point on the drawn curve to trim", "Укажите точку на кривой, которую нужно обрезать"),
            ("pick inside the portion to trim, away from an intersection", "Щёлкните внутри удаляемого участка, подальше от пересечения"),
            ("trimming a circle needs two distinct intersections", "Для обрезки окружности нужны две разные точки пересечения"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/curve_edit/mirror.rs",
        messages: &[
            ("Mirror cannot constrain Bezier handles.", "Зеркало не поддерживает ограничения для управляющих точек кривой Безье."),
            ("Mirror does not accept sketch text.", "Зеркало не поддерживает текст эскиза."),
            ("cannot mirror a degenerate arc", "Нельзя отразить вырожденную дугу"),
            ("choose a nonzero line as the mirror axis", "Выберите ненулевой отрезок как ось зеркала"),
            ("choose curves in this drawing", "Выберите кривые в этом эскизе"),
            ("pick each curve once and leave the mirror axis out of the selection", "Выберите каждую кривую один раз и исключите ось зеркала"),
            ("the selected geometry already lies on or across the mirror axis", "Выбранная геометрия уже лежит на оси зеркала или пересекает её"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/curve_edit/mod.rs",
        messages: &[
            ("Detach the projection before trimming or extending it", "Перед обрезкой или удлинением отсоедините проекцию"),
            ("Trim and Extend cannot use a spline as a curve or cutting boundary", "Нельзя обрезать или удлинить сплайн либо использовать его как границу"),
            ("choose Trim or Extend", "Выберите «Обрезать» или «Удлинить»"),
            ("choose a curve in this drawing", "Выберите кривую в этом эскизе"),
            ("choose a nondegenerate line, circle or arc", "Выберите невырожденный отрезок, окружность или дугу"),
            ("curve edits require a sketch solver for constrained geometry", "Для правки кривых с ограничениями нужен решатель эскизов"),
            ("select a chain to offset", "Выберите цепочку для смещения"),
            ("select curves to mirror", "Выберите кривые для отражения"),
            ("the edit would move {} when solved", "После расчёта сместится {0}"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/curve_edit/offset.rs",
        messages: &[
            ("A constant-distance offset of an ellipse cannot be stored exactly. Draw a separate contour.", "Нельзя точно сохранить равноудалённую кривую для эллипса. Постройте отдельный контур."),
            ("Add Tangent between {} and {} before using Keep distance.", "Перед сохранением расстояния задайте касание между «{0}» и «{1}»."),
            ("Offset cannot follow a chain through a spline", "Цепочка смещения не может проходить через сплайн"),
            ("Offset does not support splines", "Смещение сплайнов пока недоступно"),
            ("Offset needs a positive distance. For zero use Point on curve or Collinear.", "Задайте положительное смещение. Для нулевого используйте «Точка на кривой» или «Коллинеарно»."),
            ("enter a positive offset distance above the sketch tolerance", "Введите положительное смещение больше допуска эскиза"),
            ("offset needs a nondegenerate line, arc or circle", "Для смещения нужен невырожденный отрезок, дуга или окружность"),
            ("offset needs a single chain without branches", "Для смещения нужна одна цепочка без ответвлений"),
            ("offset needs one connected chain or a single circle", "Для смещения нужна одна непрерывная цепочка или одна окружность"),
            ("select a curve to offset", "Выберите кривую для смещения"),
            ("select curves from this sketch", "Выберите кривые из этого эскиза"),
            ("select each curve only once", "Выберите каждую кривую только один раз"),
            ("the offset curves cannot meet at a corner", "Смещённые кривые не сходятся в углу"),
            ("the offset leaves a gap at a corner", "После смещения в углу останется зазор"),
            ("the offset would collapse a radius", "При таком смещении радиус исчезнет"),
            ("the offset would collapse or reverse a curve", "При таком смещении кривая исчезнет или сменит направление"),
            ("the offset would intersect or overlap itself", "После смещения кривая пересечёт себя или наложится сама на себя"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/datum.rs",
        messages: &[
            ("a tangent plane needs one cylindrical or conical face", "Для касательной плоскости выберите одну цилиндрическую или коническую грань"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/dependent_closure.rs",
        messages: &[
            ("missing history feature {id}", "В истории нет операции {0}"),
            ("the stored history is incomplete or cyclic", "История операций неполна или содержит цикл"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/document.rs",
        messages: &[
            ("display angle unit must measure angles, found {angle}", "Выберите единицу угла вместо «{0}»"),
            ("display length unit must measure length, found {length}", "Выберите единицу длины вместо «{0}»"),
            ("object {id} is missing or has a different kind", "Объект {0} отсутствует или имеет другой тип"),
            ("object {id} of type {stored_kind} does not match its stored hash", "Данные объекта {0} не соответствуют сохранённой контрольной сумме"),
            ("object {id} of type {stored_kind} has envelope type {}", "В документе не совпадают типы объекта {0}"),
            ("removing object {id}; something may still depend on it", "Не удалось удалить объект {0}. Проверьте, какие операции от него зависят"),
            ("{} already exists; creating would destroy it", "Файл «{0}» уже существует. Выберите другое имя, чтобы сохранить исходный файл"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/document/assembly.rs",
        messages: &[
            ("Assembly checksum mismatch.", "Контрольная сумма сборки не совпадает."),
            ("Assembly payload exceeds 16 MiB.", "Размер данных сборки превышает 16 МиБ."),
            ("Trailing bytes after assembly.", "Лишние данные после сборки."),
            ("assembly source {source} checksum mismatch", "Контрольная сумма источника сборки {0} не совпадает"),
            ("assembly source {source} is missing from this document", "В документе нет источника сборки {0}"),
            ("assembly source {source} is not stored in this document", "Источник сборки {0} не сохранён в документе"),
            ("decoding assembly", "Не удалось прочитать сборку"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/document/checkpoint.rs",
        messages: &[
            ("a checkpoint image must be this document's model without checkpoints", "Контрольная точка должна содержать модель этого документа без других контрольных точек"),
            ("a checkpoint image needs a UTF-8 working path", "Для контрольной точки нужен путь в кодировке UTF-8"),
            ("a checkpoint name cannot contain control characters (tabs, line breaks)", "В имени контрольной точки нельзя использовать табуляцию, переносы строк и другие управляющие символы"),
            ("a checkpoint needs a name", "Укажите имя контрольной точки"),
            ("checkpoint image too large", "Копия модели слишком велика для контрольной точки"),
            ("checkpoints belong to one document and cannot be moved to another", "Контрольную точку нельзя перенести в другой документ"),
            ("closing a checkpoint working copy", "Не удалось закрыть рабочую копию контрольной точки"),
            ("copying a checkpoint image", "Не удалось скопировать модель контрольной точки"),
            ("copying the checkpoint list", "Не удалось скопировать список контрольных точек"),
            ("deleting a checkpoint", "Не удалось удалить контрольную точку"),
            ("flushing a checkpoint copy", "Не удалось записать копию контрольной точки на диск"),
            ("listing checkpoints", "Не удалось получить список контрольных точек"),
            ("measuring a checkpoint image", "Не удалось определить размер копии модели"),
            ("reading a checkpoint", "Не удалось прочитать контрольную точку"),
            ("reading a checkpoint image", "Не удалось прочитать копию модели"),
            ("reserving a checkpoint copy", "Не удалось выделить место для копии контрольной точки"),
            ("reserving a checkpoint image", "Не удалось выделить место для контрольной точки"),
            ("storing a checkpoint image", "Не удалось сохранить копию модели"),
            ("the document's checkpoint list is damaged: {what}", "Список контрольных точек повреждён"),
            ("the model changed after the checkpoint image was prepared", "После подготовки контрольной точки модель изменилась"),
            ("this document has no checkpoint {id}", "В документе нет контрольной точки {0}"),
            ("writing a checkpoint", "Не удалось записать контрольную точку"),
            ("writing a checkpoint image", "Не удалось записать копию модели для контрольной точки"),
            ("{} is open read-only: {reason}", "«{0}» доступен только для чтения"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/document/drawing.rs",
        messages: &[
            ("Check the dimension's view, position and named supports.", "Проверьте вид, положение и привязки размера."),
            ("Check the tolerance, fit and dimension text.", "Проверьте допуск, посадку и текст размера."),
            ("Drawing exceeds 16 MiB.", "Размер чертежа превышает 16 МиБ."),
            ("Drawing sheet checksum mismatch.", "Контрольная сумма листа не совпадает."),
            ("Invalid drawing sheet, title or view placement.", "Проверьте лист чертежа, его название и размещение видов."),
            ("Trailing bytes after drawing sheet.", "Лишние данные после листа чертежа."),
            ("Use ±0.1, +0.2/-0.1 or H7.", "Используйте ±0.1, +0.2/-0.1 или H7."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/document/sizes.rs",
        messages: &[
            ("Choose a parameter or a history feature.", "Выберите параметр или операцию в истории."),
            ("Missing size defaults.", "Нет исходных значений размеров."),
            ("Part sizes checksum mismatch.", "Контрольная сумма таблицы размеров не совпадает."),
            ("Part sizes exceed 16 MiB.", "Размер таблицы превышает 16 МиБ."),
            ("This column is already in Sizes.", "Этот столбец уже есть в таблице размеров."),
            ("Trailing bytes after part sizes.", "Лишние данные после таблицы размеров."),
            ("Unknown size ‘{name}’.", "Размер «{0}» не найден."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/entity_reference.rs",
        messages: &[
            ("an edge feature needs at least one reference", "Выберите хотя бы одно ребро"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/expression_edit.rs",
        messages: &[
            ("Boss needs a predecessor", "Для стойки нужен результат предыдущей операции"),
            ("Catch needs a wall.", "Для ответной части нужна стенка."),
            ("Changing the source requires a Copy", "Исходное тело можно менять только при копировании"),
            ("Choose a plate end for the fingers.", "Выберите торец пластины для шипов."),
            ("Choose the opposite plate end.", "Выберите противоположный торец пластины."),
            ("Combine needs a target Body with a previous feature", "Для булевой операции выберите тело с результатом предыдущей операции"),
            ("Copy needs an empty Body", "Для копии нужно пустое тело"),
            ("Delete faces needs a predecessor", "Для удаления граней нужен результат предыдущей операции"),
            ("Detach the projection before changing its geometry", "Перед правкой геометрии отсоедините проекцию"),
            ("Draft needs a predecessor", "Для уклона нужен результат предыдущей операции"),
            ("Grid needs a solid.", "Для решётки нужно твёрдое тело."),
            ("Groove needs a lid", "Для паза нужна крышка"),
            ("Hole needs a predecessor", "Для отверстия нужен результат предыдущей операции"),
            ("Hook needs a mounting face.", "Выберите грань для крепления крючка."),
            ("Keep tools requires Combine", "Сохранить инструменты можно только в булевой операции"),
            ("KeepSolids needs a predecessor", "Для выбора частей нужен результат предыдущей операции"),
            ("Lip needs a wall", "Для бортика нужна стенка"),
            ("Material requires a Body.", "Материал можно задать только для тела."),
            ("Motion requires a Move or Copy", "Для перемещения выберите операцию сдвига или копирования"),
            ("Move faces needs a predecessor", "Для сдвига граней нужен результат предыдущей операции"),
            ("Move needs a preceding result", "Для сдвига нужен результат предыдущей операции"),
            ("Only a Split has a cutting plane and side", "Плоскость разреза и сторону можно задать только для разделения"),
            ("Pattern needs a predecessor", "Для массива нужен результат предыдущей операции"),
            ("Rib needs a predecessor", "Для ребра нужен результат предыдущей операции"),
            ("Select a Hole for a screw size", "Выберите отверстие для задания размера винта"),
            ("Select a Thread to edit.", "Выберите резьбу для правки."),
            ("Select a grid to edit.", "Выберите решётку для правки."),
            ("Select a hook to edit.", "Выберите крючок для правки."),
            ("Select a projected curve", "Выберите спроецированную кривую"),
            ("Select an existing dimension", "Выберите существующий размер"),
            ("Shell needs a predecessor", "Для оболочки нужен результат предыдущей операции"),
            ("Split needs a preceding result", "Для разделения нужен результат предыдущей операции"),
            ("The sketch has no such projection", "В эскизе нет такой проекции"),
            ("This path belongs to a Pipe", "Этот путь принадлежит трубе"),
            ("Thread needs a predecessor", "Для резьбы нужен результат предыдущей операции"),
            ("Tool list requires Combine", "Список инструментов доступен только для булевой операции"),
            ("a STEP part needs an empty Body", "Для детали STEP нужно пустое тело"),
            ("a constant fillet has no end radius", "У скругления постоянного радиуса нет конечного радиуса"),
            ("choose an imported STEP source", "Выберите импортированный источник STEP"),
            ("constraint {} already exists", "Ограничение {0} уже существует"),
            ("curve {curve} must keep its geometry kind", "Нельзя менять тип кривой {0}"),
            ("curve {} already exists", "Кривая {0} уже существует"),
            ("edge feature needs a predecessor", "Для правки рёбер нужен результат предыдущей операции"),
            ("object {} is not a Sketch", "Объект {0} не является эскизом"),
            ("only a Draft has a neutral plane", "Нейтральную плоскость можно задать только для уклона"),
            ("only a Draft has a pull direction", "Направление вытяжки можно задать только для уклона"),
            ("only a Hole has a hole direction", "Направление сверления можно задать только для отверстий"),
            ("only a Hole has a hole extent", "Границу отверстия можно задать только для отверстий"),
            ("only a Hole has a hole head", "Форму входа можно задать только для отверстий"),
            ("only a Shell has a wall direction", "Направление стенки можно задать только для оболочки"),
            ("only a linear pattern has a second direction", "Второе направление доступно только для линейного массива"),
            ("only a pattern has a pattern source", "Источник можно задать только для массива"),
            ("only a pattern has pattern geometry", "Параметры размещения доступны только для массива"),
            ("select a boss feature", "Выберите стойку"),
            ("select a rib feature", "Выберите ребро жёсткости"),
            ("sketch has no constraint {constraint}", "В эскизе нет ограничения {0}"),
            ("sketch has no curve {curve}", "В эскизе нет кривой {0}"),
            ("the STEP source changed before replacement", "Исходный файл STEP изменился до замены"),
            ("the part belongs to another import", "Деталь относится к другому импорту"),
            ("the selected object is not a datum axis", "Выберите опорную ось"),
            ("the selected object is not a datum plane", "Выберите опорную плоскость"),
            ("the selected object is not a datum point", "Выберите опорную точку"),
            ("use one radius for {name}", "Задайте один радиус для «{0}»"),
            ("{} is not a Sketch; only a Sketch has editable curves.", "«{0}» не является эскизом. Править кривые можно только в эскизе."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/formula.rs",
        messages: &[
            ("'{name}' is reserved for a unit", "Имя «{0}» занято единицей измерения"),
            ("addition and subtraction require equal dimensions", "При сложении и вычитании размерности должны совпадать"),
            ("division by zero", "Деление на ноль"),
            ("expected a number, parameter or parenthesis", "Укажите число, параметр или скобку"),
            ("expected an operand", "Пропущено значение"),
            ("expected an operator", "Пропущен знак действия"),
            ("expected exponent digits", "После показателя степени нужны цифры"),
            ("functions are not supported in expressions", "В выражениях нельзя использовать функции"),
            ("invalid number", "Неверная запись числа"),
            ("invalid parameter name '{name}'", "Недопустимое имя параметра «{0}»"),
            ("unclosed parenthesis", "Скобка не закрыта"),
            ("unknown parameter '{name}'", "Неизвестный параметр «{0}»"),
            ("unknown unit '{name}'", "Неизвестная единица «{0}»"),
            ("unmatched closing parenthesis", "Лишняя закрывающая скобка"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/height_edit.rs",
        messages: &[
            ("extrude distance must be positive", "Расстояние вытягивания должно быть положительным"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/history.rs",
        messages: &[
            ("{feature} is not in the history of {label}.", "Операция «{0}» не входит в историю тела «{1}»."),
            ("{label} is empty and cannot roll back to {feature}.", "Тело «{0}» пусто. Откат к «{1}» невозможен."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/hole.rs",
        messages: &[
            ("Hole dimensions disagree with the screw designation", "Размеры отверстия не соответствуют обозначению винта"),
            ("hole head diameter must exceed the bore diameter", "Диаметр углубления под головку должен быть больше диаметра отверстия"),
            ("hole head must end before the blind depth", "Углубление под головку должно заканчиваться выше дна глухого отверстия"),
            ("hole {what} must be positive and finite", "Укажите положительный конечный размер отверстия"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/keep_solids.rs",
        messages: &[
            ("KeepSolids needs at least one face reference", "Выберите хотя бы одну грань сохраняемой части"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/model.rs",
        messages: &[
            ("A projection needs one edge or vertex and its matching sketch geometry", "Для проекции выберите одно ребро или вершину и соответствующую геометрию эскиза"),
            ("Add, Cut and Intersect need a predecessor", "Для добавления, выреза или пересечения нужен результат предыдущей операции"),
            ("Choose a nonnegative clearance smaller than the thread root radius.", "Задайте неотрицательный зазор меньше радиуса впадины резьбы."),
            ("Clearance and cutter radius must be zero or positive.", "Зазор и радиус фрезы не могут быть отрицательными."),
            ("Enter a positive height and thickness and a nonnegative clearance and top radius.", "Укажите положительные высоту и толщину. Зазор и верхний радиус не могут быть отрицательными."),
            ("Enter either a count from 1 to 1000 or a positive finger width. Set the other field to zero.", "Введите число шипов от 1 до 1000 или положительную ширину шипа. В другом поле укажите ноль."),
            ("Enter entry and release angles between 0 and 90 degrees, excluding the endpoints.", "Углы входа и выхода должны быть больше 0° и меньше 90°."),
            ("Move faces needs a finite, nonzero distance", "Сдвиг граней требует конечного ненулевого расстояния"),
            ("NewBody consumes no earlier result", "Для нового тела нельзя выбрать предыдущий результат"),
            ("Point-line distance must be positive. For zero use Point on curve or Collinear.", "Расстояние до прямой должно быть положительным. Для нуля выберите «Точка на кривой» или «Коллинеарно»."),
            ("Scale factors must be positive.", "Коэффициенты масштаба должны быть положительными."),
            ("Select one cylindrical face for Thread", "Выберите одну цилиндрическую грань для резьбы"),
            ("Select one flat end face for the joint.", "Выберите одну плоскую торцевую грань для шипов."),
            ("Select one flat face for the grid.", "Выберите одну плоскую грань для решётки."),
            ("Select one flat face for the snap.", "Выберите одну плоскую грань для защёлки."),
            ("Select one planar rim face.", "Выберите одну плоскую грань обода."),
            ("Sweep needs 2 different sketches, choose a separate path", "Для операции «По пути» нужны два разных эскиза. Выберите отдельную траекторию"),
            ("The draft or top radius leaves too little lip. Reduce the angle or radius.", "После уклона или скругления почти не остаётся бортика. Уменьшите угол или радиус."),
            ("Thread length must be positive and finite.", "Длина резьбы должна быть конечным положительным числом."),
            ("Use 1 to 1000 hooks and positive pitch. Leave more than twice the clearance between hooks.", "Укажите от 1 до 1000 крючков и положительный шаг. Расстояние между крючками должно превышать двойной зазор."),
            ("Use a line tangent to the ellipse and a separate endpoint coincidence.", "Задайте касание прямой с эллипсом и отдельно совпадение конечных точек."),
            ("Use a positive cell size, wall and pocket depth and a nonnegative margin.", "Укажите положительные размер ячейки, толщину стенки и глубину кармана. Отступ не может быть отрицательным."),
            ("Use positive width and thickness, length greater than thickness plus clearance, and clearance from zero to less than the hook reach.", "Задайте положительные ширину и толщину. Длина должна превышать сумму толщины и зазора. Зазор должен быть от нуля до вылета крючка, не включая сам вылет."),
            ("a cubic needs distinct control points", "Управляющие точки кубической кривой должны различаться"),
            ("a new body has no target for up to next", "У нового тела нет следующей грани для ограничения вытягивания"),
            ("a new-body extrude consumes no earlier result", "При вытягивании нового тела не указывайте предыдущий результат"),
            ("a new-body revolve consumes no earlier result", "При вращении нового тела не указывайте предыдущий результат"),
            ("a segment runs between two points, but this one names {} twice", "У отрезка должны быть две разные точки. Точка {0} указана дважды"),
            ("a {} cannot carry a suppression flag", "Этот объект нельзя отключить"),
            ("an additive, cut, or intersect extrude must name the result it modifies", "Для вытягивания с добавлением, вырезом или пересечением укажите изменяемое тело"),
            ("an additive, cut, or intersect revolve must name the result it modifies", "Для вращения с добавлением, вырезом или пересечением укажите изменяемое тело"),
            ("an imported source of {} bytes is beyond what this document addresses", "Размер импортируемого файла ({0} байт) превышает допустимый для этого документа"),
            ("constraint {} gives a radius to {curve}, which is a {} and has none", "Ограничение {0} задаёт радиус кривой {1}, у которой нет радиуса"),
            ("constraint {} names the {} of {}, which is a {} and has no such point", "Ограничение {0} ссылается на точку, которой нет у кривой {2}"),
            ("constraint {} refers to {}, which is not a curve of this sketch", "Ограничение {0} ссылается на кривую {1}, которой нет в этом эскизе"),
            ("each spline point needs its own ID", "Каждой точке сплайна нужен отдельный идентификатор"),
            ("expected 2 to 100 profile sketches", "Выберите от 2 до 100 эскизов сечений"),
            ("repeated profile sketch {id}", "Эскиз сечения {0} выбран повторно"),
            ("sketch contains duplicate constraint id {}", "В эскизе повторяется идентификатор ограничения {0}"),
            ("sketch contains duplicate curve id {}", "В эскизе повторяется идентификатор кривой {0}"),
            ("the revolve angle is more than one turn: a solid turns at most once", "Угол вращения не может превышать один оборот"),
            ("the revolve angle is not a finite number", "Угол вращения должен быть конечным числом"),
            ("turns must be positive, found {turns}", "Число витков должно быть положительным. Получено {0}"),
            ("turns must not exceed {limit}", "Допустимое число витков не больше {0}"),
            ("unknown object type {}", "Неизвестный тип объекта {0}"),
            ("vertex reference {} requires selection one", "Для ссылки на вершину {0} выберите один элемент"),
            ("{} needs two distinct arcs or circles", "Выберите две разные дуги или окружности"),
            ("{}. For tangency with an ellipse, select a straight line.", "Для касания с эллипсом выберите прямую."),
            ("{}. Remove the existing tangent at this spline end first", "Сначала снимите касание на этом конце сплайна"),
            ("{}. Select a line, circle or arc as the target", "Выберите отрезок, окружность или дугу"),
            ("{}. Select a point and a separate line of nonzero length", "Выберите точку и отдельный отрезок ненулевой длины"),
            ("{}. This rule refers to a missing spline point. Remove the rule before deleting its point", "Ограничение ссылается на отсутствующую точку сплайна. Перед удалением точки снимите ограничение"),
            ("{}. Use spline and neighbour to join an open spline end to a line or arc end", "Чтобы соединить конец открытого сплайна с концом отрезка или дуги, выберите сплайн и соседнюю кривую"),
            ("{}. Use spline_point with the point ID, including at either end of a spline", "Укажите идентификатор точки сплайна, в том числе для его концов"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/motion.rs",
        messages: &[
            ("Enter a positive scale factor or percentage.", "Введите положительный коэффициент масштаба или процент."),
            ("Shrinkage must be between 0 and 100%, excluding 100%.", "Усадка должна быть не меньше 0% и меньше 100%."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/parameters.rs",
        messages: &[
            ("duplicate parameter name '{}'", "Имя параметра «{0}» уже занято"),
            ("unknown parameter '{name}' at byte {}", "Неизвестный параметр «{0}» в позиции {1}"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/pattern.rs",
        messages: &[
            ("Choose a curve and a count or spacing. List skipped copies once in increasing order.", "Выберите кривую и задайте число копий или шаг. Перечислите пропущенные копии по возрастанию без повторов."),
            ("Fillet and Chamfer need result edges. Repeat the Hole first, then select the copied rims.", "Для скругления и фаски нужны рёбра результата. Сначала повторите отверстие, затем выберите кромки копий."),
            ("Use a nonnegative start offset and positive spacing.", "Начальный отступ не может быть отрицательным. Задайте положительный шаг."),
            ("a pattern needs at least one source feature", "Выберите хотя бы одну исходную операцию для массива"),
            ("changing pattern kind requires replacing the feature", "Для смены вида массива замените операцию"),
            ("duplicate pattern source {id}", "Источник массива {0} выбран повторно"),
            ("mirror plane {object} must be a datum plane", "Для зеркала нужна опорная плоскость"),
            ("pattern count must be an integer from 2 to 1000", "Введите целое число экземпляров от 2 до 1000"),
            ("pattern source {id} cannot use NewBody", "Операция «{0}» создаёт новое тело и не подходит для массива"),
            ("pattern source {id} must be an Extrude, Revolve, Hole, Rib or Boss", "Для массива выберите вытягивание, вращение, отверстие, ребро или стойку вместо «{0}»"),
            ("pattern source {id} must precede the pattern in the same Body", "Операция «{0}» должна находиться перед массивом в истории того же тела"),
            ("pattern spacing must be positive and finite", "Шаг массива должен быть конечным положительным числом"),
            ("second spacing must be positive and finite", "Второй шаг должен быть конечным положительным числом"),
            ("use at least two rows and at most 1000 instances in total", "Задайте не менее двух рядов и не более 1000 экземпляров всего"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/pipe.rs",
        messages: &[
            ("Pipe needs at least {count} path points", "Недостаточно точек пути для трубы. Минимум {0}"),
            ("Select one model edge for Pipe", "Для трубы выберите одно ребро модели"),
            ("Vertex {} repeats a point ID", "У вершины {0} повторяется идентификатор точки"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/polygon.rs",
        messages: &[
            ("circle radius must be finite and positive", "Радиус окружности должен быть конечным положительным числом"),
            ("inner radius must be finite and positive", "Внутренний радиус должен быть конечным положительным числом"),
            ("inner radius must be smaller than the outer radius; a hole is inside its boundary", "Внутренний радиус должен быть меньше наружного"),
            ("polygon has repeated vertices or a zero-length edge; do not repeat the closing vertex", "В многоугольнике повторяется вершина или есть ребро нулевой длины. Не повторяйте первую вершину в конце"),
            ("polygon has zero or tolerance-sized area", "Площадь многоугольника не превышает допуска"),
            ("polygon needs 3..256 distinct vertices", "Для многоугольника нужны от 3 до 256 разных вершин"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/reference_dimension.rs",
        messages: &[
            ("A reference direction needs two distinct points", "Для направления нужны две разные точки"),
            ("Expected a dimension", "Выберите размер"),
            ("Select a dimension to make it a reference", "Выберите размер, который станет справочным"),
            ("Select a reference dimension", "Выберите справочный размер"),
            ("The dimension already has this mode", "Размер уже в этом режиме"),
            ("The reference dimension needs its original geometry", "Для справочного размера нужна исходная геометрия"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/rib.rs",
        messages: &[
            ("rib thickness must be positive", "Толщина ребра должна быть положительной"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/screws.rs",
        messages: &[
            ("No ISO 10642 pocket for M{}. Choose Simple or Custom.", "Для M{0} нет углубления по ISO 10642. Выберите «Простое» или «Свой»."),
            ("No ISO 4762 pocket for M{}. Choose Simple or Custom.", "Для M{0} нет углубления по ISO 4762. Выберите «Простое» или «Свой»."),
            ("Unknown metric size M{size}", "Неизвестный размер метрической резьбы M{0}"),
            ("Unknown pitch for M{} × {pitch}", "Неизвестный шаг резьбы M{0} × {1}"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/sketch_changes.rs",
        messages: &[
            ("change belongs to another sketch", "Изменение относится к другому эскизу"),
            ("sketch {id} has no curve {}", "В эскизе {0} нет кривой {1}"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/sketch_constraints.rs",
        messages: &[
            ("Line length must be finite and positive", "Длина отрезка должна быть конечным положительным числом"),
            ("circle diameter is too small to halve into a positive radius", "Диаметр слишком мал для вычисления радиуса"),
            ("circle diameter must be finite and positive", "Диаметр окружности должен быть конечным положительным числом"),
            ("sketch coordinate must be finite", "Координата эскиза должна быть конечным числом"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/sketch_pattern.rs",
        messages: &[
            ("Choose a sketch point, line end or circle center for the pattern.", "Для массива выберите точку эскиза, конец отрезка или центр окружности."),
            ("a sketch can generate at most 100000 curves and spline points", "В эскизе может быть не более 100 000 кривых и точек сплайна"),
            ("a sketch pattern needs 2 to 1000 placements including the original", "Задайте от 2 до 1000 позиций массива, включая оригинал"),
            ("a sketch pattern repeats an existing ID", "В массиве эскиза повторяется идентификатор"),
            ("a sketch pattern source is missing", "Исходный элемент массива отсутствует в эскизе"),
            ("bolt circle diameter must be positive", "Диаметр окружности центров должен быть положительным"),
            ("choose one or more distinct pattern sources", "Выберите хотя бы один источник массива без повторов"),
            ("pattern counts must be whole numbers from 1 to 1000", "Укажите целое число экземпляров от 1 до 1000"),
            ("pattern steps must be finite and nonzero", "Шаги массива должны быть конечными ненулевыми числами"),
            ("use a nonzero step and keep the last copy within one turn", "Задайте ненулевой шаг. Последняя копия должна остаться в пределах одного оборота"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/sketch_profile.rs",
        messages: &[
            ("A polygon needs at least three sides.", "У многоугольника должно быть хотя бы три стороны."),
            ("Choose a rectangle with nonzero width and height.", "Задайте прямоугольник с ненулевой шириной и высотой."),
            ("Choose two distinct points.", "Выберите две разные точки."),
            ("Enter a positive slot width.", "Введите положительную ширину паза."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/spline.rs",
        messages: &[
            ("a closed spline needs at least three points to avoid retracing itself", "Для замкнутого сплайна нужны хотя бы три точки"),
            ("a spline needs at least two points", "Для сплайна нужны хотя бы две точки"),
            ("neighbouring spline points must be distinct", "Соседние точки сплайна должны различаться"),
            ("spline chord lengths are out of range", "Длины хорд сплайна вне допустимого диапазона"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/spline/tangent.rs",
        messages: &[
            ("A spline tangent needs a line of nonzero length", "Для касательной к сплайну нужен ненулевой отрезок"),
            ("Select a spline", "Выберите сплайн"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/step_body.rs",
        messages: &[
            ("STEP part ‘{}’ already has a Body", "Для детали STEP «{0}» уже есть тело"),
            ("a STEP part needs its imported source", "Выберите исходный импорт STEP для детали"),
            ("invalid STEP face correspondence", "Нарушено соответствие граней STEP"),
            ("no STEP occurrence {id}", "Не найден экземпляр STEP {0}"),
            ("‘{}’ is an assembly, choose a part", "«{0}» – сборка. Выберите деталь"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/text.rs",
        messages: &[
            ("Cannot open font {}", "Не удалось открыть шрифт {0}"),
            ("Cannot read the font outline for ‘{ch}’.", "Не удалось прочитать контур символа «{0}»."),
            ("Cannot read this font face. Choose a valid TrueType or OpenType font.", "Не удалось прочитать начертание. Выберите шрифт TrueType или OpenType."),
            ("Choose a font file up to 64 MiB.", "Выберите файл шрифта размером до 64 МиБ."),
            ("Duplicate text glyph identity.", "Повторяется идентификатор знака."),
            ("Enter 1 to 1024 characters. Use a line break for a new line.", "Введите от 1 до 1024 символов. Чтобы начать новую строку, вставьте перенос."),
            ("Enter a positive text height.", "Введите положительную высоту текста."),
            ("Invalid or open text outline.", "Контур текста повреждён или разомкнут."),
            ("Invalid text metrics or glyph count.", "Неверные размеры текста или число знаков."),
            ("Text has too many outline segments.", "Слишком много сегментов в контурах текста."),
            ("To change the text, locate the original {} font or select a different font.", "Для правки текста найдите исходный шрифт {0} или выберите другой."),
            ("{} has no outline for ‘{ch}’ (U+{:04X}). Choose another font.", "В шрифте {0} нет контура символа «{1}» (U+{2}). Выберите другой шрифт."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-document/src/text/outline.rs",
        messages: &[
            ("Text outlines exceed modelling precision.", "Контуры текста выходят за пределы точности модели."),
            ("Too many overlapping text outlines.", "Слишком много наложений контуров текста."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/assembly.rs",
        messages: &[
            ("Mate '{}' on '{}' ({}): component failed to build ({err})", "Не удалось построить компонент «{1}» для сопряжения «{0}»"),
            ("Mate '{}' on '{}' ({}): {reason} – replace the anchor reference", "В сопряжении «{0}» замените привязку к «{1}»"),
            ("component result has no naming table", "У компонента нет таблицы имён"),
            ("edge end vertex is unnamed", "Конечная вершина ребра не имеет имени"),
            ("edge start vertex is unnamed", "Начальная вершина ребра не имеет имени"),
            ("external Body '{}' has no shown feature", "У внешнего тела «{0}» нет видимых операций"),
            ("external object {body} is not a Body", "Внешний объект {0} не является телом"),
            ("external part does not contain Body {body}", "Во внешней детали нет тела {0}"),
            ("missing STEP import {import}", "Не найден импорт STEP {0}"),
            ("missing STEP shape {definition_key:?}", "Не найдена деталь STEP {0}"),
            ("missing STEP source", "Нет источника STEP"),
            ("straight edge endpoints have ambiguous names", "Не удалось различить концы прямого ребра по именам"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/cold.rs",
        messages: &[
            ("Draft {id} neutral plane {} is not built", "Не построена нейтральная плоскость «{1}» для уклона"),
            ("Hole {id} sketch {} or its plane is not built", "Не построен эскиз «{1}» для отверстия или его плоскость"),
            ("Loft does not yet support spline sections", "Построение по сечениям со сплайнами пока недоступно"),
            ("Loft {id} adjacent sketches {other} and {sketch} lie in the same plane", "Соседние сечения «{1}» и «{2}» лежат в одной плоскости"),
            ("Loft {id} requires a sketch, got {sketch}", "Для построения по сечениям {0} нужен эскиз. Проверьте объект {1}"),
            ("Pattern {id} source {missing} is not built", "Не построен источник массива «{1}»"),
            ("Select active fingers for the sockets.", "Для гнёзд выберите включённые шипы."),
            ("Select an active hook for the catch.", "Для ответной части выберите включённый крючок."),
            ("Select an active lip for the groove.", "Для паза выберите включённый бортик."),
            ("Select one planar face.", "Выберите одну плоскую грань."),
            ("Select one planar mounting face.", "Выберите одну плоскую грань для крепления."),
            ("Sketch {:?} carries {} constraint(s) and {unavailable}", "В эскизе {0} есть ограничения. Для их расчёта нужна сборка с решателем эскизов"),
            ("Thread length {length} mm exceeds the cylindrical wall length of {} mm.", "Длина резьбы {0} mm превышает длину цилиндрической стенки {1} mm."),
            ("Thread needs exactly one cylindrical wall.", "Для резьбы выберите одну цилиндрическую стенку."),
            ("Thread {s} needs a {required} mm {}. The selected diameter is {} mm.", "Для резьбы {0} нужен диаметр {1} mm. Выбрано {3} mm."),
            ("ThroughAll has no target to go through", "Для сквозного выреза нужно тело"),
            ("a boolean feature must specify Add, Cut or Intersect", "Выберите вид булевой операции – объединение, вычитание или пересечение"),
            ("body {id} shows feature {shown}, which produced no shape", "Тело «{0}» ссылается на операцию «{1}» без геометрии"),
            ("depends on parameter {}, which failed", "Не удалось вычислить параметр «{0}»"),
            ("document validation failed before cold rebuild: {}", "Перед перестроением обнаружены ошибки в документе"),
            ("feature {id} consumes an unavailable result {previous}", "Для операции «{0}» недоступен результат «{1}»"),
            ("feature {id} consumes {previous}, which has no solid result", "У предыдущей операции «{1}» нет твёрдого тела"),
            ("feature {id} modifies {previous}, which named nothing", "У предыдущей операции «{1}» нет именованных элементов"),
            ("feature {id} modifies {p}, which produced no result", "Нет результата операции «{1}» для изменения"),
            ("feature {id} reads {profile_id}, which produced no profile", "У эскиза «{1}» нет профиля"),
            ("feature {previous} has no shape", "У операции «{0}» нет геометрии"),
            ("missing STEP definition", "Нет определения детали STEP"),
            ("missing STEP import", "Нет импорта STEP"),
            ("object {id} has payload {}, which the cold evaluator does not implement", "Не удалось перестроить объект {0}. Этот тип данных пока не поддерживается"),
            ("region curve {curve} is missing or is construction geometry", "Кривая области {0} отсутствует или стала вспомогательной"),
            ("restoring feature {id} produced names without a shape to hang them on", "При восстановлении операции {0} получены имена элементов без геометрии"),
            ("sketch {id} is placed on {}, which is not a datum plane", "Выбранная опора эскиза не является плоскостью"),
            ("the plan names {id}, which the document does not hold", "В документе нет объекта {0}"),
            ("the source ‘{}’ has no built result", "Для источника «{0}» ничего не построено"),
            ("up to next needs a target", "Для ограничения до ближайшей грани выберите тело"),
            ("{kind} {id} {missing} is not built", "Для операции {1} не построен исходный объект"),
            ("{} has an empty target Body", "Целевое тело «{0}» пусто"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/cold/along.rs",
        messages: &[
            ("Choose a line, arc, circle, ellipse or spline.", "Выберите отрезок, дугу, окружность, эллипс или сплайн."),
            ("Choose spacing for 2 to 1000 instances.", "Подберите шаг для размещения от 2 до 1000 экземпляров."),
            ("Increase the curve spacing.", "Увеличьте шаг вдоль кривой."),
            ("Keep at least one copy away from the original.", "Оставьте хотя бы одну копию, не совпадающую с оригиналом."),
            ("Reduce count or spacing to fit the curve.", "Уменьшите число экземпляров или шаг, чтобы массив поместился на кривой."),
            ("Start offset must be smaller than the path length.", "Начальный отступ должен быть меньше длины пути."),
            ("Supply a count or spacing.", "Задайте число экземпляров или шаг."),
            ("The path sketch is missing.", "Эскиз пути отсутствует."),
            ("The selected curve is missing.", "Выбранная кривая отсутствует."),
            ("The spline has no solved spans.", "Не удалось рассчитать участки сплайна."),
            ("The station is past the end of the edge chain.", "Точка лежит за концом цепочки рёбер."),
            ("The station is past the end of the sketch curve.", "Точка лежит за концом кривой эскиза."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/cold/boss.rs",
        messages: &[
            ("Boss {id} needs 1 to 1000 main sketch points, found {}", "Для стойки нужно от 1 до 1000 основных точек эскиза. Найдено {1}"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/cold/combine.rs",
        messages: &[
            ("Combine requires a native Body", "Для булевой операции выберите тело модели"),
            ("{} has an empty tool Body", "Пустое тело-инструмент у операции «{0}»"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/cold/helix.rs",
        messages: &[
            ("Helix does not yet support a spline profile", "Профиль спирали пока не может содержать сплайн"),
            ("Helix {id} axis has no length", "Длина оси спирали равна нулю"),
            ("Helix {id} profile must span less than one pitch along the axis", "Размер профиля вдоль оси должен быть меньше шага спирали"),
            ("Helix {id} profile touches or crosses the axis", "Профиль спирали касается оси или пересекает её"),
            ("unknown Helix axis", "Неизвестная ось спирали"),
            ("unknown Helix segment", "Неизвестный сегмент спирали"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/cold/hole.rs",
        messages: &[
            ("Hole {id} needs 1 to 1000 main sketch points, found {}", "Для отверстия нужно от 1 до 1000 основных точек эскиза. Найдено {1}"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/cold/live.rs",
        messages: &[
            ("finish the pending revision before preparing another", "Сначала завершите текущее изменение"),
            ("object {} has an unavailable input {}", "Для объекта «{0}» недоступен исходный объект «{1}»"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/cold/pattern.rs",
        messages: &[
            ("A pattern may place at most 1000 drills per source.", "Для одного источника можно разместить не более 1000 отверстий."),
            ("Curve copy {} leaves no face in the result.", "Копия {0} на кривой не оставляет грани в результате."),
            ("Pattern {id} requires exactly one edge, found {}", "Для массива нужно одно ребро. Выбрано {1}"),
            ("Select a built datum axis.", "Выберите построенную опорную ось."),
            ("a pattern needs a source", "Выберите источник массива"),
            ("choose two nonparallel pattern directions", "Выберите два непараллельных направления массива"),
            ("missing reinforcement tool", "Нет инструмента для усиления"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/cold/pipe.rs",
        messages: &[
            ("Add another path point", "Добавьте ещё одну точку пути"),
            ("Choose a sketch section", "Выберите эскиз сечения"),
            ("Missing path edge", "Ребро пути отсутствует"),
            ("Pipe diameter must be positive", "Диаметр трубы должен быть положительным"),
            ("Pipe needs a straight or circular edge", "Для трубы выберите прямое или круговое ребро"),
            ("Select a model edge", "Выберите ребро модели"),
            ("Unknown spatial Sweep section", "Неизвестное сечение пространственной траектории"),
            ("Use zero for a rod or a wall thickness smaller than the pipe radius", "Для стержня введите ноль. Для трубы задайте толщину стенки меньше радиуса"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/cold/rib.rs",
        messages: &[
            ("a rib needs one open line or a connected, unbranched polyline", "Для ребра нужен один отрезок или непрерывная разомкнутая ломаная без ответвлений"),
            ("the rib sketch is not built", "Эскиз ребра не построен"),
            ("use only lines in the rib sketch or mark other curves as construction", "В эскизе ребра оставьте только отрезки. Остальные кривые сделайте вспомогательными"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/cold/sweep_path.rs",
        messages: &[
            ("Sweep needs 2 sketches", "Для операции «По пути» нужны два эскиза"),
            ("unknown Sweep profile curve", "Не найдена кривая профиля для операции «По пути»"),
            ("{} belongs to a separate path with {} unused curves, connect them", "Кривая «{0}» относится к другому пути. Соедините пути. Неиспользованных кривых: {1}"),
            ("{} has 0 length, make it construction geometry", "Длина «{0}» равна нулю. Сделайте кривую вспомогательной"),
            ("{} has 0 path curves, draw a line, arc or spline", "В «{0}» нет кривых пути. Начертите отрезок, дугу или сплайн"),
            ("{} has 0 usable profiles for Sweep, close one contour", "В «{0}» нет подходящего профиля. Замкните один контур"),
            ("{} has a zero tangent at end {}, move the adjacent point", "Касательная к «{0}» на конце {1} имеет нулевую длину. Переместите соседнюю точку"),
            ("{} has no start, use 2 tangent arcs for a circular path", "У «{0}» нет начала. Для кругового пути используйте две касательные дуги"),
            ("{} has {} regions, Sweep needs 1 region", "В «{0}» найдено областей: {1}. Оставьте одну область"),
            ("{} is the only valid start, Reverse needs 2 directions", "Путь можно начать только с «{0}». Для разворота нужны два направления"),
            ("{} meets a branch with {count} ends, use one chain", "У «{0}» есть разветвление. Оставьте одну цепочку"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/convert.rs",
        messages: &[
            ("A datum axis requires a rebuilt document.", "Для опорной оси перестройте документ."),
            ("Choose an axis in the profile plane.", "Выберите ось в плоскости профиля."),
            ("The datum axis is missing.", "Опорная ось отсутствует."),
            ("ThroughAll has nothing ahead of the sketch plane to go through", "Перед плоскостью эскиза нет материала для сквозного выреза"),
            ("ThroughAll needs a target body; there is nothing to go through", "Для сквозного выреза выберите тело"),
            ("a referenced end condition needs its resolved support", "Не удалось определить опору для границы"),
            ("a spline crosses or touches itself", "Сплайн пересекает или касается сам себя"),
            ("axis {id} is not a Line in the profile sketch", "Ось должна быть отрезком в эскизе профиля"),
            ("end vertex is not ahead of the sketch plane", "Конечная вершина не находится перед плоскостью эскиза"),
            ("sketch curve {} has geometry {other:?}, which is not implemented", "Тип кривой {0} в эскизе пока не поддерживается"),
            ("sketch curve {} is a point, which bounds no face", "Объект {0} в эскизе – точка. Она не ограничивает грань"),
            ("the sketch has no main Line, Arc, Circle or Spline, so it gives no profile", "В эскизе нет основных отрезков, дуг, окружностей или сплайнов для профиля"),
            ("this plane depends on geometry; use its evaluated plane", "Эта плоскость зависит от геометрии. Используйте плоскость после перестроения"),
            ("unknown revolve axis {other:?}", "Неизвестная ось вращения"),
            ("unknown revolve extent {other:?}", "Неизвестная граница вращения"),
            ("unsupported extrusion end condition", "Эта граница вытягивания не поддерживается"),
            ("up to next needs its target result", "Для ограничения до ближайшей грани выберите тело"),
            ("vertex point is not finite", "Координаты вершины должны быть конечными числами"),
            ("vertex projection is not finite", "Координаты проекции вершины должны быть конечными числами"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/datum.rs",
        messages: &[
            ("datum plane {object} has no built source plane {from}", "Опорная плоскость {1} для плоскости {0} не построена"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/datum/geometry.rs",
        messages: &[
            ("Choose a circular edge for its centre", "Выберите круговое ребро, чтобы указать его центр"),
            ("Choose a line or circular arc for this axis.", "Для этой оси выберите отрезок или дугу окружности."),
            ("Choose a point on the ellipse.", "Выберите точку на эллипсе."),
            ("Parallel planes do not define a unique axis.", "Параллельные плоскости не задают единственную ось."),
            ("Select a built body.", "Выберите построенное тело."),
            ("Select a circle or circular arc.", "Выберите окружность или дугу окружности."),
            ("Select a circular edge.", "Выберите круговое ребро."),
            ("Select a cylindrical face.", "Выберите цилиндрическую грань."),
            ("The axis is parallel to the plane.", "Ось параллельна плоскости."),
            ("The axis needs two distinct points.", "Для оси нужны две разные точки."),
            ("The body has no centre of mass.", "У тела нет центра масс."),
            ("The selected axis is missing.", "Выбранная ось отсутствует."),
            ("The selected point is missing.", "Выбранная точка отсутствует."),
            ("a closed spline has no endpoint tangent", "Для замкнутого сплайна нельзя задать касательную в конце"),
            ("choose a curve with two distinct ends", "Выберите кривую с двумя разными концами"),
            ("expected one {}, found {}", "Нужен один элемент. Найдено: {1}"),
            ("the curve has no tangent at the selected end", "В выбранном конце кривой нет касательной"),
            ("the edge has no distinct endpoints", "Концы ребра совпадают"),
            ("the rotation axis needs a straight edge", "Для оси вращения выберите прямое ребро"),
            ("the rotation axis needs a straight line", "Для оси вращения выберите отрезок"),
            ("the selected sketch curve is missing", "В эскизе нет выбранной кривой"),
            ("the selected {} {failure} – replace the reference", "Выбранный элемент недоступен. Замените ссылку"),
            ("the sketch curve has no {} point", "У выбранной кривой эскиза нет такой точки"),
            ("the source plane was not built", "Исходная плоскость не построена"),
            ("the spline has no tangent", "У сплайна нет касательной"),
            ("the supporting operation is suppressed", "Опорная операция отключена"),
            ("the supporting sketch was not built", "Опорный эскиз не построен"),
            ("this support needs a model reference", "Для этой опоры выберите элемент модели"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/dirty.rs",
        messages: &[
            ("dependency edge names {}, which is not in the graph", "Зависимость указывает на отсутствующий объект {0}"),
            ("object {id} was reported as changed but is not in the graph", "Изменённого объекта {0} нет в графе зависимостей"),
            ("object {} depends on {}, which is not in the graph", "Объект {0} зависит от отсутствующего объекта {1}"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/measurement.rs",
        messages: &[
            ("the body has no built solid to measure", "В теле нет построенного твёрдого тела для измерения"),
            ("the selected result is no longer on this body", "Выбранный результат больше не относится к этому телу"),
            ("the selection has no unique geometric name", "Не удалось однозначно определить выбранный элемент по его геометрии"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/solve.rs",
        messages: &[
            ("Missing solved ellipse point.", "Нет рассчитанной точки эллипса."),
            ("The projected point is unavailable", "Спроецированная точка недоступна"),
            ("The size would fold the polygon.", "При таком размере многоугольник сложится."),
            ("This projection follows the model. Detach it before dragging.", "Эта проекция связана с моделью. Отвяжите её перед перетаскиванием."),
            ("This sketch has no draggable point {}", "В эскизе нет подвижной точки {0}"),
            ("constraint {} asks for a directed angle outside (-180°, 180°]", "Направленный угол должен быть больше −180° и не больше 180°"),
            ("constraint {} carries a value that is not a number", "В ограничении «{0}» неверное число"),
            ("constraint {} names {}, which the solver was not told about", "Для ограничения {0} не найден элемент {1}"),
            ("constraint {} was stated to the solver more than once", "Ограничение {0} задано несколько раз"),
            ("missing spline point in solver result", "В результате расчёта отсутствует точка сплайна"),
            ("radius difference needs arcs or circles", "Для разности радиусов выберите дуги или окружности"),
            ("the sketch solver refused this sketch, for a reason this build cannot restate", "Не удалось решить систему ограничений эскиза"),
            ("the sketch solver was given a starting state it could not use", "Решателю не подходит исходное состояние эскиза"),
            ("the solver answered for the {} of a {}, which stores no such point", "Решатель вернул результат для отсутствующей точки"),
            ("the solver answered for {}, which is no longer one", "Решатель вернул результат для элемента {0}, тип которого изменился"),
            ("the solver answered {} for the radius of {}, which is not a circle", "Решатель вернул радиус {0} для объекта {1}, который не является окружностью"),
            ("the solver blamed a constraint missing from this sketch", "Решатель указал на отсутствующее ограничение"),
            ("the solver blamed {} more than once", "Решатель несколько раз указал ограничение {0}"),
            ("the solver returned no arc for {name}", "Не удалось рассчитать дугу «{0}»"),
            ("the solver returned no centre for {name}", "Не удалось рассчитать центр «{0}»"),
            ("the solver returned no position for {}, which it was asked about", "Не удалось рассчитать положение «{0}»"),
            ("the solver returned no radius for {}, which it was asked about", "Не удалось рассчитать радиус «{0}»"),
            ("this sketch carries {} constraint(s) and {unavailable}", "В эскизе есть ограничения. Для их расчёта нужна сборка с решателем эскизов"),
            ("this sketch names {} twice, so there is no one point to solve for", "Точка «{0}» встречается дважды. Проверьте эскиз"),
            ("{} gives a radius to {}, which is not a stored circle of this sketch", "Для радиуса в ограничении {0} нужна окружность. Проверьте элемент {1}"),
            ("{} has a coordinate that is not a number", "У «{0}» неверная координата"),
            ("{} has no centre to solve for", "Для «{0}» нельзя вычислить центр"),
            ("{} names {}, which is not a stored point of this sketch", "Точка {1} из ограничения {0} отсутствует в эскизе"),
            ("{} was stated to the solver more than once", "Элемент {0} передан решателю несколько раз"),
            ("{}. Tangency requires at least one circle or arc", "Для касания нужна хотя бы одна окружность или дуга"),
            ("{}. The arc is missing from the solver input", "Среди исходных данных нет дуги"),
            ("{}. The circle is missing from the solver input", "Среди исходных данных нет окружности"),
            ("{}. The selected vector has no length and cannot define a direction", "Нулевой вектор не задаёт направление"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/solve/continuation.rs",
        messages: &[
            ("{} would switch between a smooth joint and a cusp", "Для «{0}» гладкий стык превратится в излом или наоборот"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/status/refusal.rs",
        messages: &[
            ("Also not built: {}.", "Также не построено: {0}."),
            ("An operation could not be built. See Details.", "Не удалось построить операцию. Откройте «Сведения»."),
            ("a drill point produced no hole face – check its position and drilling direction", "в одной из точек нет отверстия. Проверьте положение точки и направление сверления"),
            ("a face could not be rebuilt at this angle", "при таком угле не удалось перестроить грань"),
            ("a line segment needs two distinct endpoints", "концы отрезка должны различаться"),
            ("a selected boundary is missing or marked as construction geometry", "выбранная граница отсутствует или стала вспомогательной"),
            ("an edge could not be rebuilt at this angle", "при таком угле не удалось перестроить ребро"),
            ("cannot close the gap left by {names}", "не удалось закрыть зазор после удаления {0}"),
            ("depends on parameter {cause}", "зависит от параметра «{0}»"),
            ("each region needs its own sketch", "для каждой области нужен отдельный эскиз"),
            ("hollowing did not reduce the volume – try a thinner wall", "оболочка не уменьшила объём. Уменьшите толщину стенки"),
            ("the cut removes no material", "вырез не затрагивает материал"),
            ("the drawing gives no usable profile", "в эскизе нет подходящего профиля"),
            ("the helical path could not be built", "не удалось построить спираль"),
            ("the inward offset could not be built", "не удалось сместить стенку внутрь"),
            ("the offset does not enclose a valid cavity", "после смещения не получилась замкнутая полость"),
            ("the outward offset could not be built", "не удалось сместить стенку наружу"),
            ("the profile curves intersect or touch", "кривые профиля пересекаются или касаются друг друга"),
            ("the profile is open", "профиль разомкнут"),
            ("the profile touches or crosses the axis – move it entirely to one side", "профиль касается оси или пересекает её. Переместите его целиком по одну сторону оси"),
            ("the requested geometry could not be built", "не удалось построить заданную геометрию"),
            ("the required input {} is not built", "не построен исходный объект «{0}»"),
            ("the result would contain no solid", "в результате не останется твёрдых тел"),
            ("the revolution failed – check whether the profile crosses the axis", "вращение не удалось. Проверьте, пересекает ли профиль ось"),
            ("the saved selection does not match the required geometry", "выбранный элемент не подходит по типу геометрии"),
            ("the saved selection is missing – select it again on the earlier result", "выбранный элемент исчез. Выберите его заново на предыдущем результате"),
            ("the section spans at least one pitch along the axis – try a larger pitch", "размер сечения вдоль оси не меньше шага. Увеличьте шаг"),
            ("the sections do not enclose a solid of positive volume", "сечения не образуют тело положительного объёма"),
            ("the selected edge was deleted from the earlier result", "выбранное ребро удалено из предыдущего результата"),
            ("the selected edges could not be chamfered – try a smaller distance", "не удалось снять фаску с выбранных рёбер. Уменьшите расстояние"),
            ("the selected edges could not be rounded – try a smaller radius", "не удалось скруглить выбранные рёбра. Уменьшите радиус"),
            ("there is no main line, arc, circle or spline", "нет основного отрезка, дуги, окружности или сплайна"),
            ("this angle does not produce a valid solid", "с таким углом не получается твёрдое тело"),
            ("two adjacent sections lie in the same plane", "два соседних сечения лежат в одной плоскости"),
            ("{} needs {cause}, which is not built.", "Для «{0}» нужен объект «{1}», который не построен."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-eval/src/text.rs",
        messages: &[
            ("A text curve folds back on itself.", "Кривая текста разворачивается назад."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-export/src/fbx/contract.rs",
        messages: &[
            ("a colour component is {linear}, outside the measured linear range from 0 to 1", "Компонент цвета {0} вне диапазона от 0 до 1"),
            ("a converted placement holds {value}, which is not a position", "Неверное положение компонента после преобразования ({0})"),
            ("a converted placement scales by {measured}, so it has no rotation to write down", "Масштаб {0} после преобразования не позволяет записать поворот"),
            ("a placement does not survive being written as a translation, three angles and one scale: rebuilding it changes element {row},{column} by {difference}", "Не удаётся точно записать положение в FBX. Элемент матрицы ({0}, {1}) меняется на {2}"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-export/src/fbx/mod.rs",
        messages: &[
            ("a planned geometry has no mesh", "У выбранной геометрии нет сетки"),
            ("a planned geometry left the scene", "Геометрия для экспорта больше не входит в сцену"),
            ("a triangle names a vertex that has no authored normal", "У вершины треугольника нет нормали"),
            ("an FBX cannot number {value} objects", "Слишком много объектов ({0}) для FBX"),
            ("an FBX cannot record {value} {what}", "В FBX нельзя записать значение {0}"),
            ("an FBX polygon index counts in 32 signed bits and this mesh names vertex {value}", "Номер вершины {0} слишком велик для FBX"),
            ("node {} places a definition this scene does not have", "В сцене нет определения для узла {0}"),
            ("node {} places definition {}, which this scene does not have", "В сцене нет определения {1} для узла {0}"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-export/src/fbx/syntax.rs",
        messages: &[
            ("an FBX array declared {count} values and produced {written}", "В массиве FBX ожидалось значений: {0}. Получено: {1}"),
            ("the FBX could not be written", "Не удалось записать FBX"),
            ("the export produced {value}, which is not a number any file can record", "При экспорте получено недопустимое числовое значение {0}"),
            ("the name {value:?} contains the control character U+{:04X}, which FBX ASCII cannot represent", "В имени {0} есть управляющий символ U+{1}, который нельзя записать в текстовый FBX"),
            ("the name {value:?} contains {entity}, which a reader turns into another character, so writing it would change the name rather than record it", "В имени {0} есть последовательность {1}, которую программа чтения заменит другим символом. Измените имя"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-export/src/lib.rs",
        messages: &[
            ("binary STL counts triangles in 32 bits and this mesh has {triangles}", "В сетке слишком много треугольников для двоичного STL ({0})"),
            ("the binary STL needs {file_len} bytes, which cannot be reserved", "Не удалось выделить память для двоичного STL ({0} байт)"),
            ("the binary STL needs {} bytes, which this platform cannot address", "Система не поддерживает двоичный STL такого размера ({0} байт)"),
            ("triangle {index} has no area, so it has no direction to write down", "У треугольника {0} нулевая площадь. Невозможно определить нормаль"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-export/src/scene.rs",
        messages: &[
            ("a node names definition {}, and {} have been added", "В узле указана деталь {0}, всего добавлено: {1}"),
            ("a node overrides its colour with the component {component}, which is not a linear intensity", "Указано недопустимое значение компонента цвета узла ({0})"),
            ("a node sits inside {}, which has not been added yet; parents come before their children", "Сначала добавьте родительский узел {0}"),
            ("a placement has an axis of length {scale}, so it collapses the geometry it places and cannot be exported", "При экспорте ось длиной {0} вырождается"),
            ("a placement has determinant {determinant}; a reflected or degenerate placement would turn every surface it places inside out", "Нельзя экспортировать вырожденное или зеркальное преобразование. Определитель матрицы: {0}"),
            ("a placement holds {value}, which is not a position anything can be exported to", "Неверная координата положения при экспорте ({0})"),
            ("a placement scales by {smallest} along one axis and {largest} along another; non-uniform scale is not exported without a policy for baking it", "По разным осям заданы разные масштабы ({0} и {1}). Укажите единый масштаб"),
            ("a placement's axes {left} and {right} are not perpendicular; a sheared placement has no translation, rotation and scale to export it as", "Оси {0} и {1} не перпендикулярны. Экспорт со сдвиговой деформацией не поддерживается"),
            ("an export cannot hold more definitions than uint32 can count", "Слишком много деталей для экспорта"),
            ("an export cannot hold more nodes than uint32 can count", "Слишком много узлов для экспорта"),
            ("an exported mesh has more material slots than uint32", "В сетке слишком много материалов для экспорта"),
            ("an exported mesh has more vertices than uint32 can index", "В сетке слишком много вершин для экспорта"),
            ("an exported mesh has the non-finite component {value}", "Сетка для экспорта содержит неконечное значение {0}"),
            ("an exported mesh has {} triangles and {} material assignments", "В сетке для экспорта не совпадает число треугольников ({0}) и назначений материала ({1})"),
            ("an exported mesh has {} vertices and {} normals", "В сетке для экспорта не совпадает число вершин ({0}) и нормалей ({1})"),
            ("an exported mesh has {} vertices and {} triangles; a definition with no geometry is a separate state and must not be written as an empty mesh", "Нельзя записать пустую сетку. Вершин: {0}, треугольников: {1}"),
            ("an exported mesh with triangles has no material slot to assign them to", "Для треугольников сетки не задан материал"),
            ("an exported triangle is assigned material slot {slot} of {slots}", "Треугольнику назначен материал {0}, всего материалов: {1}"),
            ("an exported triangle names vertex {corner} of {vertices}", "В треугольнике указана вершина {0}, всего вершин: {1}"),
            ("material {name} has base colour component {component}, which is not a linear intensity", "У материала «{0}» недопустимое значение компонента цвета ({1})"),
            ("{:?} owns geometry that no node places, so exporting it would write something the scene does not contain", "Нет экземпляров для экспорта геометрии {0}"),
            ("{occurrence:?} identifies node {} and is claimed again by node {}; one placement identity names one placement", "Узлы {1} и {2} имеют один идентификатор экземпляра"),
            ("{source:?} was added as definition {} and again as {}; one durable identity has one geometry", "Детали {1} и {2} имеют один идентификатор. Для каждого идентификатора нужна одна геометрия"),
            ("{source:?} was given the durable identity {identity:?}, which describes something else", "Идентификатор {1} уже назначен другому объекту"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-export/src/three_mf.rs",
        messages: &[
            ("Cannot print {name} ({fallback}). Missing mesh. {}", "Не удаётся напечатать «{0}» ({1}). Нет сетки."),
            ("Choose a solid inside {name}.", "Выберите твёрдое тело в «{0}»."),
            ("Choose at least one available solid and select each only once.", "Выберите хотя бы одно доступное твёрдое тело. Выбирайте каждое тело только один раз."),
            ("Invalid XML character in {text}.", "Недопустимый символ XML в тексте «{0}»."),
            ("No printable placements.", "Нет экземпляров для печати."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-export/src/three_mf/shell.rs",
        messages: &[
            ("An edge has inconsistent winding or more than two triangles.", "У ребра нарушен порядок обхода треугольников или к нему примыкает больше двух треугольников."),
            ("The mesh does not face outward.", "Нормали сетки должны быть направлены наружу."),
            ("The mesh has a zero-area triangle.", "В сетке есть треугольник с нулевой площадью."),
            ("The mesh is open. Each edge must join two triangles.", "Сетка не замкнута. Каждое ребро должно соединять два треугольника."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-export/src/three_mf/zip.rs",
        messages: &[
            ("3MF exceeds the 4 GiB ZIP limit. Choose a coarser mesh.", "Размер файла 3MF превышает допустимые для ZIP 4 ГиБ. Выберите более грубую сетку."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/assembly.rs",
        messages: &[
            ("component '{}' has no recorded source file name; pass --file explicitly", "У компонента «{0}» нет имени исходного файла. Укажите файл явно"),
            ("component '{}' is not backed by an external .fcad part", "Компонент «{0}» не связан с внешней деталью .fcad"),
            ("document has no assembly", "В документе нет сборки"),
            ("external part '{}' contains no bodies", "Во внешней детали «{0}» нет тел"),
            ("external part '{}' contains {} bodies; specify body id ({list})", "Во внешней детали «{0}» несколько тел ({1}). Укажите идентификатор тела ({2})"),
            ("external part '{}' has no body with id {wanted}", "Во внешней детали «{0}» нет тела {1}"),
            ("external part '{}' is empty", "Файл внешней детали «{0}» пуст"),
            ("external part '{}' is not a valid FerriteCAD document: {e}", "Не удалось открыть внешнюю деталь «{0}». Проверьте формат документа FerriteCAD"),
            ("external part file '{}' for component '{}' was not found on disk", "Файл внешней детали «{0}» для компонента «{1}» не найден"),
            ("reading external part {}", "Не удалось прочитать внешнюю деталь {0}"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/basic_shapes.rs",
        messages: &[
            ("Choose a planar face for Add or Cut.", "Для добавления или выреза выберите плоскую грань."),
            ("Tube radius must be smaller than major radius.", "Радиус трубки должен быть меньше большого радиуса тора."),
            ("{} needs {} positive lengths.", "Укажите положительные длины. Требуется значений: {1}."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/checkpoint.rs",
        messages: &[
            ("source has changed since it was read; read it again and repeat the request", "Исходный файл изменился. Откройте его заново и повторите действие"),
            ("the result is another document; nothing was written", "Результат относится к другому документу. Ничего не записано"),
            ("{} already exists; {TAKEN}", "Файл «{0}» уже существует. Выберите другое имя"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/create.rs",
        messages: &[
            ("drawn profile creation requires a checked kernel route", "В этой сборке нельзя создать деталь по нарисованному профилю"),
            ("sample plate dimensions must be nonzero", "Размеры пластины должны быть больше нуля"),
            ("the drawn profile did not build one shape", "Из нарисованного профиля не получилось одно тело"),
            ("{} already exists; {advice}", "Файл «{0}» уже существует. Выберите другое имя"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/drawing.rs",
        messages: &[
            ("A drawing of an assembly is not available yet. Choose the bodies to draw.", "Чертёж всей сборки пока недоступен. Выберите тела для чертежа."),
            ("A selected body has an incomplete face mesh.", "У выбранного тела неполная сетка граней."),
            ("Cut an orthographic view.", "Выберите ортогональный вид для разреза."),
            ("Repair the failed body or select other bodies to draw.", "Исправьте ошибку построения тела или выберите другие тела для чертежа."),
            ("Select available bodies or STEP imports to draw.", "Выберите доступные тела или импортированные детали STEP для чертежа."),
            ("The section misses all material. Move the cutting plane.", "Секущая плоскость проходит мимо детали. Переместите её."),
            ("Use a positive scale such as 1:2.", "Укажите положительный масштаб, например 1:2."),
            ("drawing is missing a view", "На чертеже отсутствует вид"),
            ("missing STEP part", "Нет детали STEP"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/drawing/dimensions.rs",
        messages: &[
            ("Add a view first.", "Сначала добавьте вид."),
            ("Choose a view and a positive scale.", "Выберите вид и задайте положительный масштаб."),
            ("Keep the top and right views in projection order.", "Сохраните проекционную связь видов сверху и справа."),
            ("Move the section inside the frame and away from the views.", "Переместите разрез внутрь рамки, в сторону от видов."),
            ("No space for dimensions. Reduce scale or choose a larger sheet.", "Нет места для размеров. Уменьшите масштаб или выберите лист побольше."),
            ("Repair omitted STEP parts before dimensioning.", "Перед простановкой размеров исправьте пропущенные детали STEP."),
            ("Views overlap or cross the drawing frame. Reduce scale or use a larger sheet.", "Виды пересекаются или выходят за рамку. Уменьшите масштаб или выберите лист побольше."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/drawing/dimensions/layout.rs",
        messages: &[
            ("Views do not fit. Reduce scale or choose a larger sheet.", "Виды не помещаются. Уменьшите масштаб или выберите лист побольше."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/drawing/print.rs",
        messages: &[
            ("Use a .pdf or .svg drawing file.", "Выберите файл чертежа с расширением .pdf или .svg."),
            ("Use at most 255 distinct characters on a sheet.", "На листе можно использовать не более 255 разных символов."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/drawing/sheet.rs",
        messages: &[
            ("The selected view has no edges.", "На выбранном виде нет рёбер."),
            ("Views do not fit. Choose a smaller scale, fewer views or a larger sheet.", "Виды не помещаются. Уменьшите масштаб, уберите часть видов или выберите лист побольше."),
            ("drawing coordinate out of range", "Координата на чертеже выходит за допустимые пределы"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/dxf.rs",
        messages: &[
            ("Unsupported text outline.", "Неподдерживаемый контур текста."),
            ("cannot meet the DXF spline tolerance", "Не удалось выдержать допуск сплайна при экспорте в DXF"),
            ("missing solved spline", "Отсутствует рассчитанный сплайн"),
            ("select a built feature for the face", "Для выбора грани укажите построенную операцию"),
            ("select a solved sketch to export", "Для экспорта выберите рассчитанный эскиз"),
            ("the selected face is missing from this feature", "У выбранной операции нет такой грани"),
            ("unrecognized sketch curve for DXF", "Неизвестный тип кривой эскиза для DXF"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/dxf/paths.rs",
        messages: &[
            ("DXF needs a length unit", "Для DXF нужна единица длины"),
            ("a contour segment collapses at the modelling tolerance", "Длина участка контура не превышает допуска модели"),
            ("a planar face boundary is open", "Граница плоской грани разомкнута"),
            ("ambiguous contour joint within the modelling tolerance", "С учётом допуска модели нельзя однозначно соединить части контура"),
            ("no cutting curves to export", "Нет кривых сечения для экспорта"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/edit.rs",
        messages: &[
            ("output already exists; choose a different file name", "Файл уже существует. Выберите другое имя"),
            ("source has changed since it was read; reopen the document and confirm the edit again", "После чтения файл изменился. Откройте документ заново и подтвердите правку"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/fbx.rs",
        messages: &[
            ("creating {}", "Не удалось создать «{0}»"),
            ("syncing {}", "Не удалось сохранить изменения «{0}» на диске"),
            ("writing {}", "Не удалось записать «{0}»"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/import.rs",
        messages: &[
            ("a STEP part was not built", "Деталь STEP не построена"),
            ("reading {}", "Не удалось прочитать «{0}»"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/live.rs",
        messages: &[
            ("load the session picture before editing its model", "Перед правкой модели загрузите её изображение"),
            ("nothing to redo", "Нечего возвращать"),
            ("nothing to undo", "Нечего отменять"),
            ("the history document changed", "Документ истории изменился"),
            ("the preview is no longer available", "Предпросмотр больше недоступен"),
            ("there is no accepted geometry", "Нет принятой геометрии"),
            ("there is no accepted geometry to measure", "Нет принятой геометрии для измерения"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/outline/dxf.rs",
        messages: &[
            ("DXF block nesting exceeds 32 or is cyclic", "Вложенность блоков DXF превышает 32 или содержит цикл"),
            ("DXF exceeds 500000 groups", "В файле DXF больше 500 000 групп"),
            ("bad group skipped", "пропущено повреждённых групп"),
            ("malformed DXF group or entity", "Повреждена группа или элемент DXF"),
            ("missing block skipped", "пропущено отсутствующих блоков"),
            ("missing or unknown DXF units, assumed mm", "единицы DXF не указаны или неизвестны, приняты mm"),
            ("non-planar entity skipped", "пропущено неплоских элементов"),
            ("unsupported or malformed {} skipped", "пропущено неподдерживаемых или повреждённых элементов «{0}»"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/outline/geometry.rs",
        messages: &[
            ("invalid transformed radii", "После преобразования получены недопустимые радиусы"),
            ("nonpositive radius", "Радиус должен быть больше нуля"),
            ("out of range outline coordinate", "Координата контура выходит за допустимые пределы"),
            ("unsupported outline curve", "Тип кривой контура не поддерживается"),
            ("unsupported outline edge", "Тип ребра контура не поддерживается"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/outline/mod.rs",
        messages: &[
            ("choose a .dxf or .svg file", "Выберите файл .dxf или .svg"),
            ("degenerate cubic skipped", "пропущено вырожденных кубических кривых"),
            ("expected UTF-8 SVG or text DXF", "Выберите файл SVG в кодировке UTF-8 или текстовый DXF"),
            ("invalid geometry skipped", "пропущено элементов с ошибками геометрии"),
            ("other unsupported items", "другие неподдерживаемые элементы"),
            ("outline exceeds 50000 curves", "В контуре больше 50 000 кривых"),
            ("outline exceeds 8 MiB", "Размер контура превышает 8 МиБ"),
            ("outline expansion limit exceeded", "Превышен предел развёртывания контура"),
            ("select a regular DXF or SVG file", "Выберите обычный файл DXF или SVG"),
            ("skipped on other layers", "пропущено на других слоях"),
            ("use a positive scale and finite rotation", "Укажите положительный масштаб и конечный угол поворота"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/outline/svg/mod.rs",
        messages: &[
            ("SVG declarations and external entities are disabled", "Объявления и внешние сущности SVG отключены"),
            ("SVG dimensions assumed in px at 96 dpi", "размеры SVG приняты в пикселях при 96 точках на дюйм"),
            ("SVG nesting exceeds 64", "Вложенность элементов SVG превышает 64"),
            ("empty or malformed SVG element skipped", "пропущено пустых или повреждённых элементов SVG"),
            ("invalid transform skipped", "пропущено неверных преобразований"),
            ("links ignored", "пропущено ссылок"),
            ("malformed SVG geometry or attribute", "Ошибка в геометрии или атрибуте SVG"),
            ("skipped {}", "пропущено элементов «{0}»"),
            ("stray text skipped", "пропущено фрагментов текста"),
            ("styles ignored", "пропущено стилей"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/outline/svg/path.rs",
        messages: &[
            ("SVG path exceeds 50000 edges", "В пути SVG больше 50 000 рёбер"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/outline/welding.rs",
        messages: &[
            ("collapsed cubic skipped", "пропущено схлопнувшихся кубических кривых"),
            ("duplicate lines skipped", "пропущено повторных отрезков"),
            ("intersection check incomplete (dense drawing)", "проверка пересечений неполная из-за плотности чертежа"),
            ("self-intersecting or degenerate cubic", "кубических кривых с самопересечением или вырождением"),
            ("self-intersections or overlaps (pairs)", "пар с самопересечением или наложением"),
            ("zero-length lines skipped", "пропущено отрезков нулевой длины"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/outline/welding/gaps.rs",
        messages: &[
            ("branches with more than two ends", "разветвлений с тремя и более концами"),
            ("joining skipped (dense drawing)", "соединение пропущено из-за плотности чертежа"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/parts.rs",
        messages: &[
            ("Cannot read STEP file ‘{}’: {}", "Не удалось прочитать файл STEP «{0}». Проверьте содержимое файла"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/publish.rs",
        messages: &[
            ("checking whether {} exists", "Не удалось проверить наличие файла «{0}»"),
            ("comparing source and destination file identities", "Не удалось сравнить исходный файл и файл назначения"),
            ("publishing {} without replacing it", "Не удалось записать «{0}» без замены"),
            ("replacing {}", "Не удалось заменить «{0}»"),
            ("reserving {}", "Не удалось зарезервировать «{0}»"),
            ("{} is not a file name", "«{0}» не является именем файла"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/recovery.rs",
        messages: &[
            ("LOCALAPPDATA is not set, so there is no {what}; set {env}", "Не удалось определить папку данных. Задайте {1}"),
            ("creating a recovery lease", "Не удалось зарезервировать копию для восстановления"),
            ("creating a recovery record", "Не удалось создать запись восстановления"),
            ("creating the recovery folder {}", "Не удалось создать папку восстановления «{0}»"),
            ("hashing a recovery copy", "Не удалось вычислить контрольную сумму копии"),
            ("locking a new recovery lease", "Не удалось заблокировать новую копию для восстановления"),
            ("locking a new recovery lease (this filesystem must support file locks)", "Для восстановления нужна файловая система с поддержкой блокировки файлов"),
            ("locking a recovery lease", "Не удалось заблокировать копию восстановления"),
            ("measuring a recovery copy", "Не удалось определить размер копии для восстановления"),
            ("no home folder is known, so there is no {what}; set {env}", "Не удалось определить домашнюю папку. Задайте {1}"),
            ("opening a recovery lease", "Не удалось открыть файл блокировки копии восстановления"),
            ("probing a recovery lease", "Не удалось проверить блокировку копии"),
            ("publishing a recovery copy", "Не удалось разместить копию в папке восстановления"),
            ("publishing a recovery manifest", "Не удалось сохранить описание копии для восстановления"),
            ("reading a recovery copy", "Не удалось прочитать копию для восстановления"),
            ("reading a recovery directory", "Не удалось прочитать папку копии"),
            ("reading a recovery lease", "Не удалось прочитать сведения о блокировке копии восстановления"),
            ("reading a recovery manifest", "Не удалось прочитать описание копии восстановления"),
            ("reading a recovery record", "Не удалось прочитать запись восстановления"),
            ("reading back a recovery copy", "Не удалось прочитать записанную копию для восстановления"),
            ("reading the recovery folder", "Не удалось прочитать папку восстановления"),
            ("reading the recovery folder {}", "Не удалось прочитать папку восстановления «{0}»"),
            ("recovery record {} changed after it was checked; it was not restored", "Запись «{0}» изменилась после проверки. Восстановление отменено"),
            ("releasing a recovery reader probe", "Не удалось снять блокировку чтения копии"),
            ("removing a recovery manifest", "Не удалось удалить описание копии восстановления"),
            ("removing a recovery record (files that are not FerriteCAD's were left in it)", "Не удалось удалить запись восстановления. Посторонние файлы сохранены"),
            ("restoring a recovery copy", "Не удалось восстановить копию"),
            ("syncing a recovery copy to disk", "Не удалось сохранить копию восстановления на диске"),
            ("syncing the published recovery copy", "Не удалось завершить запись копии для восстановления на диск"),
            ("syncing the recovery folder", "Не удалось записать изменения в папку восстановления"),
            ("the recovery folder already holds {kept} recovery copies, its limit; recover or delete some to protect this document", "В папке восстановления уже предельное число копий ({0}). Восстановите или удалите часть из них"),
            ("verifying a recovery copy", "Не удалось проверить копию для восстановления"),
            ("writing a recovery lease", "Не удалось записать сведения о блокировке копии"),
            ("writing a recovery manifest", "Не удалось записать описание копии для восстановления"),
            ("writing the recovery copy", "Не удалось записать копию для восстановления"),
            ("{s:?} is not a recovery record", "«{0}» не является записью восстановления"),
            ("{} is inside the recovery folder; choose a folder of your own", "Путь «{0}» ведёт в папку восстановления. Выберите другую папку"),
            ("{} is not a folder, so it cannot hold recovery copies", "«{0}» не является папкой. Здесь нельзя хранить копии для восстановления"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/replacement.rs",
        messages: &[
            ("missing STEP face measurement", "Нет измерения грани STEP"),
            ("missing STEP vertex measurement", "Нет измерения вершины STEP"),
            ("no unique replacement for STEP part ‘{}’", "Для детали STEP «{0}» нет однозначной замены"),
            ("replacement has no part definition", "В файле замены нет определения детали"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/save.rs",
        messages: &[
            ("copying the file's permissions", "Не удалось скопировать права доступа к файлу"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/session.rs",
        messages: &[
            ("copying the document into its session", "Не удалось создать рабочую копию документа"),
            ("measuring {}", "Не удалось измерить «{0}»"),
            ("rebuild facts belong to a different model", "Результаты перестроения относятся к другой модели"),
            ("recovering a document", "Не удалось восстановить документ"),
            ("reserving the document session's private directory", "Не удалось создать рабочую папку документа"),
            ("the document changed after this form was opened; open it again to edit the current version", "Документ изменился. Откройте форму заново для правки текущей версии"),
            ("the edit produced a different document; it was not applied", "Правка затрагивает другой документ. Изменения не применены"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/sizes.rs",
        messages: &[
            ("CSV exceeds 16 MiB.", "Размер CSV превышает 16 МиБ."),
            ("Cannot print an empty body.", "Нельзя напечатать пустое тело."),
            ("Choose an existing folder.", "Выберите существующую папку."),
            ("Create a size table first.", "Сначала создайте таблицу размеров."),
            ("Duplicate size output {filename}.", "Имя выходного файла {0} повторяется."),
            ("Expected a solid body.", "Выберите твёрдое тело."),
            ("No bodies to print.", "Нет тел для печати."),
            ("No solid bodies in this size.", "Для этого размера нет твёрдых тел."),
            ("The file is not UTF-8. Save it from the spreadsheet as “CSV UTF-8”.", "Сохраните таблицу в формате «CSV UTF-8». У выбранного файла другая кодировка."),
            ("The part changed. Review the files again.", "Деталь изменилась. Проверьте файлы ещё раз."),
            ("{} is not a regular file.", "«{0}» не является обычным файлом."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/stl.rs",
        messages: &[
            ("Choose an existing folder for separate STL files.", "Выберите существующую папку для отдельных файлов STL."),
            ("Published {i} STL files before stopping at {}", "До остановки на «{1}» записано файлов STL: {0}"),
            ("Select each body only once.", "Выберите каждое тело только один раз."),
            ("Too many STL triangles.", "Слишком много треугольников STL."),
            ("Too many triangles for one STL file.", "Слишком много треугольников для одного файла STL."),
            ("{} contains no bodies to export", "В «{0}» нет тел для экспорта"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-jobs/src/three_mf.rs",
        messages: &[
            ("No printable body named {name}.", "Нет пригодного для печати тела с именем «{0}»."),
            ("Several bodies are named {name}. Choose an identifier from {}.", "Имя «{0}» есть у нескольких тел. Выберите идентификатор из «{1}»."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-kernel/src/ellipse.rs",
        messages: &[
            ("An ellipse needs two positive finite semi-axes and a finite angle.", "Нужны две положительные полуоси эллипса и конечный угол."),
            ("An elliptical arc must span more than zero and less than one turn.", "Дуга эллипса должна занимать больше нуля и меньше одного оборота."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-kernel/src/kernel.rs",
        messages: &[
            ("STEP writing is unavailable", "В этой сборке недоступна запись STEP"),
            ("The kernel cannot build a finger joint.", "В этой сборке недоступны шипы."),
            ("The kernel cannot build a grid.", "В этой сборке нельзя построить решётку."),
            ("The kernel cannot build a lip and groove.", "В этой сборке недоступны бортик и паз."),
            ("The kernel cannot build a snap fit.", "В этой сборке недоступны защёлки."),
            ("The kernel cannot build a thread.", "В этой сборке нельзя построить резьбу."),
            ("The kernel cannot read a cylindrical wall.", "В этой сборке нельзя определить цилиндрическую стенку."),
            ("This kernel cannot build a Pipe", "В этой сборке недоступно построение трубы"),
            ("This kernel cannot cut sections.", "В этой сборке недоступны разрезы."),
            ("no STEP faces for {shape}", "У объекта {0} нет граней STEP"),
            ("the kernel cannot build holes", "В этой сборке недоступно построение отверстий"),
            ("the kernel cannot build patterns", "В этой сборке недоступно построение массивов"),
            ("the kernel cannot read pattern axes", "В этой сборке нельзя определить оси массива"),
            ("the {} kernel does not build a Helix", "В этой сборке недоступно построение спирали"),
            ("the {} kernel does not build a Loft", "В этой сборке недоступно построение по сечениям"),
            ("the {} kernel does not build a Sweep", "В этой сборке недоступно построение по пути"),
            ("the {} kernel does not build revolutions", "В этой сборке недоступно вращение"),
            ("the {} kernel does not chamfer edges", "В этой сборке недоступна фаска"),
            ("the {} kernel does not delete faces", "В этой сборке недоступно удаление граней"),
            ("the {} kernel does not draft faces", "Ядро {0} не поддерживает уклон граней"),
            ("the {} kernel does not hollow solids", "Ядро {0} не поддерживает построение оболочки"),
            ("the {} kernel does not move faces", "Ядро {0} не поддерживает сдвиг граней"),
            ("the {} kernel does not round edges", "В этой сборке недоступно скругление рёбер"),
            ("the {} kernel does not scale bodies", "Ядро {0} не поддерживает масштабирование тел"),
            ("this kernel cannot measure between elements", "В этой сборке нельзя измерить расстояние между элементами"),
            ("this kernel cannot project drawing views", "В этой сборке недоступны виды чертежа"),
            ("this kernel cannot sample contour edges", "В этой сборке нельзя получить точки на рёбрах контура"),
            ("this kernel cannot select solids in {target} using {} references", "В этой сборке нельзя выбрать твёрдые тела в «{0}» по ссылкам"),
            ("this kernel cannot split a body", "В этой сборке недоступно разделение тела"),
            ("this kernel cannot transfer a STEP part ({} bytes)", "В этой сборке нельзя перенести деталь STEP ({0} байт)"),
            ("this kernel does not build bosses", "В этой сборке недоступно построение стоек"),
            ("this kernel does not build ribs", "В этой сборке недоступно построение рёбер"),
            ("this kernel does not combine multiple tools", "В этой сборке нельзя объединить несколько инструментов"),
            ("this kernel does not count solids in {shape}", "В этой сборке нельзя подсчитать твёрдые тела в «{0}»"),
            ("this kernel does not extrude to a face", "В этой сборке недоступно вытягивание до грани"),
            ("this kernel does not extrude up to next", "В этой сборке недоступно вытягивание до ближайшей грани"),
            ("this kernel does not read analytic edges", "В этой сборке нельзя получить аналитическое описание рёбер"),
            ("this kernel does not report bounds", "В этой сборке недоступны габариты"),
            ("this kernel does not report full history", "В этой сборке недоступна полная история построения"),
            ("this kernel does not report full topology", "В этой сборке недоступны полные данные о топологии"),
            ("this kernel does not report geometric measurements", "В этой сборке недоступны измерения геометрии"),
            ("this kernel does not report oriented face planes", "В этой сборке нельзя определить ориентацию плоскости грани"),
            ("this kernel does not report vertex points", "В этой сборке недоступны координаты вершин"),
            ("this kernel does not validate the solid structure of {shape}", "В этой сборке нельзя проверить структуру твёрдых тел в «{0}»"),
            ("this kernel does not validate the solids of {shape}", "В этой сборке нельзя проверить твёрдые тела в «{0}»"),
            ("this kernel has no tangent planes", "В этой сборке недоступны касательные плоскости"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-kernel/src/measurement.rs",
        messages: &[
            ("The ellipse projects edge-on. Choose another sketch plane.", "Эллипс виден с ребра. Выберите другую плоскость эскиза."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-kernel/src/profile.rs",
        messages: &[
            ("a circle needs a positive radius, got {radius}", "Радиус окружности должен быть положительным. Получено {0}"),
            ("a closed curve has no endpoints, so it is a whole loop rather than a segment", "У замкнутой кривой нет концов. Она образует целый контур"),
            ("a closed loop needs at least two segments, got {}", "В замкнутом контуре должно быть не меньше двух сегментов. Сейчас: {0}"),
            ("a profile needs at least one region", "В профиле нужна хотя бы одна область"),
            ("an arc needs a positive radius, got {radius}", "Укажите радиус дуги больше нуля. Введено {0}"),
            ("empty spline", "В сплайне нет точек"),
            ("face plane has no finite unit outward normal", "Не удалось определить внешнюю единичную нормаль к плоскости грани"),
            ("face plane normal is not finite", "Координаты нормали к плоскости грани должны быть конечными числами"),
            ("face plane point is not finite", "Координаты точки на плоскости грани должны быть конечными числами"),
            ("invalid cubic spline poles, spans or knots", "Проверьте контрольные точки, интервалы и узлы кубического сплайна"),
            ("profile loop is open: segment {} ends at ({}, {}) but the next starts at ({}, {})", "Контур разомкнут. Конец участка {0} ({1}, {2}) не совпадает с началом следующего ({3}, {4})"),
            ("profile segment label {} appears in more than one loop", "Метка «{0}» повторяется в разных контурах"),
            ("profile segment label {} appears twice; a label must name one segment", "Метка «{0}» присвоена двум участкам профиля"),
            ("profile segment {} does not close on itself, so it is a link in a chain rather than a loop", "Сегмент {0} не замкнут. Используйте его в цепочке, а не как отдельный контур"),
            ("profile segment {} is a closed curve, which is a whole loop rather than one segment of a chain", "Сегмент {0} замкнут. Используйте его как отдельный контур"),
            ("region curve {curve} is not on the outer boundary of any region", "Кривая «{0}» не лежит на внешней границе области"),
            ("the plane's X axis is parallel to its normal, so it defines no frame", "Ось X плоскости параллельна нормали. Не удалось построить систему координат"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-kernel/src/request.rs",
        messages: &[
            ("a chamfer cuts an edge of the shape it modifies, and {edge} belongs to {}", "Ребро «{0}» принадлежит другому телу"),
            ("a chamfer cuts an edge, and {edge} is a {}", "Для фаски выберите ребро"),
            ("an edge operation needs at least one edge", "Выберите хотя бы одно ребро"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-kernel/src/result.rs",
        messages: &[
            ("mesh contains a non-finite coordinate: {bad}", "В сетке есть неконечная координата {0}"),
            ("mesh has more vertices than uint32 can index", "В сетке слишком много вершин"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-occt/src/ffi.rs",
        messages: &[
            ("Invalid section contour.", "Недопустимый контур сечения."),
            ("STEP text contains a null character", "В тексте STEP есть нулевой символ"),
            ("Sweep needs two cuts per path edge", "На каждом ребре пути нужны два разреза"),
            ("a region is bounded by at least one loop", "Область должна иметь хотя бы один замкнутый контур"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-occt/src/kernel.rs",
        messages: &[
            ("Body motion needs a rigid, right-handed frame", "Для сдвига тела нужна правая система координат без искажений"),
            ("Choose a face and a positive grid depth.", "Выберите грань и задайте положительную глубину решётки."),
            ("Choose end faces on two different plates.", "Выберите торцы двух разных пластин."),
            ("Choose mounting faces on two different solids.", "Выберите опорные грани на двух разных телах."),
            ("Choose rim faces on two different solids.", "Выберите грани кромки на двух разных телах."),
            ("Combine requires a tool", "Для булевой операции нужно тело-инструмент"),
            ("Helix cannot sweep a spline profile", "Для спирали нельзя использовать профиль со сплайном"),
            ("Loft cannot use a spline section", "В сечении нельзя использовать сплайн"),
            ("Loft needs sections", "Для построения по сечениям выберите сечения"),
            ("Loft sections need one region each and equal hole counts", "В каждом сечении должна быть одна область и одинаковое число отверстий"),
            ("Pipe needs one section and a nonempty path", "Для трубы нужны одно сечение и непустой путь"),
            ("Pipe volume {volume} differs from area times centreline length {expected}", "Объём трубы {0} отличается от произведения площади сечения на длину осевой линии ({1})"),
            ("Sweep needs 1 region and 1 nonempty path", "Для построения по пути нужны одна область и непустой путь"),
            ("a Helix needs one region", "Для спирали нужна одна область"),
            ("a pattern reference must name an edge", "Для направления массива выберите ребро"),
            ("a vertex point requires a vertex", "Для определения точки выберите вершину"),
            ("ambiguous tool face history", "Неоднозначная история грани инструмента"),
            ("cut faces must belong to one result", "Грани выреза должны принадлежать одному результату"),
            ("end faces must belong to one result with a finite offset", "Выберите конечные грани одного результата и задайте конечное смещение"),
            ("extrusion extent {other:?} is not implemented", "Такая граница вытягивания пока не поддерживается"),
            ("face selection is empty", "Выберите хотя бы одну грань"),
            ("face selection must belong to one result", "Выберите грани одного результата"),
            ("missing tool entry face", "Нет входной грани инструмента"),
            ("missing tool face history", "Нет истории грани инструмента"),
            ("only a cylindrical face has this axis", "Для определения оси выберите цилиндрическую грань"),
            ("only a face lies on a surface", "Поверхность можно определить только для грани"),
            ("only a face of revolution has an axis", "Ось можно определить только для поверхности вращения"),
            ("only a planar face has a plane", "Для определения плоскости выберите плоскую грань"),
            ("revolution angle {other:?} is not implemented", "Этот угол вращения пока не поддерживается"),
            ("revolution axis Line has no length", "Длина отрезка оси вращения равна нулю"),
            ("revolution axis {other:?} is not implemented", "Такая ось вращения пока не поддерживается"),
            ("select a contour edge", "Выберите ребро контура"),
            ("select an edge to project", "Выберите ребро для проекции"),
            ("solid witness must name a face of its predecessor", "Выберите грань предыдущего тела"),
            ("the base normal is parallel to the shaft axis – choose a different plane", "Нормаль основания параллельна оси вала. Выберите другую плоскость"),
            ("the body contains no solid", "В теле нет твёрдых тел"),
            ("the faces have no unique STEP entity numbers", "Не удалось однозначно определить номера граней STEP"),
            ("the measured entity belongs to a different shape", "Измеряемый элемент относится к другой модели"),
            ("the measured part belongs to a different shape", "Измеряемая деталь относится к другой модели"),
            ("the part has an invalid or non-positive solid", "В детали есть повреждённое тело или тело с неположительным объёмом"),
            ("the part must consist entirely of closed solids", "Деталь должна состоять из замкнутых твёрдых тел"),
            ("unknown meridian edge", "Не найдено меридиональное ребро"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-scene/src/lib.rs",
        messages: &[
            ("the file could not be read again", "Не удалось повторно прочитать файл"),
            ("this shape cannot be meshed", "Не удалось построить сетку для этой формы"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-scene/src/prepare.rs",
        messages: &[
            ("assembly component '{}' ({}) was not evaluated", "Не удалось рассчитать компонент сборки «{0}»"),
            ("assembly instance '{}' references unknown component {}", "Экземпляр «{0}» ссылается на неизвестный компонент {1}"),
            ("assembly instance '{}' references unregistered component {}", "В сборке нет компонента {1} для экземпляра «{0}»"),
            ("missing cached STEP definition", "В кэше нет определения детали STEP"),
            ("solid count exceeds scene capacity", "Слишком много твёрдых тел для показа"),
            ("the STEP reading has no shape for its definition", "У детали STEP нет геометрии"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-scene/src/prepare/between.rs",
        messages: &[
            ("Cannot locate the axis.", "Не удалось определить положение оси."),
            ("Cannot locate the datum point.", "Не удалось определить положение опорной точки."),
            ("Select a built axis.", "Выберите построенную ось."),
            ("Select a built point.", "Выберите построенную точку."),
            ("The axis is missing.", "Ось отсутствует."),
            ("The point is missing.", "Точка отсутствует."),
            ("missing STEP source document", "Нет исходного документа STEP"),
            ("no such element in this STEP definition", "В выбранной детали STEP нет такого элемента"),
            ("the STEP occurrence is missing", "Экземпляр STEP отсутствует"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-sketch-solver/src/error.rs",
        messages: &[
            ("constraint {0:?} is measured against a vector of zero length", "Для ограничения выбрано направление нулевой длины"),
            ("the sketch solver could not analyse this system", "Не удалось проанализировать ограничения эскиза"),
            ("the sketch solver could not build this system", "Не удалось составить систему ограничений эскиза"),
            ("the sketch solver refused the request", "Решатель не смог рассчитать эскиз"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-topology/src/archive.rs",
        messages: &[
            ("feature has no shape", "У операции нет геометрии"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-topology/src/derivation.rs",
        messages: &[
            ("invalid or incomplete naming derivation graph", "Граф имён неполный или повреждён"),
            ("unequal derivations collide at {digest}; refusing to merge names", "Не удалось однозначно сопоставить имена геометрии"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-topology/src/description.rs",
        messages: &[
            ("description has a missing derivation", "Отсутствуют данные о происхождении имени"),
            ("description has no feature operation", "У именованного элемента нет операции"),
            ("description has no feature result", "Нет результата операции для этого имени"),
            ("description has no output binding", "Именованный элемент не связан с результатом"),
            ("unknown derivation operation", "Неизвестная операция присвоения имени"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-topology/src/generative.rs",
        messages: &[
            ("KeepSolids needs one named predecessor", "Для выбора частей нужна одна именованная предыдущая операция"),
            ("Split needs a plane or a face", "Для разделения выберите плоскость или грань"),
            ("boolean operation needs a target", "Выберите целевое тело для булевой операции"),
            ("entity has no incident named faces", "Нет смежных именованных граней"),
            ("face {entity} has no operation provenance", "Не удалось определить операцию, создавшую грань «{0}»"),
            ("feature profile has no plane", "У профиля операции нет плоскости"),
            ("history names an unknown input entity", "В истории указан неизвестный исходный элемент"),
            ("history names an unknown input shape", "В истории указана неизвестная исходная форма"),
            ("history points outside the result inventory", "История ссылается на элемент вне результата"),
            ("incident face is not named", "Смежная грань не имеет имени"),
            ("incomplete or contradictory operation provenance", "Неполные или противоречивые сведения об исходной операции"),
            ("incomplete or foreign profile provenance", "Неполные или посторонние сведения о происхождении профиля"),
            ("invalid pattern size", "Неверный размер массива"),
            ("name {} ({}) resolves to {} entities under {}; refusing to choose", "Имя «{0}» соответствует нескольким элементам ({2}). Выберите один из них"),
            ("unknown pattern instance", "Неизвестный экземпляр массива"),
            ("{article} {label} feature needs at least one reference", "Выберите хотя бы один исходный элемент"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-types/src/hash.rs",
        messages: &[
            ("model values must be finite, found {value}", "Значение должно быть конечным числом. Получено {0}"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-types/src/material.rs",
        messages: &[
            ("Density must be finite and positive.", "Плотность должна быть конечным положительным числом."),
            ("Enter a material name without control characters.", "Введите название материала без управляющих символов."),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-types/src/tolerance.rs",
        messages: &[
            ("tolerances must be positive, got linear {linear} and angular {angular}", "Допуски должны быть больше нуля. Линейный допуск {0}, угловой {1}"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-types/src/transform.rs",
        messages: &[
            ("a zero-length vector has no direction", "У вектора нулевой длины нет направления"),
        ],
    },
    Group {
        #[cfg(test)]
        source: "ferritecad-types/src/units.rs",
        messages: &[
            ("a stored directed angle is canonical in (-pi, pi] radians", "Сохранённый угол должен быть больше −π и не больше π радиан"),
            ("unknown unit {other:?}", "Неизвестная единица {0}"),
        ],
    },
];
