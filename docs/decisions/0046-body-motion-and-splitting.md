<!-- SPDX-License-Identifier: MIT -->
# 46. Body motion, linked copies and splitting

**Status** accepted.

## Decision

Move is a step in a Body history. It takes the previous result in model
coordinates. Earlier sketches and results stay put. A later feature reads
the transformed geometry. Use a proper rigid transformation and copy the
geometry, including for translation. A display placement would leave the
operands of later cuts behind. Do not change the original shape in place
as a rollback, a reference or another Body can still use it.

A translation takes three length expressions. A rotation takes an angle
expression and a directed straight line. Use the sketch direction or the
edge direction from [ADR 44](0044-geometric-datum-planes.md). Alignment
takes two frames. Transform from model space into the first frame, then
from local coordinates through the second frame. This determines the
in-plane angle as well as the position and normal.

## Two histories

Copy starts a new Body. Reference either another Body's displayed result
or a specific feature in its history. A Body link follows rollback and
appended operations, even on a consumed tool. A feature link follows edits
up to that result. For example, branch at the uncut box before splitting
its two histories on opposite sides of a plane. Linking to the whole Body
there would cut the lid from the already shortened box.

Use tool and support dependencies respectively. Reject cycles even if
rollback hides the offending step. A failed source blocks its copy. A
suppressed root with no shape cannot supply a copy. Do not substitute a
fallback picture. Deleting a root also removes copies that would otherwise
read an empty Body. Copy never consumes its source. A pattern would add
material to the same Body, while a Boolean would need an existing target.

## Names and reuse

Move preserves every face, edge and vertex name and its ancestry through
the kernel's one-to-one correspondence. Copy qualifies the same names by
the copy feature and instance one. Two copies can therefore meet again
in a Combine without collapsing their meanings. Derive no identities from
coordinates or traversal order.

Key the result by operation, resolved input feature and result key, rigid
matrix, kernel identity, tolerance and naming context. Neither a changed
parameter nor a change of displayed source can reuse stale geometry.
Existing operations retain their key and archive encodings.

## Split in model space

Use one non-destructive split against the infinite plane of a datum
or a named planar face. Its directed normal defines the positive side.
Classify each solid by its centre of mass. The entire solid lies in a
single half-space, even if the centre lies in a cavity. Keep all solids
on the requested side, including islands that the plane missed.

On a 10 mm cube, a plane at Z = 5 mm produced two solids with one
common cut face. At Z = 10 mm the splitter still reported a modified
tool face, but only one solid. Require a tool face shared across both
sides. This accepts a diagonal cut through existing edges and refuses
a plane that merely touches the part.

For both sides, separate the topology of the positive part. Otherwise
the two solids would share a face with opposite orientations and only
one address. Give each cut face a cap name from the Split, the cutting
reference and the side. Preserve one-to-one names and record divided
entities as descendants under [ADR 7](0007-generative-topological-naming.md).
Do not assign ranks to indistinguishable siblings.

A Split stays in one Body. To make separate parts, branch a linked
copy at the last common feature and keep opposite sides in the two
histories. Each part can then move independently.
