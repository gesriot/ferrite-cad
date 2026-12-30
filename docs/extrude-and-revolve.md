# Extrude and Revolve

Select a built sketch in Model and choose **Extrude…** or **Revolve…**. A built drawing
without a profile shows both commands disabled with the rebuild's reason. A failed sketch
on a built plane offers **Edit sketch…** so you can repair the drawing.

## Operation and body

**New body** creates a Body and its first feature. **Add**, **Cut** and **Intersect** require
a Body with a shown feature. They fuse the tool with that feature, subtract it or keep their
common material. All valid solid members of the result survive, including disconnected
additions and both sides of a splitting cut. Other bodies do not participate. Use
[KeepSolids](keep-solids.md) to retain selected pieces. An empty result or a cut that
removes no material refuses. A rollback marker inserts the sweep after the shown feature.

## Sketch regions

Main lines, arcs and circles must make closed, disjoint boundaries. Construction geometry
and points are ignored. Boundary traversal accepts either stored direction and preserves
the names of stored ends. Touches, intersections, branching joints and loose ends prevent
a profile. Region membership uses even/odd nesting: an outer loop and its immediate holes
form one region; an island in a hole is another region. Thus extruding two nested analytic
circles gives a body with a cylindrical bore. A third disjoint loop can produce another solid.

The window creates a sweep of all regions. In CLI `add_body` or `add_feature`, omit
`regions` or give an empty array to select all. To select a region, name any saved curve
on its outer boundary. Multiple witnesses of that region select it once. A missing curve,
a construction curve or a curve on a hole is refused. Use `set_regions` to replace the
selection. Reordering sketch curves does not retarget it.

## Extrude

- **Blind** uses **Distance** along the plane normal. A new **Cut** on a face
  starts inward. Check the arrow and use **Flip direction** to switch sides.
- **Symmetric** uses that distance on each side of the sketch plane.
- **Through all** applies to Cut and Intersect. Bounds of every predecessor solid supply
  the forward distance and a 1 mm margin. A target entirely behind the plane refuses.
- **Up to next** uses the complete predecessor's first forward boundary. A new Body has
  no predecessor to supply that boundary.

### Up to next

The whole profile must start on the same side of the target and reach a complete boundary.
A step in the ceiling can end the extrusion when both levels and their connecting wall
bound the tool. An overhang that would need a newly invented transition face refuses;
choose an explicit end surface instead. Planar, cylindrical, conical and spherical
boundaries are supported. An unsupported surface, incomplete coverage or mixed starting
side gives the reason. Several cap faces can share one name. A downstream exact reference
then refuses; an explicit descendant family can name the group.

### Referenced end conditions

Use a versioned CLI edit to choose a new face or vertex end. The `result` is the
support feature whose complete result supplies the entity. The `producer` minted
the name and can be earlier in its history.

```json
{"kind":"set_end_condition","object":"<extrusion UUID>","end_condition":{
 "kind":"up_to_face","result":"<support feature UUID>",
 "face":{"producer":"<minting feature UUID>","kind":"face","digest":"<64 hex digits>","selection":"one"},
 "offset":{"value":2,"unit":"mm"}}}
```

A face ends the tool on its geometric surface beyond the trimmed boundary. Its signed
offset follows the face's outward normal. The surface must cover the full profile ahead
in the chosen direction. An explicit family must lie on the same surface with consistent
orientation. The kernel divides an auxiliary prism and checks the resulting caps to
establish coverage. A plane parallel to the starting sketch at the same distance as a
blind end gives the same names. A seam may split the end cap. Edit an existing face
offset with the `extrude_end_offset` expression slot.

For `up_to_vertex`, supply `result` and `vertex` with selection `one`. Projecting the
named vertex onto the chosen direction must give a strictly positive distance.
Dangling, split exact or ambiguous names refuse; a missing target, cycle or failed
kernel operation also prevents publication.

## Revolve

Choose **Sketch X**, **Sketch Y** or any line of the sketch, including construction
lines. The line is an infinite axis directed from its stored start to its end. The
selector shows solved coordinates. **Full turn** makes a complete revolution;
**Angle** accepts a partial turn from 0.01° through 359.99° with right-hand
orientation. The kernel decides whether the profile can meet the axis. An edge
that collapses onto it produces no face. Dimensioned profiles that touch the axis
and profiles with a bore are illustrated in the [constraint examples](sketch-constraints.md#executable-examples).

## Editing a saved feature

Choose **Edit Extrude…** or **Edit Revolve…** on the feature, including a failed sweep
or a round cut. The form needs the accepted profile drawing. If it is unavailable,
repair the sketch first or change a numeric slot through **Parameters…** and **Apply value**.
The profile, Body and region selection are read-only in this form.

A root sweep keeps New body. Later features can change between Add, Cut and Intersect.
An extrusion opens at its stored end and direction, including a saved face or vertex
end with its original reference and offset. A revolution opens at its stored axis and
extent. Edit a formula directly in the field or in Parameters.
Switching Blind and Symmetric retains the distance expression. Leaving a number alone
or re-entering its exact value preserves the stored expression, including radian angles.

To create a new XY polygon of revolution from a file, use
`ferritecad create-sketch-revolve request.json -o part.fcad`. Its template takes
`points_mm` and `axis: "sketch_y"`. Request v1 takes `angle: "full_turn"`.
Request v2 takes `extent` with `kind: "full_turn"` or `kind: "angle"` and
`degrees`. The general sweep form also supports a sketch line as an axis.

## Apply, Cancel and Undo

**Apply** submits only the changed fields in one transaction. A successful creation
uses the smallest free numbered names. The accepted version closes the form; one
document Undo restores the prior version. A refusal keeps the draft and reports the
full reason. **Cancel** discards the draft. Switching tabs parks it in memory. The
viewport shows the accepted scene throughout. Use **Save As…** after applying to
keep a copy.

## CLI edits

Use `add_body` for a new Body or `add_feature` for a subsequent sweep. Both take a
`feature` with `kind`, `profile` and `operation`. An extrusion has `reversed` and
`end_condition`. A revolution has `axis` (`"sketch_x"`, `"sketch_y"` or
`{"line":"<curve UUID>"}`) and `extent` (`full_turn`, `partial` with a unitful
angle, or `by_angle` with an expression). A ByAngle of exactly one turn is full.
Use `set_operation`, `set_end_condition`, `set_reversed`, `set_revolve_axis` and
`set_revolve_extent` to edit them. The `set_operation` change also applies to
[Loft](loft.md), [Sweep](sweep-path.md) and [Helix](helix.md). Sweep and Helix
also accept `set_reversed`.
[Edit transactions](edit-transactions.md) gives the request envelope and
publication rules.

See [sweep creation](decisions/0015-sweep-commands.md),
[saved sweep editing](decisions/0020-edit-saved-sweeps.md) and
[multi-solid results](decisions/0008-multibody-results.md).

## Executable end-condition recipe

Set `FERRITECAD` to the CLI. The example derives a face and a vertex from reported
names, sets end conditions and checks dimensions and atomic refusals.

```python
# UP_TO_END_RECIPE
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
import uuid

cli = os.environ["FERRITECAD"]
root = Path(tempfile.mkdtemp(prefix="up-to-end-"))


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
    print("SWEEP_ENDS_STUB unsupported kernel")
    raise SystemExit(0)


def reference(path, producer, kind, witness):
    lines = call("print-topology", path).splitlines()
    found = []
    pattern = rf"producer={producer} kind={kind} digest=([0-9a-f]{{64}}) entities=1"
    for i, line in enumerate(lines[:-1]):
        match = re.search(pattern, line)
        if match and witness in lines[i + 1]:
            found.append({"producer": producer, "kind": kind, "digest": match[1],
                          "selection": "one"})
    unique = {row["digest"]: row for row in found}
    assert len(unique) == 1, (kind, witness, found)
    return next(iter(unique.values()))


facts = call("inspect", source, "--json")["result"]
base = facts["features"][0]["feature_id"]
body = facts["bodies"][0]["body_id"]
top = reference(source, base, "face", "end cap, producer")
plane, profile, boss = identity(), identity(), identity()
roof_plane, roof_profile, roof = identity(), identity(), identity()
roof_body, extra_profile, roof_set = identity(), identity(), identity()
extra = sketch(extra_profile, roof_plane)
extra["curves"][0]["geometry"]["center"]["x"] = mm(120)
roof_sketch = sketch(roof_profile, roof_plane)
roof_sketch["curves"][0]["geometry"]["radius"] = mm(10)
boss_feature = extrusion(profile, "add")
boss_feature["end_condition"]["distance"] = mm(20)
roof_feature = extrusion(roof_profile, "new_body")
roof_feature["end_condition"]["distance"] = mm(3)
blind = root / "blind.fcad"
edit(source, blind, [
    {"kind": "add_datum_plane", "object": plane, "plane": {
        "kind": "face", "result": base, "face": top, "offset": mm(0)}},
    sketch(profile, plane),
    {"kind": "add_feature", "object": boss, "body": body, "feature": boss_feature},
    {"kind": "add_datum_plane", "object": roof_plane, "plane": {
        "kind": "offset", "from": plane, "distance": mm(20)}},
    roof_sketch,
    {"kind": "add_body", "object": roof_body, "feature_object": roof,
     "feature": roof_feature}, extra,
    {"kind": "add_feature", "object": roof_set, "body": roof_body,
     "feature": extrusion(extra_profile, "add")}])
results = call("inspect", blind, "--json")["result"]["feature_results"]
assert next(r["solid_count"] for r in results if r["feature_id"] == roof_set) == 2
face = reference(blind, roof, "face", "start cap, producer")
vertex = reference(blind, roof, "vertex", "start cap, producer")
cap = reference(blind, boss, "face", "end cap, producer")
probe_plane = identity()
condition = {"kind": "up_to_face", "result": roof_set, "face": face, "offset": mm(0)}
ended = root / "ended.fcad"
edit(blind, ended, [
    {"kind": "set_end_condition", "object": boss, "end_condition": condition},
    {"kind": "add_datum_plane", "object": probe_plane, "plane": {
        "kind": "face", "result": boss, "face": cap, "offset": mm(0)}}])


def height(path, z, kind):
    facts = call("inspect", path, "--json")["result"]
    saved = next(row for row in facts["features"] if row["feature_id"] == boss)
    assert saved["end_condition"]["kind"] == kind
    field = "face" if kind == "up_to_face" else "vertex"
    assert saved["end_condition"][field]["id"]
    datum = next(row for row in facts["datum_planes"] if row["object"] == probe_plane)
    assert abs(datum["computed"]["origin"]["z"] - z) < 1e-6, datum
    assert kind.replace("_", " ") in call("rebuild", path, "--cold")


height(ended, 30, "up_to_face")
offset = root / "offset.fcad"
edit(ended, offset, [{"kind": "set_expression", "object": boss,
                    "slot": {"kind": "extrude_end_offset"}, "value": 2, "unit": "mm"}])
height(offset, 28, "up_to_face")
vertex_end = root / "vertex.fcad"
edit(offset, vertex_end, [{"kind": "set_end_condition", "object": boss,
                         "end_condition": {"kind": "up_to_vertex", "result": roof_set,
                                           "vertex": vertex}}])
height(vertex_end, 30, "up_to_vertex")
through_profile, through_feature = identity(), identity()
through = sketch(through_profile, roof_plane)
through["curves"][0]["geometry"]["radius"] = mm(1)
other = sketch(identity(), roof_plane)["curves"][0]
other["geometry"]["radius"] = mm(1)
other["geometry"]["center"]["x"] = mm(120)
through["curves"].append(other)
through_result = root / "through-set.fcad"
cut = extrusion(through_profile, "cut")
cut["end_condition"] = {"kind": "through_all"}
edit(vertex_end, through_result, [through,
    {"kind": "add_feature", "object": through_feature, "body": roof_body, "feature": cut}])
results = call("inspect", through_result, "--json")["result"]["feature_results"]
assert next(r["solid_count"] for r in results if r["feature_id"] == through_feature) == 2
call("rebuild", through_result, "--cold")
next_result = root / "next.fcad"
edit(through_result, next_result, [{
    "kind": "set_end_condition", "object": through_feature, "end_condition": {"kind": "up_to_next"}
}])
facts = call("inspect", next_result, "--json")["result"]
saved = next(row for row in facts["features"] if row["feature_id"] == through_feature)
assert saved["end_condition"] == {"kind": "up_to_next"}
assert "up to next" in call("inspect", next_result)
assert "up to next" in call("rebuild", next_result, "--cold")
back = root / "through-again.fcad"
edit(next_result, back, [{
    "kind": "set_end_condition", "object": through_feature, "end_condition": {"kind": "through_all"}
}])
invalid = root / "new-body-next.fcad"
refused = edit(back, invalid, [{
    "kind": "set_end_condition", "object": base, "end_condition": {"kind": "up_to_next"}
}], code=2)
assert "new body has no target for up to next" in json.dumps(refused)
assert not invalid.exists()
mode = "SOLVER" if os.environ.get("FCAD_EXPECT_SOLVER") == "1" else "NO_SOLVER"
print("SWEEP_ENDS_" + mode + " face, offset, vertex and up to next")
```

## Rib between existing walls

On a section plane through the walls, sketch one straight line or an
open chain of lines. Mark auxiliary curves as construction. Select the
sketch in Model, choose **Rib…** in the Create group, select the target body if needed, then
set the total thickness. **Both sides** centres the rib. **Positive** and
**Negative** put all material on one side of the sketch. Draft widens
the web towards the foot. The preview shows the span between walls.
Shorten a line spanning multiple enclosed gaps to identify a single span.

In an edit request, use the following feature in `add_feature`.

```json
{"kind":"rib","sketch":"<sketch UUID>","side":"both",
 "thickness":{"value":3,"unit":"mm"},"draft":{"value":2,"unit":"deg"}}
```

Use `set_rib` with `object` and `side` (`both`, `positive` or `negative`).
The dimension slots are `rib_thickness` and `rib_draft`. See the
[section and contact rules](decisions/0054-ribs-and-bosses.md).
