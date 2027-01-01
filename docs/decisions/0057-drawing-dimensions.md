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
automatic set. If the labels crowd an arranged sheet, try larger paper
at the same scale, then smaller standard scales. Refuse the change if
none fit. Missing material leaves mass unreported.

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

## Projection, sections and workshop annotations

New metric sheets use first angle (E). Top goes below Front and Right
goes to its left. Inch and foot sheets use third angle (A). Print the
cone and its end view in the title block. The independent quick export
retains [ADR 0053](0053-drawing-views.md). A missing layout record means
the original third-angle sheet. Keep its saved centres and ratios.
Omit all unused extensions on encoding, including an empty dimension
style. The old payload can round-trip byte for byte.

Fit the projected spans, captions, section and dimension gutters to
landscape A4, A3 or A2. Prefer full size or enlargement before reduction.
Use the ISO 5455 scale series. Paper and scale can be fixed independently.
Before meshing, run the same fit on model spans. Reuse measured dimensions
for the orthographic views of one native part. Otherwise project each
placed part along the view axes and take their union. Include the actual
section profiles in this fit. Place the resulting ink with the same rule
so axes and thread marks still count. Positioned sheets use the largest
saved ratio for their shared mesh.

On a part with a plane containing at least 16 openings, use 0.018 mm
linear deflection times the inverse scale clamped to 0.02–100, with an
angular limit of 0.5 rad. Spatial tubes keep the settings of ADR 0053.
Triangulate these perforated planes by a sweep over the sampled boundary,
as in the [viewport](../build-occt.md#what-meshing-does-and-does-not-do).
Check one triangle per boundary segment and two per internal link.
If the mesh is incomplete, clean the private copy and retry with Watson.
Other faces retain the ordinary mesher. The choice affects only drawing
chords and visibility, never the measured supports or the quick SVG.

The sheet tab reads the accepted revision on the document's evaluation
thread. It retains the placed strokes, texture, supports and picks while
the model, selection, display flags, views, layout and section match.
To check an annotation edit across revisions, compare logical document
content excluding only the drawing table and modification time. Reflow
labels and refresh the date. No cache is stored in the document.

Dragging a view fixes the layout. Top and Front share a horizontal
coordinate, Right and Front share a vertical coordinate. Retain the
centres on later reads until the user arranges the sheet again.

A cutting line on an orthographic view selects a world coordinate in
millimetres. Intersect the placed solids with that plane before releasing
the rebuild. Use the resulting faces for a removed section A–A. Pair
intersections of each diagonal with all face boundaries using the even-odd
rule, including islands and inner loops. Paper spacing is 3 mm. The
reported area comes directly from the faces. The ink follows chords
with 0.0005 mm deflection. A section through empty space is refused.
There is no longitudinal exemption tag for fused ribs or fasteners.
The section shows all material. Choose a transverse cut or a different
plane where the convention requires those elements to remain uncut.

Read full cylindrical walls on the final body. A rim on an inner wire of
the adjacent face is an opening. A floor or a reducing shoulder ends
the full diameter. Two openings give THRU. Otherwise print the axial
length of the cylindrical portion, excluding any drill point. Use the
thread specification for pitch, hand and threaded length. Join touching
coaxial spans, including the predecessor wall of a thread, then extend
the axis 2.5 mm on paper. Draw both axes of an end view.

Auto uses named supports for the coordinates of holes, steps, walls
and slots. Count coincident levels once. With an overall span, omit
the longest interval between levels. Use the two outside datums for
hole locations and the shaft axis for a slot on a round end. Prefer
the end planes over the seam of a cylinder for axial spans. Keep the
diameters of the other steps. Group matching arc radii and equal 45°
chamfers in their true view. A chamfer leader gives the setback
measured along the adjoining face.

A hole group retains its named walls. At read time, test the centres
against a pitch circle or a complete rectangular lattice. Draw the
pitch circle as a chain line. Print absolute angles from the positive
horizontal direction for unequal spacings, or the initial angle for a
rotated regular group. A row uses a datum offset and a first-to-last
offset printed as the number of intervals times their pitch. Check
each cell before using the abbreviated reading. No pattern dimensions
or values are added to the file format.

Recheck coverage after edits and list omissions beside Auto. Keep
review messages out of the print area. This check is limited to the
recognised supports. Review curves, oblique features, interrupted walls
and compound bores separately.

Store a symmetric deviation, two signed deviations or a fit and a
text suffix separately from the nominal measurement. Deviations use
the displayed units. Keep the general tolerance and surface finish
in the title block. A free note has a paper anchor and a leader tip
in paper millimetres. Neither endpoint drives the model.
