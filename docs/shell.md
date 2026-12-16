<!-- SPDX-License-Identifier: MIT -->
# Shell

Shell hollows a solid inward. Select at least one [named face](cli.md#print-topology)
to open and enter a positive wall thickness. Within a multi-solid Body, each
selected face must belong to exactly one solid. Each affected member must
remain one valid solid of smaller volume. Other members keep their geometry.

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

Use `set_faces` to replace the openings in Shell or the faces to taper in
[Draft](draft.md). Edit the Shell thickness with
`set_expression` and the `shell_thickness` slot. A saved failed Shell opens
for repair. An empty list, a duplicate meaning or the wrong entity kind
refuses the edit. A missing or ambiguous face fails resolution. Open CASCADE
can also refuse a thickness that does not fit.

In the Model tree, choose **Shell…** on a Body showing a solid. Pick an opening
face in the viewport and choose **Add selected face**. Repeat for other openings,
or choose **Remove face** beside an entry. Enter the wall thickness in mm and
choose **Add shell**. With Rollback set, the Shell follows the shown feature.
Use **Edit Shell…** on a saved Shell to change its openings or thickness, then
choose **Apply**. A failed Shell opens here for repair. Change a thickness formula
in **Parameters**. Each accepted edit takes one Undo step. **Save** writes the file.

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
    assert "11 named faces; wall thickness 2 mm on 1 face from 1 face reference" in checked(
        "rebuild", case, "--cold")
    assert f"producer={shell} kind=face" in checked("print-topology", case)
    print("SHELL_OK box, rim and inner face names")
```
