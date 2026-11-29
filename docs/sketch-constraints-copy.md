# Связи линий в режиме эскиза

Откройте **Edit sketch…** и выберите линию, конец или пару линий в [режиме эскиза](sketch-mode.md#constraints-and-dimensions). Нажмите кнопку связи. Для размера введите **Value** и нажмите **Set**. **Finish** передаёт одну транзакцию текущей вкладке. Один Undo документа возвращает рисунок к версии перед Finish.

CLI принимает **edit** с ожидаемой версией документа. Формы изменений и порядок проверки описаны в [транзакциях](edit-transactions.md). Ниже сохранён рецепт для версии §25E.

## Контракт среза §25E–I

## Request и атомарность

`edit-sketch-constraints-copy SOURCE --sketch UUID --expect-version TOKEN --request REQUEST -o COPY [--json]`

```json
{"request_version":1,"remove":[],"add":[{"curve_id":"UUID_FROM_DISCOVERY","rule":"horizontal"}]}
```

Оба массива обязательны. UUID — canonical UUIDv7. Старые additions остаются
`{curve_id,rule:"horizontal"}` / `{curve_id,rule:"vertical"}` без дополнительных полей.
§25F аддитивно добавляет в request v1
`{curve_id,rule:"distance",distance_mm:N}`: N — JSON number, после декодирования
в f64 конечный и строго положительный, в mm. Это евклидово расстояние между
Start и End одного указанного Line, а не X/Y-проекция. H/V не принимают
`distance_mm`, даже null; Distance требует это поле. Строка, bool, null, NaN,
infinity, overflow, zero/negative и любые неизвестные поля отказываются. Request ограничен 65536 bytes и 512 изменениями, должен быть непустым;
неизвестные поля/версии/rules отказываются. Сначала все удаления в порядке remove,
затем добавления в порядке add; request атомарен. Remove именует существующий H/V,
Line length, Fixed, equal length, Parallel или Perpendicular constraint UUID выбранного Sketch. Повторное удаление, foreign UUID, удаление
Coincident, повторный H/V, H+V или две длины одного сегмента отказываются. Можно удалить H и
добавить V в одном request. Один add всегда ссылается на Start/End указанного Line.
Один Line может иметь H либо V и одну длину одновременно. Даже две одинаковые
длины запрещены. Замена значения — атомарный remove старого exact UUID + add
новой длины: новый constraint UUID создаётся общей операцией один раз; остальные
IDs сохраняются. Это не обновление значения с сохранением UUID заменённой связи.

При добавлении H/V, длины, Fixed, равенства или относительной ориентации отсутствующие связи замыкания создаются явно: Coincident
между End каждого Line и Start следующего, включая последний/первый. Подходящие
существующие связи (в любой ориентации) сохраняют UUID; дубликаты запрещены.
Новые Coincident добавляются в порядке кривых, затем запрошенные additions. Они видны
в discovery и result. После удаления последних H/V/length/Fixed/равенств/связей ориентации Coincident **остаются**;
скрытых Fixed или размеров нет. Этот API не удаляет closure и не возвращает такой
Sketch в unconstrained v1. Снятие H/V/length освобождает условие, не обещает отката формы.

§25G аддитивно добавляет в request v1 четвёртую форму
`{curve_id,rule:"fixed",at,x_mm,y_mm}`: `at` — строка `start` либо `end`,
`x_mm`/`y_mm` — JSON numbers, после декодирования в f64 конечные миллиметры.
Ноль и отрицательные координаты допустимы; NaN, infinity, overflow, строка,
bool, null, отсутствие поля, любой другой `at` и лишний `distance_mm`
отказываются. `at` не принимается H/V и Distance. **Не более одного Fixed на
профиль**: второй add, второй сохранённый Fixed и add на противоположный
endpoint того же adjacent Coincident joint — структурные отказы до публикации.
Сохранённый Fixed не переназначается автоматически и не связывается с другим
endpoint по близости координат. Замена — тот же атомарный remove exact UUID +
add: новый constraint UUID создаёт общая операция один раз. Удаление Fixed
сохраняет Coincident closure, H/V и длины.

§25H аддитивно добавляет в request v1 пятую форму
`{"rule":"equal_length","a_curve_id":UUID_A,"b_curve_id":UUID_B}` — точное
написание. Оба поля обязательны, это canonical UUIDv7 двух **разных** целых
Lines выбранного Sketch. `curve_id`, `distance_mm`, `at` и любые другие поля
этой формой не принимаются; `a_curve_id`/`b_curve_id` не принимаются прочими
rules. Ни одна сторона не ведущая, числа у связи нет. Для занятости слота
`(A,B)` и `(B,A)` — одна пара; сохранённый `SegmentRef`, записанный End→Start,
называет ту же Line и **не** переписывается канонизацией. Self-pair, чужая
Line, duplicate и reversed duplicate в одном запросе или против сохранённого
равенства — структурные отказы до solver. Замена — тот же атомарный remove
exact UUID + add. Удаление равенства сохраняет Coincident closure, H/V, длины
и Fixed. Избыточность и противоречие структурными категориями не являются:
их устанавливает настоящий solver через `redundant_constraint_ids` либо typed
`constraint_conflict`.

§25I аддитивно добавляет в request v1 шестую и седьмую формы
`{"rule":"parallel","a_curve_id":UUID_A,"b_curve_id":UUID_B}` и
`{"rule":"perpendicular","a_curve_id":UUID_A,"b_curve_id":UUID_B}` — точное
написание. Оба поля обязательны, это canonical UUIDv7 двух **разных** целых
Lines выбранного Sketch. `curve_id`, `distance_mm`, `at` и любые другие поля
этими формами не принимаются; `a_curve_id`/`b_curve_id` не принимаются прочими
rules. Ведущей стороны нет, числа и угла в градусах у связи нет: она задаёт
только относительную ориентацию и потому держится на наклонном профиле, не
подменяясь H/V и не переписывая stored координаты. Для занятости слота `(A,B)`
и `(B,A)` — одна пара, и сохранённый `SegmentRef`, записанный End→Start,
называет ту же Line. **Одна относительная ориентация на пару**: Parallel и
Perpendicular — два ответа на один вопрос и занимают один слот, поэтому
повторный тот же ответ, другой ответ и reversed-дубликат любого из них —
структурные отказы до solver. `EqualLength` на той же паре — независимое
свойство с собственным слотом и UUID. Замена — тот же атомарный remove exact
UUID + add, в том числе на другой ответ той же пары. Удаление связи сохраняет
Coincident closure, H/V, длины, Fixed и остальные связи. Избыточность и
противоречие структурными категориями не являются: их устанавливает настоящий
solver через `redundant_constraint_ids` либо typed `constraint_conflict`;
анализа транзитивности, ранга и косвенных конфликтов здесь нет.

Поддерживаются H/V, положительный Distance между Start/End одного Line
(сохранённая обратная ориентация endpoints также допустима), один Fixed
endpoint Line с конечными X/Y mm, EqualLength, Parallel и Perpendicular между
двумя целыми Lines и Coincident его соседних стыков. Arbitrary
point-to-point Distance между разными Lines, второй Fixed,
formula/Parameter dimensions не становятся редактируемыми. Существующие H/V/length требуют полного набора closure; другие families/связи, imports,
construction, arcs, неизвестные payload fields и более сложные документы получают
refusal и сохраняются. Stored ordered polygon обязан оставаться допустимым.
Сохранение проверяет baseline и изменённую модель cold rebuild, solver и topology refs.
Under-constrained с ненулевым DOF допускается; это не fully constrained.

## JSON v1

`inspect --json` сохраняет все прежние поля. В каждой строке `result.sketches`
добавляется обязательный `constraint_edit`:
`{available, refusal, document_refusal, curves, constraints}`. Boolean available
учитывает общий copy refusal; локальная причина и документная различаются.
curves/constraints — массивы для поддержанного Sketch, null при неподдержанном;
constraints без правил — `[]`. Curves в stored порядке:
`{curve_id,start_mm:[x,y],end_mm:[x,y]}`. Constraint в stored порядке:
`{constraint_id,rule:{kind,a:{curve_id,at},b:{curve_id,at}}}`;
kind — `horizontal`/`vertical`/`coincident`/`distance`, at — `start`/`end`.
kind дополнительно принимает `fixed`, `equal_length`, `parallel` и `perpendicular`. Distance имеет required `distance: number`
в mm. **Response поле остаётся `distance`**, request использует `distance_mm`;
версии operation/schema не меняются. Fixed сериализуется прежним DTO
`{kind:"fixed",point:{curve_id,at},x,y}` — `point`/`x`/`y`, не `at`/`x_mm`/`y_mm`
входного запроса и не `a`/`b`. EqualLength сериализуется прежним DTO
`{kind:"equal_length",a:{from,to},b:{from,to}}` с сегментами Start→End, а не
`a_curve_id`/`b_curve_id` входного запроса; `distance` у него нет. Parallel и
Perpendicular сериализуются теми же прежними DTO
`{kind:"parallel"|"perpendicular",a:{from,to},b:{from,to}}` с сегментами
Start→End и тоже без `distance`. Endpoints/value/UUID берутся из принятого snapshot или опубликованного
результата, не из текста и не из повторного открытия output.
Это persisted IDs и исходные координаты, не экранные индексы или solver ordinals.

Публикация: обычный envelope, schema_version 1,
operation `edit-sketch-constraints-copy`, ok true, exit 0. Required result:
`destination`, `document_id`, `sketch_id`, `added_constraints` (те же DTO),
`removed_constraint_ids` (ordered UUID array), `solve` с числовым
`degrees_of_freedom` и ordered UUID array `redundant_constraint_ids` из changed rebuild.
Пустые массивы — []; ничего не извлекается повторным открытием output.

Отказ: ok false, kind/message/causes и exit 2. Только для typed solver conflict
этой операции error дополнительно содержит `constraint_conflict`:
`{sketch_id,constraints:[constraint DTO]}`, с persistent document identities.
Поле отсутствует при других ошибках. Unknown response fields нужно игнорировать;
unknown rules нельзя трактовать как разрешённую правку. Ошибки старых команд
не получают новых полей. Usage/help остаются clap-текстом.

Один UTF-8 JSON object + LF через общий emitter; source/request/output должны
быть UTF-8 до файловой работы JSON-адаптера. Exit 7 означает потерю отчёта, а не
откат; публикация сохраняется. Не повторять автоматически после 7.

## Запускаемый рецепт агента

Нужны CLI с OCCT + PlaneGCS и независимый pinned ufbx reader из
`tools/unity-fbx-smoke/scripts/read_production.c` (pin читает
`tools/unity-fbx-smoke/scripts/fetch_ufbx.sh`). Укажите готовые executable в
`FERRITECAD` и `FCAD_UFBX_READER`. На macOS задайте native library paths в том же
Bash. Рецепт создаёт только свой временный каталог и печатает его путь; исходные
fixtures не используются. Он не требует UI или заранее известных UUID.

```python
# FCAD_25E_AGENT_RECIPE
import collections, json, math, os, pathlib, re, struct, subprocess, tempfile
cli = os.environ["FERRITECAD"]
reader = os.environ["FCAD_UFBX_READER"]
root = pathlib.Path(tempfile.mkdtemp(prefix="ferrite-constraints-agent-"))
def run(operation, *args):
    p = subprocess.run([cli, operation, *map(str, args), "--json"], capture_output=True)
    if p.returncode == 7:
        raise RuntimeError("Report lost; inspect destination manually. Do not retry publication.")
    data = json.loads(p.stdout)
    assert data["schema_version"] == 1 and data["operation"] == operation
    if p.returncode != 0 or not data["ok"]:
        raise RuntimeError((p.returncode, data))  # refusal/STEP 4/5 need explicit decisions
    r = data["result"]
    if operation == "validate" and (not r["valid"] or r["diagnostics"]):
        raise RuntimeError(("Validation requires a decision", r))
    if operation == "export-fbx" and (not r["complete"] or r["omissions"]):
        raise RuntimeError(("Partial FBX cannot stand in for a complete model", r))
    return r
request = root / "request.json"
source = root / "slanted.fcad"
request.write_text(json.dumps({"request_version": 1,
    "points_mm": [[-20,-10],[40,-8],[42,30],[-20,30]], "height_mm": 10}))
run("create-sketch-extrude", request, "-o", source)
source_bytes = source.read_bytes()
catalog = run("inspect", source)
choices = [s for s in catalog["sketches"] if s["constraint_edit"]["available"]]
assert len(choices) == 1, "Choose a Sketch explicitly if the catalog is ambiguous"
s = choices[0]
segments = [c for c in s["constraint_edit"]["curves"]
            if c["start_mm"] == [-20,-10] and c["end_mm"] == [40,-8]]
assert len(segments) == 1
curve = segments[0]["curve_id"]
request.write_text(json.dumps({"request_version":1,"remove":[],
    "add":[{"curve_id":curve,"rule":"horizontal"}]}))
saved = root / "horizontal.fcad"
result = run("edit-sketch-constraints-copy", source, "--sketch", s["sketch_id"],
    "--expect-version", catalog["content_version"], "--request", request, "-o", saved)
assert result["document_id"] == catalog["document_id"]
assert result["destination"] == str(saved)
assert result["solve"]["degrees_of_freedom"] > 0  # allowed, not fully constrained
run("validate", saved)
after = run("inspect", saved)
row = next(x for x in after["sketches"] if x["sketch_id"] == s["sketch_id"])
assert row["constraint_edit"]["curves"] == s["constraint_edit"]["curves"]  # stored inputs
assert row["constraint_edit"]["constraints"] == result["added_constraints"]
h = [c for c in result["added_constraints"] if c["rule"]["kind"] == "horizontal"]
assert len(h) == 1 and h[0]["rule"]["a"]["curve_id"] == curve
assert len(after["bodies"]) == 1
stl = root / "horizontal.stl"
mesh = run("export-stl", saved, "--solid", after["bodies"][0]["body_id"], "-o", stl)
b = stl.read_bytes()
n, = struct.unpack_from("<I", b, 80)
assert len(b) == 84 + 50*n == mesh["bytes"] and n == mesh["triangles"]
vertices, volume6 = [], 0.0
bottom_edges = collections.Counter()
for i in range(n):
    t = [struct.unpack_from("<3f", b, 84+50*i+12+12*j) for j in range(3)]
    vertices += t
    if all(abs(p[2]) < 1e-6 for p in t):
        for j in range(3):
            bottom_edges[tuple(sorted((t[j], t[(j+1)%3])))] += 1
    a, c, d = t
    volume6 += (a[0]*(c[1]*d[2]-c[2]*d[1]) + a[1]*(c[2]*d[0]-c[0]*d[2])
                + a[2]*(c[0]*d[1]-c[1]*d[0]))
lo = [min(p[i] for p in vertices) for i in range(3)]
hi = [max(p[i] for p in vertices) for i in range(3)]
assert all(math.isfinite(v) for p in vertices for v in p)
assert lo[2] == 0 and hi[2] == 10 and abs(volume6)/6 > 1
boundary = [edge for edge, count in bottom_edges.items() if count == 1]
# Select the long negative-Y boundary of this known input, not a tessellation diagonal.
horizontal = [edge for edge in boundary
              if max(p[1] for p in edge) < 0 and abs(edge[0][0]-edge[1][0]) > 30]
assert len(horizontal) == 1 and abs(horizontal[0][0][1]-horizontal[0][1][1]) < 1e-5
assert horizontal[0] != ((-20.,-10.,0.),(40.,-8.,0.)), "Stored slant must change"
fbx = root / "horizontal.fbx"
run("export-fbx", saved, "-o", fbx)
read = subprocess.run([reader, "--identity", str(fbx)], capture_output=True, text=True)
assert read.returncode == 0 and re.search(r"checks=[6-9]\d* failures=0", read.stdout)
# Remove the exact discovered H, retaining all closure identities. Use the new version.
request.write_text(json.dumps({"request_version":1,"remove":[h[0]["constraint_id"]],"add":[]}))
removed = root / "removed.fcad"
r = run("edit-sketch-constraints-copy", saved, "--sketch", s["sketch_id"],
    "--expect-version", after["content_version"], "--request", request, "-o", removed)
assert r["added_constraints"] == [] and r["removed_constraint_ids"] == [h[0]["constraint_id"]]
run("validate", removed)
remaining = run("inspect", removed)["sketches"][0]["constraint_edit"]["constraints"]
assert remaining == [c for c in result["added_constraints"] if c["rule"]["kind"] == "coincident"]
assert source.read_bytes() == source_bytes
print(json.dumps({"directory":str(root),"degrees_of_freedom":result["solve"]["degrees_of_freedom"],
    "stl_bounds_mm":[lo,hi],"volume_mm3":abs(volume6)/6,"ufbx":read.stdout.strip()}))
```

[Исходная проверка и результаты на прежнем интерфейсе](https://github.com/gesriot/ferrite-cad/blob/433ce1d90b82153860a2db72076153694f1c79dc/docs/sketch-constraints-copy.md).
