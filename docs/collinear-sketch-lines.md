# §31G — коллинеарность двух сохранённых Lines

Новое ограничение `SketchConstraintRule::Collinear` — **постоянная связь двух разных
Lines** одного собственного XY Line-профиля на **одной бесконечной опорной прямой**.
Это настоящие уравнения PlaneGCS (две `addConstraintPointOnLine` под одним
документным ограничением), а не однократный перенос координат: сохранённые
координаты, UUID, ссылки и остальная SQL-информация остаются теми же; меняются
только список ограничений выбранного Sketch, его layout/версия и строка
`capabilities`. В окне связь задаётся в [режиме эскиза](sketch-mode.md#constraints-and-dimensions). Запрос CLI задаёт ту же связь по идентификаторам.

Граница среза: **две разные non-construction Lines поддерживаемого XY-профиля**.
(Профиль с construction-Line редактор не принимает вовсе — общий отказ, закреплён
тестом для этой связи.) Дуги, касание, симметрия, выражения, произвольные плоскости,
`Coincident` на концах и «выровнять» без связи не входят. Hover-опоры §31D и привязка
к центру окружности §31C остаются открытыми; этот срез их не закрывает. §31F
(направленный угол) не менялся и не расширялся.

## Семантика (принято, не заменять другой)

* Две Lines лежат на **одной бесконечной прямой**. Отрезки могут не соприкасаться;
  совпадение концов и перекрытие не требуются. **Parallel недостаточен**: два
  параллельных отрезка на разных прямых — не коллинеарны; такая пара обязана
  сместиться или отказать при конфликте, а не считаться выполненной (на U-профиле
  ниже ободья остаются в 2 мм друг от друга при Parallel и сходятся при Collinear).
* Связь **не несёт направлений**. Запрос называет две Lines (`a_curve_id`,
  `b_curve_id`); в документе каждая хранится целиком, `start → end`. Разворот любого
  отрезка, порядок A/B и то, что отрезки идут в противоположные стороны (уступы
  Z-профиля), — одна и та же связь. Кнопки `A: start>end` / `B: start>end` формы
  относятся только к `DirectedAngle` и на Collinear **не влияют** (подсказка кнопки
  говорит это словами).
* **Ненулевые векторы обязательны до и после решения.** В документе сегмент, названный
  одной точкой дважды, не хранится; в solver вектор не длиннее `1e-9` длины эскиза —
  `SolverError::DegenerateVector` (общий с `DirectedAngle` отказ); в shim — тот же отказ
  уже в `fc_gcs_session_create`; **после** решения схлопнутый отрезок даёт невязку `+∞`
  и `DidNotConverge` (отрезок нулевой длины «лежит на любой прямой», и без этого
  арифметика объявила бы связь выполненной).
* **Слот.** Collinear отвечает на тот же вопрос об относительном положении пары, что
  `Parallel`/`Perpendicular`/`DirectedAngle`, и делит с ними слот
  `Relation(sorted(A, B))`: `(A,B)` и `(B,A)` — один слот, повтор, другой ответ о той
  же паре, пара из одной Line, чужая Line и занятый слот — структурный отказ до
  solver без публикации (сообщение называет «Collinear»). `EqualLength` на той же паре —
  независимое свойство со своим слотом. Замена — прежнее «remove exact UUID + add» в
  одном запросе. Транзитивность (A~B, B~C, A~C) документ **не анализирует**: избыточность
  и конфликт через несколько пар устанавливает только solver.
* **Хранится именно ограничение.** Координаты Lines не подгоняются перед записью,
  связь не заменяется автоматически двумя `Coincident`, `Horizontal`/`Vertical` или
  `DirectedAngle(0)`, фиктивные UUID не создаются. Пара непересекающихся отрезков
  остаётся такой, если этого требуют остальные ограничения. Обычная проверка
  многоугольника остаётся последним общим рубежом и **не ослабляется ради solve**
  (измерено: две соседние Lines, сделанные коллинеарными, дают «collinear or backtracking
  vertex»; дно выемки U, сведённое с низом, — «edges intersect or touch»; в обоих
  случаях ничего не опубликовано).

## Кодирование в PlaneGCS (по фактическому API закреплённой библиотеки)

Закреплён PlaneGCS из FreeCAD 1.0.1. Рассмотрены два готовых уравнения, и выбор
следует из их исходников (`Constraints.cpp`):

* `ConstraintParallel` — **одно** уравнение `cross(d1, d2)`, масштаб
  `1/sqrt(|d1|²·|d2|²)` фиксируется при построении. Оно держит направление и **ничего
  не знает о смещении** прямых — именно его и нельзя считать коллинеарностью.
* `ConstraintPointOnLine(p, lp1, lp2)` — знаковое расстояние точки до бесконечной
  прямой `area/d` в единицах длины (мм).

Collinear кодируется **двумя** `PointOnLine` под **одним** tag (индекс ограничения +1):
оба конца `a` лежат на прямой через `b`. Два уравнения держат ровно то, что есть в
связи, — направление и поперечное смещение; единицы невязки — мм, а не безразмерный
синус и не мм². Направление и порядок концов ни одно из них не читает.

Что измерено на настоящей библиотеке (`tests/collinear.rs`, 9 тестов):

| Что | Результат |
| --- | --- |
| две свободные пары отрезков | DOF 8 → 6: ровно два уравнения |
| `a` закреплена, `b` свободна | DOF 2: две позиции `b` вдоль прямой |
| замкнутая пара (`Coincident` на стыке) | DOF 6 → **5**, не 4 и не 6: одно из двух уравнений истинно уже, второе (направление) нужно; решённый файл измерен — наклон (синус 0.37, около 22°) снят |
| то же во всех написаниях (кто ведёт, чей конец первый) | то же |
| связь не redundant при частичной избыточности | `redundant` пуст: см. ниже |
| Collinear дважды (обратное написание) | `redundant` = ровно один из двух id, `conflicting` пуст, DOF учтён один раз |
| три отрезка уже на одной прямой, три попарные связи | `redundant` = ровно один id |
| те же три, но старт не на прямой | **не видно**: DOF 6 вместо 8, `redundant` пуст (ограничение, ниже) |
| закреплённое смещение (`Fixed` вне прямой) | `Conflicting`, в причинах id Collinear и закреплений |
| схлопнутый `a` при свободном `b` | planegcs «успешен», измеренная невязка `+∞` → `DidNotConverge` |
| drag одного конца | связь держится, конец следует за указателем |

**Частичная избыточность — по API, а не по догадке.** В `GCS.cpp` (`identifyConflicting…`)
tag считается redundant, только если **каждое** его уравнение redundant;
уравнения, избыточные частично, попадают в отдельный `partiallyRedundantTags`.
Shim отдаёт только `getRedundant`, поэтому UUID связи нельзя объявить полностью
избыточным лишь потому, что одна её составляющая повторяет уже сказанное
(замкнутая пара — реальный solver-тест, а не DTO). Уточнение для чтения диагностики:
`getPartiallyRedundant` shim не отдаёт, документ такого понятия не имеет.

**Ограничение, не скрываемое.** PlaneGCS ранжирует Якобиан в **стартовых**
положениях. Зависимость, которая выполняется только на решении (третья парная
Collinear из A~B, B~C, A~C, когда сохранённые координаты ещё не на одной прямой;
Parallel + замыкание + Collinear), на старте выглядит независимой: `redundant` пуст,
а DOF занижен (в примере 6 вместо 8). Решение при этом точное (измерено), а
ограничения не противоречат; тот же класс ограничения уже есть у прежних семейств.
Если сохранённые координаты уже удовлетворяют зависимости, redundant называется
(строка таблицы выше).

**Невязка** (Rust, `residual.rs`, судит ответ solver): наихудшее из — синус угла между
отрезками (безразмерный) и четырёх знаковых расстояний (мм): оба конца `a` от прямой `b`
и оба конца `b` от прямой `a`. Нулевой cross сам по себе не доказательство: параллельные
отрезки на разных прямых дают расстояние, а не нуль. Результат симметричен в `a`/`b`;
отрезок не длиннее `1e-9` — `+∞`. Предел прежний, `RESIDUAL_LIMIT = 1e-6`.

**Shim и ABI.** Новый вид `FC_GCS_COLLINEAR = 10`; номера `0…9` не
переинтерпретируются. `points[0..4] = a.from, a.to, b.from, b.to`, `circles = [-1,-1]`,
`value` и `value2` обязаны быть `0` (не 0, NaN, ±∞ — `NULL`). Раскладка `FcGcsConstraint`
(48 байт) и `FcGcsCircle` (16) **не меняется**; обе стороны утверждают её
(`static_assert` и `assert_abi_layout`), ручной тест
`planegcs::tests::the_shim_names_the_collinear_kind_and_refuses_what_the_header_forbids`
вызывает `fc_gcs_session_create` напрямую: вид 10 строится (в обоих написаниях концов);
непустые `circles`, `points[3] = -1`, чужой/огромный индекс, `value ≠ 0` (включая `1e-300`,
NaN), `value2 ≠ 0`, отрезок из одной точки или нулевой длины, неизвестные виды
`-1, 11, 12, 255, i32::MAX` — `NULL`; старые виды 7 и 9 не сдвинулись. Старый тест
прежнего вида исправлен только в списке «неизвестных»: `10` перестал быть неизвестным.
Pin (FreeCAD 1.0.1) и вторая библиотека не менялись; shim — статическая часть
Rust-бинаря, поэтому ранее собранный main сохраняет старый shim.

## Строгий запрос CLI (request v1, аддитивно)

```json
{"rule": "collinear", "a_curve_id": "<uuid>", "b_curve_id": "<uuid>"}
```

Оба UUID явные; никаких скрытых вторых идентификаторов, направлений, чисел. Лишние,
неизвестные и повторные поля (в том числе `from`/`to`, `a`/`b`-объекты формы угла,
`angle_deg`), отсутствие любого из двух, не-UUID, число/`null`/bool/массив вместо UUID,
иное написание правила (`Collinear`, `colinear`) — `kind:"input"`, код 2, без публикации.
Self-pair, чужая Line и занятый слот — тоже `input`, до solver. Прежние формы и ответы
прежних видов, `request_version` и operation не менялись.

Ответ (`added_constraints[]`, `inspect`, `constraint_conflict`) для нового вида — свой
`kind` в прежней `Segment`-форме (обе Lines целиком, `start → end`, как хранятся):

```json
{"kind": "collinear",
 "a": {"from": {"curve_id": "…", "at": "start"}, "to": {"curve_id": "…", "at": "end"}},
 "b": {"from": {"curve_id": "…", "at": "start"}, "to": {"curve_id": "…", "at": "end"}}}
```

## Storage

See the [current document format](file-format.md).

## В окне

Откройте **Edit sketch…**. Щелчком выберите первую линию, Shift-щелчком — вторую. Нажмите **Collinear**. Выбор перейдёт на новую связь. Нажмите **Finish**, чтобы сохранить рисунок.

## Выполняемый рецепт

Нужны OCCT + PlaneGCS и `FERRITECAD` — путь к `ferritecad`. На macOS native library paths
экспортируются в том же shell. Рецепт создаёт свой временный каталог, не меняет fixtures
и не требует заранее известных UUID. Без ядра печатает `FCAD_31G_RECIPE_NO_KERNEL`, с ядром
без solver — `FCAD_31G_RECIPE_NO_SOLVER` (при `FCAD_EXPECT_SOLVER=1` это провал), с
обоими — `FCAD_31G_RECIPE_OK` с измеренными числами. Всё измерено по **STL**
(вершины основания → кольцо → знаковые расстояния), не по ответу CLI; начало Line 0
закреплено только затем, чтобы кольцо читалось как Line 0, 1, …, 7 без помощи solver.
STL хранит float32 и кольцо округляется до `1e-4`, поэтому допуск рецепта `1e-3` мм.

```python
# FCAD_31G_AGENT_RECIPE
import hashlib, json, math, os, pathlib, struct, subprocess, sys, tempfile
sys.path.insert(0, str(pathlib.Path.cwd() / "tools"))
from edit_requests import constraint_request, line_rule, distance, fixed as pin_rule, relation, point_ref, number
cli = os.environ["FERRITECAD"]
expect_solver = os.environ.get("FCAD_EXPECT_SOLVER") == "1"
root = pathlib.Path(tempfile.mkdtemp(prefix="ferrite-collinear-"))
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
            print("FCAD_31G_RECIPE_NO_KERNEL", json.dumps(error)); sys.exit(0)
        if error["kind"] == "unsupported" and "sketch solver" in error["message"]:
            if expect_solver:
                sys.exit(f"FCAD_EXPECT_SOLVER=1 but this build has no sketch solver: {error}")
            print("FCAD_31G_RECIPE_NO_SOLVER", json.dumps(error)); sys.exit(0)
    assert p.returncode == 0, (what, p.returncode, p.stdout)
    return json.loads(p.stdout)["result"]

def base_ring(path):
    """The solved footprint, from the exported STL alone: the base face's boundary as an
    ordered ring (counter-clockwise), plus the solid's volume from the whole mesh."""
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
    assert len(ring) == len(adj) == 8, ring
    area = sum(ring[i][0]*ring[(i+1) % 8][1] - ring[i][1]*ring[(i+1) % 8][0] for i in range(8)) / 2
    if area < 0:
        ring.reverse(); area = -area
    assert math.isclose(abs(six) / 6, area * 10, rel_tol=1e-5), (six / 6, area * 10)  # independent volume
    return ring, abs(six) / 6

def lines(path, pinned):
    """Line k as (start, end): the ring read from the vertex at the pinned start of Line 0."""
    ring, volume = base_ring(path)
    first = min(range(8), key=lambda i: math.hypot(ring[i][0] - pinned[0], ring[i][1] - pinned[1]))
    ring = ring[first:] + ring[:first]
    assert math.hypot(ring[0][0] - pinned[0], ring[0][1] - pinned[1]) < 1e-3, ring
    return [(ring[k], ring[(k + 1) % 8]) for k in range(8)], volume

def gap(ls, i, j):
    """The signed distance of A's two ends from B's line and of B's from A's (positive
    to the left of the line as it runs), and the sine of the angle between them."""
    (a0, a1), (b0, b1) = ls[i], ls[j]
    da, db = (a1[0]-a0[0], a1[1]-a0[1]), (b1[0]-b0[0], b1[1]-b0[1])
    la, lb = math.hypot(*da), math.hypot(*db)
    side = lambda p, f, d, l: (d[0]*(p[1]-f[1]) - d[1]*(p[0]-f[0])) / l
    off = [side(a0, b0, db, lb), side(a1, b0, db, lb), side(b0, a0, da, la), side(b1, a0, da, la)]
    return off, (da[0]*db[1] - da[1]*db[0]) / (la * lb)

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

def curves_of(catalog):
    return [c["curve_id"] for c in catalog["sketches"][0]["curves"]]

def col(curves, i, j):
    return relation(curves[i], curves[j], "collinear")

def rule(name, curves, i, j):
    return relation(curves[i], curves[j], name)

def said(curves, i, j):
    whole = lambda k: {"from": {"curve_id": curves[k], "at": "start"}, "to": {"curve_id": curves[k], "at": "end"}}
    return {"kind": "collinear", "a": whole(i), "b": whole(j)}

# 1. A U: its two rims (Lines 0 and 4) are parallel, share no point and are 2 mm apart.
#    The start of Line 0 is pinned where it already is, only so that the exported
#    footprint can be read back as Line 0, 1, ... 7 without any help from the solver.
U = [[50, 22], [35, 22], [35, 8], [15, 8], [15, 20], [0, 20], [0, 0], [50, 0]]
source, catalog = make(U)
c = curves_of(catalog)
assert len(c) == 8
untouched = sha(source)
pin = pin_rule(c[0], "start", 50, 22)
horizontal = line_rule(c[0], "horizontal")

# 2. What the measurement says about the unsolved source: the signs and the scale.
#    Both rims run west; Line 4 is 2 below Line 0, so Line 0's ends are 2 to the right
#    of Line 4's line and Line 4's ends are 2 to the left of Line 0's.
before, _ = lines(source, (50, 22))
off, sine = gap(before, 0, 4)
assert all(abs(a - b) < 1e-3 for a, b in zip(off, [-2, -2, 2, 2])) and abs(sine) < 1e-6, (off, sine)
offset_before = max(abs(d) for d in off)

# 3. Collinear: the rims come onto one line though they never touch. Either Line may lead.
published = {}
for name, i, j in (("A first", 0, 4), ("B first", 4, 0)):
    out = root / f"u-{i}-{j}.fcad"
    done = edit(source, catalog, [], [pin, col(c, i, j)], out)
    assert done["constraints"][-1]["rule"] == said(c, i, j), done["constraints"][-1]

    ls, volume = lines(out, (50, 22))
    for p, q in ((0, 4), (4, 0)):
        off, sine = gap(ls, p, q)
        assert max(abs(d) for d in off) < 1e-3 and abs(sine) < 1e-4, (name, off, sine)
        offset_after = max(abs(d) for d in off)
    assert all(math.hypot(a[1][0]-a[0][0], a[1][1]-a[0][1]) > 5 for a in ls), "a Line collapsed"
    published[name] = (out, done, round(volume, 2))
first = published["A first"][0]

# 4. The negative control one Parallel passes: the same pair, parallel and still 2 apart.
parallel = root / "u-parallel.fcad"
done = edit(source, catalog, [], [pin, rule("parallel", c, 0, 4)], parallel)
ls, parallel_volume = lines(parallel, (50, 22))
off, sine = gap(ls, 0, 4)
assert abs(sine) < 1e-4 and all(abs(abs(d) - 2) < 1e-2 for d in off), (off, sine)
offset_parallel = min(abs(d) for d in off)
assert abs(published["A first"][2] - round(parallel_volume, 2)) > 1, "one solid, two relations"

# 5. Lines that run opposite ways: the ledges of a Z (Lines 2 and 6) are 1 mm apart.
Z = [[0, 0], [40, 0], [40, 9], [60, 9], [60, 21], [20, 21], [20, 10], [0, 10]]
zsource, zcatalog = make(Z)
zc = curves_of(zcatalog)
zout = root / "z.fcad"
edit(zsource, zcatalog, [], [pin_rule(zc[0], "start", 0, 0), col(zc, 2, 6)], zout)
zl, _ = lines(zout, (0, 0))
off, sine = gap(zl, 2, 6)
assert max(abs(d) for d in off) < 1e-3 and abs(sine) < 1e-4, (off, sine)
assert zl[2][1][0] > zl[2][0][0] and zl[6][1][0] < zl[6][0][0], "Lines 2 and 6 still run opposite ways"

# 6. Replace it by its exact UUID with a Parallel, then remove that: freedom comes back.
first_catalog = call(["inspect", first])
collinear_id = published["A first"][1]["constraints"][-1]["constraint_id"]
replaced = root / "u-replaced.fcad"
r = edit(first, first_catalog, [collinear_id], [rule("parallel", c, 0, 4)], replaced)

after = call(["inspect", replaced])
assert ids(after) == [i for i in ids(first_catalog) if i != collinear_id] + [r["constraints"][-1]["constraint_id"]]
off, sine = gap(lines(replaced, (50, 22))[0], 0, 4)
assert all(abs(abs(d) - 2) < 1e-2 for d in off), "the rims are 2 apart again"
removed = root / "u-free.fcad"
r = edit(replaced, after, [r["constraints"][-1]["constraint_id"]], [], removed)


# 7. Structural refusals before any solving: the pair holds one relation, whichever way
#    it is said, and the request has no field but the two Lines.
def refused(request, source=first, catalog=first_catalog):
    error = edit(source, catalog, [], [request], root / "never.fcad", 2)
    assert error["kind"] == "input" and "constraint_conflict" not in error, error
# Repeating the relation adds a distinct UUID; the solver keeps the same line.
repeated = root / "u-redundant.fcad"
edit(first, first_catalog, [], [col(c, 0, 4)], repeated)
assert len(ids(call(["inspect", repeated]))) == len(ids(first_catalog)) + 1
off, sine = gap(lines(repeated, (50, 22))[0], 0, 4)
assert max(abs(d) for d in off) < 1e-3 and abs(sine) < 1e-4
for request in [relation(c[0], "00000000-0000-7000-8000-000000000000", "collinear"),
                {**col(c, 2, 6), "from": "start"}, {**col(c, 2, 6), "angle_deg": 0},
                {"rule": "collinear", "a_curve_id": c[2]}, relation(c[2], c[6], "Collinear")]:
    refused(request)

# 8. The solver's own answers, with the UUIDs of their reasons. Both rims are told to be
#    horizontal at the heights they have, by a pin, two walls and their lengths: nothing
#    with them is a line, so a collinearity conflicts, with the collinearity among the reasons.
held = [pin_rule(c[6], "start", 0, 0),
        line_rule(c[6], "horizontal"),
        line_rule(c[5], "vertical"), distance(c[5], 20),
        line_rule(c[4], "horizontal"),
        line_rule(c[7], "vertical"), distance(c[7], 22),
        line_rule(c[0], "horizontal")]
pinned_file = root / "u-pinned.fcad"
edit(source, catalog, [], held, pinned_file)
error = edit(pinned_file, call(["inspect", pinned_file]), [], [col(c, 0, 4)], root / "conflict.fcad", 2)
assert error["kind"] == "constraint", error
reasons = error["constraint_conflict"]["constraints"]
assert any(r["rule"]["kind"] == "collinear" for r in reasons) and all(isinstance(r["constraint_id"], str) for r in reasons), reasons
conflict_reasons = len(reasons)
#    Two ledges already on one line, each also horizontal: three facts in four equations.
Zf = [[0, 0], [40, 0], [40, 10], [60, 10], [60, 21], [20, 21], [20, 10], [0, 10]]
fsource, fcatalog = make(Zf)
fc = curves_of(fcatalog)
r = edit(fsource, fcatalog, [], [line_rule(fc[2], "horizontal"), line_rule(fc[6], "horizontal"), col(fc, 2, 6)], root / "z-flat.fcad")






assert sha(source) == untouched, "the source changed"
assert not (root / "never.fcad").exists() and not (root / "conflict.fcad").exists()
print("FCAD_31G_RECIPE_OK", f"offset_before={offset_before:.3f} collinear={offset_after:.5f} parallel={offset_parallel:.3f}",
      f"volumes={published['A first'][2]}/{round(parallel_volume, 2)} conflict_reasons={conflict_reasons}")
```

[Исходная проверка и результаты на прежнем интерфейсе](https://github.com/gesriot/ferrite-cad/blob/433ce1d90b82153860a2db72076153694f1c79dc/docs/collinear-sketch-lines.md).
