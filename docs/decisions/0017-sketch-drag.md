# 17. Drag sketch points and snap targets in the viewport

**Status:** accepted design.

[ADR 0018](0018-retire-canvas-forms.md) retires the separate saved vertex, circle,
annulus and constraint forms; their replacements use the viewport sketch draft.

## Who owns the gesture

In Select, use the selection hit test at the primary press position. A line end,
circle centre, standalone point or circle rim captures the press. A point handle
has priority over the rim. This decision gives either the sketch or the view
ownership until release or cancellation. Moving beyond the viewport's click
threshold starts a drag and preserves the selection.
Releasing within the threshold performs the usual selection click.

A press on a line body, arc, constraint label or empty space keeps
the existing click and orbit behaviour. Line, Circle and Point keep their
drawing gestures. Middle and secondary button gestures retain their bindings.

## What moves

Of the stored sketch rules, only Radius reads the radius of a circle. The
Diameter control writes the same Radius rule. Point and segment rules can refer
to the circle's centre. Changing only the radius leaves those coordinates intact.
A rim drag therefore needs no solver session. Measure from the centre at the
press to the snapped target. Ignore a zero radius. A Radius rule on this circle
keeps the rim still and releasing it records no draft step.

With no constraints, move only the named point to the snapped target. Two ends
can share coordinates and still move independently. A Coincident constraint
keeps them together. A polyline drawn with PlaneGCS already has this constraint
at each joint, including the closing corner, so dragging either end moves both.

For a constrained point, the evaluator exposes a sketch drag that takes the sketch,
its object identity and a document point reference. It uses the same translation
of points, curves, constraints, solutions and refusals as the ordinary sketch
solve. Start one solver gesture when the pointer first crosses the click
threshold. For each frame with movement, submit the most recent target once.
Hover and frames without movement do no solver work.

On success, show the solved coordinates of all curves, including neighbours of
the grabbed point. Retain the draft's degrees of freedom and redundant constraint
report throughout the drag. On refusal, keep the last successful drawing and
show the full diagnostic, using the constraint labels for a conflict. A later
success clears the diagnostic. A refusal at the start leaves the drawing and
history intact. The evaluator uses the same missing-component error as the
ordinary solve. The form explains it with
`This build has no sketch solver, so constrained drawings cannot be dragged.`

## The drag target in PlaneGCS

Give the gesture one temporary pin with the PlaneGCS temporary constraint tag.
The point moves as close as possible to the target in a least-squares solve
subject to the sketch constraints. A horizontal line with one fixed end lets
the other end slide along the line. A fixed point stays where it is and the
gesture succeeds without a history step. Caller constraints keep their tags.
Only their residuals determine whether the result is a solution. The pin
contributes neither a degree of freedom nor a conflict or redundancy to the
sketch diagnosis.

## Large drawing preview

On a large drawing the background worker can also return a disposable
drawing while the button is down. Keep it separate from the draft, its
history and its diagnostics. Use it for painting and snapping only.

Start each projection at the press reference. Include both target
coordinates with the driving equations. Solve the linearized system by
sparse Cholesky on the row Gram matrix. Recompute the Jacobian on each
iteration. Weight the angular steps by the arc sweep so short arcs prefer
to move their centres over reversing. For a large move of a floating
tangent chain, translate the connected points together first. This limits
the local deformation while preserving the original pointer target.
Never translate through a fixed point.

All point, segment, circular and symmetry rules can contribute rows to
this projection. A height uses the signed distance to the supporting
line. A contact uses the side or containment at press time, even while
the radii change. Keep either right angle for perpendicular segments,
but use the full signed turn for directed angles. Equal chords limit
local motion like tangent joints. Reject a folded circumscribed polygon
before displaying it. These extra rows are gesture-only and do not
change which document solves qualify for the rank shortcut.

Check every candidate against the ordinary residual limit (1e-6 for
lengths in mm), joint orientation and arc checks. Small systems below
64 scalar unknowns, unsupported rules, projections, splines, singular
steps and unreachable targets use the existing soft drag. The preview
does not update the native reference, so skipping events cannot alter
the seed.

On release, wait for the newest sample. When it reached the target,
start a fresh PlaneGCS solve of the actual rules at those displayed
coordinates. Always run the native solver even if the residuals are
already small. Verify that the grabbed point is still at the target.
Otherwise retry the ordinary soft drag from the displayed drawing.
Check the returned handles and circular outlines with the current
camera in physical pixels. Only a confirmed native answer within half
a pixel can replace the preview. If confirmation fails or exceeds that
limit, keep the last exact state and use exact dragging for the rest
of this editing session. Escape and closing the form discard all
pending samples, including an outstanding confirmation.

## History and Finish

Keep the pre-press drawing for cancellation. Escape or loss of focus restores
it. Releasing a changed drawing records one draft history step. Returning the
drawing to its starting state costs no step. Undo and Redo restore the recorded
drawing and report directly. Finish uses the stored-coordinate prediction from
ADR 0016. Only Finish publishes a document edit.

## Choosing coordinates

For a drawing click or drag sample, take the first available target in this order.

1. Use the existing object snap targets and their exact sketch coordinates.
   During a drag, exclude the grabbed point and every point that Coincident
   constraints keep with it, because they move with the pointer.
2. Project onto the held guide. Line uses its current segment start as the
   anchor. A point drag uses the point's position at press time. Circle, Point
   and circle rim drags have no guide anchor. Share the canvas's guide
   acquisition, including aperture, minimum reach, competition and retention.
   Measure screen points per millimetre at the anchor with the projection used to
   draw the curves. A horizontal guide preserves the anchor's Y exactly and a
   vertical guide preserves its X. Draw the held direction through the anchor.
3. Round the sketch-plane coordinates to the selected grid step with the
   canvas's shared rounding rule. Round halves away from zero. For tenths of
   a millimetre, multiply by ten, round, then divide by ten.
4. Use the unrounded point on the sketch plane.

Grid offers Off, 0.1 mm, 1 mm, 5 mm and 10 mm. Guides offers Off, Orthogonal
and Polar 45°. Both start Off each time the form opens. The snap marker shows
where the next click will land. The viewport draws the held guide and marker
without a grid overlay or guide-length lock. Snapping changes coordinates only.

## Rejected alternatives

- Solving at every pointer event repeats work for intermediate positions the
  viewport never displays.
- Creating constraints from snaps or guides silently makes a transient
  coordinate choice govern future edits.
- Welding coincident endpoints gives independent stored points the behaviour of
  a Coincident constraint the user never added.
- Translating sketch entities a second time in the window would give diagnostics
  and solved coordinates two different mappings back to the document.
- Moving constrained geometry without a solver could display a drawing that
  violates its own constraints.
- A hard pin makes off-line targets infeasible for a point limited to a line.
- Projecting the target in the window would duplicate the solver’s constraint
  interpretation and would only handle selected geometries.
