<!-- SPDX-License-Identifier: MIT -->
# 59. Import a planar outline

**Status** proposed.

## Decision

Read an outline once, in the jobs crate. Give the CLI and the sketch
editor the same drawing, millimetre bounds, layer counts and notices.
Apply scale, then counterclockwise rotation about the anchor, then move
the anchor to the insertion point. The CLI uses the drawing origin.
SVG has its origin at the top left with Y reversed. A missing physical
size uses 96 pixels per inch. DXF uses $INSUNITS and reports a fallback
to millimetres. Layer 0 in a block inherits the insert layer.

Lines, circular and elliptical arcs stay analytic. Transform both radius
vectors together so that nonuniform scaling and skew can produce an
ellipse. Reverse the traversal under a reflection. Store a cubic Bezier
as one clamped spline span with four ordered poles in millimetres
(`kind: "bezier"`). A fit through the same four points would change
the shape. Elevate quadratics exactly and split polynomial DXF splines
of degree 1 through 3 at their knots. Report unsupported splines,
including unequal rational weights, instead of fitting samples.
Existing geometry tags and field order are unchanged. Older readers
reject the new tag only on documents containing it.

Keep the original numerical snap of 0.0000001 mm for coincident ends
and duplicate removal. Apply the optional gap repair only to the remaining
free ends. Its default is one thousandth of the larger drawing dimension
after unit conversion and scaling, before rotation, capped at 0.02 mm.
This covers typical two-place millimetre rounding on part-sized drawings,
stays below a 0.05 mm web and shrinks with small artwork. A manual value
is in final sketch millimetres even for an inch drawing. Zero keeps just
the numerical snap. Neither setting is saved in the document.

Pair only mutually nearest ends on different curves, leaving ties open.
Keep existing joints and full conics out of the search. Use the conic
endpoint where possible, carrying a cubic's adjacent handle with its end.
Otherwise share the midpoint. For two trims on a common conic, put the
joint back on that conic. Use the original point of tangency where two
circles touch within the gap. Otherwise fit both ends of each arc together
by projecting its centre onto the new chord's perpendicular bisector
(weighted for an ellipse). Keep the original sweep direction. If the fit
would move a short arc too far, its other end can move with it only when
that end has no neighbour in range. Leave connected repairs open if they
reverse or collapse an edge or if a
centre or radius would move farther than the largest gap on that edge.

Count the two ends of each repaired gap, report the largest original
distance and mark the remaining free ends. Branches and crossings have
separate notices. No driving constraints or solver are needed. Limit
the gap search and intersection check to two million candidate pairs
each. If the search runs out of work, discard partial matches and warn.

Mint native curve IDs on read and preserve them through placement, save
and subsequent editing. A second import inserts a separate copy. SVG
elements can lack IDs and a path can gain or lose subpaths. DXF handles
can repeat across block instances or change on export. There is no
persistent source-to-curve map in a sketch. Replacing by order or nearest
geometry could attach a later operation to the wrong edge.

## Limits

Accept UTF-8 text up to 8 MiB, 50,000 curves, 500,000 DXF groups, 32
levels of block references and 64 XML levels. Bound expansion work
independently of input length. Never fetch resources or resolve XML
entities. Reject document type declarations. Ignore styles and report
skipped content such as text, rasters, definitions and linked objects.
The result describes paths, without stroke width, clipping or fills.
