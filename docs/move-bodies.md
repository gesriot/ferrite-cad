# Move and copy bodies

Use [edit](edit-transactions.md) to reposition a solid before a cut or
to make another part that follows its dimensions. A Move changes the
result at that point in history. It leaves earlier sketches and tool
positions alone. Select the moved result when projecting a moved edge
or supporting a new sketch on a moved face.

Move and Copy accept the result of any native Body operation. An imported
STEP scene has no Body history and cannot be moved or copied.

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
