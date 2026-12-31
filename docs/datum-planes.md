# Datum planes and sketches on faces

Select a planar face and choose **New sketch…** on the **Model** tab or in the face menu.
The drawing follows the named face when its supporting feature changes. A curved
face cannot support a sketch. To draw on a saved datum, select its row in Model
instead. While the drawing is empty you can also choose a standard XY, XZ or YZ
plane or a saved plane from the list.

**Offset** starts at zero. A positive value moves the drawing along the
normal (outward on a face), a negative value in the opposite direction.
**Finish** adds the sketch and any missing planes in one edit. The same face
on the same result with the same offset reuses its existing built plane, unless
that plane takes its offset from a formula. Choose such a plane from the list.
**Cancel** leaves no plane behind.

## Cut an inclined pocket in the window

1. Open a 60 × 40 × 10 mm plate. Choose **Plane…** and leave **Angle**
   selected. Pick the top face, then the straight front edge of that face.
   Enter `30` for 30°, a value such as `0.5 rad`, or an angle parameter name.
   The readout uses the document units. The preview shows the local X axis
   along the edge and **N** along the rotated normal. Try `-30` to see the
   other side, then return to `30` and choose **Apply**.
2. Choose **Plane…** again, select **Offset** and click the inclined plane
   in Model. Enter 4 mm in the displayed length unit and choose **Apply**.
   The new plane is selected. Choose **New sketch…**.
3. Draw a circle of radius 1 mm at local X = 30 mm and Y = 4 mm or −4 mm.
   Use positive Y if X points along model X and negative Y otherwise, so
   the circle sits over the plate. Choose **Finish**.
4. Select the circle sketch and choose **Extrude…**, **Cut**, **Blind** and
   **Flip direction**. Set the depth to 8 mm and choose **Apply**.
5. Select the inclined plane in Model and choose **Edit plane…**. Change
   the angle to 15°. With **Preview** on, check the new orientation and
   the pocket. **Apply** commits one step. **Undo** restores the angle,
   sketch and cut together.

For **Three points**, select vertices or sketch points in order. For
**Midplane**, choose two saved planes or planar faces. For **Normal**,
choose an open sketch curve or model edge and select **Start** or **End**.
Hold Shift to pick sketch geometry where it overlaps an edge or vertex.
Select a field to replace its input, or choose **Clear** to empty it.
A lost edge can be replaced in the same form. A plane cannot use its own
sketch or a face created by its pocket.

In Model, select a plane and choose **Show plane** or **Hide plane**.
Click the visible outline or caption away from the solid to select it.
The translucent fill leaves model picks available. These guides belong
to the tab and do not affect the part bounds, measurements or exports.

## Keep a keyway open when a shaft changes

Choose **Plane… → Tangent**. Pick the round side of the shaft and then a
datum or planar face. Its normal points towards the contact side at zero.
Choose a base whose normal is not parallel to the shaft axis. Enter an
angle or formula. Check **N** in the preview and use 180° for the opposite
side. **Apply**, sketch the slot around the origin at mid-span and cut
with **Flip direction**. The sketch follows the radius. A cone also tilts the
plane to follow the taper.

When an edit seals a previously exposed cut, look for ⚠ in Model and
open the cut form to check its support and depth. The edit still succeeds.
The warning follows undo and redo in the session. Reopening a file sets
a fresh baseline. CLI `edit --json` lists the affected feature IDs in
`closed_cuts` when an edit closes a cut.

## Define a plane

| Definition | What you supply in an edit | Where the sketch lies |
| --- | --- | --- |
| `fixed` | `placement` | The frame stored in the document. |
| `offset` | Base datum `from` and signed length `distance` | Translate along the base normal, keeping the axes. |
| `face` | Supporting feature `result`, named `face` and signed length `offset` | Follow the outward normal of the selected planar face. Zero lies on the face. |
| `tangent` | Cylindrical or conical `surface`, `base` datum or planar face and signed `angle` | Touch the turned face at the chosen azimuth. |
| `angle` | `base` plane or face, straight `line` in it and signed `angle` | Rotate about the line from its first end towards its second. |
| `points` | Three ordered `points` | Start at the first point, aim X at the second and put the third on the positive Y side. |
| `midplane` | `first` and `second` planes or faces | Halfway between parallel planes, or on the acute bisector of inclined planes. |
| `normal` | `curve` and `end` (`start` or `end`) | Perpendicular to the curve at that end, with normal along the tangent. |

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
the support feature. Edit the signed offset of a face or offset plane with the
`datum_offset` expression slot. `inspect --json` reports the definition and the
computed origin, X axis and normal. A failed datum has no computed frame. Text
`rebuild` reports the definition and normal.

Use `set_datum_plane` with the existing `object` and a new `plane` to
change the references. An angle accepts a value and angular unit or
`{"expression":"tilt"}` for an angle parameter. Change just that
expression with the `datum_angle` slot. To move a sketch away from a
geometric plane, add an offset plane based on it.

The geometric definitions take these inputs:

| Input | JSON example |
| --- | --- |
| Datum | `{"kind":"plane","object":"<datum UUID>"}` |
| Solved sketch curve | `{"kind":"curve","sketch":"<sketch UUID>","curve":"<curve UUID>"}` |
| Point in a solved sketch | `{"kind":"point","sketch":"<sketch UUID>","point":{"curve":"<curve UUID>","at":"start"}}` |
| Face, edge or vertex | `{"kind":"model","result":"<feature UUID>","entity":{"producer":"<feature UUID>","kind":"edge","digest":"<64 hex digits>","selection":"one"}}` |

A sketch line, arc or open spline follows its stored direction. A model
line or circular arc starts at the endpoint with the smaller vertex name.
Use the right-hand rule for a positive rotation about that direction.
See [frame conventions](decisions/0044-geometric-datum-planes.md) for
the origin and X axis of each plane.

## Refusals

The face name resolves in the complete supporting result. Its producer can precede
that feature. With `one`, a deleted face, unknown name or split face fails. With
`all_descendants`, every member must be planar, coplanar and have the same outward
normal within tolerance. A curved surface cannot carry a planar sketch. Replacing
the support with one of its own dependents would create a cycle and refuses.

The geometric definitions require each model input to resolve to
one entity at the requested history step. If a cut splits an edge or a
fillet consumes it, select a replacement. An angle axis must lie in its
base plane. Three collinear points cannot define a plane. A normal needs
a distinct endpoint and a nonzero tangent.

A newly failing datum or dependent rejects the edit. In an already broken document,
the datum carries the failure, its dependents can be skipped, and independent bodies
still build. [Multi-solid references](decisions/0008-multibody-results.md) describes the
support rule. [Sketch mode](decisions/0014-sketch-mode.md) explains how the window
chooses a plane; [referenced sweep ends](extrude-and-revolve.md#referenced-end-conditions)
use the same naming system.

## Executable recipe

Set `FERRITECAD` to the CLI. This example finds a cap by its reported derivation,
attaches a boss to it, then creates a second body on an offset plane.

The last part returns to the original plate. It tilts a plane 30° about
the upper front edge and cuts a radius 1 mm pocket from a 4 mm offset.
The blind cut travels 8 mm. The cylinder spends `4 + y tan(30°)` mm
above the plate along its centre line. The sloping entry adds as much
on one side as it removes on the other. The volume removed is therefore
`π (4 − y tan(30°))` mm³, where `y` is the signed local coordinate in mm.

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

# Use normal planes to identify the long upper edge at Y = 0 by its coordinates.
# Each edge starts at the endpoint with the smaller vertex name.
import math

plate = root / "plate.fcad"
measurements = call("rebuild", plate, "--cold", "--json")["result"]["measurements"]
axes = {}
for item in measurements["bodies"][0]["entities"]:
    if item["kind"] == "edge" and item["properties"]["length"] == 60:
        edge = {"kind": "edge", "producer": base, "digest": item["digest"], "selection": "one"}
        axes[identity()] = {"kind": "model", "result": base, "entity": edge}
probe_file = root / "ends.fcad"
edit(plate, probe_file, [
    {"kind": "add_datum_plane", "object": key,
     "plane": {"kind": "normal", "curve": line, "end": "start"}}
    for key, line in axes.items()
])
ends = call("inspect", probe_file, "--json")["result"]["datum_planes"]
axis, = [p for p in ends if p["object"] in axes and p["computed"]["origin"]["y"] == 0
         and p["computed"]["origin"]["z"] == 10]
line = axes[axis["object"]]
y = 4 * axis["computed"]["normal"]["x"]

# Start the cut 4 mm above the tilted plane. Keep the circle on the inside
# of the plate for either direction of the named edge.
tilt, start, ring, cut = [identity() for _ in range(4)]
section = sketch(ring, start)
section["curves"][0]["geometry"].update(radius=mm(1), center={"x": mm(30), "y": mm(y)})
pocket = root / "pocket.fcad"
edit(plate, pocket, [
    {"kind": "add_datum_plane", "object": tilt, "name": "Inclined",
     "plane": {"kind": "angle", "base": {"kind": "model", "result": base, "entity": face},
               "line": line, "angle": {"value": 30, "unit": "deg"}}},
    {"kind": "add_datum_plane", "object": start,
     "plane": {"kind": "offset", "from": tilt, "distance": mm(4)}},
    section,
    {"kind": "add_feature", "object": cut, "body": body,
     "feature": {"kind": "extrude", "profile": ring, "operation": "cut", "reversed": True,
                 "end_condition": {"kind": "blind", "distance": mm(8)}}},
])
built = call("rebuild", pocket, "--cold", "--json")["result"]
volume = built["measurements"]["bodies"][0]["properties"]["volume"]
expected = 60 * 40 * 10 - math.pi * (4 - y * math.tan(math.radians(30)))
assert abs(volume - expected) < 1e-6, (volume, expected)

print("DATUM_PLANES_OK boss, offset body, moving support and atomic refusal")
```

## Axes and points

The form of **Plane…** starts all three kinds. A wide window also shows
**Axis…** and **Point…** in the ribbon. Choose **Axis** for two points,
the intersection of two planes, the axis of a cylinder, or the normal to
a flat face or plane through a point. Choose **Point** for coordinates, a
vertex, the centre of a circle, or the intersection of an axis and a
plane. Use the tree to show or hide a reference. Edit a support to update
the objects that depend on it.

An axis can drive a pattern, a rotation or an in-plane revolve. A point
can locate a construction plane or a Pipe station. For measurements, use
`point:<UUID>` and `axis:<UUID>` in the same positions as model references.

For edits use `add_datum_point` or `set_datum_point` with `object` and
`point`. The choices for `point.kind` are `coordinates` (three lengths
in `xyz`), `vertex` (a vertex reference), `center` (a `circle` reference)
and `intersection` (an `axis` and a `plane`). For `add_datum_axis` or
`set_datum_axis` supply `object` and `axis`. Use `points` or `planes`
with `first` and `second`, `cylinder` with `face`, or `normal` with
`point` and `plane`. Reference the resulting objects as
`{"kind":"datum_point","object":"<point UUID>"}` and
`{"kind":"axis","object":"<axis UUID>"}`.
