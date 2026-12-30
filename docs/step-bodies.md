# Machine a STEP part

Use `ferritecad import-step supplier.step --as-bodies -o parts.fcad` to start a
Body for each usable placement. Each Body starts with the part in model coordinates
and inherits its name and colour. A part that cannot supply a valid solid or
identifiable faces stays in the imported scene. The command names each such
placement, gives the reason and exits 4 with the document saved.

## Add a file to an existing model

Use this change in an [edit request](edit-transactions.md) with a fresh object ID.

```json
{"kind":"add_step","object":"<import UUID>","file":"supplier.step","as_bodies":true}
```

An optional `name` overrides the filename stem. Omit `as_bodies` to keep the
whole assembly in the scene. To convert all remaining usable placements later,
send `{"kind":"make_step_bodies","object":"<import UUID>"}`. A suppressed Body
still owns its placement. Each request is one edit. Two imports of the same file
have independent placements and share the stored bytes.

## Choose one occurrence

Run `ferritecad inspect parts.fcad --json`. Find the placement in `result.step_parts`.
Use the row's `import` and `occurrence` together. Copies of one definition have
different occurrences. Submit an [edit](edit-transactions.md) with fresh Body
and feature IDs, for example with these fields in one change:

```json
{"kind":"add_body","object":"<Body UUID>","feature_object":"<feature UUID>",
 "feature":{"kind":"step_body","import":"<import UUID>","occurrence":"<occurrence UUID>"}}
```

The new Body takes the part's place in the scene. A STEP export writes the Body
and preserves the assembly paths of the other occurrences. Suppressing the
first operation or undoing the edit brings the original occurrence back.
If a later Combine consumes the Body, its source stays hidden.

To fill an old hole or change the thickness of a converted plate,
see [Delete and move faces](direct-edits.md).

## Update the source

Use `{"kind":"replace_step","object":"<import UUID>","file":"revision.step"}`
in an edit request. This updates the whole source, including occurrences still
in the imported scene. Review the new reader diagnostics. The document
retains the new bytes even if the supplier file subsequently disappears.

A single part can replace a single part. In an assembly each converted part
needs a unique match by name and placement. Face matches are made once in
local coordinates. New holes and changes in thickness can leave earlier
selections intact. An ambiguous or missing match does not carry the old name.
If a later feature needs that selection, the edit fails and names the feature.
Include its replacement selection in the same request, for example with
`set_edges` for a fillet. See [STEP face identity](decisions/0048-imported-body.md).

In the window, use **Replace source…**. Under **Lost references**, select
the missing edge of a fillet or chamfer. Click its replacement on the
revised part. You can also search the list by coordinates. **Apply**
commits the source and the repaired references together.

## Drill, round and cut a pocket

From the repository root, set `FERRITECAD` to a CLI built with OCCT. Drill a
6 mm clearance hole in a 60 × 40 × 10 mm plate and round a vertical corner
with a 1 mm fillet. Subtract that finished tool from a 70 × 50 × 15 mm housing.
The volume check includes the post left inside the hole.

```python
# STEP_BODY_RECIPE
import json
import math
import os
from pathlib import Path
import subprocess
import tempfile

def uid(n):
    return f"01980000-0000-7000-8000-{n:012x}"

def run(*args):
    r = subprocess.run([os.environ["FERRITECAD"], *map(str, args), "--json"],
                       capture_output=True, text=True)
    assert r.returncode == 0, (r.stdout, r.stderr)
    return json.loads(r.stdout)["result"]

def mm(value):
    return {"value": value, "unit": "mm"}

def point(x, y):
    return {"x": mm(x), "y": mm(y)}

def profile(n, z, curves):
    return [
        {"kind": "add_datum_plane", "object": uid(n),
         "plane": {"kind": "fixed", "placement": {
             "rows": [[1,0,0,0], [0,1,0,0], [0,0,1,z]]}}},
        {"kind": "add_sketch", "object": uid(n+1), "plane": uid(n),
         "constraints": [], "curves": [
             {"id": uid(100*n+i), "construction": False, "geometry": g}
             for i, g in enumerate(curves)]}]

def edit(start, output, changes):
    version = run("inspect", start)["content_version"]
    request = start.with_suffix(".json")
    request.write_text(json.dumps({"request_version": 1, "changes": changes}))
    run("edit", start, "--expect-version", version, "--request", request, "--output", output)

def measure(path):
    return run("rebuild", path, "--cold")["measurements"]["bodies"]

with tempfile.TemporaryDirectory() as work:
    plate, drilled, result = [Path(work) / f"{n}.fcad" for n in range(3)]
    run("import-step", "fixtures/step/canonical/01-single-part.step",
        "--as-bodies", "-o", plate)
    info = run("inspect", plate)
    tool = info["bodies"][0]["body_id"]
    stock = info["step_parts"][0]["feature_id"]
    edit(plate, drilled, profile(1, 10, [{"kind": "point", "at": point(10,20)}]) + [
        {"kind": "add_feature", "object": uid(3), "body": tool, "feature": {
            "kind": "hole", "sketch": uid(2), "diameter": mm(6),
            "extent": {"kind": "through_all"}, "head": {"kind": "simple"}}}])
    corners = [e for e in measure(drilled)[0]["entities"]
               if e["kind"] == "edge" and e["producer"] == stock
               and math.isclose(e["properties"]["length"], 10)]
    assert len(corners) == 4
    edge = {"kind": "edge", "producer": stock,
            "digest": corners[0]["digest"], "selection": "one"}
    outline = [point(-5,-5), point(65,-5), point(65,45), point(-5,45)]
    rectangle = [{"kind": "line", "start": p, "end": outline[(i+1) % 4]}
                 for i, p in enumerate(outline)]
    edit(drilled, result, [
        {"kind": "add_feature", "object": uid(4), "body": tool,
         "feature": {"kind": "fillet", "edges": [edge], "radius": mm(1)}},
        *profile(5, 0, rectangle),
        {"kind": "add_body", "object": uid(7), "feature_object": uid(8),
         "feature": {"kind": "extrude", "profile": uid(6), "operation": "new_body",
                     "reversed": False, "end_condition": {"kind": "blind", "distance": mm(15)}}},
        {"kind": "add_feature", "body": uid(7), "object": uid(9),
         "feature": {"kind": "combine", "tools": [tool],
                     "operation": "cut", "keep_tools": False}}])
    housing, = measure(result)
    removed = 10 * (60*40 - 9*math.pi - (1 - math.pi/4))
    assert math.isclose(housing["properties"]["volume"], 70*50*15 - removed, rel_tol=1e-12)
    print("STEP_BODY_OK one pocket")
```
