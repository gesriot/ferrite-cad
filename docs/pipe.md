# Pipe and spatial paths

For a bent tube enter its outside diameter, wall thickness and bend
radius. Set the thickness to zero for a rod. Each bend is tangent to
both straight runs. Use the radius of the centreline, greater than half
the outside diameter. Leave enough straight length on each side.

## In the window

1. Open **Pipe…** beside **Sweep** on the Model ribbon. Choose **New body**,
   **Add** or **Cut**. For a spatial Sweep pick a sketch in the section list.
2. Set **Diameter**, **Wall** and **Bend**. **Add point** creates a row for
   absolute X, Y and Z. Click a model vertex, circular rim or sketch point
   to start a row of offsets. Hold Shift to prefer the sketch. A value in
   **R** overrides the common bend radius at that corner.
3. Select a row or a numbered point. Drag its coloured arrows to move it.
   The gold arrows change the diameter and bend radius. Click **+** on a
   segment or use **Insert** to split it. **Delete** removes the selected
   point. Switch on **Closed path** to join the ends.
4. For a path already on the part, switch to **Edge chain** and click one
   straight or circular edge. **Reverse** swaps the start and finish.
5. Check the axis and developed length. **Preview** controls the solid.
   Enter applies the operation, Escape cancels it and Space repeats the
   last command. Use **Edit Pipe…** in the model tree to revise the path.

On a drawing sheet, round pipes show their projected centreline and
outside diameter in the sheet units.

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
