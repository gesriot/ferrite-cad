<!-- SPDX-License-Identifier: MIT -->
# Grids and finger joints

## Lighten a plate

Choose **Grid…** in Faces. Pick the top of a flat plate. The cell size,
wall and margin start smaller on narrow faces. On a 60 × 40 mm plate,
try **Hexagon** with a 6 mm opening, 1 mm wall and 2 mm margin.
Preview and **Apply**.
Edit the grid to try **Circle**, **Square** or **Triangle**.

- Cell size is the diameter of the largest circle that fits inside the
  opening. Wall is the minimum distance between adjacent openings.
- Margin keeps the entire opening clear of the outline and all inner
  boundaries, including holes and the bases of mounting pads. Make those
  features before the grid. Partial cells are skipped.
- **Through** stops at the first parallel back face. Clear it to leave a
  floor and enter a depth. If the cut meets a step or a cavity, try a
  shallower pocket or increase the margin.
- The layout starts at the projection of the world origin. Editing the
  outline can add or remove cells without moving the other ones.
  Up to 1,000 openings share one feature. Drawings keep visible outlines
  and omit the repeated hidden lines and cell axes.

## Join two plates

Make two 20 × 40 × 3 mm plates touching along their 40 mm ends. Hide
the second plate to expose the joint. Choose **Joint…** in Faces and
click the first plate’s rectangular end. Check the suggested matching
end. If several faces could fit, pick the other end yourself. You can
focus the pick prompt and use Left, Right and Enter for a buried face.

1. Use **By count** for four fingers on this plate. Each finger is
   5 mm wide and projects by the plate thickness. To specify the width
   directly, choose **By width** and enter, for example, 4 mm.
   The row stays centred.
2. Set Clearance to 0.2 mm for that much play at each side and at the
   tip. Try a 0.5 mm cutter radius for dogbone relief in the two inside
   corners of each socket. Zero leaves square corners.
3. Preview and **Apply**. **Edit Fingers…** updates both bodies.
   **Edit Sockets…** replaces the mating face. Undo restores both plates.

The two end faces must coincide, have opposite normals, and be longer
than the plate thickness. Use the end before cutting openings into it.
A cutter must leave material between sockets.

## CLI

All dimensions accept expressions. Bind the fields to named parameters
for [part sizes](expressions.md#part-sizes). See the
[edit fields](cli-json-v1.md#grids-and-finger-joints) and
[design notes](decisions/0063-print-details.md#grids-and-finger-joints).

### Executable example

Set `FERRITECAD` to the CLI. This creates the plates, cuts sockets for
four fingers and perforates the top of the second plate.

```python
# GRID_RECIPE
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

def uid(n):
    return f"01980000-0000-7000-8000-{n:012x}"

def mm(value):
    return {"value": value, "unit": "mm"}

def run(*args):
    reply = subprocess.run([os.environ["FERRITECAD"], *map(str, args), "--json"],
                           capture_output=True, text=True)
    data = json.loads(reply.stdout)
    if "error" in data and data["error"]["kind"] == "unsupported":
        assert "kernel" in str(data).lower() or "cascade" in str(data).lower()
        print("GRID_NO_KERNEL unsupported kernel")
        raise SystemExit(0)
    assert reply.returncode == 0, data
    return data["result"]

def edit(src, dst, changes):
    request = src.with_suffix(".json")
    request.write_text(json.dumps({"request_version": 1, "changes": changes}))
    run("edit", src, "--expect-version", run("inspect", src)["content_version"],
        "--request", request, "--output", dst)

with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    start, stock, fitted = [root / (n + ".fcad") for n in ("start", "stock", "fitted")]
    run("create", start)
    changes = [{"kind": "add_datum_plane", "object": uid(1), "plane": {
        "kind": "fixed", "placement": {"rows": [[1,0,0,0], [0,1,0,0], [0,0,1,0]]}}}]
    def point(x, y):
        return {"x": mm(x), "y": mm(y)}

    for n, left, right, height in [(2, -20, 0, 3), (5, 0, 20, 3)]:
        pts = [point(left,-20), point(right,-20), point(right,20), point(left,20)]
        curves = [{"id": uid(10*n+i), "construction": False, "geometry": {
                   "kind": "line", "start": pts[i], "end": pts[(i+1)%4]}} for i in range(4)]
        changes.append({"kind": "add_sketch", "object": uid(n), "plane": uid(1),
                        "constraints": [], "curves": curves})
        changes.append({"kind": "add_body", "object": uid(n+1), "feature_object": uid(n+2),
                        "feature": {"kind": "extrude", "profile": uid(n), "operation": "new_body",
                                    "reversed": False, "end_condition": {
                                        "kind": "blind", "distance": mm(height)}}})
    edit(start, stock, changes)
    lines = subprocess.check_output([os.environ["FERRITECAD"], "print-topology", stock],
                                    text=True).splitlines()
    def face(n, name):
        for line, desc in zip(lines, lines[1:]):
            m = re.search(r"producer=(\S+) kind=face digest=(\w+) entities=1$", line)
            if m and m[1] == uid(n) and name in desc:
                return {"producer": m[1], "digest": m[2], "kind": "face", "selection": "one"}
        raise ValueError(name)
    joined = root / "joined.fcad"
    edit(stock, joined, [
        {"kind": "add_parameter", "object": uid(10), "name": "play",
         "dimension": "length", "expression": "0.2 mm"},
        {"kind": "add_feature", "object": uid(8), "body": uid(3), "feature": {
            "kind": "fingers", "faces": [face(4, uid(21))],
            "dimensions": {"count": 4, "width": mm(0),
                           "clearance": {"expression": "play"}, "radius": mm(0.5)}}},
        {"kind": "add_feature", "object": uid(9), "body": uid(6), "feature": {
            "kind": "sockets", "faces": [face(7, uid(53))], "fingers": uid(8)}}])
    parts = run("rebuild", joined, "--cold")["joints"]
    assert parts[1]["fingers"] == parts[0]["feature_id"] == uid(8)
    edit(joined, fitted, [
        {"kind": "add_feature", "object": uid(11), "body": uid(6), "feature": {
            "kind": "grid", "faces": [face(7, "end cap")],
            "cell": "hexagon", "through": True,
            "dimensions": {"size": mm(4), "wall": mm(1), "margin": mm(2), "depth": mm(1)}}}])
    assert run("inspect", fitted)["grids"][0]["cell"] == "hexagon"
    pockets = root / "pockets.fcad"
    edit(fitted, pockets, [{"kind": "set_grid_options", "object": uid(11),
                            "cell": "triangle", "through": False}])
    assert run("rebuild", pockets, "--cold")["grids"][0]["through"] is False
    print("GRID_OK joint and grid")
```
