<!-- SPDX-License-Identifier: MIT -->
# 50. Direct face edits on a Body

**Status** proposed.

## Context

A supplier's STEP solid has no editable hole diameter, boss or pocket depth.
Its named faces can still serve as inputs to a new step in the same history
as an extrusion. The preceding shape must remain usable for Undo and rebuild.

On a 60 × 40 × 10 mm plate, OCCT 8.0.2 reported success both when removing a
bore wall and when removing the same wall together with an outer side. In
the second case the side survived as a modified face. Removing a plain top
alone also reported success and returned the input. Removing a countersink
and bore together or all four rim rounds restored the 24,000 mm³ box.

## Decision

Store the predecessor and a nonempty set of named face references in a
feature. Resolve them on that predecessor under the usual history rules.
Delete faces extends the remaining surfaces to meet. Submit the whole set
together, including successive rounds or several levels of a pocket. Check
each requested disappearance against both history and the result. A warning
or completion flag alone cannot establish that the request succeeded.

Move faces also stores one signed length expression. Offset each selected
plane or cylinder along its outward material normal. Positive motion on a
bore reduces its radius. Adjacent faces may change their limits. Check the
support of every unselected face within 1e-7 mm on every operation. On a
plate with a 2 mm round, offsetting one tangent plane by 2 mm also moved the
other plane by 2 mm and enlarged the radius to 4 mm. Refuse such a result
and identify the interfering face.

The only permitted moving neighbour is a constant-radius round tangent to
the selection. Its supports must meet along an edge when the round is
removed. A slot end between parallel walls fails this test. Roll the round
along the stationary support, keeping its name, both tangencies and its
radius within 1e-7 mm. Refuse variable radii, loss of a support or lack of
room. The stored request is the same with or without a round.

For two planar supports, remove the round, offset the sharp solid and
rebuild the round at their common edge. Include connected mitres and
the spherical corner between three rounds. Each pair of supports must
recover a unique edge. That edge identifies the replacement cylinder.
The three incident rounds identify a corner. Verify all supports again
after rounding, including the radius and both contacts of every round.

On the plate above, moving the side 2 mm in either direction with
the 2 mm corner radius preserved changes the volume by 800 mm³.
The perpendicular support stays in place. The same construction works
after a STEP round trip without any record of a fillet operation.

Keep the identity of surviving faces through the modification history.
Check solid and cavity counts, orientation and validity before publishing
anything. The material volume must change in the requested direction for
a move. Deleting a boss and filling a pocket can cancel in volume, so use
individual face checks for deletion. An unsuccessful edit leaves the
previous version intact.

The check for crossing walls follows the cancel request. It leaves out the
test of a surface against itself, because an edit keeps the surfaces of its
input. On a supplier part that test alone took more than nine minutes.
Refuse to extend a spline surface over a smooth joint before calling the
builder. It lands on another surface or does not return at all.

## Consequences

Both imported and constructed solids use the same commands, cache and
history. Old documents need no migration. A missing reference fails at the
edit that needs it. Extending a prism from a trimmed face would give the
wrong intersection with inclined neighbours. Accepting a partially healed
part would silently lose part of the selection.
