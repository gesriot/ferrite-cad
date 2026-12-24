# Sweep along a path

A Sweep carries one closed section along another sketch. A disk makes
a round rail. A rectangle can cut a groove. Use a closed path to make
a seal without end caps. The section follows each bend without twisting
about the path.

## Draw the sketches

1. Draw one region without holes in the profile sketch. Its position
   matters. A section offset toward a bend travels a shorter distance.
2. In another sketch draw a continuous path of lines, arcs and splines.
   Make guides construction geometry. Use two tangent arcs for a full
   circle. Apply **Tangent** at a joint to keep it smooth during edits.
3. Put a path end on the profile plane. The path must leave the plane at
   right angles. For a closed path, put a joint there, or the first
   point of a closed spline.
4. Check that the inside of the section clears the centre of each bend.
   Leave enough space between distant passes for the full width of
   the section. Sweep conservatively checks the whole projected width
   even when the section narrows at some heights.

## In the window

1. Select the closed section sketch in the tree and choose **Profiles** → **Sweep…**.
   **Path** is active first. Click the path in the tree or on a line in
   the view, or choose its name from the list.
2. **Section** is blue and **Path** is orange. Point to a row to see its
   sketch highlighted. To replace either sketch, click the role and pick
   again. The same sketch cannot fill both roles.
3. Choose **New body**, or select **Add**, **Cut** or **Intersect** and
   check the target body. Choose **Reverse** to use the other direction
   on a closed path or the other eligible end of an open path.
4. Check **Preview**. If a bend is too tight, try a smaller section or
   choose a wider bend. If the path has a corner, use a smooth path.
   Choose **Apply** to commit one step, or **Cancel** to discard it.
5. To change a saved feature, including one that failed to build, choose
   **Edit Sweep…** on the operation. The body stays fixed. **Undo**
   restores the previous choices.

## Edit requests

Use a feature like this in [`add_body`](edit-transactions.md).

```json
{
  "kind": "sweep",
  "profile": "<section sketch UUID>",
  "path": "<path sketch UUID>",
  "operation": "new_body",
  "reversed": false
}
```

For an existing Body use `add_feature` with `add`, `cut` or `intersect`.
Supply the Sweep feature ID as `object` in each change below.

| Change | Field | Effect |
| --- | --- | --- |
| `set_sweep_profile` | `profile` | Choose a different section sketch. |
| `set_sweep_path` | `path` | Replace the entire path sketch. |
| `set_reversed` | `reversed` | Select the other valid direction. |
| `set_operation` | `operation` | Change how the tool combines with its predecessor. |

With two eligible ends, travel starts at the one nearest the middle
of the section projected into the path plane. Local X then Y break a
tie. Reverse starts at the other end. With just one eligible end, a
request to reverse is refused. On a closed chain the nearest eligible
joint is the seam. Travel starts along the profile normal. Reverse
changes direction at the same seam.

Use `inspect --json` or `rebuild --cold --json` to read `sweeps`.
Each side is named by its section curve and path curve. Changing
dimensions or reordering the curves keeps those names.

## Executable recipe

Set `FERRITECAD` to the CLI executable. This example starts in XY,
travels 10 mm along Z and bends through a quarter turn of radius 10 mm.

```python
# PATH_RECIPE
import json
import os
from pathlib import Path
import subprocess
import tempfile

def uid(n):
    return f"01980000-0000-7000-8000-{n:012x}"

def run(*args):
    result = subprocess.run([os.environ["FERRITECAD"], *map(str, args), "--json"],
                            capture_output=True, text=True)
    return json.loads(result.stdout)

def mm(value):
    return {"value": value, "unit": "mm"}

def point(x, y):
    return {"x": mm(x), "y": mm(y)}

def datum(n, rows):
    return {"kind": "add_datum_plane", "object": uid(n),
            "plane": {"kind": "fixed", "placement": {"rows": rows}}}

def sketch(n, plane, curves):
    return {"kind": "add_sketch", "object": uid(n), "plane": uid(plane),
            "constraints": [], "curves": [
                {"id": uid(10*n+i), "construction": False, "geometry": g}
                for i, g in enumerate(curves)]}

with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    start, result = root / "start.fcad", root / "rail.fcad"
    run("create", start)
    version = run("inspect", start)["result"]["content_version"]
    changes = [
        datum(1, [[1,0,0,0], [0,1,0,0], [0,0,1,0]]),
        datum(2, [[1,0,0,0], [0,0,-1,0], [0,1,0,0]]),
        sketch(3, 1, [{"kind": "circle", "center": point(0,0), "radius": mm(1)}]),
        sketch(4, 2, [
            {"kind": "line", "start": point(0,0), "end": point(0,10)},
            {"kind": "arc", "center": point(-10,10), "radius": mm(10),
             "start_angle": {"value": 0, "unit": "deg"},
             "end_angle": {"value": 90, "unit": "deg"}}]),
        {"kind": "add_body", "object": uid(5), "feature_object": uid(6),
         "feature": {"kind": "sweep", "profile": uid(3), "path": uid(4)}},
    ]
    request = root / "request.json"
    request.write_text(json.dumps({"request_version": 1, "changes": changes}))
    reply = run("edit", start, "--expect-version", version, "--request",
                request, "--output", result)
    if "error" in reply:
        assert reply["error"]["kind"] == "unsupported" and not result.exists(), reply
        print("PATH_NO_KERNEL unsupported kernel")
        raise SystemExit(0)
    row, = run("inspect", result)["result"]["sweeps"]
    assert row["profile"] == uid(3) and row["path"] == uid(4)
    cold = run("rebuild", result, "--cold")["result"]
    assert cold["sweeps"] == [row] and not cold["rebuild"]["failed"]
    assert cold["feature_results"] == [{"feature_id": uid(6), "solid_count": 1}]
    print("PATH_OK quarter bend, one solid")
```
