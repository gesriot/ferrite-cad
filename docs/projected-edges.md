<!-- SPDX-License-Identifier: MIT -->
# Project edges and vertices into a sketch

Use a projected edge to locate a hole from a machined edge. Put the sketch
on a datum or a flat face, project the edge, then dimension the centre of
your circle from the projected line. The dimension stays in the sketch.
Changing the stock or chamfer moves the line and the hole together.

A projected vertex gives a point. A straight edge gives a line segment,
including when it slopes towards the plane. A parallel circle or circular
arc keeps its radius. An elliptical edge, such as the rim of a cylinder
cut at an angle, gives an ellipse or elliptical arc. Choose a plane that
does not see it edge-on. A perpendicular straight edge collapses to a
point – select one of its vertices. Tilted circular edges and spline
edges are unsupported.

## Edit a link

Use [edit](edit-transactions.md) with a sketch ID and a permanent curve ID.
Get the feature and entity names from `print-topology` on the source file.

* `add_projection` takes `sketch`, `curve`, `result`, `entity` and optional
  `construction` (default true). Set it to false to use the segment in a
  profile. A closed loop of projected edges can make an entire pocket.
* `result` selects the feature whose output you see. Its edge may originate
  in an earlier feature or another Body. Copy the displayed `producer`,
  `kind` (edge or vertex) and `digest` into `entity` with `selection` set
  to `one`. An optional reference `id` identifies the occurrence.
* `replace_projection` takes the same four required fields, retaining the
  curve ID, construction flag and references to that curve. Existing
  rules must still make sense for the new geometry.
* `detach_projection` takes `sketch` and `curve`. The geometry becomes
  editable in place. Use `remove_curve` with those two IDs to delete it.

The source must be a native feature independent of this sketch.
Imported STEP shapes have no such history. The operation must exist in
the input file. You can add a plane and sketch before the link in one
request. A rebuild evaluates all changes before accepting the result.

Use `inspect --json` to find a curve's `projection.result` and
`projection.entity`. If a later cut splits the edge, or a fillet removes
it, the sketch fails to rebuild. Choose a surviving edge or detach to
recover the last saved position. Dragging a linked curve cannot move it.
Sketch constraints can move other curves against it.

## Follow a long edge of a plate

Run this Python example with `FERRITECAD` set to the CLI executable.
The sample has one operation, so every edge has that operation as its
producer. All four 60 mm edges project to a full length line on XY.

```python
# PROJECTION_RECIPE
import json
import os
from pathlib import Path
import subprocess
import tempfile

def run(*args):
    p = subprocess.run([os.environ["FERRITECAD"], *map(str, args), "--json"],
                       capture_output=True, text=True)
    return json.loads(p.stdout)

with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    plate, out = root / "plate.fcad", root / "guide.fcad"
    run("create", plate, "--sample", "--size", 60, 40, 10)
    info = run("inspect", plate)["result"]
    cold = run("rebuild", plate, "--cold")
    if "error" in cold:
        assert cold["error"]["kind"] == "unsupported", cold
        print("PROJECTION_NO_KERNEL unsupported kernel")
        raise SystemExit(0)
    body, = cold["result"]["measurements"]["bodies"]
    edge = next(e for e in body["entities"] if e["kind"] == "edge"
                and abs(e["properties"]["length"] - 60) < 1e-7)
    feature = edge["feature_id"]
    sketch = "01980000-0000-7000-8000-000000000031"
    curve = "01980000-0000-7000-8000-000000000032"
    changes = [
        {"kind": "add_sketch", "object": sketch, "name": "Guide",
         "plane": info["sketches"][0]["plane_id"], "curves": [], "constraints": []},
        {"kind": "add_projection", "sketch": sketch, "curve": curve,
         "result": feature, "entity": {"producer": feature, "kind": "edge",
         "digest": edge["digest"], "selection": "one"}}]
    request = root / "changes.json"
    request.write_text(json.dumps({"request_version": 1, "changes": changes}))
    reply = run("edit", plate, "--expect-version", info["content_version"],
                "--request", request, "--output", out)
    assert "result" in reply, reply
    sketches = run("inspect", out)["result"]["sketches"]
    line, = next(s["curves"] for s in sketches if s["sketch_id"] == sketch)
    assert line["construction"] and line["curve_id"] == curve
    assert line["projection"]["entity"]["digest"] == edge["digest"]
    g = line["geometry"]
    assert abs(abs(g["end_mm"][0] - g["start_mm"][0]) - 60) < 1e-7
    print("PROJECTION_OK linked 60 mm edge")
```

See [ADR 0043](decisions/0043-projected-edges.md) for storage, direction
and rebuild guarantees.
