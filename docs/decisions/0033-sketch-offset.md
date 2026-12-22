<!-- SPDX-License-Identifier: MIT -->
# 33. Offset a chain in the solved sketch

**Status** proposed.

## Decision

Use the [solved drawing](0032-trim-and-extend.md) for picking and construction.
Follow matching endpoints in either storage direction. The first selected
curve orients an open chain. For a closed chain use signed area, including
the circular segments, to identify the inside.

Translate lines along their normals and adjust arc radii according to the
signed sweep. Keep tangent ends together. Meet adjacent supports at the
intersection nearest the joint. Reject a missing joint, a collapsed or
reversed span, a full turn of an arc or a crossing or overlap in the copy.

Append ordinary curves and existing rules. Join adjacent ends, make each
new line parallel to its source and keep each circular centre coincident
with its source centre. Preserve the original stored coordinates and rules.
Solve again and refuse the entire change if the drawing moves beyond the
linear tolerance. The preview uses the same construction without solving
or allocating document identities.

## Consequences

By default the distance sets the initial geometry. Later edits can change
spacing and tangency. With [Keep distance](0036-offset-distance.md) one
length parameter drives perpendicular distances and concentric radii.
That option transfers explicit tangent joints to the copy and omits
line rules already implied by tangency. The original rules stay intact.
