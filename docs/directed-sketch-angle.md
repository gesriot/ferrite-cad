# §31F — направленный угол между двумя сохранёнными Lines

Новое ограничение `SketchConstraintRule::DirectedAngle` — **постоянная связь двух
направленных векторов** двух разных Lines одного собственного XY Line-профиля. Это
настоящее уравнение PlaneGCS (`addConstraintL2LAngle`), а не однократный поворот
координат: сохранённые координаты, UUID, ссылки и остальная SQL-информация
остаются теми же; меняются только список ограничений выбранного Sketch, его
layout/версия и строка `capabilities`. В окне связь задаётся в [режиме эскиза](sketch-mode.md#constraints-and-dimensions). Запрос CLI задаёт ту же связь по идентификаторам.

Граница среза: **два существующих Line (не construction) поддерживаемого XY-профиля**.
Дуги, касание, коллинеарность, симметрия, выражения, произвольные плоскости и
Diameter-подобные «новые операции» не входят. Hover-опоры §31D и привязка к центру
окружности §31C остаются открытыми; этот срез их не закрывает.

## Семантика (принято, не заменять другой)

* Вектор назван **двумя упорядоченными концами** Line: из `from` в `to`
  (`start>end` либо `end>start`). Угол — **против часовой стрелки** от первого
  вектора ко второму в локальных XY эскиза (Y вверх):
  `θ = atan2(cross(a, b), dot(a, b))`.
* Канонический диапазон `(−180°, 180°]`. `0` — сонаправленность, `180` —
  противоположность, и она хранится **только** как `+180`. `−0` нормализуется в
  `0`. Ввод — **одна полная окружность** `[−180, 180]`: ровно `−180` читается как
  `+180`, всё вне диапазона (`181`, `270`, `360`, `−181`, `180.000001`) —
  **отказ**, а не оборот на `360`: арифметика с плавающей запятой политику не
  выбирает.
* Границы единиц: **градусы** — только UI и CLI (`angle_deg`, поле формы);
  **радианы** — документ и solver (`angle` в `(−π, π]`, `180° ≡ π`). Конверсия одна
  (`DirectedAngle::from_degrees`); обратная (`degrees()`) выбирает округление до
  `1e-9°` только если его повторный разбор даёт те же биты радиан. Иначе выдаётся
  полное число: ненулевой угол не становится нулём, сосед −180° не становится −180°.
  Ненулевой ввод, исчезающий при переводе в радианы, отказывается. Сохранённое
  значение — радианы, без округления. Угол Revolve (`0.01° … 359.99°`, отдельный
  параметр тела) и его политика здесь не используются; `Length` направляющей §31D
  — другая величина другого поля.
* Перестановка векторов меняет знак с нормализацией (`30 → −30`, `180 → 180`);
  разворот одного вектора добавляет `180` с нормализацией (`30 → −150`,
  `180 → 0`); разворот обоих возвращает исходный угол. Направления хранятся как
  сказаны и **не** переписываются в «каноническую» форму: ни сортировка UUID, ни
  `whole_line` (который для ненаправленных связей справедливо игнорирует обратный
  `SegmentRef`) их не теряют — слот читает только то, **какие** Lines названы.
* Нулевая длина вектора — **отказ**, не угол `0`: в запросе (`from == to`
  непроизносимо), в solver до native (`SolverError::DegenerateVector`, также
  вектор короче `1e-9` длины эскиза), в shim (тот же отказ уже в
  `fc_gcs_session_create`) и **после** решения: схлопнутый вектор даёт невязку `+∞`
  и `DidNotConverge`, а не «выполнено» (`atan2(0, 0)` иначе удовлетворило бы `0°`).
  Невязка — `wrap(atan2(cross, dot) − θ)` с переносом через `±180`: решение `+30`
  не удовлетворяет `−30` (промах `60°`), `0` не удовлетворяет `180` (промах `180°`),
  а `170` и `−170` — ближний путь `20°`, а не `340°`.
* `Parallel` остаётся прежним ненаправленным отношением (нулевое векторное
  произведение допускает оба направления). Старые ограничения и их wire-формы не
  меняются.

## Слот и дубликаты (авторское решение, помечено для ревью)

Угол отвечает на **тот же вопрос об относительной ориентации пары**, что `Parallel`
и `Perpendicular`, и занимает **тот же слот** `Relation(sorted(A, B))`. Поэтому
повторный угол, угол на паре с `Parallel`/`Perpendicular` и **любая эквивалентная
запись** (`(B,A,−θ)`, `(A обратный, B, θ+180)` …) — структурный отказ до solver без
публикации; замена — точное «remove UUID + add» в одном запросе (проверка по
retained состоянию). `EqualLength` на той же паре — другое свойство, собственный
слот. Пара — две **разные** Lines этого Sketch. Избыточность и противоречие через
несколько пар (четыре прямых угла замкнутого контура, угол против Parallel другой
пары) устанавливает **только solver** (`redundant_constraint_ids`, typed
`constraint_conflict` с UUID): анализа транзитивности нет. Альтернатива —
отдельный слот ради solver-избыточности `Parallel + Angle(0)` — отвергнута: она
превратила бы «один ответ на пару» в два.

## Строгий запрос CLI (request v1, аддитивно)

```json
{"rule": "directed_angle",
 "a": {"curve_id": "<uuid>", "from": "start", "to": "end"},
 "b": {"curve_id": "<uuid>", "from": "end", "to": "start"},
 "angle_deg": 30}
```

Все поля обязательны; лишние, неизвестные и повторные — отказ на каждом уровне;
`a`, `b` — объекты (массив «по порядку полей» отвергается явной проверкой, потому что
иначе `["<uuid>","start","end"]` разобрался бы как вектор); `from`/`to` — только
`start`/`end` и разные; `angle_deg` — конечное число JSON в `[−180, 180]`
(`NaN`, `Infinity`, `1e999`, строка, `null`, bool — отказ). Любое нарушение —
`kind:"input"`, код 2, без публикации. Прежние формы и ответы прежних видов не
менялись.

Ответ (`added_constraints[]`, `inspect`, `constraint_conflict`) для нового вида —
отдельный `kind`, с теми же `Segment`-формами, что у `parallel`:

```json
{"kind": "directed_angle",
 "a": {"from": {"curve_id": "…", "at": "start"}, "to": {"curve_id": "…", "at": "end"}},
 "b": {"from": {"curve_id": "…", "at": "end"}, "to": {"curve_id": "…", "at": "start"}},
 "angle_deg": 30}
```

## Storage

See the [current document format](file-format.md).

## Solver, shim и ABI

Новый вид shim `FC_GCS_DIRECTED_ANGLE = 9`; старые номера `0…8` не
переинтерпретируются. `points[0..4] = a.from, a.to, b.from, b.to`, `circles = [-1,-1]`,
`value` — угол в радианах, `value2` не используется и обязан быть `0`. Раскладка
`FcGcsConstraint` (48 байт, смещения 0/4/20/32/40) и `FcGcsCircle` (16 байт) **не
меняются**; обе стороны ABI по-прежнему утверждают её (`static_assert` и
`assert_abi_layout`), а ручной тест вызывает `fc_gcs_session_create` напрямую и
проверяет: вид 9 строится; `value2 ≠ 0`, непустые `circles`/неиспользованный `points[3]`,
`value ∉ (−π, π]`, `NaN`, вектор из одной точки или нулевой длины, чужой индекс и
неизвестные виды `−1, 10, 11, 255, i32::MAX` — `NULL`. Применено то, что уже есть в
закреплённом PlaneGCS (FreeCAD 1.0.1, `ConstraintL2LAngle`: невязка
`atan2` повёрнутого вектора, перенос через `±π` встроен); pin и вторая библиотека не
менялись. Shim — статическая часть Rust-бинаря, поэтому ранее собранная сборка main
сохраняет старый shim, и это используется для проверки совместимости.

## В окне

Откройте **Edit sketch…**. Выберите две линии в нужном порядке и нажмите **Angle**. У выбранной связи введите угол в градусах и нажмите **Set**. Нажмите **Finish**, чтобы сохранить рисунок.

## Выполняемый рецепт

Нужны OCCT + PlaneGCS и `FERRITECAD` — путь к `ferritecad`. На macOS native library
paths экспортируются в том же shell. Рецепт создаёт свой временный каталог, не
меняет fixtures и не требует заранее известных UUID. Без ядра он печатает
`FCAD_31F_RECIPE_NO_KERNEL`, с ядром без solver — `FCAD_31F_RECIPE_NO_SOLVER` (при
`FCAD_EXPECT_SOLVER=1` это провал), с обоими — `FCAD_31F_RECIPE_OK` с измеренными
числами. Угол и знак читаются из **STL** (вершины основания → кольцо → `atan2`), не из
ответа CLI; Line 0 закреплена в начале координат и сделана горизонтальной только
затем, чтобы кольцо читалось как Line 0, 1, 2, 3 без помощи solver.

```python
# FCAD_31F_AGENT_RECIPE
import hashlib, json, math, os, pathlib, struct, subprocess, sys, tempfile
sys.path.insert(0, str(pathlib.Path.cwd() / "tools"))
from edit_requests import constraint_request, line_rule, distance, fixed as pin_rule, relation, point_ref, number
cli = os.environ["FERRITECAD"]
expect_solver = os.environ.get("FCAD_EXPECT_SOLVER") == "1"
root = pathlib.Path(tempfile.mkdtemp(prefix="ferrite-directed-angle-"))
OP = "edit"

def call(args, code=0):
    """One CLI call; the JSON answer, or the error it refused with."""
    p = subprocess.run([cli, *map(str, args), "--json"], capture_output=True, encoding="utf-8")
    if p.returncode == 7:
        raise RuntimeError("Report lost; inspect the destination. Do not retry automatically.")
    data = json.loads(p.stdout)
    assert data["schema_version"] == 1 and p.returncode == code, (args, p.returncode, p.stdout)
    return data["result"] if code == 0 else data["error"]

def need(args, what, code=0):
    """A step that needs the kernel (or, for constraints, the solver): a build without
    it refuses typed, and the recipe says so and stops, unless the solver is expected."""
    p = subprocess.run([cli, *map(str, args), "--json"], capture_output=True, encoding="utf-8")
    if p.returncode == 2:
        error = json.loads(p.stdout)["error"]
        if error["kind"] == "unsupported" and "Open CASCADE" in error["message"]:
            print("FCAD_31F_RECIPE_NO_KERNEL", json.dumps(error)); sys.exit(0)
        if error["kind"] == "unsupported" and "sketch solver" in error["message"]:
            if expect_solver:
                sys.exit(f"FCAD_EXPECT_SOLVER=1 but this build has no sketch solver: {error}")
            print("FCAD_31F_RECIPE_NO_SOLVER", json.dumps(error)); sys.exit(0)
    assert p.returncode == 0, (what, p.returncode, p.stdout)
    return json.loads(p.stdout)["result"]

def deg_turn(u, v):
    """Counter-clockwise turn from u to v, in degrees: atan2(cross, dot)."""
    return math.degrees(math.atan2(u[0]*v[1] - u[1]*v[0], u[0]*v[0] + u[1]*v[1]))

def base_ring(path):
    """The solved footprint, from the exported STL alone: the base face's boundary
    as an ordered ring, counter-clockwise, plus the solid's volume."""
    stl = path.with_suffix(".stl")
    body = call(["inspect", path])["bodies"][0]["body_id"]
    call(["export-stl", path, "--solid", body, "-o", stl])
    data = stl.read_bytes()
    n = struct.unpack_from("<I", data, 80)[0]
    assert len(data) == 84 + 50 * n
    edges, six = {}, 0.0
    for i in range(n):
        f = struct.unpack_from("<12fH", data, 84 + 50 * i)
        a, b, c = f[3:6], f[6:9], f[9:12]
        six += (a[0]*(b[1]*c[2]-b[2]*c[1]) + a[1]*(b[2]*c[0]-b[0]*c[2]) + a[2]*(b[0]*c[1]-b[1]*c[0]))
        if all(abs(p[2]) < 1e-6 for p in (a, b, c)):
            k = [(round(p[0], 4), round(p[1], 4)) for p in (a, b, c)]
            for u, v in ((0, 1), (1, 2), (2, 0)):
                key = tuple(sorted((k[u], k[v])))
                edges[key] = edges.get(key, 0) + 1
    adj = {}
    for u, v in (e for e, c in edges.items() if c == 1):
        adj.setdefault(u, []).append(v); adj.setdefault(v, []).append(u)
    start = next(iter(adj)); ring = [start]; prev, cur = None, start
    while True:
        nxt = [w for w in adj[cur] if w != prev]
        if not nxt or nxt[0] == start: break
        prev, cur = cur, nxt[0]; ring.append(cur)
    assert len(ring) == len(adj) == 4, ring
    area = sum(ring[i][0]*ring[(i+1) % 4][1] - ring[i][1]*ring[(i+1) % 4][0] for i in range(4)) / 2
    if area < 0:
        ring.reverse(); area = -area
    assert math.isclose(abs(six) / 6, area * 10, rel_tol=1e-5), (six / 6, area * 10)  # independent volume
    return ring, area, abs(six) / 6

def corners(path):
    """Line k runs from vertex k to vertex k+1 of the ring started at the pinned
    corner; corner k is the counter-clockwise turn from Line k to Line k+1."""
    ring, area, volume = base_ring(path)
    first = min(range(4), key=lambda i: math.hypot(*ring[i]))
    ring = ring[first:] + ring[:first]
    assert math.hypot(*ring[0]) < 1e-3 and abs(ring[1][1]) < 1e-3 and ring[1][0] > 1, ring
    edge = [(ring[(i+1) % 4][0] - ring[i][0], ring[(i+1) % 4][1] - ring[i][1]) for i in range(4)]
    return [deg_turn(edge[i], edge[(i+1) % 4]) for i in range(4)], area, volume

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest(), path.stat().st_mtime_ns

def make(points):
    (root / "profile.json").write_text(json.dumps({"request_version": 1, "points_mm": points, "height_mm": 10}))
    source = root / f"source-{len(list(root.glob('source-*.fcad')))}.fcad"
    need(["create-sketch-extrude", root / "profile.json", "-o", source], "create")
    return source, call(["inspect", source])

def edit(source, catalog, remove, add, out, code=0):
    (root / "request.json").write_text(json.dumps(constraint_request(catalog["sketches"][0], remove, add)))
    args = [OP, source, "--expect-version",
            catalog["content_version"], "--request", root / "request.json", "-o", out]
    if code != 0:
        error = call(args, code)
        assert not out.exists(), "a refusal published"
        return error
    need(args, "edit")
    return call(["inspect", out])["sketches"][0]

def ids(catalog):
    return [c["constraint_id"] for c in catalog["sketches"][0]["constraints"]]

def vec(curves, i, f="start", t="end"):
    return {"from": point_ref(curves[i], f), "to": point_ref(curves[i], t)}

def turn_rule(a, b, degrees):
    return {"kind": "directed_angle", "a": a, "b": b, "angle": number(degrees, "deg")}

def said(v):
    return {end: {"curve_id": v[end]["curve"], "at": v[end]["at"]} for end in ("from", "to")}

# 1. A dart: Line 1 meets Line 2 at a reflex corner that turns about -53 degrees.
#    Line 0 is pinned at the origin and made horizontal, only so that the exported
#    footprint can be read back as Line 0, 1, 2, 3 without any help from the solver.
source, catalog = make([[0, 0], [40, 0], [10, 10], [0, 40]])
edit_view = catalog["sketches"][0]
curves = [c["curve_id"] for c in edit_view["curves"]]
assert len(curves) == 4
untouched = sha(source)
V = lambda i, f="start", t="end": vec(curves, i, f, t)
pins = [pin_rule(curves[0], "start", 0, 0),
        line_rule(curves[0], "horizontal")]

# 2. -70 degrees counter-clockwise from Line 1 to Line 2, said five ways. Every
#    spelling is one relation: swapping the vectors negates the angle, turning one
#    of them adds 180 degrees (110 = -70 + 180), turning both changes nothing.
spellings = [("A to B", V(1), V(2), -70.0), ("B to A", V(2), V(1), 70.0),
             ("A turned", V(1, "end", "start"), V(2), 110.0),
             ("B turned", V(1), V(2, "end", "start"), 110.0),
             ("both turned", V(1, "end", "start"), V(2, "end", "start"), -70.0)]
published = {}
for i, (name, a, b, degrees) in enumerate(spellings):
    out = root / f"dart-{i}.fcad"
    done = edit(source, catalog, [], pins + [turn_rule(a, b, degrees)], out)
    rule = done["constraints"][-1]["rule"]
    assert rule == {"kind": "directed_angle", "a": said(a), "b": said(b), "angle": {"value": degrees, "unit": "deg"}}, (name, rule)

    turns, area, volume = corners(out)
    assert abs(turns[1] + 70) < 1e-3, (name, turns)          # the reflex corner, measured
    reflex_turn = turns[1]
    assert turns[0] > 0 and turns[2] > 0 and turns[3] > 0 and area > 0, (name, turns)
    assert abs(sum(turns) - 360) < 1e-2
    published[name] = (out, done, round(volume, 3))
assert len({v[2] for v in published.values()}) == 1, "five spellings, one solid"

# 3. +50 is another shape, not the mirror image of the reflex corner: it is convex.
mirror = root / "dart-mirror.fcad"
edit(source, catalog, [], pins + [turn_rule(V(1), V(2), 50.0)], mirror)
turns, area, mirror_volume = corners(mirror)
mirror_turn = turns[1]
assert abs(turns[1] - 50) < 1e-3 and all(t > 0 for t in turns), turns
assert abs(mirror_volume - published["A to B"][2]) > 100

# 4. Replace the angle by its exact UUID in one request; every other UUID, rule and
#    order survives. Then remove it: the freedom comes back.
first, first_done, _ = published["A to B"]
first_catalog = call(["inspect", first])
angle_id = first_done["constraints"][-1]["constraint_id"]
replaced = root / "dart-replaced.fcad"
r = edit(first, first_catalog, [angle_id], [turn_rule(V(1), V(2), -60.0)], replaced)

after = call(["inspect", replaced])
assert ids(after) == [i for i in ids(first_catalog) if i != angle_id] + [r["constraints"][-1]["constraint_id"]]
replaced_turn = corners(replaced)[0][1]
assert abs(replaced_turn + 60) < 1e-3
removed = root / "dart-free.fcad"
r = edit(replaced, after, [r["constraints"][-1]["constraint_id"]], [], removed)

assert all(c["rule"]["kind"] != "directed_angle" for c in
           call(["inspect", removed])["sketches"][0]["constraints"])

# 5. Structural refusals before any solving: the pair holds one relation, however it
#    is said; two different Lines, each from one end to the other; one full circle.
def refused(request, source=first, catalog=first_catalog):
    error = edit(source, catalog, [], [request], root / "never.fcad", 2)
    assert error["kind"] == "input" and "constraint_conflict" not in error, error
# A repeated relation has a distinct identity and is accepted as redundant.
repeated = root / "dart-redundant.fcad"
edit(first, first_catalog, [], [turn_rule(V(1), V(2), -70.0)], repeated)
assert len(ids(call(["inspect", repeated]))) == len(ids(first_catalog)) + 1
assert abs(corners(repeated)[0][1] + 70) < 1e-3
for request in [turn_rule(V(2), {"from": point_ref("00000000-0000-7000-8000-000000000000", "start"), "to": point_ref("00000000-0000-7000-8000-000000000000", "end")}, 90.0),
                turn_rule(V(2), V(3), 181.0), turn_rule(V(2), V(3), -181.0), turn_rule(V(2), V(3), 270.0),
                {**turn_rule(V(2), V(3), 90.0), "extra": 1},
                {"rule": "directed_angle", "a": V(2), "angle_deg": 90.0},
                {"kind": "directed_angle", "a": V(2), "b": {"curve_id": curves[3], "from": "start"}, "angle": number(90.0, "deg")}]:
    refused(request)

# 6. The solver's own answers, with the UUIDs of their reasons: a closed contour
#    of right turns. The fourth turn is implied by the three before it (redundant, and
#    still published); turned the other way it cannot hold (a conflict, nothing published).
slanted, scatalog = make([[-20, -10], [40, -8], [42, 30], [-20, 30]])
scurves = [c["curve_id"] for c in scatalog["sketches"][0]["curves"]]
S = lambda i, j, degrees: turn_rule(vec(scurves, i), vec(scurves, j), degrees)
rect = root / "right-turns.fcad"
r = edit(slanted, scatalog, [], [S(0, 1, 90.0), S(1, 2, 90.0), S(2, 3, 90.0)], rect)

four = root / "right-turns-4.fcad"
r = edit(slanted, scatalog, [], [S(0, 1, 90.0), S(1, 2, 90.0), S(2, 3, 90.0), S(3, 0, 90.0)], four)




error = edit(slanted, scatalog, [], [S(0, 1, 90.0), S(1, 2, 90.0), S(2, 3, 90.0), S(3, 0, -90.0)],
             root / "contradiction.fcad", 2)
assert error["kind"] == "constraint", error
reasons = error["constraint_conflict"]["constraints"]
assert reasons and all(c["rule"]["kind"] == "directed_angle" and isinstance(c["constraint_id"], str)
                       and c["rule"]["angle"]["value"] in (90.0, -90.0) for c in reasons), reasons

# 7. The opposite is +180 and nothing else: -180 is read as +180, and the response
#    says 180.
box, bcatalog = make([[0, 0], [60, 0], [60, 30], [0, 30]])
bcurves = [c["curve_id"] for c in bcatalog["sketches"][0]["curves"]]
opposite = root / "opposite.fcad"
r_opposite = edit(box, bcatalog, [], [turn_rule(vec(bcurves, 0), vec(bcurves, 2), -180.0)], opposite)
assert r_opposite["constraints"][-1]["rule"]["angle"]["value"] == 180.0


assert sha(source) == untouched, "the source changed"
assert not (root / "never.fcad").exists()
print("FCAD_31F_RECIPE_OK", f"reflex={reflex_turn:.3f} mirror={mirror_turn:.3f} replaced={replaced_turn:.3f}",
      f"volumes={published['A to B'][2]}/{mirror_volume:.3f} conflict_reasons={len(reasons)}",
      f"opposite={r_opposite['constraints'][-1]['rule']['angle']['value']}")
```

Результат этого рецепта на native-сборке (OCCT + PlaneGCS 1.0.1), измерено по STL:

```
FCAD_31F_RECIPE_OK reflex=-70.000 mirror=50.000 replaced=-60.000 volumes=2533.364/11097.030 redundant=1 conflict_reasons=4 opposite=180.0
```

Пять записей одного и того же `−70°` дают одно тело (2533.364 mm³), `+50°` — другое
(11097.030 mm³, все четыре угла выпуклые). Без ядра рецепт печатает
`FCAD_31F_RECIPE_NO_KERNEL`, с ядром без solver — `FCAD_31F_RECIPE_NO_SOLVER`.

[Исходная проверка и результаты на прежнем интерфейсе](https://github.com/gesriot/ferrite-cad/blob/433ce1d90b82153860a2db72076153694f1c79dc/docs/directed-sketch-angle.md).
