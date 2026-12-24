<!-- SPDX-License-Identifier: MIT -->
# 43. Projected edges and vertices

**Status** accepted.

## Decision

A link belongs to one sketch curve. It owns an ordinary stable curve ID.
Two projections of one edge can have different IDs, rules and construction
flags. A link defaults to construction geometry. A profile can include
any number of linked segments, even its entire boundary.

### Identity and history

Store a `projection` containing the feature `result` and a single
`EntityReference` in `entity`. Require one edge or vertex. The feature
where the entity is selected can differ from the producer of its name,
particularly after Add or Combine. Resolve through the ancestry of that
specific result. Zero or multiple descendants fail the sketch. A rolled
back Body still has its full history. Suppressing the selected operation
invalidates the selection. Removing either the result or the producer
requires dealing with its users first.

Each distinct result has a Support dependency from the sketch. This
orders evaluation after both the datum and the sources, and makes a
dependent feature an invalid source. The graph includes Body tools and
face supports. Imported STEP geometry lacks the required feature names.

### Drawing and solver

Project a vertex by taking the two dot products of its displacement
from the sketch origin with the plane axes. Use the endpoint with the
smaller published vertex name as the start of an open edge, independent
of edge traversal and kernel enumeration. Project both ends of a line.
A line collapsing within linear tolerance needs a vertex selection.

Use the native centre, radius, normal and parameter span of a circular
edge. Require parallel planes within angular tolerance. A shared seam
vertex gives a full circle. For an arc, reverse the sign of the span for
opposite normals and again for exchanged ends. Retain the full span to
distinguish major and minor arcs. OCCT stores the straight sides of a
loft as splines. Read one as a segment if all its poles lie within
1e-9 mm of one line. Reject other curves.

Resolve links before solving. The same drawing feeds presentation,
profile conversion, downstream names and geometry. For a constrained
drawing the translation to solver terms fixes each projected point,
both endpoints of a line and the centre of a circle, which also needs a
radius equation. For an arc fix the centre and the start, then the
directed angle between its two radii. Fixing the end as well would state
the radius twice, and the rounding of real coordinates turns that into a
contradiction as soon as a rule uses that end. These temporary equations
carry private tags and never enter stored constraints or diagnostics as
user rules.
Keep the exact projection when applying the solution. Unconstrained
sketches still work without a solver.

### Storage and recovery

Ordinary curves keep the same encoding. A linked curve stores `id`,
`construction`, `projection` and `last_geometry`. Omitting the old
required field `geometry` makes earlier readers reject a linked drawing
instead of silently using a stale snapshot. Reading both representations
together is invalid.

A cold rebuild never substitutes recovery coordinates for a failed link.
After successful evaluation the edit job refreshes changed snapshots in
the private candidate before publishing the file and its version. A
standalone sketch solve can therefore work without owning a kernel.
Detaching uses the current drawing when available and explicitly recovers
the last saved one after a broken link. Replacing preserves curve identity
and rechecks dependent rules. The normal document history handles Undo.

## Consequences

References follow source edits without an extra stored dimension.
A source edit can now fail because an edge disappeared, split or became
unprojectable. Repair the sketch by replacing, detaching or removing the
link. A linked handle explains the refusal to drag. The CLI exposes the
stored link and the saved drawing separately in
[inspect](../cli-json-v1.md). See the [recipe](../projected-edges.md).

The new bridge query changes the build fingerprint. Existing feature
archive contents retain their format. A previous build's entries miss
once under the ordinary cache policy.
