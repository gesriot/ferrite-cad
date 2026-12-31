# Move and copy bodies

Use [edit](edit-transactions.md) to reposition a solid before a cut or
to make another part that follows its dimensions. A Move changes the
result at that point in history. It leaves earlier sketches and tool
positions alone. Select the moved result when projecting a moved edge
or supporting a new sketch on a moved face.

Move and Copy accept the result of any native Body operation. An imported
STEP scene has no Body history and cannot be moved or copied.

## In the window

Select a Body or some geometry on it and choose **Move…**.
For a second part, choose **Copy…** instead. A Body link
follows later edits, new operations and rollback. To stop at a particular
operation, select that operation in the tree before starting Copy or
while its form is open. Check the source and the explanation below it.

- **Translate** uses the model X, Y and Z axes. With Preview on, drag a
  letter at an arrow tip. The field and the mesh follow the pointer.
  Release to rebuild. Orbit to reach an axis pointing straight at you.
  A field with a formula keeps its link and has no drag handle.
- **Rotate** takes a straight edge or a sketch line. Hold Shift to pick
  a line under an edge. Positive angles follow the right-hand rule.
- **Align** takes two planes or flat faces. Pick **From**, then **To**.
  Click visible faces, plane outlines or plane names in the tree.
  Both origins, normals and X directions coincide. A face with a different
  origin may also move the part along the plane.

For example, to stand one block on another, start with a block extruded
up from the XY plane. Use its sketch plane as **From** and the upper
face of the other block as **To**. Both normals point up. Picking the
downward-facing bottom face instead would turn the block over.

A face or straight edge picked in Translate also starts Align or Rotate.
Type numbers in the units beside each field, parameter names or formulas
such as `pitch * 2`. **Apply** adds one Undo step. **Cancel** or Escape
discards the draft. To change a saved operation, select it in the tree
and choose **Edit Move…** or **Edit Copy…**. Click the field of a missing
reference, then pick a replacement independent of the edited operation.

## Scale a solid

Select a Body and choose **Scale…** next to Move. Drag the arrow or enter a
positive factor. **Uniform** keeps analytic planes and cylinders. **Per axis**
uses model X, Y and Z. Unequal factors can turn circles into ellipses, so an
operation that needs a circular edge may need a new reference.

Choose the origin, the centre of mass of the input solid, or a point. The
dimensions show the input size and the predicted size. A factor of `1.1` or
`110 %` enlarges each dimension by 10 %. For a mould, enable **Compensate for
shrinkage** and enter the loss. A loss of `1.5 %` gives a factor of
`1 / (1 – 0.015)`. A 60 mm length becomes approximately 60.914 mm.

Select the saved Scale step and choose **Edit Scale…** to change its
centre or factors. **Apply** adds one Undo step.

To add this step through the CLI, use the following feature in `add_feature`.

```json
{"kind":"scale","center":{"kind":"body"},"shrinkage":"1.5 %"}
```

Supply exactly one of `factor`, `factors` (three values) and `shrinkage`.
A factor may also be an expression such as `{"expression":"ratio"}`.
The centre can be `{"kind":"origin"}`, `{"kind":"body"}`,
`{"kind":"coordinates","xyz":{"x":5,"y":0,"z":2}}` in millimetres, or
`{"kind":"point","point":{"kind":"datum_point","object":"<point ID>"}}`.

Use the same scale definition as the `motion` in `set_motion` to revise a
saved feature. Inspection reports the evaluated factors. Later features
keep their original dimensions. Earlier features scale with the solid.

## Choose the source

For an existing Body, use `add_feature` with a `move_body` feature.
For a separate Body, use `add_body` with a `copy_body` feature.
Both take a `motion`. A copy also takes one `source`:

| Source | Editing the original |
| --- | --- |
| `{"body":"<Body ID>"}` | Follows the displayed end of the history, including rollback. A tool consumed by Combine is still available. |
| `{"feature":"<feature ID>"}` | Follows edits through this operation. Later operations in either history are independent. |

For example, to start a second bracket 30 mm higher, supply this feature
to `add_body`:

```json
{
  "kind": "copy_body",
  "source": {"body": "01980000-0000-7000-8000-00000000000a"},
  "motion": {
    "kind": "translate",
    "x": {"value": 0, "unit": "mm"},
    "y": {"value": 0, "unit": "mm"},
    "z": {"value": 30, "unit": "mm"}
  }
}
```

## Choose the motion

| Motion kind | Inputs |
| --- | --- |
| `scale` | A [centre and scale factors](#scale-a-solid). |
| `translate` | Model-space lengths `x`, `y`, `z`. |
| `rotate` | A straight sketch line or model edge in `axis` and a right-handed `angle`, for example `{"expression":"tilt + 5 deg"}`. |
| `align` | The origins, X directions and normals of the planes `from` and `to` coincide after the move. |

Use the [datum reference forms](datum-planes.md#edit-and-inspection) for
lines and planes. Replace the motion with `set_motion` and a copy link
with `set_copy_source`. Both take the feature ID in `object`. Edit
individual expressions in `move_x`, `move_y`, `move_z` or `move_angle`.
Read the definitions in `inspect --json` under `motions`.

For a model reference use the result's `feature_id` and the name's
`producer` from `rebuild --cold --json`. Moving an existing edge preserves
its producer. A copied edge belongs to the copy.
