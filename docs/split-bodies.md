# Split a body

Use `split_body` in [edit](edit-transactions.md) to cut a Body with a
datum plane or the infinite plane of a flat face. The plane must pass
through material. Split refuses a plane that only touches a
face or edge and leaves the model unchanged.

Use a [plane reference](datum-planes.md#edit-and-inspection) in `plane`.
For a model face supply both the result feature and the persistent face
reference. Its normal determines which side is positive.

| `side` | Material retained |
| --- | --- |
| `both` | All parts in one Body, each with its own cut faces. |
| `positive` | The side the normal points towards. |
| `negative` | The opposite side. |

Use `set_split` with the Split feature in `object` and replacements for
both `plane` and `side`. Check `splits` in `inspect --json`.

## In the window

Select the Body and open **Bodies** → **Split…**. Select a datum plane
in Model, click its visible outline or pick a flat face. The face can
belong to another Body. Its supporting plane extends beyond its edges.

Choose **Both** to keep all pieces in the same history, **Positive** to
keep material along the normal or **Negative** to keep the opposite
side. With Preview on, the material to remove appears in translucent
orange. It has no selectable faces or edges of its own. Check the cut
before choosing **Apply**. **Cancel** or Escape leaves the Body intact.
To move the cut or change sides, use **Edit Split…** on the saved step.

## Box and lid in the window

1. Sketch a 20 × 10 mm rectangle on XY and extrude it 10 mm upward.
   Select the Body. Choose **Shell…**, leave the openings empty and apply
   a 1 mm inward wall.
2. Use **Plane…** → **Offset** to make a plane 7 mm above XY. Select
   the Shell operation in Model. Choose **Bodies** → **Copy…** and
   leave the three translations at zero. Check that the link follows
   the Shell operation. A link to the whole Body would follow the cut too.
3. Select the original Body in Model, choose **Bodies** → **Split…**,
   select the offset plane and keep **Negative**. Apply. The two bodies
   overlap, so hide the copy to inspect the open box.
4. Show the copy and hide the base. Split the copy with the same plane,
   keeping **Positive**. Apply. Choose **Bodies** → **Move…** on the
   copy and translate it 30 mm along Z. Show both and frame all.
5. The base spans Z = 0 to 7 mm and contains 536 mm³. The lid spans
   Z = 37 to 40 mm and contains 312 mm³. Their volumes add up to the
   original shell, 848 mm³.

## Make a box with a separate lid

Set `FERRITECAD` to the CLI executable. Hollow a 20 × 10 × 10 mm block
with 1 mm walls. [Copy](move-bodies.md) the Shell feature so that both
histories start from the closed box. Cut each at Z = 7 mm, then lift the
lid 30 mm. Editing Shell changes both parts. Linking the copy to the
entire Body here would feed the already cut base to the second Split.

```python
# SPLIT_RECIPE
import json
import os
from pathlib import Path
import subprocess
import tempfile

def uid(n):
    return f"01980000-0000-7000-8000-{n:012x}"

def run(*args):
    result = subprocess.run([os.environ["FERRITECAD"], *map(str, args), "--json"],
                            capture_output=True, text=True)
    return json.loads(result.stdout)

def mm(value):
    return {"value": value, "unit": "mm"}

def point(x, y):
    return {"x": mm(x), "y": mm(y)}

def datum(n, rows):
    return {"kind": "add_datum_plane", "object": uid(n),
            "plane": {"kind": "fixed", "placement": {"rows": rows}}}

def sketch(n, plane, curves):
    return {"kind": "add_sketch", "object": uid(n), "plane": uid(plane),
            "constraints": [], "curves": [
                {"id": uid(10*n+i), "construction": False, "geometry": g}
                for i, g in enumerate(curves)]}

with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    start, result = root / "start.fcad", root / "box.fcad"
    run("create", start)
    version = run("inspect", start)["result"]["content_version"]

    def shift(z):
        return {"kind": "translate", "x": mm(0), "y": mm(0), "z": mm(z)}

    def append(n, body, kind, **inputs):
        return {"kind": "add_feature", "object": uid(n), "body": uid(body),
                "feature": {"kind": kind, **inputs}}

    corners = [point(0,0), point(20,0), point(20,10), point(0,10)]
    cutter = {"kind": "plane", "object": uid(8)}
    changes = [
        datum(1, [[1,0,0,0], [0,1,0,0], [0,0,1,0]]),
        sketch(2, 1, [{"kind": "line", "start": p, "end": corners[(i+1)%4]}
                      for i, p in enumerate(corners)]),
        {"kind": "add_body", "object": uid(3), "name": "Base", "feature_object": uid(4),
         "feature": {"kind": "extrude", "profile": uid(2), "operation": "new_body",
                     "reversed": False, "end_condition": {"kind": "blind", "distance": mm(10)}}},
        append(5, 3, "shell", faces=[], thickness=mm(1), direction="inward"),
        {"kind": "add_body", "object": uid(6), "name": "Lid", "feature_object": uid(7),
         "feature": {"kind": "copy_body", "source": {"feature": uid(5)}, "motion": shift(0)}},
        datum(8, [[1,0,0,0], [0,1,0,0], [0,0,1,7]]),
        append(9, 3, "split_body", plane=cutter, side="negative"),
        append(10, 6, "split_body", plane=cutter, side="positive"),
        append(11, 6, "move_body", motion=shift(30)),
    ]
    request = root / "request.json"
    request.write_text(json.dumps({"request_version": 1, "changes": changes}))
    reply = run("edit", start, "--expect-version", version, "--request",
                request, "--output", result)
    if "error" in reply:
        assert reply["error"]["kind"] == "unsupported" and not result.exists(), reply
        print("SPLIT_NO_KERNEL unsupported kernel")
        raise SystemExit(0)
    info = run("inspect", result)["result"]
    cold = run("rebuild", result, "--cold")["result"]
    assert info["splits"] == cold["splits"] and len(info["splits"]) == 2
    parts = {b["body_id"]: b for b in cold["measurements"]["bodies"]}
    for part, volume, z in [(3, 536, [0, 7]), (6, 312, [37, 40])]:
        body = parts[uid(part)]
        assert abs(body["properties"]["volume"] - volume) < 1e-7
        heights = [e["properties"]["point"][2] for e in body["entities"]
                   if e["kind"] == "vertex"]
        assert [round(min(heights), 7), round(max(heights), 7)] == z
    print("SPLIT_OK base and lid, 30 mm apart")
```
