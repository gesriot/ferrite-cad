# Fillet and Chamfer

Select a named edge in the viewport. Choose **Fillet…** or **Chamfer…** in the
top bar or the edge menu. The edge is already in the list. For each additional
edge, select it and choose **Add selected edge**. Use **Remove edge** to drop
one from the list. Enter a radius for the fillet or a distance for the
chamfer, then choose **Add fillet** or **Add chamfer**. A stale scene or an
edge with several stored meanings cannot supply a reference. To change a saved
amount, select the feature and choose **Edit Fillet radius…** or
**Edit Chamfer distance…**.

## Name the edges

Run `ferritecad print-topology model.fcad` to find the producer, kind and digest. The
producer minted the name; the feature's predecessor supplies the result in which it
must resolve. This lets you round a pocket rim, an edge of a Revolve or a named edge
that another operation has modified. `one` requires exactly one surviving edge.
`all_descendants` asks for every surviving descendant. The optional diagnostic
reference ID identifies this use of the name.

In a [versioned edit](edit-transactions.md), add the feature to the desired Body:

```json
{"kind":"add_feature","object":"<new feature UUID>","body":"<Body UUID>","name":"Round edges",
 "feature":{"kind":"fillet","edges":[{"producer":"<minting feature UUID>","kind":"edge",
 "digest":"<64 hex digits>","selection":"one"}],"radius":{"value":2,"unit":"mm"}}}
```

For a chamfer use `kind: "chamfer"` and `distance`. Replace a saved edge set with
`set_edges` and its `object` and `edges` fields. To change the amount use
`set_expression` with slot `fillet_radius` or `chamfer_distance`.
`inspect --json` reports saved references and diagnostic UUIDs. `rebuild` reports
the amount and how many references and edges it resolved.

## Refusals and repair

Each edge must have a unique owning solid. Edges may come from different members of
one Body. A single operation builds them together and keeps the unaffected members.
An empty list, a non-edge reference, repeated meanings or an invalid amount refuse.
Radius and distance must be finite and positive. The kernel decides what fits and
checks that every requested edge generates a face and that all resulting solids are valid.

A deleted edge, a missing producer or an exact name that splits fails the feature. The
diagnosis names the consuming feature and the unresolved references. Supply a new named
edge or explicitly choose its descendants. An edit that makes a dependent fail leaves
the document at its accepted version. A saved document with a failed edge feature
can open for repair.

[Generative names](decisions/0007-generative-topological-naming.md) explains how names
survive operations. [Multi-solid results](decisions/0008-multibody-results.md) defines
membership and [KeepSolids](keep-solids.md) describes how to select pieces.

## Variable radius

A variable fillet can round a handle from 1 mm at one end of an edge to
3 mm at the other. The radius varies linearly with distance along the edge.
At one quarter of the length it is 1.5 mm, at the midpoint 2 mm and at
three quarters 2.5 mm. The named start vertex determines the direction.
Choosing the opposite vertex exchanges the two end contacts.

Use one open edge that forms a contour by itself. Both the edge and its start
vertex must resolve with selection `one` in the preceding result. In the
`fillet` object of an `add_feature` change, supply `radius` at the start and
include both `start` and `end_radius`. The latter accepts a length with a
unit or an expression such as `{"expression":"wall + 1 mm"}`. Omit both
fields for a constant radius.

To change the start or switch from a constant radius, send a [versioned
edit](edit-transactions.md) with this change.

```json
{"kind":"set_fillet_variable","object":"<Fillet UUID>",
 "variable":{"start":{"producer":"<producer UUID>","kind":"vertex",
                      "digest":"<64 hex digits>","selection":"one"},
             "end_radius":{"value":3,"unit":"mm"}}}
```

Set `variable` to `null` to keep the start radius along the entire edge.
Use `set_expression` with slot `fillet_radius` for the start and
`fillet_end_radius` for the other end. Both lengths must be positive.
While the radius varies, `set_edges` must still give one exact edge.
The generated face takes its name from that edge. The name survives
changes to the radii and a switch between constant and variable radius
when the same edge generates the face.

A closed rim, a tangent chain or a start outside the edge refuses the edit.
The kernel also checks the radius law and rejects a round clipped by a
face outside the endpoint neighbourhood. If an upstream edit removed the
saved vertex, use `print-topology` to find a surviving endpoint and replace
the start. Replace a missing edge in the same request if necessary.
`inspect --json` reports the saved values even when the feature fails.

### In the window

1. Select one edge and choose **Fillet…**. Enter the start radius and
   check **Variable radius**.
2. Click one endpoint in the viewport. The edge stays in the list. Choose
   **Use selected vertex** to assign the start radius there.
3. Enter **End radius** for the opposite end and choose **Add fillet**.

Use **Edit Fillet radius…** to change either radius. Clear **Variable radius**
to use the start radius along the whole edge. Choose **Apply radius** to
make all changes in one step. Edit saved formulas in **Parameters**.

The original corners usually disappear when the edge is rounded. To choose
a different start or convert a constant fillet, first choose **Roll back to
here** on the preceding feature. Edit the Fillet and pick the original
endpoint. After applying, choose **Roll to end** to view the result.

### Try a variable fillet

Set `FERRITECAD` to the CLI. On this box each vertex of an edge shares both
incident faces with it. The example uses those two face names to find a
start vertex and checks the result after a cold rebuild.

```python
# VARIABLE_FILLET_RECIPE
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

cli = os.environ["FERRITECAD"]


def call(*args):
    return subprocess.run([cli, *map(str, args)], text=True, capture_output=True)


def result(*args):
    p = call(*args, "--json")
    assert p.returncode == 0, (p.stdout, p.stderr)
    return json.loads(p.stdout)["result"]


def names(text, kind):
    pattern = rf"producer=([0-9a-f-]+) kind={kind} digest=([0-9a-f]{{64}}) entities=1\n([^\n]+)"
    for producer, digest, history in re.findall(pattern, text):
        inputs = re.search(r"incident-faces, inputs \[([^\]]+)\]", history)
        faces = set(re.findall(r"face ([0-9a-f]{64})", inputs[1]))
        yield {"producer": producer, "kind": kind, "digest": digest, "selection": "one"}, faces


with tempfile.TemporaryDirectory() as folder:
    root = Path(folder)
    box, rounded = root / "box.fcad", root / "round.fcad"
    result("create", box, "--sample", "--size", 60, 40, 10)
    probe = call("print-topology", box)
    if probe.returncode:
        reason = probe.stdout + probe.stderr
        assert "Open CASCADE" in reason and "unsupported" in reason.lower(), reason
        print("VARIABLE_FILLET_NO_KERNEL unsupported kernel")
        raise SystemExit(0)

    edge, sides = next(names(probe.stdout, "edge"))
    ends = [v for v, faces in names(probe.stdout, "vertex") if sides <= faces]
    assert len(sides) == 2 and len(ends) == 2
    facts = result("inspect", box)
    feature = {"kind": "fillet", "edges": [edge], "start": ends[0],
               "radius": {"value": 1, "unit": "mm"}, "end_radius": {"expression": "3 mm"}}
    change = {"kind": "add_feature", "object": "01980000-0000-7000-8000-000000000007",
              "body": facts["bodies"][0]["body_id"], "feature": feature}
    request = root / "edit.json"
    request.write_text(json.dumps({"request_version": 1, "changes": [change]}))
    result("edit", box, "--expect-version", facts["content_version"],
           "--request", request, "--output", rounded)
    cold = result("rebuild", rounded, "--cold")
    row = cold["fillets"][0]
    assert row["start"]["digest"] == ends[0]["digest"]
    assert row["expression"]["value"] == 1 and row["end_radius"]["expression"]["value"] == 3
    assert row == result("inspect", rounded)["fillets"][0]
    print("VARIABLE_FILLET_OK 1 mm to 3 mm")
```

## Executable recipe

Set `FERRITECAD` to the CLI. This example selects a plate's edges by identity, builds
both edge operations and checks a duplicate refusal and cold rebuilds.

```python
# NAMED_EDGES_RECIPE
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
import uuid

cli = os.environ["FERRITECAD"]
root = Path(tempfile.mkdtemp(prefix="named-edges-"))


def call(*args, code=0):
    result = subprocess.run([cli, *map(str, args)], capture_output=True, text=True)
    assert result.returncode == code, (args, result.stdout, result.stderr)
    return json.loads(result.stdout) if "--json" in args else result.stdout


def identity():
    raw = bytearray(int(time.time() * 1000).to_bytes(6, "big") + os.urandom(10))
    raw[6] = (raw[6] & 15) | 112
    raw[8] = (raw[8] & 63) | 128
    return str(uuid.UUID(bytes=bytes(raw)))


source = root / "plate.fcad"
call("create", source, "--sample", "--size", 60, 40, 10, "--json")
probe = subprocess.run([cli, "rebuild", str(source), "--cold"],
                       capture_output=True, text=True)
if probe.returncode:
    text = probe.stdout + probe.stderr
    assert "Open CASCADE" in text and "unsupported" in text.lower(), text
    print("NAMED_EDGES_NO_KERNEL unsupported kernel")
    raise SystemExit(0)
facts = call("inspect", source, "--json")["result"]
body = facts["bodies"][0]["body_id"]
text = call("print-topology", source)
edges = [{"producer": producer, "kind": "edge", "digest": digest, "selection": "one"}
         for producer, digest in re.findall(
             r"producer=([0-9a-f-]+) kind=edge digest=([0-9a-f]{64}) entities=1", text)]
assert len(edges) == 12, text


def edit(path, target, changes, code=0):
    version = call("inspect", path, "--json")["result"]["content_version"]
    request = root / "request.json"
    request.write_text(json.dumps({"request_version": 1, "changes": changes}))
    return call("edit", path, "--expect-version", version, "--request", request,
                "--output", target, "--json", code=code)


profile, addition = identity(), identity()
plane = facts["sketches"][0]["plane_id"]
points = [(70, 0), (80, 0), (80, 10), (70, 10)]
curves = []
for start, end in zip(points, points[1:] + points[:1]):
    curves.append({"id": identity(), "construction": False, "geometry": {
        "kind": "line", "start": {"x": {"value": start[0], "unit": "mm"},
                                  "y": {"value": start[1], "unit": "mm"}},
        "end": {"x": {"value": end[0], "unit": "mm"},
                "y": {"value": end[1], "unit": "mm"}}}})
pieces = root / "pieces.fcad"
edit(source, pieces, [
    {"kind": "add_sketch", "object": profile, "plane": plane,
     "curves": curves, "constraints": []},
    {"kind": "add_feature", "object": addition, "body": body, "feature": {
        "kind": "extrude", "profile": profile, "operation": "add", "reversed": False,
        "end_condition": {"kind": "blind", "distance": {"value": 10, "unit": "mm"}}}}])
set_edges = {digest: {"producer": producer, "kind": "edge", "digest": digest, "selection": "one"}
             for producer, digest in re.findall(
                 r"producer=([0-9a-f-]+) kind=edge digest=([0-9a-f]{64}) entities=1",
                 call("print-topology", pieces))}
assert len(set_edges) == 24

for source, edges, solids in [(source, edges, 1), (pieces, list(set_edges.values()), 2)]:
    for kind, amount in [("fillet", "radius"), ("chamfer", "distance")]:
        feature = identity()
        added = root / (kind + f"-{solids}.fcad")
        edit(source, added, [{"kind": "add_feature", "object": feature, "body": body,
                             "name": kind, "feature": {"kind": kind, "edges": edges,
                                                       amount: {"value": 0.5, "unit": "mm"}}}])
        results = call("inspect", added, "--json")["result"]["feature_results"]
        assert next(r["solid_count"] for r in results if r["feature_id"] == feature) == solids
        noun = "solid" if solids == 1 else "solids"
        assert f"feature {feature}; {solids} {noun}" in call("print-topology", added)
        reordered = root / (kind + f"-reordered-{solids}.fcad")
        edit(added, reordered, [{"kind": "set_edges", "object": feature,
                                "edges": list(reversed(edges))}])
        text = call("rebuild", reordered, "--cold")
        assert f"on {len(edges)} edges from {len(edges)} edge references" in text
        if solids == 1:
            one = root / (kind + "-one-edge.fcad")
            edit(added, one, [{"kind": "set_edges", "object": feature, "edges": edges[:1]}])
            assert "on 1 edge from 1 edge reference" in call("rebuild", one, "--cold")
        before = reordered.read_bytes()
        refused = root / (kind + f"-duplicate-{solids}.fcad")
        result = edit(reordered, refused, [{"kind": "set_edges", "object": feature,
                                           "edges": [edges[0], edges[0]]}], code=2)
        assert result["error"]["kind"] == "input", result
        assert reordered.read_bytes() == before and not refused.exists()
print("NAMED_EDGES_OK both operations, replacement and atomic duplicate refusal")
```
