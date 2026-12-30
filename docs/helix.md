# Helix

A Helix turns one closed section while advancing along a straight axis.
Use a circle to make a coil spring, add a triangle to a shaft to form a
thread or cut a groove with a rectangle. The pitch stays constant.

## In the window

Select the section sketch in **Model** and press **Profiles** → **Helix…**. With a
single sketch and no selection, the command uses that sketch. Choose
**Sketch X**, **Sketch Y** or a line in the sketch. Enter **Pitch**
and **Turns**. Use **Left-handed** and **Reverse** to set the directions
shown below.

Choose **New body** for a separate coil. To cut a groove, select **Cut**
and the Body of the shaft. The section must reach into the shaft.
**Add** and **Intersect** also operate on a selected Body. Press **Apply**.

Use **Edit Helix…** on the saved feature to adjust it or fix a failure.
The profile and Body stay the same. For a dimension driven by an
expression, edit the expression here or in **Parameters**. A refusal leaves
the form open for correction.

## Section and axis

Draw one region. For a hollow spring, draw two concentric circles
on the same side of the axis. The inner circle defines the bore.
You can also draw several separate holes inside the outer contour.
The sketch plane contains the axis.
Choose `"sketch_x"`, `"sketch_y"` or `{"line":"<curve UUID>"}`. A line
runs from its saved start to its end, as for [Revolve](extrude-and-revolve.md).
Use a construction line to keep it out of the section.

The section starts exactly where you drew it. Pitch is the positive
distance along the axis per turn. Turns can be fractional and must be
greater than zero and at most 100. For example, 2.5 turns at a pitch
of 5 mm advance 12.5 mm, ending half a turn from the start.

With the axis along +Z and the section on the +X side, a quarter
turn moves the end cap as follows.

| Left-handed | Reverse | End side | Axial travel |
| --- | --- | --- | --- |
| No | No | +Y | +pitch/4 |
| Yes | No | −Y | +pitch/4 |
| No | Yes | −Y | −pitch/4 |
| Yes | Yes | +Y | −pitch/4 |

Reversing changes travel and rotation together, preserving handedness.

## Edit requests

Pass a feature like this in an [edit](edit-transactions.md).

```json
{
  "kind": "helix",
  "profile": "<sketch UUID>",
  "axis": "sketch_y",
  "pitch": {"value": 2, "unit": "mm"},
  "turns": 5,
  "operation": "add"
}
```

For a thread on a 9 mm radius shaft along sketch Y, use a triangle
with corners (9, 0.1), (9, 1.9) and (10.2, 1) in mm. Its base follows
the shaft wall. With the inputs above, the last section starts
10 mm along the shaft from the first.

Use `add_body` for `new_body` without a predecessor. Use `add_feature`
for `add`, `cut` or `intersect` with the preceding result in the Body.
The request supplies the Body ID. The history supplies `previous`.
Omitting `operation` selects `new_body` for a new Body and `add` for an
existing one. Both `left_handed` and `reversed` default to false.

Either dimension can use an [expression](expressions.md) such as
`{"expression":"wire + 1 mm"}` for pitch. To edit a saved Helix, pass
its feature ID as `object` with any of these changes.

| Change | Other fields |
| --- | --- |
| `set_helix_axis` | `axis` |
| `set_helix_handedness` | `left_handed` |
| `set_reversed` | `reversed` |
| `set_operation` | `operation`, consistent with the predecessor |
| `set_expression` | `slot` with `kind` equal to `helix_pitch` (length) or `helix_turns` (scalar), and the expression text |

## Refusals and repair

Keep the whole profile on one side of the axis, farther from it than
the document's linear tolerance. Its span along the axis must fall
short of one pitch by more than that tolerance, even for a partial turn.
For example, a wire of diameter 2 mm needs a pitch greater than 2 mm.
This conservative check prevents overlapping or touching turns.

A new failure rejects the edit. A saved failure can be opened for
repair. Inspect `helices` and the failure message, fix the sketch,
move the axis or increase pitch, then check with `rebuild --cold --json`.
Restore a missing predecessor before rebuilding a boolean operation.
A [pattern](patterns.md) can repeat the entire Body after a Helix.
A Helix cannot serve as an individual [pattern source](patterns.md#sources).

## Names and references

The caps identify the start and end of travel. Each side comes from
a profile curve, and the helical edges come from its endpoints. A side
longer than one turn splits into equal spans of at most one turn. Use
`all_descendants` when you want every part of a source. Selection `one`
refuses an ambiguous match. Use `print-topology` to find a unique rim
edge where the start cap meets a side for a
[Fillet](fillets-and-chamfers.md).

## Executable recipe

Set `FERRITECAD` to the CLI executable. Build a spring from a circle
of radius 1 mm with its centre 10 mm from the sketch Y axis.

```python
# HELIX_RECIPE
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
    return f"01980000-0000-7000-8000-{n:012x}"

def mm(value):
    return {"value": value, "unit": "mm"}

def ring(n, plane, radius):
    return {"kind": "add_sketch", "object": uid(n), "plane": uid(plane),
            "constraints": [], "curves": [{
                "id": uid(n + 10), "construction": False,
                "geometry": {"kind": "circle", "radius": mm(radius),
                             "center": {"x": mm(10), "y": mm(1)}}}]}

with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    start, result = root / "start.fcad", root / "result.fcad"
    checked("create", start)
    version = checked("inspect", start)["content_version"]
    changes = [
        {"kind": "add_datum_plane", "object": uid(1), "plane": {
            "kind": "fixed", "placement": {"rows": [
                [1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0]]}}},
        ring(3, 1, 1),
        {"kind": "add_body", "object": uid(5), "feature_object": uid(6),
         "feature": {"kind": "helix", "profile": uid(3), "axis": "sketch_y",
                     "pitch": mm(5), "turns": 2.5}},
    ]
    request = root / "request.json"
    request.write_text(json.dumps({"request_version": 1, "changes": changes}))
    reply = run("edit", start, "--expect-version", version, "--request",
                request, "--output", result, "--json")
    if reply.returncode:
        error = json.loads(reply.stdout)["error"]
        assert error["kind"] == "unsupported" and not result.exists(), error
        print("HELIX_NO_KERNEL unsupported kernel")
        raise SystemExit(0)
    row, = checked("inspect", result)["helices"]
    assert row["profile"] == uid(3) and row["operation"] == "new_body"
    assert not row["left_handed"] and not row["reversed"]
    assert row["pitch"]["display_value"] == 5
    assert row["turns"]["display_value"] == 2.5
    cold = checked("rebuild", result, "--cold")
    assert cold["helices"] == [row] and not cold["rebuild"]["failed"]
    assert cold["feature_results"] == [{"feature_id": uid(6), "solid_count": 1}]
    print("HELIX_OK 2.5 turns, one solid")
```
