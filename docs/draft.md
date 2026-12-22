<!-- SPDX-License-Identifier: MIT -->
# Draft

Draft tapers selected faces of a Body so the part can leave a mould.
All selected faces share one angle and one neutral plane. The cross
section at that plane stays the same. Solids with no selected face
keep their shape.

## In the window

Select a Body with a built solid and choose **Draft…** in the top row.
You can also start from a named face in the viewport. That face is already
in the list. For each additional wall, click it in the viewport and choose
**Add selected face**. Use **Remove face** to correct the list.

Choose the neutral plane from the saved datums, set the angle in degrees
and check **Reversed** to pull against the normal. Choose **Add draft**.
To adjust or repair a saved feature, select it in Model, choose
**Edit Draft…**, change the faces or settings and choose **Apply**.
Use **Parameters…** to change an angle defined by a formula.

## Neutral plane and pull

Choose a [datum plane](datum-planes.md). A plane on the base of a plate
holds the footprint fixed. Offset the datum to keep a section partway
up the plate fixed instead. Moving the datum recalculates the taper.

The Body narrows along the datum normal. Set `reversed` to `true` to
pull against the normal. For example, the outward normal of a bottom
face points down. Reverse it to make the plate narrower at the top.

A straight wall parallel to the pull moves inward by `d × tan(angle)`
at distance `d` along the pull. At 5 degrees over 10 mm each side
moves in by about 0.875 mm. A 60 × 40 mm footprint with all four
walls drafted leaves a top about 58.25 × 38.25 mm.

## Choose faces

Read [print-topology](cli.md#print-topology) for the result immediately
before Draft. Pick 1 to 1000 distinct face references as for
[Shell](shell.md). Include the producer, digest and selection policy.
Use `one` to require a unique face. The operation can propagate across
tangent faces, for example from flat walls to the rounds between them.

Draft produces names for the new walls. A face trimmed to one successor
keeps its name. For a later Fillet, find the edge between the top and
a tilted wall in the Draft result. Its name can survive a change in the
angle, as long as the same named faces still meet along that edge.

## Edit requests

Use [edit](edit-transactions.md) with `add_feature` and the target Body.
The `draft` feature takes `faces`, `plane` (the datum ID), `angle` and
optional `reversed` (default `false`). Give an angle such as
`{"value":5,"unit":"deg"}` or an angular expression such as
`{"expression":"a"}` when `a` is an angle parameter.

To change a saved Draft, put its ID in `object` on each change.

| Change | Fields | Effect |
| --- | --- | --- |
| `set_faces` | `faces` | Replace the complete selection. |
| `set_draft_plane` | `plane` | Choose another neutral datum. |
| `set_draft_direction` | `reversed` | Change the pull direction. |
| `set_expression` | `slot: "draft_angle"`, `expression` | Set an angle formula such as `"3 deg"`. |

## Refusals and repair

Use a finite angle strictly between 0 and 90 degrees. A repeated face,
a missing selection or the wrong kind of plane refuses the request.
If the datum fails to build, repair its support. If a reference no
longer resolves, check the predecessor and replace the selection.

A face perpendicular to the pull cannot tilt about the neutral plane.
The kernel reports the name digest when it identifies a problematic
face. Look it up in the predecessor's topology report. A large angle
can make walls cross or cut into a hole. Reduce the angle or move the
datum. A new failure rejects the whole transaction. A saved failed
Draft can still be opened and edited.

## Executable recipe

Create a plate on the sample sketch plane and draft its four straight
walls. Each wall comes from a sketch curve. The cap names have different
derivations, so the selection does not depend on face order.

```python
# DRAFT_RECIPE
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

cli = os.environ["FERRITECAD"]

def run(*args):
    return subprocess.run([cli, *map(str, args)], capture_output=True, text=True)

def checked(*args):
    result = run(*args)
    assert result.returncode == 0, (result.stdout, result.stderr)
    return result.stdout

with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    box, case = root / "box.fcad", root / "taper.fcad"
    checked("create", box, "--sample", "--size", 60, 40, 10)
    probe = run("rebuild", box, "--cold")
    if probe.returncode:
        assert "Open CASCADE" in probe.stderr + probe.stdout
        assert "unsupported" in (probe.stderr + probe.stdout).lower()
        print("DRAFT_NO_KERNEL unsupported kernel")
        raise SystemExit(0)

    facts = json.loads(checked("inspect", box, "--json"))["result"]
    lines = checked("print-topology", box).splitlines()
    plane = facts["sketches"][0]["plane_id"]
    walls = []
    for line, description in zip(lines, lines[1:]):
        match = re.search(r"producer=(\S+) kind=face digest=(\w+) entities=1$", line)
        if match and " = curve " in description:
            walls.append({"kind": "face", "producer": match[1], "digest": match[2],
                          "selection": "one"})
    assert len(walls) == 4
    draft = "01970000-0000-7000-8000-000000000007"
    request = {"request_version": 1, "changes": [
        {"kind": "add_feature", "object": draft, "name": "Taper",
         "body": facts["bodies"][0]["body_id"],
         "feature": {"kind": "draft", "faces": walls, "plane": plane,
                     "angle": {"value": 5, "unit": "deg"}}}
    ]}
    path = root / "request.json"
    path.write_text(json.dumps(request))
    checked("edit", box, "--expect-version", facts["content_version"],
            "--request", path, "--output", case)
    row, = json.loads(checked("inspect", case, "--json"))["result"]["drafts"]
    assert row["feature_id"] == draft and row["face_count"] == 4
    assert row["plane"] == plane and not row["reversed"]
    assert row["display_value"] == 5 and row["display_unit"] == "deg"
    cold = json.loads(checked("rebuild", case, "--cold", "--json"))["result"]
    assert cold["drafts"] == [row]
    assert not cold["rebuild"]["failed"] and not cold["rebuild"]["skipped"]
    assert f"producer={draft} kind=face" in checked("print-topology", case)
    print("DRAFT_OK four tapered walls at 5 degrees")
```
