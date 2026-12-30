# Keep pieces of a Body

A Body has one feature history. Its shown feature can contain several disconnected
solids. A Cut can split a part and an Add can leave a detached solid. The complete
result passes to the next feature. Use **Keep solid pieces** to retain particular members.

## Window interaction and export

Select a named face on the piece you want. In **Model** under **Bodies**, open **Keep solid pieces**. Choose **Keep
selected piece** on the Body to add a KeepSolids feature. On the existing feature
the same command replaces its selection. Choose **All** to restore the complete
predecessor result. If a saved witness fails, the tree names the feature and offending
reference. Use a surviving face or choose All to repair the feature.

The command requires a current scene and a face with a single stored meaning. The
accepted edit is one Undo step. **Save** writes the change to disk. The window draws
all retained members. STL exports all components of the selected Body in one file;
FBX uses the Body's identity for one geometry definition and occurrence. Neither
export assigns a separate model identity to each piece.

## Requests and refusals

Add the selection immediately after the operation that produces the pieces. A
splitting Cut and its selection may share one [transaction](edit-transactions.md).

```json
{"kind":"add_feature","object":"<new feature UUID>","body":"<Body UUID>",
 "feature":{"kind":"keep_solids","selection":{"kind":"all"}}}
```

Replace it by a set of faces with this change:

```json
{"kind":"set_keep_selection","object":"<KeepSolids UUID>",
 "selection":{"kind":"containing_faces","faces":[{"producer":"<minting feature UUID>",
 "kind":"face","digest":"<64 hex digits>","selection":"one"}]}}
```

Each witness resolves in the predecessor. `one` requires one surviving face.
`all_descendants` can select several faces if they all belong to the same solid.
Repeated witnesses select a solid once. Different witnesses retain the union of
their solids. To identify a piece individually, find an unambiguous face on it.
Coordinates, volumes and enumeration order do not identify pieces.

An empty witness list, wrong reference kind or missing predecessor refuses the
input. A vanished name or a family spanning several solids fails resolution.
Naming happens before selection and surviving faces keep their names. A later
merge or split must still resolve the stored reference. The complete result must
contain at least one valid solid, every member must have finite positive volume,
and no loose edges, faces or vertices may remain. The transaction refuses if it
would introduce any new failure, including in a downstream consumer.

`inspect --json` reports predecessor, selection, diagnostic reference IDs and built
solid counts. Text `inspect` and `rebuild` describe the selection. See
[the result and selection contract](decisions/0008-multibody-results.md).

## Executable recipe

Set `FERRITECAD` to the CLI. The example creates a detached cylinder, keeps the
original plate by a named cap, and checks cold rebuild, export and downstream editing.

```python
# KEEP_SOLIDS_RECIPE
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
import uuid

cli = os.environ["FERRITECAD"]
root = Path(tempfile.mkdtemp(prefix="keep-solids-"))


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


def edit(source, target, changes, code=0):
    version = call("inspect", source, "--json")["result"]["content_version"]
    request = root / "request.json"
    request.write_text(json.dumps({"request_version": 1, "changes": changes}))
    return call("edit", source, "--expect-version", version, "--request", request,
                "--output", target, "--json", code=code)


source = root / "plate.fcad"
call("create", source, "--sample", "--size", 60, 40, 10, "--json")
probe = subprocess.run([cli, "rebuild", str(source), "--cold"],
                       capture_output=True, text=True)
if probe.returncode:
    text = probe.stdout + probe.stderr
    assert "Open CASCADE" in text and "unsupported" in text.lower(), text
    print("KEEP_SOLIDS_NO_KERNEL unsupported kernel")
    raise SystemExit(0)
facts = call("inspect", source, "--json")["result"]
body = facts["bodies"][0]["body_id"]
base = facts["features"][0]["feature_id"]
plane = facts["features"][0]["profile_sketch_id"]
plane = next(s["plane_id"] for s in facts["sketches"] if s["sketch_id"] == plane)
lines = call("print-topology", source).splitlines()
witnesses = []
for line, detail in zip(lines, lines[1:]):
    match = re.search(rf"producer={base} kind=face digest=([0-9a-f]{{64}}) entities=1", line)
    if match and "end cap, producer" in detail:
        witnesses.append({"producer": base, "kind": "face", "digest": match[1],
                          "selection": "one"})
assert len(witnesses) == 1, witnesses
profile, addition, keep = identity(), identity(), identity()
all_pieces = root / "all.fcad"
edit(source, all_pieces, [
    {"kind": "add_sketch", "object": profile, "plane": plane, "constraints": [],
     "curves": [{"id": identity(), "construction": False, "geometry": {
         "kind": "circle", "center": {"x": mm(75), "y": mm(20)}, "radius": mm(3)}}]},
    {"kind": "add_feature", "object": addition, "body": body, "feature": {
        "kind": "extrude", "profile": profile, "operation": "add", "reversed": False,
        "end_condition": {"kind": "blind", "distance": mm(10)}}},
    {"kind": "add_feature", "object": keep, "body": body,
     "feature": {"kind": "keep_solids", "selection": {"kind": "all"}}}])


def count(path):
    facts = call("inspect", path, "--json")["result"]
    return next(r["solid_count"] for r in facts["feature_results"] if r["feature_id"] == keep)


assert count(all_pieces) == 2
# One Body exports every component to each file, without a component selector.
for command, suffix in [("export-fbx", "fbx"), ("export-stl", "stl")]:
    target = root / ("all-pieces." + suffix)
    call(command, all_pieces, "--output", target, "--json")
    assert target.is_file() and target.stat().st_size > 84
# A later edge edit consumes the set without requiring a piece selection first.
plate_edges = {digest: {"producer": producer, "kind": "edge", "digest": digest, "selection": "one"}
               for producer, digest in re.findall(
                   rf"producer=({base}) kind=edge digest=([0-9a-f]{{64}}) entities=1",
                   call("print-topology", all_pieces))}
assert len(plate_edges) == 12
rounded = root / "rounded.fcad"
rounding = identity()
edit(all_pieces, rounded, [{"kind": "add_feature", "object": rounding, "body": body,
                          "feature": {"kind": "fillet", "edges": list(plate_edges.values()),
                                      "radius": mm(0.5)}}])
results = call("inspect", rounded, "--json")["result"]["feature_results"]
assert next(r["solid_count"] for r in results if r["feature_id"] == rounding) == 2
all_pieces = rounded
selected = root / "selected.fcad"
edit(all_pieces, selected, [{"kind": "set_keep_selection", "object": keep,
                            "selection": {"kind": "containing_faces", "faces": witnesses}}])
assert count(selected) == 1
call("rebuild", selected, "--cold")
before = selected.read_bytes()
refused = root / "refused.fcad"
error = edit(selected, refused, [{"kind": "set_keep_selection", "object": keep,
                                 "selection": {"kind": "containing_faces", "faces": []}}], code=2)
assert error["error"]["kind"] == "input"
assert selected.read_bytes() == before and not refused.exists()
print("KEEP_SOLIDS_OK complete set, named selection, cold rebuild and atomic refusal")
```
