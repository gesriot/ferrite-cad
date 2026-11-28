# Diameter input through Radius

Open **Edit sketch…** and pick the circle. **Diameter** creates a Radius constraint. To change an existing radius, select its dimension, switch to **Diameter (Ø)**, enter the full diameter and press **Set**. A diameter of 17 mm gives a stored radius of 8.5 mm. **Finish** publishes the edit to this tab. [Sketch constraints and dimensions](sketch-mode.md#constraints-and-dimensions)

## Agent recipe (executable)

Needs the native `ferritecad` (OCCT and planegcs) in `FERRITECAD`; run it with
`python3 -I`. It prints `FCAD_31E_AGENT_RECIPE_OK` after its last assertion.

```python
# FCAD_31E_AGENT_RECIPE
import json, os, pathlib, subprocess, tempfile
cli = os.environ["FERRITECAD"]
root = pathlib.Path(tempfile.mkdtemp(prefix="ferrite-diameter-"))

def run(args, code=0):
    p = subprocess.run([cli, *args], capture_output=True, text=True)
    assert p.returncode == code, (args, p.returncode, p.stdout, p.stderr)
    return json.loads(p.stdout) if "--json" in args else p.stdout

def edit(source, remove, add, out, code=0):
    """One request v1 against the version this very inspect reported."""
    seen = run(["inspect", str(source), "--json"])["result"]
    (root / "request.json").write_text(
        json.dumps({"request_version": 1, "remove": remove, "add": add}))
    return run(["edit-sketch-constraints-copy", str(source),
                "--sketch", seen["sketches"][0]["sketch_id"],
                "--expect-version", seen["content_version"],
                "--request", str(root / "request.json"), "-o", str(out), "--json"], code)

# 1. A source, and the circle's UUID from discovery (a ring offers two, with roles).
(root / "create.json").write_text(json.dumps(
    {"schema_version": 1, "center_mm": [12.0, -7.0], "radius_mm": 10.0, "height_mm": 15.0}))
source = root / "cylinder.fcad"
assert run(["create-circle-extrude", str(root / "create.json"), "-o", str(source), "--json"])["ok"]
circle = run(["inspect", str(source), "--json"])["result"]["sketches"][0][
    "constraint_edit"]["circles"][0]["curve_id"]

# 2. A diameter is stored as the ordinary Radius D/2; the answer still says radius.
sized = root / "sized.fcad"
done = edit(source, [], [{"rule": "diameter", "curve_id": circle, "diameter_mm": 13.5}], sized)
added = done["result"]["added_constraints"][0]
assert added["rule"] == {"kind": "radius", "curve_id": circle, "radius": 6.75}, added
assert done["result"]["solve"]["degrees_of_freedom"] == 2  # a sized circle still moves

# 3. Strict: nothing is guessed, nothing is published.
for bad in ({"rule": "diameter", "curve_id": circle, "radius_mm": 6.75},
            {"rule": "diameter", "curve_id": circle, "diameter_mm": 13.5, "radius_mm": 6.75},
            {"rule": "diameter", "curve_id": circle},
            {"rule": "diameter", "curve_id": circle, "diameter_mm": 0},
            {"rule": "diameter", "curve_id": circle, "diameter_mm": "13.5"}):
    refused = edit(source, [], [bad], root / "never.fcad", code=2)
    assert refused["error"]["kind"] == "input", refused
assert not (root / "never.fcad").exists()

# 4. One circle, one Radius slot: another diameter (or a radius) is refused, and
#    replacing is the existing exact remove + add, in one request.
edit(sized, [], [{"rule": "diameter", "curve_id": circle, "diameter_mm": 9.0}],
     root / "never.fcad", code=2)
assert not (root / "never.fcad").exists()
wider = root / "wider.fcad"
edit(sized, [added["constraint_id"]],
     [{"rule": "diameter", "curve_id": circle, "diameter_mm": 17.0}], wider)
kept = run(["inspect", str(wider), "--json"])["result"]["sketches"][0][
    "constraint_edit"]["constraints"]
assert [c["rule"]["radius"] for c in kept] == [8.5]

# 5. A cold rebuild resolves every stored name on the solved cylinder.
rebuilt = run(["rebuild", str(wider), "--cold"])
assert "3 of 3 stored references resolved" in rebuilt, rebuilt
print("FCAD_31E_AGENT_RECIPE_OK")
```

[Original window exercise and measurements](https://github.com/gesriot/ferrite-cad/blob/433ce1d90b82153860a2db72076153694f1c79dc/docs/circle-diameter-input.md).
