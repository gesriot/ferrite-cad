<!-- SPDX-License-Identifier: MIT -->
# Snap fit

Attach a rectangular hook to a flat base. Its tooth passes through a window
or catches behind a ledge on a second body. Both bodies stay printable.

1. Place the base under XY, with its top at Z = 0. Put a 3 mm upright
   wall on the positive X side of X = 0. Make the wall 20 mm high.
   Leave at least 4 mm of base to the left of the wall.
2. Choose the base and **Snap…** in Faces. Pick the top, then the inside
   wall. For a hidden face, focus the pick prompt and use Left, Right
   and Enter. To replace a pick, click the same body again.
3. Enter the point where the wall plane meets the base plane. X and Y
   start at the projected world origin. X follows projected world X
   (world Y for a normal within about 8° of ±X). Y is the outward normal
   crossed with X. Direction turns from X toward Y and points into the
   wall. For this example use 0, 0 and 0°.
4. Try length 10, thickness 1.5, width 5, reach 1 and clearance 0.2 mm.
   Length ends where the tooth starts. Entry (30°) and release (60°)
   are measured from the arm. The tooth adds 2.31 mm to its length.
   Choose **Window** for a through opening in a parallel-sided wall,
   or **Ledge** for a raised stop. The arm moves back to clear the stop.
5. Set Count to 2 and Pitch to 10 mm for a row along positive Y.
   The row turns with Direction. Each instance needs a complete footprint.
   Check the strain estimate, preview and **Apply**. Undo removes the pair.
   **Edit Hook…** changes both parts. **Edit Catch…** replaces the wall.

The strain warning is advisory. Unknown materials show the strain without
a limit. See [the estimate and limits](decisions/0063-print-details.md#snap-fit).
Check the grade, print direction and expected cycles on a test piece.

## CLI

Send both features in one [edit](cli.md). Use `set_snap_style` on the hook
to switch between `window` and `ledge`. Use `set_faces` on the feature
whose support changed. All twelve dimensions have slots named `snap_`
followed by the field name below. Use named parameters for
[size columns](expressions.md#part-sizes). Count is scalar.

### Executable example

Set `FERRITECAD` to the CLI. This example builds two hooks, reads the
warning for a short arm, and switches both catches to ledges.

```python
# SNAP_RECIPE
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
        print("SNAP_NO_KERNEL unsupported kernel")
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

    def deg(v):
        return {"value": v, "unit": "deg"}

    for n, left, right, height in [(2, -14, 6, 3), (5, 0, 3, 20)]:
        pts = [point(left,-20), point(right,-20), point(right,20), point(left,20)]
        curves = [{"id": uid(10*n+i), "construction": False, "geometry": {
                   "kind": "line", "start": pts[i], "end": pts[(i+1)%4]}} for i in range(4)]
        changes.append({"kind": "add_sketch", "object": uid(n), "plane": uid(1),
                        "constraints": [], "curves": curves})
        changes.append({"kind": "add_body", "object": uid(n+1), "feature_object": uid(n+2),
                        "feature": {"kind": "extrude", "profile": uid(n), "operation": "new_body",
                                    "reversed": n == 2, "end_condition": {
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
    edit(stock, fitted, [
        {"kind": "set_material", "object": uid(3),
         "material": {"name": "PC/ABS", "density_kg_m3": 1150}},
        {"kind": "add_parameter", "object": uid(10), "name": "play",
         "dimension": "length", "expression": "0.2 mm"},
        {"kind": "add_feature", "object": uid(8), "body": uid(3), "feature": {
            "kind": "hook", "faces": [face(4, "start cap")], "style": "window",
            "dimensions": {"x": mm(0), "y": mm(0), "direction": deg(0), "length": mm(8),
                           "thickness": mm(1.5), "width": mm(5), "reach": mm(1),
                           "entry": deg(30), "release": deg(60), "clearance": {"expression": "play"},
                           "count": 2, "pitch": mm(10)}}},
        {"kind": "add_feature", "object": uid(9), "body": uid(6), "feature": {
            "kind": "catch", "faces": [face(7, uid(53))], "hook": uid(8)}}])
    hooks = run("inspect", fitted)["snaps"]
    assert hooks[1]["hook"] == hooks[0]["feature_id"] == uid(8)
    assert "Warning" in hooks[0]["advice"]
    assert run("rebuild", fitted, "--cold")["snaps"] == hooks
    ledges = root / "ledges.fcad"
    edit(fitted, ledges, [{"kind": "set_snap_style", "object": uid(8), "style": "ledge"}])
    assert run("rebuild", ledges, "--cold")["snaps"][0]["style"] == "ledge"
    print("SNAP_OK paired hooks with window and ledge")
```
