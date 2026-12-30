# Pipe and spatial paths

For a bent tube enter its outside diameter, wall thickness and bend
radius. Set the thickness to zero for a rod. Each bend is tangent to
both straight runs. Use the radius of the centreline, greater than half
the outside diameter. Leave enough straight length on each side.

## Command line

This edit makes a hollow handrail with two bends in different planes.
Use it as the request to [edit](edit-transactions.md).

```json
{
  "request_version": 1,
  "changes": [{
    "kind": "add_body",
    "object": "01980000-0000-7000-8000-000000000002",
    "feature_object": "01980000-0000-7000-8000-000000000007",
    "feature": {
      "kind": "pipe",
      "section": {
        "kind": "round",
        "diameter": {"value": 4, "unit": "mm"},
        "thickness": {"value": 0.5, "unit": "mm"}
      },
      "path": {
        "kind": "points",
        "radius": {"value": 10, "unit": "mm"},
        "points": [
          {"xyz": [{"value":0,"unit":"mm"},{"value":0,"unit":"mm"},{"value":0,"unit":"mm"}]},
          {"xyz": [{"value":40,"unit":"mm"},{"value":0,"unit":"mm"},{"value":0,"unit":"mm"}]},
          {"xyz": [{"value":40,"unit":"mm"},{"value":40,"unit":"mm"},{"value":0,"unit":"mm"}]},
          {"xyz": [{"value":40,"unit":"mm"},{"value":40,"unit":"mm"},{"value":40,"unit":"mm"}]}
        ]
      }
    }
  }]
}
```

Use `add_feature` and operation `add` or `cut` to change an existing body.
For a spatial Sweep, use a section with kind `sketch` and the sketch ID
in `profile`. Draw one region perpendicular to the start tangent. The
section turns with each bend, without twisting about the path.

Use `closed: true` on the path for a frame. Supply each corner once.
Override `radius` on any point. Any length accepts a formula such as
`{"expression":"width / 2"}`. With an `anchor`, the coordinates are
offsets. The anchor uses the same point or model reference as a datum.
Select a vertex or a circular edge for its centre. For a tangent chain
use path kind `edges` with one model edge reference in `seed` and optional
`reversed`.

Use `inspect --json` to read the point IDs. Keep those IDs on the
surviving stations when using `set_pipe` with the operation ID in
`object` and the new `section` and `path`. Use `rebuild --cold --json`
to read `axis_length_mm` and `developed_length_mm` in `pipes`. The example
uses 80 mm of straight tube and 10π mm of bends.
