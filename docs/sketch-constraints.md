# Sketch constraints and dimensions

Select a sketch in Model and choose **Edit sketch…** on the **Model** tab.
Select geometry in the drawing, using Shift-click for each additional operand.
A disabled button explains which selection it needs. Adding a constraint selects
its marker or dimension. Select the operands again to add another.

Details shows the selected item’s label above its UUID. Labels follow storage order
within each curve kind and can shift after a deletion, so always use UUIDs for references.

## Rules and CLI fields

The table lists the buttons and the matching `rule` object in an `add_constraint`
change. Each point reference gives a `curve` UUID and an `at` selector. A line has
`start` and `end`, a circle has `center`, and a standalone point has `at`. Each
segment reference has two point references, `from` and `to`. A numeric field
has `value` and `unit`.

On a spline, the CLI names any interpolation point with
`{"curve":"<curve UUID>","at":{"spline_point":"<point UUID>"}}`.
Use the same form at the ends. A spline can supply a point for a rule.
Point on curve cannot use it as the target.

Both the window and CLI accept `start`, `end` and `center` on an arc. The ends follow the
stored angles in both directions. A solve that reverses the sweep, collapses the
radius or arc length to the linear tolerance or below, or reaches a full turn
refuses the edit and names the arc. Click a handle for a point rule or click the
arc between its ends for a radius.

| Rule | Window selection and button | Meaning | CLI kind and fields |
| --- | --- | --- | --- |
| Coincident | Two handles, **Coincident** | Keep the two positions together. Two circle centres can be concentric. | `coincident`: points `a`, `b` |
| PointOnCurve | One point and a separate line, circle or arc, **Point on curve** | Keep the point on the infinite line or full supporting circle. | `point_on_curve` with point reference `point` and target UUID `curve` |
| Fixed | One handle, **Fix** | Hold the point at its current solved X and Y. Fixing a circle centre leaves its radius free. | `fixed`: `point`, lengths `x`, `y` |
| Distance | Two handles or one line, **Distance** | Hold their Euclidean distance. One line supplies its own start and end. | `distance`: points `a`, `b`, length `distance` |
| PointLineDistance | A point and a separate line in either order, or two parallel lines, **Distance** | Keep a point at a positive normal distance on one side of a line. | `point_line_distance` with point reference `point`, target UUID `line`, `side` and length `distance` |
| Horizontal | Two handles or one line, **Horizontal** | Keep the same sketch Y. | `horizontal`: points `a`, `b` |
| Vertical | Two handles or one line, **Vertical** | Keep the same sketch X. | `vertical`: points `a`, `b` |
| EqualLength | Two lines, **Equal** | Keep their lengths equal while allowing either direction. | `equal_length`: segments `a`, `b` |
| Radius difference | **Offset** with **Keep distance** on arcs or circles | Keep the second radius smaller or larger than the first by a positive length. | `radius_difference` with `source`, `copy`, `side` (`smaller` or `larger`) and `distance` |
| Parallel | Two lines, **Parallel** | Keep directions parallel, including opposite directions. Offset remains free. | `parallel`: segments `a`, `b` |
| Perpendicular | Two lines, **Perpendicular** | Hold a right angle between the directions. | `perpendicular`: segments `a`, `b` |
| Collinear | Two lines, **Collinear** | Hold both lines on the same infinite line. Separate finite segments can stay apart. | `collinear`: segments `a`, `b` |
| Radius | One circle or arc, **Radius** or **Diameter** | Hold its radius. Diameter input of 17 mm stores a radius of 8.5 mm under the same rule. | `radius`: circle or arc UUID `curve`, length `radius` |
| DirectedAngle | Two lines in order, **Angle** | Turn counterclockwise in sketch XY from the first directed segment to the second. | `directed_angle`: segments `a`, `b`, quantity `angle` |
| Tangent | Two supporting curves or two endpoints, **Tangent** | Make two supporting curves tangent or join two ends smoothly. | `tangent` with curve UUIDs `curve_a`, `curve_b`, endpoints `a`, `b` or `spline`, `neighbour` |
| Symmetric | Two points and an axis line, **Symmetric** | Reflect one point into the other across the line through the axis. | `symmetric` with points `a`, `b` and segment `axis` |
| Midpoint | A point and a line, **Midpoint** | Place a point halfway between the ends of a segment. | `midpoint` with `point` and `segment` |

For example, the following rule lets a line end slide on a construction arc's
[full circle](decisions/0031-point-on-curve.md), even past either end of the arc.
Use `coincident` to keep two specific ends together.

```json
{"kind":"point_on_curve","point":{"curve":"<line UUID>","at":"end"},"curve":"<arc UUID>"}
```

Measure [point-line distance](decisions/0034-point-line-distance.md) to the
infinite line. Choose `left` or `right` looking from its start to its end.
For two parallel lines, use one endpoint of the other line as the point.
For zero use **Point on curve** or **Collinear**.

```json
{"kind":"point_line_distance","point":{"curve":"<point UUID>","at":"at"},"line":"<line UUID>","side":"left","distance":{"value":0.25,"unit":"in"}}
```

In the window, Shift-select the second item and choose **Distance**. The
arrows run from the point to its perpendicular foot. Click the label to
edit the distance. For a pair of lines the first is the reference and the
second supplies its start point. The tool adds **Parallel** only if the
current rules leave the angle free. Undo removes the entire step.

To drive this dimension with a length parameter called `wall`, use
`set_expression` on the sketch with `"slot":{"kind":"distance","constraint":"<rule UUID>"}`
and `"expression":"wall"`. Editing the value preserves the chosen side.

The viewport uses each line's stored direction. The CLI can reverse either segment
by exchanging its ends. Swapping the operands negates the angle; reversing one vector
changes it by half a turn. The signed angle is stored in radians in (−π, π]. An input of
−180° means +180°. Values beyond a half turn in either direction and degenerate vectors
are refused. A directed sketch angle and the extent of a Revolve are separate dimensions.

Use curve UUIDs for a line with a circle or arc, or for any pair of circles and
arcs. This form uses the infinite line and the full supporting circles. The point
of contact can fall outside the drawn portion. For two circular curves, the solver
chooses internal tangency if the initial centre distance is less than the larger
radius. Equality and greater distances select external tangency. The solution must
keep that choice.

In the window, click a shared endpoint and Shift-click it again to select
both ends. **Tangent** replaces a Coincident rule on that pair in one step.
Undo restores the original rule. To constrain the supporting curves instead,
pick each curve away from its handles.

A joint between two ends keeps the way the curves meet. A smooth join
stays smooth and a cusp stays a cusp. For a large change in size the
solver can [try intermediate dimensions](decisions/0049-large-sketch-dimensions.md).
If the joint would still have to flip, the refusal names the two ends.

For an open spline, pick its first or last point and the end of a line
or arc in either order. **Tangent** keeps the ends together and uses
the solved direction of the line or arc. Each end can have one such
joint. In a CLI edit the rule takes this form.

```json
{
  "kind": "tangent",
  "spline": {"curve": "<spline UUID>", "at": {"spline_point": "<point UUID>"}},
  "neighbour": {"curve": "<line or arc UUID>", "at": "end"}
}
```

For a joint between two lines or arcs, name `start` or `end` on each.
The joint already includes coincidence. A line meets an arc at right angles
to its radius. Two arcs have parallel radii at the joint, and two lines share
a direction up to reversal. Use just one pair of operands per `tangent` rule.
The point references in `inspect --json` use `curve_id` where edit requests use `curve`.

Inspect a sketch with `ferritecad inspect source.fcad --json`. Send the change with
`ferritecad edit source.fcad --expect-version HASH --request changes.json -o copy.fcad`.
For example, substitute UUIDs and a fresh constraint ID in this request:

```json
{"request_version":1,"changes":[
  {"kind":"add_constraint","sketch":"<sketch UUID>","constraint":{
    "id":"<new UUID>","rule":{"kind":"radius","curve":"<circle UUID>",
    "radius":{"value":8.5,"unit":"mm"}}}}
]}
```

Use `remove_constraint` with the exact constraint UUID to remove a rule. Both changes
can share one request. A duplicate identity, an absent curve or an incompatible point
selector refuses the candidate. Distinct identities can carry redundant rules.
PlaneGCS diagnoses redundancy or conflict after translation. For example, repeating a
satisfied directed angle can produce a redundant rule; incompatible constraints can
prevent the sketch from solving. Independent objects keep building.

With **Select**, click a point and Shift-click the target curve, or pick them
in reverse order. Choose **Point on curve**. The point can slide past the end
of a line or around the full circle carrying an arc. For a joint at a specific
endpoint choose **Coincident** on the two handles instead.

## Values and solver feedback

The drawing reserves space for the contour and dimensions first. Other
rules appear as small geometric icons. Hover over an icon to read its
name and highlight the geometry it connects. Hover over a curve to see
its rules and related geometry. Click an icon to select its rule, then
use **Delete** to remove it. Toggle **Icons** to hide ordinary icons.
Dimensions of curves in view, conflicts and redundant rules stay visible.

Dimension labels use the document’s display units. Select a label, enter **Value**
in the displayed unit and press **Set** or Enter. A new dimension
starts with the measured draft value. Submit the field before changing selection. **Diameter (Ø)** changes how a
radius is displayed and entered. Reopening reads the stored radius in **Radius (R)**.
Enter a formula here or change it in [Parameters](expressions.md#in-the-window).

For a large sketch the panel shows **Solving sketch…** while a worker
checks the change. The last accepted drawing stays visible. **Stop** or
Escape discards the pending answer and keeps the draft open. **Cancel**
discards the draft. Closing a tab also retires its pending answer.

A successful change adds one draft history step. Undo and Redo restore the drawing and
solver report. The panel shows remaining degrees of freedom and redundant rules. Two side
lengths and horizontal/vertical sides can leave a rectangle free to translate; fixing
one corner anchors it. Redundancy depends on the solver's starting positions. Collinear
uses two point-on-line equations under one rule identity; partial redundancy need not
appear in the list of redundant rules.

The sketch highlights redundant rules and their curves in amber. A conflict keeps
the last accepted drawing and marks the conflicting rules and curves in red. Click
a rule in the message to select its marker. A rejected dimension edit shows the
attempted value in the message and keeps the previous value on the drawing.
Distance between two lines can propose both Parallel and a dimension. Each rule
labelled **not added** has its own preview marker. Selecting a preview leaves
the sketch and its undo history unchanged.

Without PlaneGCS the window explains: `This build has no sketch solver, so constraints cannot be added.`
Rebuilding a constrained sketch reports the missing component:
`this build did not link planegcs, so FerriteCAD has no sketch solver; build it with tools/build-planegcs.sh and point FCAD_PLANEGCS_DIR at the result`.
Drawing unconstrained geometry remains available. With a solver and a built datum,
[repair an unbuilt sketch](sketch-mode.md#finish-cancel-and-undo) by editing its stored rules.

## Dragging and snapping

In **Select**, drag a line endpoint, a standalone point or a circle centre. For an
unconstrained drawing only the grabbed handle moves. A Coincident joint holds adjacent
ends together. On a constrained drawing the solver finds the reachable position closest
to the target. A fixed point stays still. A failed drag sample leaves the last successful
drawing visible. Release records one draft step if the drawing changed; Escape or loss
of focus restores the drawing at the press.

Drag a circle rim to resize about the original centre, including in a build without
PlaneGCS. A point handle takes priority over a rim. A zero target radius keeps the last
radius. A Radius rule on that circle holds its rim; a constraint on the centre alone
does not. Dragging a line body or empty space moves the view.

On a large constrained sketch one worker owns the drag session. If more
pointer positions arrive during a solve, the worker takes the latest target
next. The editor discards outdated answers. Release waits for that last
target without blocking the window. For reachable points on large drawings
the worker can show a fast preview while the button is down. Release
confirms the displayed position in PlaneGCS. If confirmation would move
it by more than half a pixel, the editor keeps the last exact drawing
and switches to exact dragging until the sketch is closed.

Nearby geometry has first priority for snapping. During a point drag, its own handle and
the group that moves with it are excluded. Next come **Guides** (Orthogonal or Polar 45°),
then **Grid**, then the unrounded point on the plane. **Auto** starts on
and adjusts the step as you zoom. Choose a fixed step (0.1, 1, 5 or 10 in the
drawing unit) or **Off** to override it. The window remembers this choice
for the next sketch, including after a restart. Guides use the
previous line vertex or the grabbed point's original position as an anchor. A circle
rim can snap to geometry or the grid. Snaps normally set coordinates only. With PlaneGCS a
new arc also joins its snapped ends to existing handles with Coincident rules.

**Finish** predicts the rebuild from saved coordinates with the final rules, adding
geometry writes where needed to preserve the displayed drawing. A CLI transaction
containing only rule changes solves from the stored coordinates and can reach a different
valid shape in a sketch with free degrees of freedom. See [draft solving](decisions/0016-sketch-constraints.md)
and [dragging and snap precedence](decisions/0017-sketch-drag.md).

## Executable examples

Set `FERRITECAD` to the built executable and run the Python blocks from the repository root.
The examples inspect identities in a new document before editing it and measure the exported geometry.

### Directed angle

```python
# SKETCH_ANGLE_RECIPE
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
            print("SKETCH_ANGLE_NO_KERNEL", json.dumps(error)); sys.exit(0)
        if error["kind"] == "unsupported" and "sketch solver" in error["message"]:
            if expect_solver:
                sys.exit(f"FCAD_EXPECT_SOLVER=1 but this build has no sketch solver: {error}")
            print("SKETCH_ANGLE_NO_SOLVER", json.dumps(error)); sys.exit(0)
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
print("SKETCH_ANGLE_OK", f"reflex={reflex_turn:.3f} mirror={mirror_turn:.3f} replaced={replaced_turn:.3f}",
      f"volumes={published['A to B'][2]}/{mirror_volume:.3f} conflict_reasons={len(reasons)}",
      f"opposite={r_opposite['constraints'][-1]['rule']['angle']['value']}")
```

### Collinear lines

```python
# SKETCH_COLLINEAR_RECIPE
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
            print("SKETCH_COLLINEAR_NO_KERNEL", json.dumps(error)); sys.exit(0)
        if error["kind"] == "unsupported" and "sketch solver" in error["message"]:
            if expect_solver:
                sys.exit(f"FCAD_EXPECT_SOLVER=1 but this build has no sketch solver: {error}")
            print("SKETCH_COLLINEAR_NO_SOLVER", json.dumps(error)); sys.exit(0)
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
print("SKETCH_COLLINEAR_OK", f"offset_before={offset_before:.3f} collinear={offset_after:.5f} parallel={offset_parallel:.3f}",
      f"volumes={published['A first'][2]}/{round(parallel_volume, 2)} conflict_reasons={conflict_reasons}")
```

### Revolve profiles

```python
# REVOLVE_PROFILE_RECIPE
import json, math, os, pathlib, sqlite3, struct, subprocess, sys, tempfile
sys.path.insert(0, str(pathlib.Path.cwd() / "tools"))
from edit_requests import constraint_request, line_rule, distance, fixed as pin_rule, relation
cli = os.environ["FERRITECAD"]
root = pathlib.Path(tempfile.mkdtemp(prefix="ferrite-27g-"))
OP = "edit"

def run(args, code=0):
    p = subprocess.run([cli, *map(str, args)], capture_output=True, encoding="utf-8")
    if p.returncode == 7:
        raise RuntimeError("report lost: inspect the destination; do not retry blindly")
    assert p.returncode == code, (args, p.returncode, p.stdout, p.stderr)
    return json.loads(p.stdout) if "--json" in args else p.stdout

def inspect(path):
    return run(["inspect", path, "--json"])["result"]

def create(name, points, extent=None):
    request = root / f"{name}-create.json"
    body = {"request_version": 1, "points_mm": points, "axis": "sketch_y", "angle": "full_turn"}
    if extent is not None:
        body = {"request_version": 2, "points_mm": points, "axis": "sketch_y", "extent": extent}
    request.write_text(json.dumps(body))
    out = root / f"{name}.fcad"
    run(["create-sketch-revolve", request, "-o", out, "--json"])
    return out

def constrain(source, body, out, code=0):
    """One request against the snapshot `inspect` reports right now."""
    catalog = inspect(source)
    request = root / f"{out.stem}.json"
    request.write_text(body if isinstance(body, str) else json.dumps(body))
    return run([OP, source, "--expect-version", catalog["content_version"], "--request", request,
                "-o", out, "--json"], code)

def lines(catalog):
    return catalog["sketches"][0]["curves"]



def stored_constraint(catalog, kind, i):
    curve = lines(catalog)[i]["curve_id"]
    for c in catalog["sketches"][0]["constraints"]:
        r = c["rule"]
        if r["kind"] == kind and curve in (r.get("a", {}).get("curve_id"),
                                           r.get("point", {}).get("curve_id")):
            return c["constraint_id"]
    raise KeyError((kind, i))

def cells(path):
    db = sqlite3.connect(f"{path.resolve().as_uri()}?mode=ro", uri=True)
    out = {}
    for (t,) in db.execute("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name"):
        cur = db.execute(f'SELECT * FROM "{t}"')
        names = [d[0] for d in cur.description]
        out[t] = sorted((sorted(zip(names, row)) for row in cur.fetchall()), key=repr)
    db.close()
    return out

def allowlist(source, copy, sketch):
    """Only the Sketch row's payload/payload_hash may differ."""
    sid = bytes.fromhex(sketch.replace("-", ""))
    a, b = cells(source), cells(copy)
    assert a.keys() == b.keys()
    for t in a:
        def strip(rows):
            kept = []
            for r in rows:
                d = dict(r)
                if t == "objects" and d["id"] == sid:
                    for k in ("payload", "payload_hash"):
                        d.pop(k)
                if t == "meta":
                    d.pop("modified_at")
                kept.append(sorted(d.items()))
            return sorted(kept, key=repr)
        assert strip(a[t]) == strip(b[t]), f"{t}: a cell outside the allowlist"

def stl_facts(path):
    """Independent of the product: signed volume, and the radius and height
    range of the vertices, which lie on the true surfaces."""
    data = path.read_bytes()
    (count,) = struct.unpack_from("<I", data, 80)
    assert len(data) == 84 + 50 * count
    six, radii, heights = 0.0, [], []
    for i in range(count):
        a, b, c = (struct.unpack_from("<3f", data, 84 + 50 * i + 12 + 12 * k) for k in range(3))
        six += (a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
        for p in (a, b, c):
            radii.append(math.hypot(p[0], p[2]))
            heights.append(p[1])
    return six / 6, min(radii), max(radii), min(heights), max(heights)

def pappus(points):
    n = len(points)
    return 2 * math.pi * abs(sum(
        (points[(i + 1) % n][1] - points[i][1])
        * (points[i][0] ** 2 + points[i][0] * points[(i + 1) % n][0]
           + points[(i + 1) % n][0] ** 2) / 6 for i in range(n)))

def exported(copy, points, degrees=360.0):
    run(["validate", copy, "--json"])
    run(["rebuild", copy, "--cold"])
    stl = copy.with_suffix(".stl")
    run(["export-stl", copy, "-o", stl, "--linear-deflection", "0.05", "--json"])
    fbx = run(["export-fbx", copy, "-o", copy.with_suffix(".fbx"), "--json"])["result"]
    assert fbx["complete"] is True, fbx
    volume, r_min, r_max, y_min, y_max = stl_facts(stl)
    exact = pappus(points) * degrees / 360
    # A chord moves a face of revolution by at most the 0.05 mm deflection,
    # so each Line's swept band bounds what the mesh may gain or lose.
    n = len(points)
    band = sum(2 * math.pi * max(points[i][0], points[(i + 1) % n][0]) * 0.05
               * abs(points[(i + 1) % n][1] - points[i][1]) for i in range(n)) * degrees / 360
    assert volume > 0 and abs(exact - volume) <= band, (volume, exact, band)
    xs = [p[0] for p in points]
    ys = [p[1] for p in points]
    assert abs(r_min - min(xs)) < 1e-4 and abs(r_max - max(xs)) < 1e-4, (r_min, r_max)
    assert abs(y_min - min(ys)) < 1e-4 and abs(y_max - max(ys)) < 1e-4, (y_min, y_max)
    return volume, r_max

# 1. A full-turn bushing with fractional radii, off the origin in Y.
BUSHING = [[4.25, -1.5], [10.5, -1.5], [10.5, 13.75], [4.25, 13.75]]
source = create("bushing", BUSHING)
catalog = inspect(source)
row = catalog["sketches"][0]
edit = row



sketch = row["sketch_id"]
source_bytes = source.read_bytes()

# 2. Strict request parsing rejects an array and an escaped duplicate key.
first = lines(catalog)[0]["curve_id"]
for body in ('[]', '{"request_version":1,"changes":[],"chan\\u0067es":[]}'):
    refused = constrain(source, body, root / "never.fcad", 2)
    assert refused["error"]["kind"] == "input", refused
assert not (root / "never.fcad").exists() and source.read_bytes() == source_bytes

# 3. Rigid: H/V on all four Lines, the inner bottom corner pinned where it
#    is stored, both sizes as stored.
rigid_body = constraint_request(catalog["sketches"][0], [], [
    line_rule(lines(catalog)[0]["curve_id"], "horizontal"), line_rule(lines(catalog)[1]["curve_id"], "vertical"),
    line_rule(lines(catalog)[2]["curve_id"], "horizontal"), line_rule(lines(catalog)[3]["curve_id"], "vertical"),
    pin_rule(lines(catalog)[0]["curve_id"], "start", 4.25, -1.5),
    distance(lines(catalog)[0]["curve_id"], 6.25),
    distance(lines(catalog)[1]["curve_id"], 15.25)])
rigid = root / "rigid.fcad"
rigid_request = root / "rigid.json"
rigid_request.write_text(json.dumps(rigid_body))
p = subprocess.run([cli, OP, source, "--expect-version",
                    catalog["content_version"], "--request", rigid_request,
                    "-o", rigid, "--json"], capture_output=True, encoding="utf-8")
reply = json.loads(p.stdout)
if p.returncode == 2 and "planegcs" in reply["error"]["message"]:
    assert reply["error"]["kind"] == "unsupported", reply
    assert not rigid.exists() and source.read_bytes() == source_bytes
    print("REVOLVE_PROFILE_NO_SOLVER", json.dumps(reply["error"]["message"]))
    sys.exit(1 if os.environ.get("FCAD_EXPECT_SOLVER") == "1" else 0)
assert p.returncode == 0, (p.stdout, p.stderr)
published = reply["result"]


allowlist(source, rigid, sketch)
assert lines(inspect(rigid)) == lines(catalog), "stored inputs never move"
rigid_volume, rigid_r = exported(rigid, BUSHING)

# 4. A changed dimension: the exact old length removed, a new one added.
catalog = inspect(rigid)
old = stored_constraint(catalog, "distance", 0)
wide = root / "wide.fcad"
changed = constrain(rigid, constraint_request(catalog["sketches"][0], [old], [distance(lines(catalog)[0]["curve_id"], 7.5)]), wide)["result"]


allowlist(rigid, wide, sketch)
WIDE = [[4.25, -1.5], [11.75, -1.5], [11.75, 13.75], [4.25, 13.75]]
wide_volume, wide_r = exported(wide, WIDE)
assert wide_volume > rigid_volume and abs(wide_r - 11.75) < 1e-4

# 5. Typed errors, nothing written: a real conflict and a solved profile
#    that would cross the axis.
catalog = inspect(wide)
conflict = constrain(wide, constraint_request(catalog["sketches"][0], [], [
    relation(lines(catalog)[0]["curve_id"], lines(catalog)[1]["curve_id"], "equal_length")]), root / "conflict.fcad", 2)["error"]
assert conflict["kind"] == "constraint", conflict
assert conflict["constraint_conflict"]["constraints"], conflict
pin = stored_constraint(catalog, "fixed", 0)
crossing = constrain(wide, constraint_request(catalog["sketches"][0], [pin], [
    pin_rule(lines(catalog)[0]["curve_id"], "start", -1.0, -1.5)]), root / "crossing.fcad", 2)["error"]
assert "axis" in crossing["message"], crossing
assert not (root / "conflict.fcad").exists() and not (root / "crossing.fcad").exists()

# 6. Every user constraint removed by exact UUID: closure stays, the
#    stored inputs rebuild again, coordinate edits stay refused.
user = [c["constraint_id"] for c in catalog["sketches"][0]["constraints"]
        if c["rule"]["kind"] != "coincident"]
bare = root / "bare.fcad"
removed = constrain(wide, constraint_request(catalog["sketches"][0], user, []), bare)["result"]

after = inspect(bare)["sketches"][0]
assert [c["rule"]["kind"] for c in after["constraints"]] == ["coincident"] * 4

exported(bare, BUSHING)

# 7. A 137.5° sector: dimensioned, its outer wall made taller; the angle is
#    kept and later edited with the constraints kept.
SECTOR = [[2.75, -3.25], [7.5, -3.25], [7.5, 2.125], [4.25, 9.5], [2.75, 9.5]]
sector = create("sector", SECTOR, {"kind": "angle", "degrees": 137.5})
catalog = inspect(sector)

sector_rigid = root / "sector-rigid.fcad"
constrain(sector, constraint_request(catalog["sketches"][0], [], [
    line_rule(lines(catalog)[0]["curve_id"], "horizontal"), line_rule(lines(catalog)[1]["curve_id"], "vertical"),
    line_rule(lines(catalog)[3]["curve_id"], "horizontal"), line_rule(lines(catalog)[4]["curve_id"], "vertical"),
    pin_rule(lines(catalog)[0]["curve_id"], "start", 2.75, -3.25),
    distance(lines(catalog)[0]["curve_id"], 4.75),
    distance(lines(catalog)[1]["curve_id"], 5.375),
    distance(lines(catalog)[3]["curve_id"], 1.5),
    distance(lines(catalog)[4]["curve_id"], 12.75)]), sector_rigid)
catalog = inspect(sector_rigid)
tall = root / "sector-tall.fcad"
constrain(sector_rigid, constraint_request(catalog["sketches"][0], [stored_constraint(catalog, "distance", 1)], [distance(lines(catalog)[1]["curve_id"], 7.0)]), tall)
TALL = [[2.75, -3.25], [7.5, -3.25], [7.5, 3.75], [4.25, 9.5], [2.75, 9.5]]
sector_volume, _ = exported(tall, TALL, 137.5)
revolve = inspect(tall)["revolves"][0]
angle_request = root / "angle.json"
angle_request.write_text(json.dumps({"request_version": 1, "changes": [{"kind": "set_expression", "object": revolve["feature_id"], "slot": {"kind": "revolve_angle"}, "value": 212.25, "unit": "deg"}]}))
turned = root / "sector-turned.fcad"
run(["edit", tall, "--expect-version", inspect(tall)["content_version"], "--request", angle_request, "-o", turned, "--json"])
assert inspect(turned)["sketches"][0]["constraints"] == \
    inspect(tall)["sketches"][0]["constraints"]
turned_volume, _ = exported(turned, TALL, 212.25)
assert source.read_bytes() == source_bytes
print("REVOLVE_PROFILE_OK", json.dumps({
    "bushing_rigid_mm3": round(rigid_volume, 3), "bushing_wide_mm3": round(wide_volume, 3),
    "bushing_wide_outer_r_mm": round(wide_r, 5), "sector_tall_mm3": round(sector_volume, 3),
    "sector_turned_mm3": round(turned_volume, 3)}))
```

### Profiles meeting the revolve axis

```python
# AXIS_CLOSED_REVOLVE_RECIPE
import json, math, os, pathlib, sqlite3, struct, subprocess, sys, tempfile
sys.path.insert(0, str(pathlib.Path.cwd() / "tools"))
from edit_requests import constraint_request, line_rule, distance, fixed as pin_rule, relation
cli = os.environ["FERRITECAD"]
root = pathlib.Path(tempfile.mkdtemp(prefix="ferrite-27h-"))
OP = "edit"

def output_names(path):
    text = run(["print-topology", path])
    feature, names = None, []
    for line in text.splitlines():
        fields = line.split()
        if line.startswith("  feature "):
            feature = fields[1].removesuffix(";")
        elif len(fields) == 4 and fields[0].startswith("producer="):
            row = dict(field.split("=", 1) for field in fields)
            assert row["producer"] == feature and len(row["digest"]) == 64, line
            assert row["entities"] == "1", line
            names.append((feature, row["kind"], row["digest"]))
    assert names, text
    return sorted(names)


def run(args, code=0):
    p = subprocess.run([cli, *map(str, args)], capture_output=True, encoding="utf-8")
    if p.returncode == 7:
        raise RuntimeError("report lost: inspect the destination; do not retry blindly")
    assert p.returncode == code, (args, p.returncode, p.stdout, p.stderr)
    return json.loads(p.stdout) if "--json" in args else p.stdout

def inspect(path):
    return run(["inspect", path, "--json"])["result"]

def create(name, points, extent=None):
    request = root / f"{name}-create.json"
    body = {"request_version": 1, "points_mm": points, "axis": "sketch_y", "angle": "full_turn"}
    if extent is not None:
        body = {"request_version": 2, "points_mm": points, "axis": "sketch_y", "extent": extent}
    request.write_text(json.dumps(body))
    out = root / f"{name}.fcad"
    run(["create-sketch-revolve", request, "-o", out, "--json"])
    return out

def constrain(source, body, out, code=0):
    """One request against the snapshot `inspect` reports right now."""
    catalog = inspect(source)
    request = root / f"{out.stem}.json"
    request.write_text(body if isinstance(body, str) else json.dumps(body))
    return run([OP, source, "--expect-version", catalog["content_version"], "--request", request,
                "-o", out, "--json"], code)

def lines(catalog):
    return catalog["sketches"][0]["curves"]



def stored_constraint(catalog, kind, i):
    curve = lines(catalog)[i]["curve_id"]
    for c in catalog["sketches"][0]["constraints"]:
        r = c["rule"]
        if r["kind"] == kind and curve in (r.get("a", {}).get("curve_id"),
                                           r.get("point", {}).get("curve_id")):
            return c["constraint_id"]
    raise KeyError((kind, i))

def axis_index(catalog):
    """Find the fixture boundary on the stated coordinate axis."""
    feature = catalog["revolves"][0]
    assert feature["axis"] == "sketch_y" and feature["axis_curve_id"] is None, feature
    candidates = [i for i, c in enumerate(lines(catalog))
                  if c["geometry"]["start_mm"][0] == 0 and c["geometry"]["end_mm"][0] == 0]
    assert len(candidates) == 1, candidates
    return candidates[0]

def cells(path):
    db = sqlite3.connect(f"{path.resolve().as_uri()}?mode=ro", uri=True)
    out = {}
    for (t,) in db.execute("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name"):
        cur = db.execute(f'SELECT * FROM "{t}"')
        names = [d[0] for d in cur.description]
        out[t] = sorted((sorted(zip(names, row)) for row in cur.fetchall()), key=repr)
    db.close()
    return out

def allowlist(source, copy, sketch):
    """Only the Sketch row's payload/payload_hash may differ. The Revolve row, with
    its axis and extent, and every derived face name are compared exactly."""
    sid = bytes.fromhex(sketch.replace("-", ""))
    a, b = cells(source), cells(copy)
    assert a.keys() == b.keys()
    for t in a:
        def strip(rows):
            kept = []
            for r in rows:
                d = dict(r)
                if t == "objects" and d["id"] == sid:
                    for k in ("payload", "payload_hash"):
                        d.pop(k)
                if t == "meta":
                    d.pop("modified_at")
                kept.append(sorted(d.items()))
            return sorted(kept, key=repr)
        assert strip(a[t]) == strip(b[t]), f"{t}: a cell outside the allowlist"

def stl_facts(path):
    """Independent of the product: signed volume, and the radius and height
    range of the vertices, which lie on the true surfaces."""
    data = path.read_bytes()
    (count,) = struct.unpack_from("<I", data, 80)
    assert len(data) == 84 + 50 * count
    six, radii, heights = 0.0, [], []
    for i in range(count):
        a, b, c = (struct.unpack_from("<3f", data, 84 + 50 * i + 12 + 12 * k) for k in range(3))
        six += (a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
        for p in (a, b, c):
            radii.append(math.hypot(p[0], p[2]))
            heights.append(p[1])
    return six / 6, min(radii), max(radii), min(heights), max(heights)

def pappus(points):
    n = len(points)
    return 2 * math.pi * abs(sum(
        (points[(i + 1) % n][1] - points[i][1])
        * (points[i][0] ** 2 + points[i][0] * points[(i + 1) % n][0]
           + points[(i + 1) % n][0] ** 2) / 6 for i in range(n)))

def exported(copy, points, degrees=360.0):
    run(["validate", copy, "--json"])
    run(["rebuild", copy, "--cold"])
    stl = copy.with_suffix(".stl")
    run(["export-stl", copy, "-o", stl, "--linear-deflection", "0.05", "--json"])
    fbx = run(["export-fbx", copy, "-o", copy.with_suffix(".fbx"), "--json"])["result"]
    assert fbx["complete"] is True, fbx
    volume, r_min, r_max, y_min, y_max = stl_facts(stl)
    exact = pappus(points) * degrees / 360
    n = len(points)
    band = sum(2 * math.pi * max(points[i][0], points[(i + 1) % n][0]) * 0.05
               * abs(points[(i + 1) % n][1] - points[i][1]) for i in range(n)) * degrees / 360
    assert volume > 0 and abs(exact - volume) <= band, (volume, exact, band)
    xs = [p[0] for p in points]
    ys = [p[1] for p in points]
    # Closed on the axis: nothing is bored out, so the volume above is the
    # whole solid. A flat end face need not carry a vertex at its centre,
    # so the smallest vertex radius says nothing here; it is only >= 0.
    assert min(xs) == 0 and r_min >= 0, r_min
    assert abs(r_max - max(xs)) < 1e-4, r_max
    assert abs(y_min - min(ys)) < 1e-4 and abs(y_max - max(ys)) < 1e-4, (y_min, y_max)
    return volume, r_max

# 1. A solid cylinder with fractional sizes, off the origin in Y; its last
#    Line lies on the axis.
CYLINDER = [[0, -1.5], [7.25, -1.5], [7.25, 13.75], [0, 13.75]]
source = create("cylinder", CYLINDER)
catalog = inspect(source)
row = catalog["sketches"][0]
edit = row


axis = axis_index(catalog)
assert axis == 3
sketch = row["sketch_id"]
source_bytes = source.read_bytes()
# One saved face name per Line but the axis Line.
assert len([n for n in output_names(source) if n[1] == "face"]) == 3

# 2. Strict request parsing rejects an array and an escaped duplicate key.
first = lines(catalog)[0]["curve_id"]
for body in ('[]', '{"request_version":1,"changes":[],"chan\\u0067es":[]}'):
    refused = constrain(source, body, root / "never.fcad", 2)
    assert refused["error"]["kind"] == "input", refused
assert not (root / "never.fcad").exists() and source.read_bytes() == source_bytes

# 3. Rigid: H/V on all four Lines, the axis Line's lower end pinned at X 0,
#    both sizes as stored. Nothing is snapped: the pin and the V are what
#    keep the solved axis Line on the axis.
rigid_body = constraint_request(catalog["sketches"][0], [], [
    line_rule(lines(catalog)[0]["curve_id"], "horizontal"), line_rule(lines(catalog)[1]["curve_id"], "vertical"),
    line_rule(lines(catalog)[2]["curve_id"], "horizontal"), line_rule(lines(catalog)[3]["curve_id"], "vertical"),
    pin_rule(lines(catalog)[3]["curve_id"], "end", 0.0, -1.5),
    distance(lines(catalog)[0]["curve_id"], 7.25),
    distance(lines(catalog)[1]["curve_id"], 15.25)])
rigid = root / "rigid.fcad"
rigid_request = root / "rigid.json"
rigid_request.write_text(json.dumps(rigid_body))
p = subprocess.run([cli, OP, source, "--expect-version",
                    catalog["content_version"], "--request", rigid_request,
                    "-o", rigid, "--json"], capture_output=True, encoding="utf-8")
reply = json.loads(p.stdout)
if p.returncode == 2 and "planegcs" in reply["error"]["message"]:
    assert reply["error"]["kind"] == "unsupported", reply
    assert not rigid.exists() and source.read_bytes() == source_bytes
    print("AXIS_CLOSED_REVOLVE_NO_SOLVER", json.dumps(reply["error"]["message"]))
    sys.exit(1 if os.environ.get("FCAD_EXPECT_SOLVER") == "1" else 0)
assert p.returncode == 0, (p.stdout, p.stderr)
published = reply["result"]

allowlist(source, rigid, sketch)
assert lines(inspect(rigid)) == lines(catalog), "stored inputs never move"
rigid_volume, _ = exported(rigid, CYLINDER)
assert abs(rigid_volume - math.pi * 7.25 ** 2 * 15.25) < 0.02 * rigid_volume

# 4. A changed radius: the exact old length removed, a new one added.
catalog = inspect(rigid)
old = stored_constraint(catalog, "distance", 0)
wide = root / "wide.fcad"
changed = constrain(rigid, constraint_request(catalog["sketches"][0], [old], [distance(lines(catalog)[0]["curve_id"], 8.5)]), wide)["result"]


allowlist(rigid, wide, sketch)
WIDE = [[0, -1.5], [8.5, -1.5], [8.5, 13.75], [0, 13.75]]
wide_volume, wide_r = exported(wide, WIDE)
assert wide_volume > rigid_volume and abs(wide_r - 8.5) < 1e-4

# 5. Refused, nothing written: the radius changed without the pin (the
#    solver moves the axis Line off X 0), the axis Line pinned across the
#    axis, and a real conflict.
pin = stored_constraint(catalog, "fixed", 3)
for name, body in (
        ("unpinned", constraint_request(catalog["sketches"][0], [pin, old], [distance(lines(catalog)[0]["curve_id"], 8.5)])),
        ("crossing", constraint_request(catalog["sketches"][0], [pin], [pin_rule(lines(catalog)[3]["curve_id"], "end", -1.0, -1.5)]))):
    error = constrain(rigid, body, root / f"{name}.fcad", 2)["error"]
    assert "axis" in error["message"] and "constraint_conflict" not in error, error
    assert not (root / f"{name}.fcad").exists()
conflict = constrain(rigid, constraint_request(catalog["sketches"][0], [], [
    relation(lines(catalog)[0]["curve_id"], lines(catalog)[1]["curve_id"], "equal_length")]), root / "conflict.fcad", 2)["error"]
assert conflict["kind"] == "constraint", conflict
assert conflict["constraint_conflict"]["constraints"], conflict

# 6. Every user constraint removed by exact UUID: the closure stays, the
#    stored inputs rebuild again, coordinate edits stay refused.
catalog = inspect(wide)
user = [c["constraint_id"] for c in catalog["sketches"][0]["constraints"]
        if c["rule"]["kind"] != "coincident"]
bare = root / "bare.fcad"
removed = constrain(wide, constraint_request(catalog["sketches"][0], user, []), bare)["result"]

after = inspect(bare)["sketches"][0]
assert [c["rule"]["kind"] for c in after["constraints"]] == ["coincident"] * 4

exported(bare, CYLINDER)

# 7. A solid stepped shaft turned through 137.5°: dimensioned, its base
#    widened so the upper step follows; both end faces keep their names; the
#    angle is then edited with the constraints kept.
SHAFT = [[0, -2.25], [8, -2.25], [8, 3.5], [5.5, 3.5], [5.5, 12.75], [0, 12.75]]
shaft = create("shaft", SHAFT, {"kind": "angle", "degrees": 137.5})
catalog = inspect(shaft)

assert axis_index(catalog) == 5
shaft_sketch = catalog["sketches"][0]["sketch_id"]
shaft_rigid = root / "shaft-rigid.fcad"
constrain(shaft, constraint_request(catalog["sketches"][0], [], [
    *(line_rule(lines(catalog)[i]["curve_id"], "horizontal" if i % 2 == 0 else "vertical") for i in range(6)),
    pin_rule(lines(catalog)[0]["curve_id"], "start", 0.0, -2.25),
    distance(lines(catalog)[0]["curve_id"], 8.0),
    distance(lines(catalog)[1]["curve_id"], 5.75),
    distance(lines(catalog)[2]["curve_id"], 2.5),
    distance(lines(catalog)[3]["curve_id"], 9.25)]), shaft_rigid)
allowlist(shaft, shaft_rigid, shaft_sketch)
catalog = inspect(shaft_rigid)
shaft_wide = root / "shaft-wide.fcad"
constrain(shaft_rigid, constraint_request(catalog["sketches"][0], [stored_constraint(catalog, "distance", 0)], [distance(lines(catalog)[0]["curve_id"], 9.25)]), shaft_wide)
allowlist(shaft_rigid, shaft_wide, shaft_sketch)
assert len([n for n in output_names(shaft_wide) if n[1] == "face"]) == 5 + 2, "five faces and two caps"
SHAFT_WIDE = [[0, -2.25], [9.25, -2.25], [9.25, 3.5], [6.75, 3.5], [6.75, 12.75], [0, 12.75]]
shaft_volume, shaft_r = exported(shaft_wide, SHAFT_WIDE, 137.5)
revolve = inspect(shaft_wide)["revolves"][0]
angle_request = root / "angle.json"
angle_request.write_text(json.dumps({"request_version": 1, "changes": [{"kind": "set_expression", "object": revolve["feature_id"], "slot": {"kind": "revolve_angle"}, "value": 212.25, "unit": "deg"}]}))
turned = root / "shaft-turned.fcad"
run(["edit", shaft_wide, "--expect-version", inspect(shaft_wide)["content_version"], "--request", angle_request, "-o", turned, "--json"])
assert inspect(turned)["sketches"][0]["constraints"] == \
    inspect(shaft_wide)["sketches"][0]["constraints"]
turned_volume, _ = exported(turned, SHAFT_WIDE, 212.25)
assert source.read_bytes() == source_bytes
print("AXIS_CLOSED_REVOLVE_OK", json.dumps({
    "cylinder_rigid_mm3": round(rigid_volume, 3), "cylinder_wide_mm3": round(wide_volume, 3),
    "cylinder_wide_r_mm": round(wide_r, 5), "shaft_wide_mm3": round(shaft_volume, 3),
    "shaft_wide_r_mm": round(shaft_r, 5), "shaft_turned_mm3": round(turned_volume, 3)}))
```

## Offset copies

[Offset a chain](edit-transactions.md#offset-a-chain) creates ordinary
curves. The [initial construction](decisions/0033-sketch-offset.md) keeps
tangent ends together and makes sharp corners at intersections. Each
arc or circle shares its source centre through Coincident.

By default, Coincident joins the ends and Parallel keeps each copied
line parallel to its source. The distance sets the initial spacing.

Select **Keep distance** before placing the copy to dimension it. After
Finish, open **Parameters** and change the indicated length, for example
`Offset1`. A signed radius difference links each circle or run of tangent
arcs to its source. Changing the source radius moves the copy with it.

At a smooth joint with an arc, put **Tangent** on the source first.
Keep distance transfers that joint to the copy. A line tangent at both
ends needs no further rules. A line tangent at one end keeps Parallel.
Other lines use Parallel and a perpendicular distance. Sharp corners
keep Coincident. The [same length](decisions/0036-offset-distance.md)
drives the whole chain.

## Reference dimensions

Select the operands, open **Reference** and choose Distance, Radius,
Diameter or Angle. A value in parentheses follows the drawing without
removing a degree of freedom. Select an existing dimension and choose
**Make reference** to release it, or **Make driving** to hold its current
value. Conversion drops the old formula. If the solver rejects a new
dimension as conflicting, choose **Add as reference**. For an accepted
redundant dimension choose **Make reference** while it is selected.

In an edit request, use the usual `add_constraint` with a rule such as
`{"kind":"reference","measurement":{"kind":"radius","curve":"<UUID>"}}`.
The other measurement kinds are `distance`, `point_line_distance`,
`radius_difference` and `directed_angle`. Supply just the usual operands.
Use `{"kind":"set_reference","sketch":"<UUID>","constraint":"<UUID>","reference":true}`
to release a dimension and false to promote it. The ID stays the same.
Use `remove_constraint` to delete it. In `inspect --json`, the reference
rule's `value` contains a number and display unit, or null when the
measurement is unavailable. It cannot be used in a formula.

See [the storage decision](decisions/0052-reference-dimensions.md).

## Rules while drawing

With PlaneGCS, watch the cue beside the pointer before placing geometry.
Snap to a handle for **Coincident**, the middle of a segment for **Midpoint**
or a line or circular edge for **Point on curve**. A line can follow the
horizontal, vertical, parallel or perpendicular direction shown. Start on
a circle or arc and follow its tangent for **Tangent**.

On a grid, a straight horizontal or vertical run also shows its length
when it can set a new size. Returning to the starting coordinate leaves
room for the closing side. Edit the resulting distances to resize a step.
A conflicting or redundant proposal is skipped. Undo removes the geometry
and its rules together. Hold Ctrl or Command while clicking to omit inferred
rules. CLI edits add only the constraints in the request.
