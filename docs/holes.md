# Holes

Use one Hole to drill the same profile at several points in a Body. For
example, a single operation can cut four clearance holes with recesses for
screw heads. Use separate features for different sizes.

## In the window

Select the centre sketch in Model and choose **Hole…** on the **Model** tab.
Check the hole count. If more than one Body has a built solid, choose the
target from the list. Set the diameter in the displayed unit. Choose **Through all**
or **Blind**. For a blind hole, set the depth and choose **Flat** or **Drill**
with the included angle in the displayed angular unit.

Choose **Simple**, **Counterbore** (diameter and depth) or **Countersink**
(diameter and included angle). Only visible dimensions apply. On a face the arrow
points into the part. For a plate extruded upwards from XY, use
**Flip direction** to drill from XY into the plate.
Choose **Apply**.

Select a saved Hole in Model and choose **Edit Hole…**, even if the feature
failed to build. Change the profile or direction and choose **Apply**.
Edit formulas here or in **Parameters…**. To move the centres, edit the sketch.

## Metric screws

In **Hole…** choose **Clearance for M5** or **Tapped M5** from the
**Custom** list. Select a size from M1.6 to M24. Clearance offers Close,
Normal and Loose. Tapped starts at coarse pitch and offers fine pitches in
millimetres. It drills the pilot hole for a tap. Select **Counterbore** or
**Countersink** for a head pocket. If a head is unavailable for that size,
choose **Simple** or enter a custom pocket.

The diameter and pocket dimensions remain editable in the display units.
Changing one switches the hole to **Custom**, including edits in Parameters.
Depth, tip and direction are independent. Changing size updates the bore
and pocket together. Apply once and Undo once to restore the previous size.
The tree and Details show the designation alongside the feature name.

- [ISO 273, section 2](https://cdn.standards.iteh.ai/samples/8249/1499a931691544b1935937354a5b8a41/SIST-EN-20273-1996.pdf)
  gives the fine, medium and coarse clearance series respectively.
- Use the [tap drill recommendations](https://clinetool.com/wp-content/uploads/2020/02/ISO-Metric-Threads.pdf)
  or nominal diameter minus pitch for additional sizes. Check the drill
  against the tap and material before cutting.
- Pocket diameters and depths allow room for [ISO 4762 socket heads](https://engineersbible.com/counterbore-socket-iso/).
  The 90 degree recess uses the theoretical maximum diameter from
  [ISO 10642:2019, tables 1 and 2](https://www.iso.org/standard/72578.html).
  These are starting dimensions for the head, independent of the shank fit.

In an edit request the following feature creates an M5 normal clearance
hole with a counterbore. Omit the recess for a simple bore.

```json
{"kind":"screw_hole","sketch":"01960000-0000-7000-8000-000000000006",
 "extent":{"kind":"through_all"},"recess":"counterbore",
 "screw":{"kind":"clearance","size":5,"fit":"normal"}}
```

Use `close`, `normal` or `loose` for the fit. To change the size or select a
tap drill, supply the whole designation and the desired recess (`simple`,
`counterbore` or `countersink`) in a single change.

```json
{"kind":"set_hole_screw","object":"01960000-0000-7000-8000-000000000007",
 "screw":{"kind":"tapped","size":6,"pitch":0.75},"recess":"simple"}
```

Use `"screw":null` to keep the current dimensions as Custom. Inspection and
cold rebuild include `screw` only for designated holes.

## Centres and direction

Place a [sketch](sketch-mode.md) on a [datum plane](datum-planes.md). Every
main Point is a centre. Construction points, lines, circles and arcs do not
take part. You can include open curves in the drawing. The feature uses the
coordinates after solving the sketch. Supply between 1 and 1000 centres.

The tool starts on the sketch plane and travels against its normal. With the
normal pointing out of the top face, the tool cuts down into the material.
Set `reversed` to drill along the normal. All tools cut the preceding result
of this Body together. The operation keeps all valid remaining solids.

## Dimensions

The diameter spans the straight bore. Distances along the axis start at the
sketch plane, including when there is a recess.

- **Blind** measures depth to the end of the cylindrical wall. A flat bottom
  stops there. A drill point extends deeper by the bore radius divided by
  the tangent of half the included angle. A 6 mm bore with an 8 mm depth
  and a 118 degree point reaches about 9.80 mm at the centre.
- **Through all** covers the preceding result in the drilling direction.
  There is no depth or tip setting.

Choose an entrance.

- **Simple** starts at the bore diameter.
- **Counterbore** starts at a larger diameter. At the head depth, a flat
  annular shoulder meets the straight wall.
- **Countersink** tapers from the larger diameter down to the bore. The
  angle is the full included angle. A 12 mm entrance at 90 degrees reaches
  a 6 mm bore at a depth of 3 mm.

## Edit requests

In an [edit transaction](edit-transactions.md), use `add_feature` with the
Body ID and a new feature ID. This example shows the nested `feature` for a
blind hole with a cylindrical recess. Replace the sketch ID before use.

```json
{
  "kind": "hole", "sketch": "01960000-0000-7000-8000-000000000006",
  "reversed": false,
  "diameter": {"value": 6, "unit": "mm"},
  "extent": {"kind": "blind", "depth": {"value": 8, "unit": "mm"},
             "tip": {"kind": "drill", "angle": {"value": 118, "unit": "deg"}}},
  "head": {"kind": "counterbore", "diameter": {"value": 11, "unit": "mm"},
           "depth": {"value": 4, "unit": "mm"}}
}
```

Use `{"expression":"2*d"}` instead of a value and unit to reference a length
parameter `d`. Address an existing Hole by its `object` ID.

| Change | Fields besides the object ID |
| --- | --- |
| `set_hole_extent` | `extent` as above, optionally with `"tip":{"kind":"flat"}`, or `{"kind":"through_all"}` |
| `set_hole_head` | `head` as above, `{"kind":"simple"}` or `{"kind":"countersink","diameter":{"value":12,"unit":"mm"},"angle":{"value":90,"unit":"deg"}}` |
| `set_hole_direction` | `reversed` as a boolean |

Supply the complete new variant. Expressions for slots that remain in use
survive the change, including depth when switching tips and head diameter
when switching recess types. Change their values with `set_expression`.
The slot kinds are `hole_diameter`, `hole_depth`, `hole_tip_angle`,
`hole_head_diameter`, `hole_head_depth` and `hole_head_angle`.

## Refusals and repair

Use positive finite lengths and angles strictly between 0 and 180 degrees.
Make the entrance wider than the bore. In a blind hole, end the shoulder or
taper before the end of the straight wall. Repair a failed supporting plane
or sketch first.

Each point must leave a tool face in the result. A disk merely touching the
surface does not count. If a message names a point, check the direction and
the point's location relative to the stock. Move the point, remove it or
mark it as construction geometry. A cut that leaves no solid fails. An
edit that breaks a previously built feature is refused as a whole.
A saved failure can be opened, inspected and repaired.

## Names and edge references

Each tool face is named by the Hole feature, sketch point ID and section of
the profile. Resizing a bore or adding another point preserves the original
wall name. Removing a point removes its bindings. Use `print-topology` to
find the point and section, then select a named [edge for a fillet](fillets-and-chamfers.md#name-the-edges).
A counterbore replaces the original entry rim. A fillet using that rim
needs a new selection in the same transaction. For overlapping holes,
`one` refuses a split name and `all_descendants` selects all its members.

A [pattern or mirror](patterns.md) can repeat a Hole, including every main
point, head and tip. To round the copies, select their rims after the pattern.

## Executable recipe

Set `FERRITECAD` to the CLI executable. Run the following Python code to
drill a plate and check the displayed diameter and point identity.

```python
# HOLE_RECIPE
import json
import os
from pathlib import Path
import subprocess
import tempfile

def run(*args):
    return subprocess.run([os.environ["FERRITECAD"], *map(str, args)],
                          capture_output=True, text=True)

def checked(*args):
    result = run(*args)
    assert result.returncode == 0, (result.stdout, result.stderr)
    return result.stdout

def mm(value):
    return {"value": value, "unit": "mm"}

with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    source, output = root / "plate.fcad", root / "drilled.fcad"
    checked("create", source, "--sample", "--size", 60, 40, 10)
    probe = run("rebuild", source, "--cold")
    if probe.returncode:
        assert "Open CASCADE" in probe.stderr + probe.stdout
        assert "unsupported" in (probe.stderr + probe.stdout).lower()
        print("HOLE_NO_KERNEL unsupported kernel")
        raise SystemExit(0)

    facts = json.loads(checked("inspect", source, "--json"))["result"]
    plane, sketch, point, hole = [
        f"01960000-0000-7000-8000-{i:012x}" for i in range(1, 5)]
    request = {"request_version": 1, "changes": [
        {"kind": "add_datum_plane", "object": plane, "plane": {
            "kind": "offset", "from": facts["sketches"][0]["plane_id"],
            "distance": mm(10)}},
        {"kind": "add_sketch", "object": sketch, "plane": plane,
         "curves": [{"id": point, "construction": False, "geometry": {
             "kind": "point", "at": {"x": mm(10), "y": mm(20)}}}],
         "constraints": []},
        {"kind": "add_feature", "object": hole, "name": "Clearance",
         "body": facts["bodies"][0]["body_id"], "feature": {
             "kind": "hole", "sketch": sketch, "diameter": mm(6),
             "extent": {"kind": "through_all"},
             "head": {"kind": "counterbore", "diameter": mm(11), "depth": mm(4)}}}
    ]}
    path = root / "request.json"
    path.write_text(json.dumps(request))
    checked("edit", source, "--expect-version", facts["content_version"],
            "--request", path, "--output", output)
    row, = json.loads(checked("inspect", output, "--json"))["result"]["holes"]
    assert row["points"] == 1 and row["diameter"]["display_value"] == 6
    cold = json.loads(checked("rebuild", output, "--cold", "--json"))["result"]
    assert cold["holes"] == [row] and not cold["rebuild"]["failed"]
    assert f"hole at point {point}, section Wall" in checked("print-topology", output)
    print("HOLE_OK counterbore, cold result and wall identity")
```

## Add bosses at sketch points

Sketch the centres on the supporting face. Mark layout points as
construction to exclude them. Select the sketch in Model, then choose
**Boss…** in the Create group. Select the target body if needed. Set the outside
and bore diameters and choose **Height** or **Up to face**. For the latter,
pick a planar face on the selected limit body. Its plane trims each rim,
including on an incline. The arrow points out of the part on a face.
Choose **Flip direction** to build on the other side.

Set **Bore diameter** to zero for a solid post. In an `add_feature`
request, omit `bore` or supply a zero length for the same result.

The outside diameter is measured at the sketch before rounding. Draft
narrows the outside towards the rim. Root radius rounds the junction with
the support. Set either to zero to switch it off. The bore stops at the
sketch. Use Hole separately to drill into the support. A missing support
or overlapping posts reject the edit for all points.

Example feature for an `add_feature` edit request, with a 6 mm height
and a 4 mm bore.

```json
{"kind":"boss","sketch":"<sketch UUID>","reversed":false,
 "diameter":{"value":8,"unit":"mm"},"bore":{"value":4,"unit":"mm"},
 "extent":{"kind":"height","height":{"value":6,"unit":"mm"}},
 "draft":{"value":2,"unit":"deg"},"fillet":{"value":0.5,"unit":"mm"}}
```

For a face limit use `"extent":{"kind":"up_to_face","result":"<feature UUID>","face":<face reference>}`.
Use `set_boss` with `object`, `reversed` and `extent` to replace the limit
or direction. The dimension slots are `boss_diameter`, `boss_bore`,
`boss_draft`, `boss_fillet` and, with an explicit height, `boss_height`.
See [ADR 0054](decisions/0054-ribs-and-bosses.md) for naming and contact rules.

## Thread a shaft or hole

Select **Thread…** in Faces and click the cylindrical wall. The form
distinguishes a shaft from a bore and suggests a metric size and pitch.
For example, use a 5 mm shaft or a 4.2 mm tap drill for M5 × 0.8.
Check the pitch when more than one tap uses the same drill.

Choose **Full face** or enter a **Length**. The initial entry is the high
end along the largest axis component. Use **Other end** to swap it and
**Left-handed** to change the hand. For a modeled thread, **Entry chamfer**
cuts a 45° lead. Start at a flat end. A full thread stops at the shoulder,
opposite end or start of the drill point. Use a shorter length for more
than 100 turns.

**Gap per side** starts at zero. A 0.1 mm gap reduces the shaft radius
by 0.1 mm or increases the bore radius by 0.1 mm. Setting it on both
parts gives 0.2 mm radial clearance between matching flanks at the same
angle and height. **Designation only** leaves the solid and STL unchanged.
Both modes mark the minor diameter on drawings.

Use the following feature in an `add_feature` request. Replace the face
reference with the selected wall's producer and digest from
`print-topology` and assign a new reference UUID.

```json
{"kind":"thread",
 "faces":[{"id":"<reference UUID>","producer":"<producer UUID>",
           "kind":"face","digest":"<face digest>","selection":"one"}],
 "spec":{"size":5,"pitch":0.8,"length_mm":8,"left_handed":false,
         "reversed":false,"chamfer":true,"clearance_mm":0.1,"cosmetic":false}}
```

Only `size` and `pitch` are required within `spec`. These and the optional
length and clearance are in millimetres. Omit `length_mm` for the whole
face. Use `cosmetic: true` for designation only. To change the specification,
send `set_thread` with `object` and the complete replacement `spec`.
Use `set_faces` to replace the wall. A diameter mismatch after a model
edit requires changing the size or correcting the wall.
See [ADR 0055](decisions/0055-threads.md) for the profile and limits.
