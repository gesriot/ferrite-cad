<!-- SPDX-License-Identifier: MIT -->
# Shell

Use Shell to make a hollow part with a uniform wall. For example, grow a
cover around an existing part or leave a sealed void inside a float.

## Direction and openings

Choose `inward` to keep the exterior dimensions. This is the default.
Choose `outward` to use the original surface as the inside of the wall.
The offset faces meet at sharp corners. Use Fillet to round them.

Select [named faces](cli.md#print-topology) for openings. Each face must
belong to one solid. Shell changes only the members with openings. Each
changed member must remain one valid solid.

For a closed cavity, supply `"faces": []`. The predecessor must contain
exactly one solid. Use [KeepSolids](keep-solids.md) first to select it
in a multi-solid Body. The result has an outer boundary and an inner one.

For a 40 × 30 × 20 mm box with a 2 mm outward wall and the top open,
the cover measures 44 × 34 × 22 mm. Closing the top increases the height
to 24 mm. In both cases the original box encloses the empty space.

## Names and support

A retained face keeps its name. With an outward wall a sketch supported
on that face stays in the same plane, now on the inside. Its offset face
on the outside has a new name produced by Shell.

If the opening face is trimmed to one rim, it keeps its name, just like a
face trimmed by a Cut. If the face disappears completely, its reference
no longer resolves in the Shell result. An edge shared by two openings can
also disappear. A newly failing dependent rejects the whole edit.

Fillet and Chamfer edges and Shell opening faces resolve in the immediate
predecessor (`previous`). A [face datum](datum-planes.md) and the
[sweep ends `up_to_face` and `up_to_vertex`](extrude-and-revolve.md#referenced-end-conditions)
resolve their references in the complete result of the stored support (`result`).
Inserting Shell after that support leaves the sketch plane or sweep end in
place. Shell affects the reference when the support is Shell itself or a
feature that consumes its result. Use `print-topology` on the Shell result
to find inner faces and edges for later operations such as a Fillet.

## Edit requests

Add a `shell` feature with `faces`, a positive length `thickness` and an
optional `direction`. In a versioned [edit](edit-transactions.md) request,
these two changes grow an existing wall outward and close its openings
in one step. Replace the object ID with the Shell's ID.

```json
{
  "request_version": 1,
  "changes": [
    {"kind": "set_shell_direction", "object": "01930000-0000-7000-8000-000000000001", "direction": "outward"},
    {"kind": "set_faces", "object": "01930000-0000-7000-8000-000000000001", "faces": []}
  ]
}
```

Use `set_faces` with references from the predecessor to reopen the wall.
[Draft](draft.md) still needs at least one face. Edit the wall thickness
with `set_expression` on the `shell_thickness` slot. Both `inspect --json`
and `rebuild --cold --json` list the direction and openings in `shells`.

## Refusals and repair

An unknown direction, a repeated face meaning, a reference of the wrong
kind or a nonpositive thickness refuses the edit. A missing or ambiguous
face fails resolution. The kernel can refuse an offset when walls meet,
a cavity collapses or the result is inverted. For example, opening the top
and side of a cylinder to leave just the bottom can invert an outward wall.
Use Extrude for a solid disk. A saved failure opens for repair. Reduce the
thickness, replace the openings or change direction, then rebuild.

Select the Body and choose **Shell…**. Choose **Inward** to keep the
outside dimensions or **Outward** to keep the inside dimensions. Leave the
face list empty for a closed cavity. To make an opening, click a face in the
viewport and choose **Add selected face**. Starting **Shell…** from a face
already lists that face. Enter the wall thickness and choose **Add shell**.

Choose **Edit Shell…** on the feature to switch direction, change the wall
thickness or edit the openings. **Remove face** on the last opening closes
the cavity. If the original face is hidden inside an outward wall, choose
**Roll back to here** on the preceding feature before editing the Shell.
Choose **Apply** to make all changes together and **Roll to end** to see
the final result.

## Executable recipe

Open the top of a 40 × 30 × 20 mm box with a 2 mm wall. The end-cap
derivation identifies the top in the predecessor's topology report.
The digest and producer in the request come from that document.

```python
# SHELL_RECIPE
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
    box, case = root / "box.fcad", root / "housing.fcad"
    checked("create", box, "--sample", "--size", 40, 30, 20)
    probe = run("rebuild", box, "--cold")
    if probe.returncode:
        assert "Open CASCADE" in probe.stderr + probe.stdout
        assert "unsupported" in (probe.stderr + probe.stdout).lower()
        print("SHELL_NO_KERNEL unsupported kernel")
        raise SystemExit(0)

    facts = json.loads(checked("inspect", box, "--json"))["result"]
    lines = checked("print-topology", box).splitlines()
    caps = []
    for line, description in zip(lines, lines[1:]):
        match = re.search(r"producer=(\S+) kind=face digest=(\w+) entities=1$", line)
        if match and "end cap, producer" in description:
            caps.append({"kind": "face", "producer": match[1], "digest": match[2],
                         "selection": "one"})
    assert len(caps) == 1
    shell = "01930000-0000-7000-8000-000000000001"
    request = {"request_version": 1, "changes": [
        {"kind": "add_feature", "object": shell, "name": "Housing",
         "body": facts["bodies"][0]["body_id"],
         "feature": {"kind": "shell", "faces": caps, "thickness": {"value": 2, "unit": "mm"}}}
    ]}
    path = root / "request.json"
    path.write_text(json.dumps(request))
    checked("edit", box, "--expect-version", facts["content_version"],
            "--request", path, "--output", case)
    report = json.loads(checked("inspect", case, "--json"))["result"]
    row, = report["shells"]
    assert row["display_value"] == 2 and row["display_unit"] == "mm"
    assert row["faces"][0]["digest"] == caps[0]["digest"]
    assert not report["rebuild"]["failed"] and not report["rebuild"]["skipped"]
    assert "11 named faces; inward wall thickness 2 mm on 1 face from 1 face reference" in checked(
        "rebuild", case, "--cold")
    assert f"producer={shell} kind=face" in checked("print-topology", case)
    print("SHELL_OK box, rim and inner face names")
```

## Outward wall and closed cavity recipe

Create a sealed cover around a sample box. Then switch the wall inward.
The second edit uses the version of the cover.

```python
# SHELL_OUTWARD_RECIPE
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

def inspect(path):
    return json.loads(checked("inspect", path, "--json"))["result"]

with tempfile.TemporaryDirectory() as work:
    root = Path(work)
    source = root / "box.fcad"
    checked("create", source, "--sample", "--size", 40, 30, 20)
    probe = run("rebuild", source, "--cold")
    if probe.returncode:
        assert "Open CASCADE" in probe.stderr + probe.stdout
        assert "unsupported" in (probe.stderr + probe.stdout).lower()
        print("SHELL_OUTWARD_NO_KERNEL unsupported kernel")
        raise SystemExit(0)

    shell = "01930000-0000-7000-8000-000000000001"
    body = inspect(source)["bodies"][0]["body_id"]
    add = {"kind": "add_feature", "object": shell, "body": body, "name": "Cover",
           "feature": {"kind": "shell", "faces": [], "direction": "outward",
                       "thickness": {"value": 2, "unit": "mm"}}}
    switch = {"kind": "set_shell_direction", "object": shell, "direction": "inward"}
    for direction, change in [("outward", add), ("inward", switch)]:
        request = root / "edit.json"
        request.write_text(json.dumps({"request_version": 1, "changes": [change]}))
        dest = root / (direction + ".fcad")
        checked("edit", source, "--expect-version", inspect(source)["content_version"],
                "--request", request, "--output", dest)
        row, = inspect(dest)["shells"]
        assert row["direction"] == direction and row["faces"] == []
        rebuilt = json.loads(checked("rebuild", dest, "--cold", "--json"))["result"]
        assert rebuilt["shells"] == [row]
        assert f"{direction} wall thickness 2 mm, closed" in checked("rebuild", dest, "--cold")
        source = dest
    print("SHELL_OUTWARD_OK closed cover in both directions")
```
