# Combine bodies

Use **Combine** when a part already exists as a separate Body. For
example, model a punch once, then cut several plates with it. Editing the
punch updates every cut. Use the window or the [CLI](cli.md).

## Combine in the window

1. Choose **Bodies** → **Combine…**. Click the target in the view, the Model tree or
   the form list. A selected body starts as the target. Click **Target**
   to choose another one. The blue outline marks the target.
2. Under **Tools**, click one or more bodies the same way. The numbered
   list follows your clicks. Point to a row to highlight the body in
   white. Click a tool again to remove it. The orange outlines show the
   remaining tools, even when Preview has removed their material.
3. Choose **Add**, **Cut** or **Intersect**. For example, use **Cut** with
   the plate as target and the punch as tool. Check **Keep tools** if
   you also want the punch as a separate solid.
4. Check **Preview**. If a cut misses the plate, remove the misplaced
   punch and choose another. Choose **Apply** to commit the whole change.
   **Undo** reverses it in one step. **Cancel** leaves the document alone.

A consumed body in Model lists the operations that use it. Select the
body and follow a **Consumed by** link. Right-click the operation and
choose **Edit Combine…**. The target belongs to this history. Pick the original tools in the view to remove them, or choose
other bodies to add. Changing the tool order leaves the result and its
geometry names unchanged.

Expand the tool's own history to edit its dimensions. For example, edit
the punch extrusion to change the depth of the cut. When editing Shell,
Draft, Fillet or Pattern on a consumed tool, pick on the tool before that
feature. The window temporarily hides every body built from it. Apply
rebuilds all dependent operations.

## Choose a target and tools

Append `add_feature` to a Body that already has a solid. Set the feature
`kind` to `combine` and put one or more **Body IDs** in `tools`. Use the
IDs of native Bodies, including Bodies with several solids. STEP imports
cannot act as tools directly. Each tool contributes its shown result,
so rolling it back also changes what the target receives.

| `operation` | Result |
| --- | --- |
| `add` | The union of the target and all tools. |
| `cut` | Material in the target outside every tool. |
| `intersect` | Material in the target inside at least one tool. |

A cut that removes no material and an empty result both fail. If a cut
separates the part, use KeepSolids to select the pieces to keep.
Each tool must be distinct from the target and the other tools. Check
the dependency direction, including face attachments. A plate cannot
use a punch that itself depends on the finished plate.

## Show the tools or change the operation

By default Combine consumes the tools. Their histories stay in the tree,
but only the result is displayed and exported. Set `keep_tools` to
`true` to retain separate tool solids. When a tool is shared, every
active Combine using it must keep it for it to appear. Suppressing
Combine or rolling the target back before it releases that use.

Use the Combine **feature ID** as `object` in any of these edits.

| Change | Field |
| --- | --- |
| `set_combine_tools` | `tools` replaces the complete list of Body IDs. |
| `set_operation` | `operation` selects `add`, `cut` or `intersect`. |
| `set_keep_tools` | `keep_tools` selects `true` or `false`. |

Read `combines` in [inspect or cold rebuild JSON](cli-json-v1.md).
The `bodies` list in inspect excludes consumed tools. Look up their IDs
in the object inventory. Deleting a tool requires removing the dependent
operations too. **Delete with dependents** lists them before removal.

## Executable recipe

Set `FERRITECAD` to the CLI executable. Two 10 mm cubes overlap by 5 mm.
Adding them leaves one visible solid measuring 15 × 10 × 10 mm.

```python
# COMBINE_RECIPE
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
    start, result = root / "start.fcad", root / "joint.fcad"
    run("create", start)
    version = run("inspect", start)["result"]["content_version"]
    changes = [datum(1, [[1,0,0,0], [0,1,0,0], [0,0,1,0]])]
    for n, x in [(2, 0), (3, 5)]:
        corners = [point(x,0), point(x+10,0), point(x+10,10), point(x,10)]
        changes.append(sketch(n, 1, [
            {"kind": "line", "start": p, "end": corners[(i+1) % 4]}
            for i, p in enumerate(corners)]))
        changes.append({
            "kind": "add_body", "object": uid(n+2), "feature_object": uid(n+4),
            "feature": {"kind": "extrude", "profile": uid(n), "operation": "new_body",
                        "reversed": False,
                        "end_condition": {"kind": "blind", "distance": mm(10)}}})
    changes.append({
        "kind": "add_feature", "body": uid(4), "object": uid(8), "name": "Joint",
        "feature": {"kind": "combine", "tools": [uid(5)],
                    "operation": "add", "keep_tools": False}})
    request = root / "request.json"
    request.write_text(json.dumps({"request_version": 1, "changes": changes}))
    reply = run("edit", start, "--expect-version", version, "--request",
                request, "--output", result)
    if "error" in reply:
        assert reply["error"]["kind"] == "unsupported" and not result.exists(), reply
        print("COMBINE_NO_KERNEL unsupported kernel")
        raise SystemExit(0)
    info = run("inspect", result)["result"]
    assert [b["body_id"] for b in info["bodies"]] == [uid(4)]
    joint, = info["combines"]
    assert joint["feature_id"] == uid(8) and joint["tools"] == [uid(5)]
    cold = run("rebuild", result, "--cold")["result"]
    assert cold["combines"] == [joint] and not cold["rebuild"]["failed"]
    print("COMBINE_OK one visible Body")
```
