# Sweep along a path

A Sweep carries one closed section along another sketch. A disk makes
a round rail. A rectangle can cut a groove. Use a closed path to make
a seal without end caps. The section follows each bend without twisting
about the path.

## Draw the sketches

1. Draw one region in the profile sketch. For a tube, draw one or more
   closed contours inside the outer one. Leave space between all contours.
   A section offset toward a bend travels a shorter distance.
2. In another sketch draw a continuous path of lines, arcs and splines.
   Make guides construction geometry. Use two tangent arcs for a full
   circle. Two lines can meet at a sharp corner. Where either
   curve is an arc or a spline, use **Tangent** to make the joint smooth.
3. Cross the profile plane at right angles. On an open path use an
   end. On a closed path use a joint, any point inside a line or arc,
   or the first point of a closed spline. For example, put the profile
   halfway along an upright of the frame below.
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
   choose a wider bend. If the inside of a corner runs out of room,
   lengthen the straight run or move the section outward.
   Choose **Apply** to commit one step, or **Cancel** to discard it.
5. To change a saved feature, including one that failed to build, choose
   **Edit Sweep…** on the operation. The body stays fixed. **Undo**
   restores the previous choices.

### Make a rectangular frame

1. On XY draw a 2 × 2 mm square centred at the origin. Finish the sketch.
2. On XZ draw a rectangle from (0, 0) to (−60, 40) mm. Its first
   upright leaves the section at right angles. Finish the sketch.
3. Select the square, choose **Sweep…**, pick the rectangle as **Path**
   and keep **New body**. In **Preview** check the four mitred corners
   and the open centre. Choose **Apply**. The frame has 16 faces and a
   volume of 800 mm³.

A mitre divides the turn equally between the two sides. At a 90° turn
each side loses the distance from the path to the inside edge. A run
between two such turns needs room for both cuts. Move the square 2 mm
toward negative X to make a smaller frame on the same path (736 mm³).

### Sweep a tube around a 60 × 40 mm frame

1. On XY draw two circles centred at the origin with radii 1 and
   0.5 mm. Keep both as model curves. Finish the sketch.
2. On XZ make a rounded rectangle with X from −60 to 0 and Z from
   −20 to 20 mm. These are the dimensions of the path. Use four
   10 mm quarter circles, with centres at (−10, ±10) and (−50, ±10).
   Join the arcs with two 40 mm horizontal lines and two 20 mm
   vertical lines. The right upright passes through the section centre.
3. Select the circles' sketch, choose **Sweep…** and pick the rounded
   path. Choose **New body**, check **Preview** and press **Apply**.
   The bore follows all four bends. A section cut across an upright
   shows a 0.5 mm wall.

The centreline length is 120 + 20π mm. Multiply by the section area
0.75π mm² to get about 430.7874 mm³. The frame has eight outside faces,
eight inside faces and no end caps.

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
request to reverse is refused.

On a closed chain Sweep compares the joints and the crossings inside
lines and arcs by the same distance. A joint wins a tie.
Travel starts along the profile normal when possible. Reverse works
in both directions within a line or arc. At a joint both sides must
leave at right angles to the profile. At a corner of the frame above,
only the upright qualifies.

Use `inspect --json` or `rebuild --cold --json` to read `sweeps`.
Each side is named by its section curve and path curve. Changing
dimensions or reordering the curves keeps those names.

## Executable recipe

Set `FERRITECAD` to the CLI executable. This example starts in XY,
travels 10 mm along Z and bends through a quarter turn of radius 10 mm.
Two more edits build the mitred frame and the tube with rounded corners
from the same empty file.

```python
# PATH_RECIPE
import json
from math import pi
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
    def rectangle(x, y, u, v):
        corners = [point(x,y), point(x,v), point(u,v), point(u,y), point(x,y)]
        return [{"kind": "line", "start": a, "end": b}
                for a, b in zip(corners, corners[1:])]

    changes[2] = sketch(3, 1, rectangle(-1,-1,1,1))
    changes[3] = sketch(4, 2, rectangle(0,0,-60,40))
    request.write_text(json.dumps({"request_version": 1, "changes": changes}))
    frame = root / "frame.fcad"
    reply = run("edit", start, "--expect-version", version, "--request",
                request, "--output", frame)
    assert "error" not in reply, reply
    rebuilt = run("rebuild", frame, "--cold")["result"]
    assert rebuilt["feature_results"] == [{"feature_id": uid(6), "solid_count": 1}]
    body, = rebuilt["measurements"]["bodies"]
    assert abs(body["properties"]["volume"] - 800) < 1e-7

    def line(x, y, u, v):
        return {"kind": "line", "start": point(x, y), "end": point(u, v)}

    def corner(x, y, angle):
        return {"kind": "arc", "center": point(x, y), "radius": mm(10),
                "start_angle": {"value": angle, "unit": "deg"},
                "end_angle": {"value": angle + 90, "unit": "deg"}}

    changes[2] = sketch(3, 1, [
        {"kind": "circle", "center": point(0, 0), "radius": mm(r)}
        for r in (1, 0.5)])
    changes[3] = sketch(4, 2, [
        line(0, -10, 0, 10), corner(-10, 10, 0),
        line(-10, 20, -50, 20), corner(-50, 10, 90),
        line(-60, 10, -60, -10), corner(-50, -10, 180),
        line(-50, -20, -10, -20), corner(-10, -10, -90)])
    request.write_text(json.dumps({"request_version": 1, "changes": changes}))
    tube = root / "tube.fcad"
    reply = run("edit", start, "--expect-version", version, "--request",
                request, "--output", tube)
    assert "error" not in reply, reply
    rounded = run("rebuild", tube, "--cold")["result"]
    assert rounded["feature_results"] == [{"feature_id": uid(6), "solid_count": 1}]
    body, = rounded["measurements"]["bodies"]
    expected = 0.75 * pi * (120 + 20 * pi)
    assert abs(body["properties"]["volume"] - expected) <= expected * 1e-7
    print("PATH_OK quarter bend, mitred frame and hollow rounded frame")
```
