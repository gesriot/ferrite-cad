<!-- SPDX-License-Identifier: MIT -->
# 57. Associative dimensions on a document sheet

**Status** proposed.

## Storage

Keep the quick SVG export in [ADR 0053](0053-drawing-views.md). A saved
sheet belongs to the document. Create the optional single-row
`drawing_sheet` table on its first edit. Its checked CBOR payload has a
paper size, title, source selection, display options, orthographic frames,
scale and centre per view, and dimensions. Centres and label anchors are
millimetres from the upper left. One sheet can hold one of each view.
No schema change runs on open or on unrelated edits. The existing logical
version, snapshot, checkpoint and undo paths include extension tables.

A dimension stores its kind and one or more body-qualified, single
[entity meanings](0007-generative-topological-naming.md). Never persist a
measured value, kernel handle, screen location, segment number or position
in a topology enumeration. The feature graph does not depend on the sheet.
Removal of a support remains a valid model edit. A missing, ambiguous or
incompatible support prints **? MISSING**. Do not repair by proximity.
A group retains every bore name. Changing one bore cannot silently change
the specification of all the others.

## Reading a sheet

Use the HLR mesh only for the views. Read length, circular radius and
material volume from the rebuilt solid. Straight lines and circular axes
use the support convention of [ADR 0045](0045-measure-between.md).
A thread designation comes from the explicit [thread](0055-threads.md)
or tapped hole specification. A modeled thread can consume the cylinder,
so read its named input wall when constructing its annotation. Only
persistent native elements can carry dimensions. Convert STEP occurrences
to bodies to dimension them.

Auto chooses the outside supports and cylindrical walls once. Keep the
chosen names as the part changes and check the overall spans against the
solid. Lay out automatic labels again around current view bounds and
captions. Manual anchors remain fixed. Explicit Auto replaces only the
automatic set. Refuse an overcrowded sheet. Missing material leaves mass
unreported.

## Paper

Use ISO 129-1 conventions for dimension and extension lines, closed
arrowheads, decimal commas, radii, diameters and repeated sizes. Show the
document length unit in the title block. Round millimetres and degrees to
two decimal places and inches to four. Remove trailing fractional zeroes.
Metric thread designations retain millimetres. Print the model modification
date in the time zone of the computer.

One vector page describes strokes, filled arrowheads and text for both
writers. The SVG viewBox uses millimetres. The PDF uses 72 points per inch
with a top-left transform and embeds a single-stroke Type 3 font with a
Unicode map. Latin and Cyrillic use technical capitals. The same paths
draw SVG lettering. Print at actual size. View scale acts only on
placement. A future annotation can add its own fields and paper marks
without changing feature geometry or the projection algorithm.
