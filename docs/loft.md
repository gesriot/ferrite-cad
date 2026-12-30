<!-- SPDX-License-Identifier: MIT -->
# Loft

Loft makes a solid through a sequence of sketch profiles. For example,
use a square on one plane and a circle on a second plane to make a
transition from a square opening to a round one.

## In the window

Select the first sketch in **Model** and press **Profiles** → **Loft…**. Click another
sketch in the tree or use **Add section…**. With only one sketch in
the document you can start without selecting it. To draw sections on
parallel planes, set **Offset (mm)** when starting each new sketch.

The numbered list sets the path through the sections. **Up** and **Down**
change that order. **Remove** drops a section from the list and keeps
its sketch in the document. Check **Ruled** for straight spans between
neighbours or leave it clear for a smooth transition.

Choose **New body** or select **Add**, **Cut** or **Intersect** and a
target Body. Press **Apply**. To change the sections or fix a failed
transition, choose **Edit Loft…** on the saved Loft. Its Body stays
the same. A refusal leaves the list open for correction.

## Choose the sections

Use 2 to 100 distinct sketches. Each sketch must supply one region.
Points and construction geometry do not contribute to the contour.
Make stray lines construction geometry. Move separate regions into
separate sketches.

For a hollow Loft, draw the same number of holes in every section.
Loft pairs the first hole with the first, the second with the second,
and so on. The earliest saved curve of each hole determines its order.
For example, draw the left hole first on both ends of a two-channel
duct. Reversing that order can make the passages intersect. A hole can
change shape along the duct, including from a square to a circle.

List sketches in the order the solid should pass through them. The
solid must not turn back: the sections before and after each
intermediate section must lie on opposite sides of its plane. With
parallel [datum planes](datum-planes.md), list the sketches by height.
Neighbouring sections must lie in different planes. Tilted planes work
too. For a tapered block, offset the upper plane to change the height
without changing the sketches.

## Smooth or ruled

The default smooth transition interpolates the complete sequence.
Set `ruled` to `true` for a linear transition between each adjacent
pair. This can leave a sharp edge at an intermediate section.

For example, centre squares of side 20, 10 and 20 mm on the same axis
at heights 0, 10 and 20 mm. The ruled result has ten faces and a volume
of about 4666.67 mm³. The smooth result has six faces and a volume of
about 3733.33 mm³. With just two aligned squares both modes give the
same truncated pyramid.

A flat side can support a sketch, a datum plane, Draft or Up to face
even when the kernel stores it as a spline. All control points must
lie within 1e-7 mm of the plane. Details identifies the surface as a
plane. A twisted side with straight edges can still be curved.

## Twist and starting vertices

The kernel aligns the wires and can split edges to match different
section shapes. A square changing to a circle can give five side faces
when the circular seam divides one square edge. At a 45° turn between
two squares, two alignments can be equally short. Changing the starting
vertex or direction of the second contour can switch which corners
connect. Check the result before adding edge features. Manual vertex
connectors are unavailable.

## Edit requests

Use [edit](edit-transactions.md) with a `feature` containing `kind: "loft"`,
`profiles`, `operation` and optional `ruled`.

| Request | Operation | Effect |
| --- | --- | --- |
| `add_body` | `new_body` | Start a Body with the Loft and no predecessor. |
| `add_feature` | `add` | Unite the tool with the shown result of the named Body. |
| `add_feature` | `cut` | Remove the tool from that result. |
| `add_feature` | `intersect` | Keep the common material. |

The Body supplies `previous` for the last three operations. All valid
result solids remain in the Body. A [pattern](patterns.md) can repeat
the whole Body. A Loft cannot serve as an individual [pattern source](patterns.md#sources).

To edit a saved Loft, set `object` to its feature ID. Use
`set_loft_profiles` with the complete ordered `profiles` array,
`set_loft_ruled` with `ruled`, or `set_operation` with `operation`.
Keep NewBody at the root and use Add, Cut or Intersect elsewhere.

## Refusals and repair

A missing profile reports the sketch and the reason the drawing gives
no profile. Check that the contour closes. For coplanar neighbours,
check both plane placements, even if the planes have different IDs.
A sequence that turns back is refused, because the kernel would return
a self-intersecting solid with the wrong volume. The side of a plane is
judged at the mean of a section's corners or at a circle's centre.
Reorder the sketches or move a plane.
Repair a failed sketch or predecessor before using its result. If the
kernel cannot make a valid solid, check for crossing sections and try
a different order or a less abrupt transition.

A new failure rejects the complete edit. You can open a document with
a failed Loft to repair its inputs. Replace a referenced sketch in the
profile list before deleting it, or remove the Loft in the same edit.

## Names and references

The first and last sections supply the caps. Side faces take their
names from the contributing section edges. One source edge can have
several descendants. Use `print-topology` to find an unambiguous
rim edge between a cap and a side for a [Fillet](fillets-and-chamfers.md).
An exact selection refuses multiple matches. Changing a dimension can
preserve the rim, while changing the section order or splitting a side
can require a new selection.

## Executable recipe

Build a tapered solid with radii 10 and 5 mm, 20 mm apart. Omit
`ruled` to use the smooth default. Set `FERRITECAD` to the CLI path.

```python
# LOFT_RECIPE
import json
import os
from pathlib import Path
import subprocess
import tempfile

cli = os.environ["FERRITECAD"]

def run(*args):
    return subprocess.run([cli, *map(str, args)], capture_output=True, text=True)

def checked(*args):
    reply = run(*args, "--json")
    assert reply.returncode == 0, (reply.stdout, reply.stderr)
    return json.loads(reply.stdout)["result"]

def uid(n):
    return f"01970000-0000-7000-8000-{n:012x}"

def mm(value):
    return {"value": value, "unit": "mm"}

def ring(n, plane, radius):
    return {"kind": "add_sketch", "object": uid(n), "plane": uid(plane),
            "constraints": [], "curves": [{
                "id": uid(n + 10), "construction": False,
                "geometry": {"kind": "circle", "radius": mm(radius),
                             "center": {"x": mm(0), "y": mm(0)}}}]}

with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    start, result = root / "start.fcad", root / "result.fcad"
    checked("create", start)
    version = checked("inspect", start)["content_version"]
    changes = [
        {"kind": "add_datum_plane", "object": uid(1), "plane": {
            "kind": "fixed", "placement": {"rows": [
                [1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0]]}}},
        {"kind": "add_datum_plane", "object": uid(2), "plane": {
            "kind": "offset", "from": uid(1), "distance": mm(20)}},
        ring(3, 1, 10), ring(4, 2, 5),
        {"kind": "add_body", "object": uid(5), "feature_object": uid(6),
         "feature": {"kind": "loft", "profiles": [uid(3), uid(4)],
                     "operation": "new_body"}},
    ]
    request = root / "request.json"
    request.write_text(json.dumps({"request_version": 1, "changes": changes}))
    reply = run("edit", start, "--expect-version", version, "--request",
                request, "--output", result, "--json")
    if reply.returncode:
        error = json.loads(reply.stdout)["error"]
        assert error["kind"] == "unsupported" and not result.exists(), error
        print("LOFT_NO_KERNEL unsupported kernel")
        raise SystemExit(0)
    row, = checked("inspect", result)["lofts"]
    assert row["profiles"] == [uid(3), uid(4)] and not row["ruled"]
    cold = checked("rebuild", result, "--cold")
    assert cold["lofts"] == [row] and not cold["rebuild"]["failed"]
    assert cold["feature_results"] == [{"feature_id": uid(6), "solid_count": 1}]
    print("LOFT_OK two circular sections, one solid")
```
