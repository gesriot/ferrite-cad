<!-- SPDX-License-Identifier: MIT -->
# Patterns and mirrors

Repeat an earlier operation to drill a row of holes, cut a bolt circle or
reflect a boss. To mirror a complete half of a part, use the whole Body as
the source. Each pattern occupies one step in the Body's history.

Select a solid Body, its geometry or a feature in its history. Choose **Pattern…**
or **Mirror…** on the **Model** tab. Select a feature in Model and choose
**Add selected feature**. Repeat in the order to apply the tools. Use
**Remove feature** beside a source to remove it, or choose **Whole body**
to copy the preceding result instead.

For **Linear**, choose **X**, **Y** or **Z** and enter the spacing in the displayed unit.
For a grid, enable **Second direction**. Choose a nonparallel row axis,
enter **Rows** and **Row spacing**, and use **Reverse rows** if needed.
For **Circular**, choose an axis through a point and enter the angle
in the displayed units. To use an edge instead, choose **Selected edge** and click the
edge in the viewport. Set **Count**, including
the original, and choose **Apply**. For a mirror, choose a datum plane
from the list and select **Apply**. With Rollback set, the new feature
follows the shown result.

Choose **Edit Pattern…** or **Edit Mirror…** to change a saved feature or
repair a failed one. **Saved: …** shows a custom direction from the file.
It stays in use until you choose another. Change formulas here or in **Parameters**.
Choose **Apply** to submit all edits in one Undo step. To change the kind
of transform, delete the feature and create a new one. **Save** writes the file.

## Sources

Use `{"kind":"features","features":["<Cut UUID>"]}` to repeat the **tool**
of an earlier [Extrude or Revolve](extrude-and-revolve.md) (Add, Cut or
Intersect), [Hole](holes.md), [Rib](extrude-and-revolve.md#rib-between-existing-walls)
or [Boss](holes.md#add-bosses-at-sketch-points).
Choose distinct features in the same Body. A Rib copies the web trimmed by
its original walls. Each copy must still meet the walls across its width.
A Boss copies every post, including its draft, root radius and optional bore.
Each copied centre needs support on the target body.
Each Hole repeats all its drill points and preserves the entrance and tip.
Fillet and Chamfer need result edges. Apply them to the rims after patterning. Each source applies
its own operation with all its copies at once. The next source acts on the
result of that operation. Source order matters.

The tool travels with its original extent. Through all and Up to next use
the material in front of the source **at its own history position**. A
Through all hole copied to a thicker part of the plate can stop inside it.
Changing the source profile or end condition changes every copy.

Use `{"kind":"body"}` to add copies of the entire preceding result. Touching
halves can fuse. All valid disconnected solids remain in the Body. Other
Bodies stay separate.

## Placement

Instance 0 is the original. The count includes it and must be an integer
from 2 to 1000. Choose one of the following transform objects.

**Linear.** The vector uses document coordinates. Its length does not affect
the step. Instance k moves k times the positive spacing along the unit
direction. Set `reversed` to move in the opposite direction.

```json
{"kind":"linear","direction":{"kind":"vector","x":1,"y":0,"z":0},
 "reversed":false,"count":5,"spacing":{"value":10,"unit":"mm"}}
```

For a grid, add a `second` object to the linear transform. Its direction is
a vector. The counts include the original column and row. The product must
be at most 1000. A Hole can place up to 1000 additional drills per source.
This example places four columns and three rows.

```json
{"kind":"linear","direction":{"kind":"vector","x":1,"y":0,"z":0},
 "reversed":false,"count":4,"spacing":{"value":16,"unit":"mm"},
 "second":{"direction":{"x":0,"y":1,"z":0},"reversed":false,
           "count":3,"spacing":{"value":0.5,"unit":"in"}}}
```

Use `set_pattern_second` with `object` and `second` to replace the row
settings. Supply `null` to return to a single row. The expression slots
are `pattern_row_count` and `pattern_row_spacing`. Widening a grid keeps
the names of copies at existing row and column coordinates.

**Circular.** Supply a point in millimetres and a nonzero direction. A full
turn places six instances at 60° intervals for a count of six. A shorter
span includes both endpoints, so six instances across 180° use a 36° step.
The angle must be positive and at most 360°. Reversing changes the sign of
each rotation.

```json
{"kind":"circular","axis":{"kind":"axis","origin":{"x":0,"y":0,"z":0},
 "direction":{"x":0,"y":0,"z":1}},"reversed":false,
 "count":6,"angle":{"value":360,"unit":"deg"}}
```

**Named edge.** Run [`ferritecad print-topology SOURCE`](cli.md#print-topology)
and find the intended edge in the result immediately before the pattern.
Read the derivation to identify the edge. Copy its producer UUID and digest
from a line with `kind=edge` and `entities=1`. Use the following object in
place of `direction` or `axis`. A straight edge supplies its line. For a
rotation, a circular edge also works and supplies the axis through its centre.
The stored curve determines the direction of a straight edge. Picking near
the other end gives the same direction. If the copies go the wrong way,
choose **Reversed** or set `reversed` to `true` in the CLI request.

```json
{"kind":"edge","reference":{"producer":"<producer UUID>","kind":"edge",
 "digest":"<digest>","selection":"one"}}
```

**Mirror.** Reflect once across an existing [datum plane](datum-planes.md).
To use a flat face, first create a datum on it. A mirror has no count, step
or reversal field.

```json
{"kind":"mirror","plane":{"kind":"datum","object":"<datum UUID>"}}
```

## Edits and repair

Use `add_feature` as in the recipe below. To drive the count and spacing
from [parameters](expressions.md), use `"count":{"expression":"n"}` and
`"spacing":{"expression":"pitch"}` with a scalar and a length. Angle
expressions work the same way. The following changes illustrate how to
edit an existing linear pattern. Substitute identifiers from your document.

```json
{"request_version":1,"changes":[
  {"kind":"set_pattern_source","object":"<pattern UUID>",
   "source":{"kind":"features","features":["<source UUID>"]}},
  {"kind":"set_pattern_geometry","object":"<pattern UUID>",
   "geometry":{"kind":"linear","direction":{"kind":"vector","x":0,"y":1,"z":0},
               "reversed":true}},
  {"kind":"set_expression","object":"<pattern UUID>",
   "slot":{"kind":"pattern_spacing"},"expression":"pitch"}
]}
```

Use the slots `pattern_count`, `pattern_spacing` and `pattern_angle` where
applicable. A geometry edit preserves expressions. Supply the saved kind
and the new direction or axis with `reversed`, or the new mirror plane.
To change kind, remove the feature and add its replacement.

A missing source, a suppressed source or an edge that no longer resolves
can prevent a rebuild. Each copy must contribute a face. If the report
names positions outside the plate, reduce the count or change the spacing.
A builder failure or invalid result also refuses the operation. An edit
that introduces a new failure leaves the previous version intact. Open an
existing failed pattern with `inspect --json`, read `patterns` and
`rebuild.failed`, then use [edit](edit-transactions.md) to repair it.

Overlapping holes can form a slot. Copies have distinct names by index.
When the history cannot distinguish parts of one source entity within one
copy, the parts share a name. Selection `one` refuses to choose. A later
Fillet can request all those edges with `all_descendants`. A direction or
axis still needs exactly one edge.

## Executable recipe

Create three separate boxes in one Body and check the placement, the cold
rebuild and the names of the second copy.

```python
# PATTERN_RECIPE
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

with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    source, output = root / "box.fcad", root / "row.fcad"
    checked("create", source, "--sample", "--size", 40, 30, 20)
    probe = run("rebuild", source, "--cold")
    if probe.returncode:
        assert "Open CASCADE" in probe.stderr + probe.stdout
        assert "unsupported" in (probe.stderr + probe.stdout).lower()
        print("PATTERN_NO_KERNEL unsupported kernel")
        raise SystemExit(0)

    facts = json.loads(checked("inspect", source, "--json"))["result"]
    pattern = "01960000-0000-7000-8000-000000000008"
    request = {"request_version": 1, "changes": [
        {"kind": "add_feature", "object": pattern, "name": "Row",
         "body": facts["bodies"][0]["body_id"],
         "feature": {"kind": "pattern", "source": {"kind": "body"},
                     "transform": {"kind": "linear", "reversed": False,
                                   "direction": {"kind": "vector", "x": 1, "y": 0, "z": 0},
                                   "count": 3, "spacing": {"value": 50, "unit": "mm"}}}}
    ]}
    path = root / "request.json"
    path.write_text(json.dumps(request))
    checked("edit", source, "--expect-version", facts["content_version"],
            "--request", path, "--output", output)
    report = json.loads(checked("inspect", output, "--json"))["result"]
    row, = report["patterns"]
    assert row["instances"] == 3 and row["display_value"] == 50
    assert row["source"] == {"kind": "body"}
    assert not report["rebuild"]["failed"] and not report["rebuild"]["skipped"]
    assert "3 instances, spacing 50 mm" in checked("rebuild", output, "--cold")
    assert f"instance 2, producer {pattern}" in checked("print-topology", output)
    print("PATTERN_OK whole Body, spacing and copy names")
```

## Along a curve

Choose **Along curve** and click a sketch line, arc, circle, ellipse or spline.
Hold Shift to prefer sketch geometry. A model edge follows the same tangent
chain as [Pipe](decisions/0061-space-path.md). **Reversed** starts from the
other end. The original stays put. Align it with the start of the path if
the centres should lie directly on the guide.

**Fill by count** distributes all positions over the guide. **Count + pitch**
places the requested number at a fixed interval. **Pitch to end** fits as
many as possible. Drag the pitch arrow to adjust the interval. **Start offset**
adds extra distance before the first copy. **Follow tangent** turns each copy
by the change in tangent since the start.

Click a marker to omit or restore that copy. The other copies keep their
station numbers. A closed curve never adds another copy at its seam.

The following edit transform places copies every 12 mm, leaving station 3 empty.

```json
{"kind":"along_curve","path":{"kind":"curve","sketch":"<sketch UUID>","curve":"<curve UUID>"},
 "spacing":{"value":12,"unit":"mm"},"offset":{"value":2,"unit":"mm"},
 "reversed":false,"tangent":true,"skipped":[3]}
```

Add `count` to limit the number of positions, or provide only `count` to
fill the guide. For linear and circular patterns use
`{"kind":"datum","object":"<axis UUID>"}` for the direction or axis.
