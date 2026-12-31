<!-- SPDX-License-Identifier: MIT -->
# Lip and groove

A raised lip locates a lid on the housing. The groove follows the same
wall, including the ends of a break for a connector. Both bodies remain
separate for printing. See [the design decision](decisions/0063-print-details.md).

## Fit a lid

1. Place the two bodies in their assembled positions. The flat wall end
   and the underside of the lid must meet, with opposite outward normals.
   Use a constant-width wall. Straight runs can meet at corners. Join
   circular arcs tangentially. A connector opening needs two square ends.
2. Hide the lid to expose the rim. Choose **Lip…** and click the wall
   end. Check the suggested lid face. If several faces could fit, choose
   the underside yourself. Focus the pick prompt, use Left and Right
   to browse and press Enter to choose a hidden face. Clicking another
   face on the same body replaces its pick.
3. For a 3 mm wall and a 4 mm lid, try 1.5 mm height, 1 mm thickness,
   0.2 mm clearance, 2° draft and a 0.1 mm top radius. The groove is
   1.4 mm wide at its mouth and 1.7 mm deep. Clearance applies on
   **each side** and above the lip. Draft narrows both sides towards
   the top. The top round removes material only from the lip.
4. Check **Preview** and choose **Apply**. Undo removes both features
   together. Hide the lid to see the lip. Hide the housing and look
   from below to check the groove.
5. Use **Edit Lip…** in Model to change the fit, including the clearance.
   Use **Edit Groove…** to replace the lid face. If the groove breaks
   through a wall, reduce thickness or clearance. For a shallow lid,
   reduce height or increase lid thickness.

## CLI

Send two `add_feature` changes in one [edit](cli.md). Give each feature
one named face from its own predecessor. A `groove` refers to the `lip`
feature ID. [Inspect](cli-json-v1.md) and cold rebuild report both in
`rims`. The lip owns five expression slots, `lip_height`, `lip_thickness`,
`lip_clearance`, `lip_draft` and `lip_fillet`. Use an angle for draft
and lengths for the other four. Drive each with a named parameter to
vary it in a [size table](expressions.md#part-sizes).

### Executable example

Set `FERRITECAD` to the CLI executable. Build a circular wall below the
XY plane and a lid above it. Read the two start caps by name and set
the fit with a length parameter.

```python
# LIP_RECIPE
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
        print("LIP_NO_KERNEL unsupported kernel")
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
    for n, radii in [(2, [18, 15]), (5, [18])]:
        changes.append({"kind": "add_sketch", "object": uid(n), "plane": uid(1),
                        "constraints": [], "curves": [
            {"id": uid(10*n+i), "construction": False, "geometry": {"kind": "circle",
             "radius": mm(r), "center": {"x": mm(0), "y": mm(0)}}}
            for i, r in enumerate(radii)]})
        changes.append({"kind": "add_body", "object": uid(n+1), "feature_object": uid(n+2),
                        "feature": {"kind": "extrude", "profile": uid(n), "operation": "new_body",
                                    "reversed": n == 2, "end_condition": {
                                        "kind": "blind", "distance": mm(10 if n == 2 else 4)}}})
    edit(start, stock, changes)
    lines = subprocess.check_output([os.environ["FERRITECAD"], "print-topology", stock],
                                    text=True).splitlines()
    caps = {}
    for line, description in zip(lines, lines[1:]):
        match = re.search(r"producer=(\S+) kind=face digest=(\w+) entities=1$", line)
        if match and "start cap, producer" in description:
            caps[match[1]] = {"producer": match[1], "digest": match[2],
                              "kind": "face", "selection": "one"}
    edit(stock, fitted, [
        {"kind": "add_parameter", "object": uid(10), "name": "play",
         "dimension": "length", "expression": "0.2 mm"},
        {"kind": "add_feature", "object": uid(8), "body": uid(3), "feature": {
            "kind": "lip", "faces": [caps[uid(4)]], "dimensions": {
                "height": mm(1.5), "thickness": mm(1), "clearance": {"expression": "play"},
                "draft": {"value": 2, "unit": "deg"}, "fillet": mm(0.1)}}},
        {"kind": "add_feature", "object": uid(9), "body": uid(6), "feature": {
            "kind": "groove", "faces": [caps[uid(7)]], "lip": uid(8)}}])
    info = run("inspect", fitted)
    lip, groove = info["rims"]
    assert lip["dimensions"]["clearance"]["value"] == 0.2
    assert groove["lip"] == lip["feature_id"] == uid(8)
    assert len(info["bodies"]) == 2
    assert run("rebuild", fitted, "--cold")["rims"] == info["rims"]
    print("LIP_OK two bodies with one clearance")
```
