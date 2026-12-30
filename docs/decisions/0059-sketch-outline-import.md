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

At placement, snap line and Bezier ends within 0.0000001 mm, preferring
analytic ends. Conics retain their exact parameters. The profile builder
joins their ends at its existing tolerance. No driving constraints or
solver are needed. Skip collapsed and duplicate lines, report crossings
and keep the drawing available for repair. The intersection check stops
with a notice on dense drawings after two million candidate pairs.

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
