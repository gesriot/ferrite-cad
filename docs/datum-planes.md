# Datum planes and sketches on faces

Select a planar face and choose **New sketch…** in the top bar or the face menu.
The drawing follows the named face when its supporting feature changes. A curved
face cannot support a sketch. To draw on a saved datum, select its row in Model
instead. While the drawing is empty you can also choose a standard XY, XZ or YZ
plane or a saved plane from the list.

**Offset (mm)** starts at zero. A positive value moves the drawing along the
normal (outward on a face), a negative value in the opposite direction.
**Finish** adds the sketch and any missing planes in one edit. The same face
on the same result with the same offset reuses its existing built plane, unless
that plane takes its offset from a formula. Choose such a plane from the list.
**Cancel** leaves no plane behind.

## Define a plane

| Definition | What you supply in an edit | Where the sketch lies |
| --- | --- | --- |
| `fixed` | `placement` | The frame stored in the document. |
| `offset` | Base datum `from` and signed length `distance` | Translate along the base normal, keeping the axes. |
| `face` | Supporting feature `result`, named `face` and signed length `offset` | Follow the outward normal of the selected planar face. Zero lies on the face. |

For a face plane, the origin is the projection of the model origin onto the plane.
Its X axis is the normalized projection of model X. If model X is parallel to
the normal within angular tolerance, the kernel projects model Y instead. Moving
the support moves the sketches without changing stored curve identities.

## Edit and inspection

Put this change before its sketch and consuming sweep in the same [edit request](edit-transactions.md):

```json
{"kind":"add_datum_plane","object":"<new plane UUID>","name":"Top face",
 "plane":{"kind":"face","result":"<support feature UUID>",
 "face":{"producer":"<minting feature UUID>","kind":"face",
 "digest":"<64 hex digits>","selection":"one"},"offset":{"value":0,"unit":"mm"}}}
```

`set_datum_face` takes the plane's `object` and a replacement `face`; it retains
the support feature. Edit the signed offset of either derived definition with the
`datum_offset` expression slot. `inspect --json` reports the definition and the
computed origin, X axis and normal. A failed datum has no computed frame. Text
`rebuild` reports the definition and normal.

## Refusals

The face name resolves in the complete supporting result. Its producer can precede
that feature. With `one`, a deleted face, unknown name or split face fails. With
`all_descendants`, every member must be planar, coplanar and have the same outward
normal within tolerance. A curved surface cannot carry a planar sketch. Replacing
the support with one of its own dependents would create a cycle and refuses.

A newly failing datum or dependent rejects the edit. In an already broken document,
the datum carries the failure, its dependents can be skipped, and independent bodies
still build. [Multi-solid references](decisions/0008-multibody-results.md) describes the
support rule. [Sketch mode](decisions/0014-sketch-mode.md) explains how the window
chooses a plane; [referenced sweep ends](extrude-and-revolve.md#referenced-end-conditions)
use the same naming system.

## Executable recipe

Set `FERRITECAD` to the CLI. This example finds a cap by its reported derivation,
attaches a boss to it, then creates a second body on an offset plane.

```python
# DATUM_PLANES_RECIPE
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
import uuid

cli = os.environ["FERRITECAD"]
root = Path(tempfile.mkdtemp(prefix="datum-planes-"))


def call(*args, code=0):
    result = subprocess.run([cli, *map(str, args)], capture_output=True, text=True)
    assert result.returncode == code, (args, result.stdout, result.stderr)
    return json.loads(result.stdout) if "--json" in args else result.stdout


def identity():
    raw = bytearray(int(time.time() * 1000).to_bytes(6, "big") + os.urandom(10))
    raw[6] = (raw[6] & 15) | 112
    raw[8] = (raw[8] & 63) | 128
    return str(uuid.UUID(bytes=bytes(raw)))


def mm(value):
    return {"value": value, "unit": "mm"}


def edit(path, target, changes, code=0):
    version = call("inspect", path, "--json")["result"]["content_version"]
    request = root / "request.json"
    request.write_text(json.dumps({"request_version": 1, "changes": changes}))
    return call("edit", path, "--expect-version", version, "--request", request,
                "--output", target, "--json", code=code)


def sketch(object_id, plane):
    return {"kind": "add_sketch", "object": object_id, "plane": plane,
            "curves": [{"id": identity(), "construction": False,
                        "geometry": {"kind": "circle", "radius": mm(3),
                                     "center": {"x": mm(25), "y": mm(20)}}}],
            "constraints": []}


def extrusion(profile, operation):
    return {"kind": "extrude", "profile": profile, "operation": operation,
            "reversed": False, "end_condition": {"kind": "blind", "distance": mm(4)}}


source = root / "plate.fcad"
call("create", source, "--sample", "--size", 60, 40, 10, "--json")
probe = subprocess.run([cli, "rebuild", str(source), "--cold"],
                       capture_output=True, text=True)
if probe.returncode:
    text = probe.stdout + probe.stderr
    assert "Open CASCADE" in text and "unsupported" in text.lower(), text
    print("DATUM_PLANES_NO_KERNEL unsupported kernel")
    raise SystemExit(0)
facts = call("inspect", source, "--json")["result"]
base = facts["features"][0]["feature_id"]
body = facts["bodies"][0]["body_id"]
base_plane = facts["sketches"][0]["plane_id"]
detached_profile, support = identity(), identity()
detached = sketch(detached_profile, base_plane)
detached["curves"][0]["geometry"]["center"]["x"] = mm(75)
set_source = root / "set.fcad"
edit(source, set_source, [detached,
    {"kind": "add_feature", "object": support, "body": body,
     "feature": extrusion(detached_profile, "add")}])
source = set_source
lines = call("print-topology", source).splitlines()
caps = []
for i, line in enumerate(lines[:-1]):
    match = re.search(rf"producer=({base}) kind=face digest=([0-9a-f]{{64}}) entities=1", line)
    if match and "end cap, producer" in lines[i + 1]:
        caps.append({"producer": match[1], "kind": "face", "digest": match[2],
                     "selection": "one"})
caps = list({face["digest"]: face for face in caps}.values())
assert len(caps) == 1, lines
face = caps[0]
plane, profile, boss = identity(), identity(), identity()
offset, upper_profile = identity(), identity()
added = root / "supported.fcad"
edit(source, added, [
    {"kind": "add_datum_plane", "object": plane, "plane": {
        "kind": "face", "result": support, "face": face, "offset": mm(0)}},
    sketch(profile, plane),
    {"kind": "add_feature", "object": boss, "body": body,
     "feature": extrusion(profile, "add")},
    {"kind": "add_datum_plane", "object": offset, "plane": {
        "kind": "offset", "from": plane, "distance": mm(10)}},
    sketch(upper_profile, offset),
    {"kind": "add_body", "object": identity(), "feature_object": identity(),
     "feature": extrusion(upper_profile, "new_body")},
])
results = call("inspect", added, "--json")["result"]["feature_results"]
assert next(r["solid_count"] for r in results if r["feature_id"] == boss) == 2
raised = root / "raised.fcad"
edit(added, raised, [
    {"kind": "set_expression", "object": base, "slot": {"kind": "extrude_distance"},
     **mm(20)},
    {"kind": "set_datum_face", "object": plane, "face": face},
    {"kind": "set_expression", "object": offset, "slot": {"kind": "datum_offset"},
     **mm(12)},
])
planes = {p["object"]: p for p in call("inspect", raised, "--json")["result"]["datum_planes"]}
assert planes[plane]["computed"]["origin"]["z"] == 20
assert planes[offset]["computed"]["origin"]["z"] == 32
assert "face plane; normal X 0 Y 0 Z 1" in call("rebuild", raised, "--cold")
before = raised.read_bytes()
refused = root / "refused.fcad"
error = edit(raised, refused, [{"kind": "set_datum_face", "object": plane,
                               "face": {**face, "kind": "edge"}}], code=2)
assert error["error"]["kind"] == "input", error
assert raised.read_bytes() == before and not refused.exists()
print("DATUM_PLANES_OK boss, offset body, moving support and atomic refusal")
```
