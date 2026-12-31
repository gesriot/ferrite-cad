# Model edit transactions

Use **Finish** in a viewport sketch or **Apply** in a sweep form to publish one
edit to the open document. The session validates the complete candidate, rebuilds
affected objects, then publishes the accepted version and scene together. Undo
and Redo restore whole accepted versions. Use **Save** to write the document.
A rejected candidate leaves the accepted drawing and document untouched.

The CLI uses the same modelling transaction to create a new file:

```sh
ferritecad inspect source.fcad --json
ferritecad edit source.fcad --expect-version HASH --request changes.json -o edited.fcad --json
```

Take `HASH` from `result.content_version` and the identities from that inspection.
`sketches` lists the stored curves, construction flags and constraint UUIDs.
The feature and Body rows identify their profile, predecessor, history, references
and expression slots. An inspected stored value is a starting guess when the sketch
has constraints. Use `rebuild --cold` to see what actually builds.

## Request and publication

The envelope is `{"request_version":1,"changes":[...]}`. Every change has a `kind`.
Explicit additions use caller-supplied UUIDv7 identities. Curve tools allocate
identities for their new pieces and constraints. A later
change can use an object created earlier in the same request. All lengths and angles
in a numeric request carry units; the model uses mm and rad internally.

The candidate must satisfy stored structure, graph dependencies, expression dimensions
and rebuild rules. An occupied ID, a missing input, a wrong object type, a cycle or an
unresolved consumed reference can reject the whole request. The rebuild reports each
newly failed or skipped consumer and why. A saved document with existing failures
can be opened for repair. The CLI checks the source version and never overwrites
either the source or an existing destination. A successful copy retains document
and surviving object identities. Its result reports destination, document ID,
content version and rebuild. See [session publication](decisions/0005-document-session.md),
[modelling invariants](decisions/0006-generic-modelling-core.md) and
[live evaluation](decisions/0010-live-evaluated-model.md).

If an edit would break a rebuild, read the operation name and value first.
For example, a failed fillet can suggest trying a smaller radius. **Also not
built** lists the objects blocked by the failure. Expand **Details** in the
window for object IDs and the original diagnostics. The CLI prints them below
the summary and returns them in [JSON errors](cli-json-v1.md#errors).

## Drawing curves

Use [projected edges](projected-edges.md) for `add_projection`,
`replace_projection` and `detach_projection`. Use `remove_curve` to
delete a projection.

`add_sketch` takes a plane, curve list and constraint list. `add_curve` appends
one curve in the same representation. `set_curve_geometry` changes coordinates.
Curve geometry keeps its kind. `set_construction` switches the saved flag and
`remove_curve` takes the exact curve UUID. Repeated writes to a curve or slot
take their final value. Setting a construction or suppression flag to the saved
value adds no content change.

For a `spline`, send `closed` and the ordered `points` in the geometry.
Each point has an `id` and an `at` with lengths `x` and `y`. For example,
one point may be written as

```json
{"id":"<point UUID>","at":{"x":{"value":2,"unit":"mm"},"y":{"value":4,"unit":"mm"}}}
```

To insert, move or remove points, send the complete new array with
`set_curve_geometry`. Keep each surviving point's UUID. A closed curve
needs three distinct points. Leave out the repeated first point. See
[ADR 0037](decisions/0037-sketch-splines.md) for the exact interpolation.

For example, put these four changes into an existing empty sketch. The stored
directions and order need not follow the loop. Substitute five UUIDs.

```json
{"request_version":1,"changes":[
  {"kind":"add_curve","sketch":"<sketch>","curve":{"id":"<bottom>","construction":false,"geometry":{"kind":"line","start":{"x":{"value":0,"unit":"mm"},"y":{"value":0,"unit":"mm"}},"end":{"x":{"value":10,"unit":"mm"},"y":{"value":0,"unit":"mm"}}}}},
  {"kind":"add_curve","sketch":"<sketch>","curve":{"id":"<top>","construction":false,"geometry":{"kind":"line","start":{"x":{"value":0,"unit":"mm"},"y":{"value":8,"unit":"mm"}},"end":{"x":{"value":10,"unit":"mm"},"y":{"value":8,"unit":"mm"}}}}},
  {"kind":"add_curve","sketch":"<sketch>","curve":{"id":"<right>","construction":false,"geometry":{"kind":"line","start":{"x":{"value":10,"unit":"mm"},"y":{"value":8,"unit":"mm"}},"end":{"x":{"value":10,"unit":"mm"},"y":{"value":0,"unit":"mm"}}}}},
  {"kind":"add_curve","sketch":"<sketch>","curve":{"id":"<left>","construction":false,"geometry":{"kind":"line","start":{"x":{"value":0,"unit":"mm"},"y":{"value":0,"unit":"mm"}},"end":{"x":{"value":0,"unit":"mm"},"y":{"value":8,"unit":"mm"}}}}}
]}
```

Use `add_constraint` and `remove_constraint` for [sketch rules](sketch-constraints.md#rules-and-cli-fields).
The entire sketch is validated after applying the ordered changes. Removing a referenced
curve requires removing its constraint in the same request, in either order. You may
remove a curve and add a replacement with the same identity in one request. Main curves
that no longer form a profile fail a consuming sweep. You can open or empty an
unconsumed drawing. See [sketch mode](sketch-mode.md#drawing-and-profile).

### Trim and extend

Pick a point on the solved drawing in sketch coordinates. For example, a line
from (0, 0) to (12, 0) crosses guides at x = 3 and x = 8. This request removes
the middle 5 mm. Supply the sketch and line UUIDs from inspection.

```json
{"request_version":1,"changes":[
  {"kind":"trim_curve","sketch":"<sketch>","curve":"<line>","point":{"x":{"value":5,"unit":"mm"},"y":{"value":0,"unit":"mm"}}}
]}
```

The retained piece from x = 0 to x = 3 keeps the original UUID. The piece
from x = 8 to x = 12 gets a new UUID. A pick before the first crossing or
after the last removes just the end portion. A curve bounded at both ends
can disappear entirely. A circle needs two distinct intersections. Its
remaining arc keeps the circle UUID. Splitting an arc preserves its direction.

To continue a line or arc, choose its `start` or `end`.

```json
{"request_version":1,"changes":[
  {"kind":"extend_curve","sketch":"<sketch>","curve":"<line>","end":"end"}
]}
```

The selected end travels to the nearest intersection ahead, retaining the
curve UUID. Targets include construction geometry. Only the drawn extent
of each target counts. A tangent contact counts once. A missing crossing,
an unsupported curve, a pick off the curve or a pick on a crossing rejects
the request.

Each new end gets a [point-on-curve rule](sketch-constraints.md#rules-and-cli-fields)
or a coincidence if it meets another endpoint. Rules on surviving points
follow their pieces. Curves that lose a rule keep their [last visible
coordinates](decisions/0032-trim-and-extend.md). An unsolved sketch cannot
be trimmed or extended. The result lists each operation under `curve_edits`
with removed rules, written curves and the sketch's degrees of freedom
before and after. Removed rules keep their original labels. Written curves
use their labels after the operation. Both lists include IDs for subsequent
edits. Undo restores the whole request in one step.

### Round or bevel a corner

Name two meeting ends on different lines or arcs. Both changes keep the
side IDs. The first two entries below share one **new** length parameter.
Omit `parameter` to give an arc its own numeric radius. For a chamfer,
`distance` applies to `a` and `second` to `b`. Omit `second` to use
the first distance on both sides. Use positive lengths with units.

```json
{"request_version":1,"changes":[
  {"kind":"fillet_corner","sketch":"<sketch>",
   "a":{"curve":"<bottom>","at":"end"},"b":{"curve":"<right>","at":"start"},
   "radius":{"value":5,"unit":"mm"},"parameter":"Fillet1"},
  {"kind":"fillet_corner","sketch":"<sketch>",
   "a":{"curve":"<right>","at":"end"},"b":{"curve":"<top>","at":"start"},
   "radius":{"value":5,"unit":"mm"},"parameter":"Fillet1"},
  {"kind":"chamfer_corner","sketch":"<sketch>",
   "a":{"curve":"<top>","at":"end"},"b":{"curve":"<left>","at":"start"},
   "distance":{"value":0.125,"unit":"in"},"second":{"value":2,"unit":"mm"}}
]}
```

With PlaneGCS, dimensions follow the virtual vertex and the response lists
any removed joint in `curve_edits`. Without it, only unconstrained drawings
can be edited and the result has no rules or parameters.

### Mirror sketch curves

Supply one or more curve IDs from the drawing and a different straight
line as the axis. The line can be a construction line or a projection.
Copies follow drawing order and keep the source construction flags.
Use `curve_edits` to find their new IDs, including construction guides.

```json
{"request_version":1,"changes":[
  {"kind":"mirror_curves","sketch":"<sketch>",
   "curves":["<line>","<arc>","<circle>","<spline>"],"axis":"<axis line>"}
]}
```

A point or line on the axis and a circle centred on it need no copy.
At least one selected curve must produce a copy. PlaneGCS keeps the
[reflected points linked](decisions/0047-sketch-corners-and-mirror.md).
Without a solver, an unconstrained drawing gets coordinates only.

### Offset a chain

Choose one connected set of lines and arcs, or one circle. Supply each
curve UUID once. Curves can appear in any order. For a closed loop choose
`inward` or `outward`. For an open chain use `left` or `right` looking from
start to end of the first listed curve. The positive distance needs a unit.

```json
{"request_version":1,"changes":[
  {"kind":"offset_curves","sketch":"<sketch>",
   "curves":["<bottom>","<right>","<top>","<left>"],
   "distance":{"value":5,"unit":"mm"},"side":"inward"}
]}
```

On a 40 × 30 mm rectangle the new loop measures 30 × 20 mm. Extrude
the region between the loops by 5 mm for a wall of 3000 mm³. Choosing
`outward` gives a 50 × 40 mm loop and a wall of 4000 mm³.

To drive the wall with one length, include `"keep_distance":"Wall"` in
`offset_curves`. This creates a length parameter named `Wall` with the given
distance. Choose an unused name. Find its ID with `inspect --json` and use
`set_parameter` to change the thickness. A 3 mm inward offset on the same
rectangle gives a wall volume of 1920 mm³. Omitting `keep_distance` leaves
the spacing free. The `distance` of a `point_line_distance` or
`radius_difference` rule also accepts `{"expression":"Wall"}` in an edit.

Offset appends the copy in chain order, retaining construction flags.
The first listed curve identifies the operation in `curve_edits`.
`written_curves` contains the new IDs and labels. Existing curves and rules
stay unchanged. The [new rules](sketch-constraints.md#offset-copies)
require a sketch solver. A branch, gap, collapsed curve, self-intersection
or change of shape during the solve rejects the request as a whole.

## Slots and regular polygons

Each change expands to ordinary curves and constraints in the same transaction.
Use the sketch ID from inspect. Lengths carry units. The following changes create
a slot of width 4 mm and a hexagon with 10 mm between opposite sides.

```json
{"request_version":1,"changes":[
  {"kind":"add_slot","sketch":"<sketch>",
   "first":{"x":{"value":0,"unit":"mm"},"y":{"value":0,"unit":"mm"}},
   "second":{"x":{"value":6,"unit":"mm"},"y":{"value":8,"unit":"mm"}},
   "width":{"value":4,"unit":"mm"}},
  {"kind":"add_polygon","sketch":"<sketch>","sides":6,"circumscribed":true,
   "center":{"x":{"value":25,"unit":"mm"},"y":{"value":0,"unit":"mm"}},
   "point":{"x":{"value":30,"unit":"mm"},"y":{"value":0,"unit":"mm"}}}
]}
```

The slot has four tangent joints and parallel sides. Its dimensions are the
centre distance and full width. A polygon needs 3 to 255 sides.
With `circumscribed: true`, `point` locates a side midpoint. With
`circumscribed: false`, it locates a vertex. Equal chords on one construction
circle keep the sides regular. Inspect the result for the new rule IDs.
Use the distance slot for either slot dimension or the centre-to-side
distance, and the radius slot for the inscribed polygon.
A build without the solver adds only the outline, as in the sketch window.

## Features and named inputs

| Edit | Inputs and result |
| --- | --- |
| [STEP part](step-bodies.md) | Use `add_step` with a new `object`, `file`, optional `name` and optional `as_bodies`. Use `make_step_bodies` with an existing import `object` for all remaining usable parts. `add_body` with a `step_body` feature takes a saved `import` object and `occurrence`. `replace_step` takes the source object in `object` and reads the new `file` once for the transaction. |
| [Extrude or Revolve](extrude-and-revolve.md#cli-edits) | `add_body` takes `object`, `feature_object`, optional names and a NewBody feature. `add_feature` adds to the Body's shown result. `set_regions` selects outer boundaries. Operation, direction, axis and end/extent changes retain the feature UUID. |
| [Split bodies](split-bodies.md) | Append `split_body` to a Body. Change the cutting plane and side with `set_split`. |
| [Move and copy](move-bodies.md) | Append `move_body` or begin a Body with `copy_body`. Replace placement with `set_motion` and relink a copy with `set_copy_source`. |
| [Combine](combine-bodies.md) | Append a Boolean with Body IDs in `tools`. Use `set_combine_tools`, `set_operation` and `set_keep_tools` on its feature ID. |
| [Sweep](sweep-path.md) | Move one `profile` along a `path`. Use `set_sweep_profile`, `set_sweep_path`, `set_reversed` and `set_operation`. |
| [Helix](helix.md#edit-requests) | Sweep one `profile` about an `axis` with `pitch` and `turns`. Use `set_helix_axis`, `set_helix_handedness`, `set_reversed`, `set_operation` or `set_expression` on `helix_pitch` and `helix_turns`. |
| [Loft](loft.md#edit-requests) | Pass `profiles` in section order, optional `ruled` and `operation` in `add_body` or `add_feature`. Use `set_loft_profiles`, `set_loft_ruled` and `set_operation` to edit the saved feature. |
| [Edge operations](fillets-and-chamfers.md#name-the-edges) | Fillet and Chamfer take named edges. `set_edges` replaces the list. A reference contains producer, kind, digest, selection and an optional diagnostic ID; without it the CLI assigns one. |
| [Variable fillet](fillets-and-chamfers.md#variable-radius) | Supply both `start` and `end_radius` with a single exact edge. Use `set_fillet_variable` with `variable` holding this pair or `null` for constant radius. Edit the lengths with `fillet_radius` and `fillet_end_radius`. |
| [Patterns and mirrors](patterns.md) | Repeat earlier feature tools or the preceding Body result. Use `set_pattern_source`, `set_pattern_geometry` and the `pattern_count`, `pattern_spacing` and `pattern_angle` expression slots. |
| [Holes](holes.md#edit-requests) | Cut a common profile at sketch points. Use `set_hole_extent`, `set_hole_head`, `set_hole_direction` and the six hole expression slots. |
| [Delete faces](#delete-faces) | Remove a set of faces together and extend their neighbours. Replace the selection with `set_faces`. |
| [Move faces](#move-faces) | Offset named planes or cylinders. Use `set_faces` and the `move_faces_distance` length slot. |
| [Draft](draft.md#edit-requests) | Taper named faces with one angle. Use `set_faces`, `set_draft_plane`, `set_draft_direction` and the `draft_angle` expression slot. |
| [Shell](shell.md) | Use `direction` (`inward` by default or `outward`) on creation and `set_shell_direction` to change it. `set_faces` replaces the openings (empty for a closed cavity in one solid) and `set_expression` on `shell_thickness` changes the wall thickness. |
| [Datum planes](datum-planes.md#edit-and-inspection) | `add_datum_plane` supplies a fixed, offset, face, angle, points, midplane or normal definition. `set_datum_plane` replaces the definition. Edit an angle with `datum_angle`. `set_datum_face` changes the witness on its support; the `datum_offset` expression slot changes its offset. |
| [KeepSolids](keep-solids.md#requests-and-refusals) | Append a selection feature or replace its selection with `set_keep_selection`. Select all pieces or the union identified by named faces in the predecessor. |
| [Assemblies](assemblies.md#cli-edits) | Manage components, instances and tree-structured mates with `rename_assembly`, `remove_assembly`, `add_component`, `update_component`, `remove_component`, `add_instance`, `move_instance`, `remove_instance`, `add_mate`, `update_mate` and `remove_mate`. |
| [Named parameters](expressions.md#cli-and-refusals) | `add_parameter`, `set_parameter`, `rename_parameter` and `set_expression` can share a batch with curve or feature changes. Dependencies and evaluated values advance together. |

For example, reduce a fillet radius and resize its input profile in one request if
changing only the profile would invalidate the fillet. The kernel decides what fits.
References must resolve against the consumed result; the transaction never picks a
nearby edge or face. Lost or ambiguous consumed names identify their consumers.

### Delete faces

For the window workflow, see [Delete and move faces](direct-edits.md).

Use `add_feature` on a Body with a `delete_faces` feature. Supply 1 to 1000
distinct entries in `faces` using the [same references as Draft](draft.md#choose-faces).
For a [STEP part](step-bodies.md), first make the occurrence a Body. Pick
faces on the result immediately before this operation.

To fill a through hole, select its cylindrical wall. Include the cone of
a countersink or the shoulder and outer wall of a counterbore. To remove
a boss or pocket, select the end and all its sides. Select a whole chain
of rounds in one request. The neighbours must extend to meet without
losing a solid or a cavity. If even one selected face remains, the edit
fails and the document stays as it was.

Use `inspect --json` or `rebuild --json` to read the saved `delete_faces`
list. If a change earlier in the history removes a face, replace the
complete selection with `set_faces` on the deletion in the same request.
See [direct face edits](decisions/0050-direct-face-edits.md).

### Move faces

Use `add_feature` with `kind: "move_faces"`, the same `faces` selection as
[Delete faces](#delete-faces) and a signed `distance`. For example,
`{"value":2,"unit":"mm"}` adds 2 mm of material at each selected face.
On a bore this reduces the radius by 2 mm. Use a negative distance to
deepen a pocket or widen a bore. A formula such as `{"expression":"2 * allowance"}`
can refer to a length parameter.

Each face moves along its own outward normal. Sloping neighbours keep
their slope. A wall must stop short of the opposite wall. Replace the
full selection with `set_faces` or change the distance with `set_expression`
on the `move_faces_distance` slot.

A constant-radius round between two planes can follow the moving face
while staying tangent to both planes. The other plane stays in place.
For example, move the side of a rounded plate out by 2 mm to widen it
and keep the same corner radius. The edit fails if the round runs out
of room, has a changing radius or ends a slot between parallel walls.

The builder recomputes intersections throughout the part. A spline edge
between two faces makes that step unsafe, even away from the selection.
A periodic seam on one face is allowed.

## Rename an object

Use `{"kind":"rename_object","object":"<UUID>","name":"Mounting plate"}` to
give an object a nonblank, single-line name. The object keeps its UUID. For
parameters this invokes `rename_parameter`, including its expression updates
and name checks. Pass the stored name without any [display number](decisions/0038-object-names.md).

## Removal and suppression

`remove_object` takes an object UUID. Include every intended dependent removal
explicitly. Remaining successors and Body tips bypass removed features where valid.
A surviving feature that needs a predecessor cannot become a root implicitly. To
remove a Body, include all its history features. Removing all features and retaining
the Body leaves it empty. Retained dependents are identified by name, kind and UUID.
Unused import bytes are reclaimed after their last owning import is removed.

`set_suppressed` takes a history feature's `object` and a boolean `suppressed`.
A suppressed feature passes through its predecessor's shape and names. A suppressed
root gives an empty result. Later consumers must still resolve. Use false to restore
the feature. The rebuild lists suppressed objects separately. The Model commands
use the same rules. See [tree operations](decisions/0011-tree-operations.md).

## Rollback and insertion

`set_rollback` takes a Body and a `feature` earlier than its tip. `clear_rollback`
takes the Body alone. The marker changes the shown result. All features still
build. Adding at the marker inserts after the shown feature and advances the
marker; the previous successor now consumes the insertion. Its stored references
remain unchanged. To show the final result in the same transaction, end the
batch with `clear_rollback`. Setting the same marker or clearing an absent one
is a no-op. A marker at the tip, a later dependency that creates a cycle, or a
newly failed downstream consumer refuses. See [history rollback](decisions/0012-history-rollback.md).
