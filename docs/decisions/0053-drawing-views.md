<!-- SPDX-License-Identifier: MIT -->
# 53. Drawing views on a sheet

**Status** proposed.

Project the selected solids together. A line hidden by a different Body
must have the same dash pattern as a line hidden by its own Body. Use
the result shown by each Body, including an explicit rollback. Refuse a
repair preview. Place remaining STEP occurrences in world coordinates
and exclude those already used by native features.

Use the polygonal hidden-line algorithm in the pinned TKHLR toolkit.
Mesh a private copy once per definition, shared by every placement
and view. At full size and larger, use a linear deflection of 0.002 mm
and an angular deflection of 0.05 rad. For reductions multiply the first
by the reduction factor (up to 100) and the second by its square root
(up to 0.25 rad). These are the settings for the quick SVG export.
For perforated parts on document sheets see
[ADR 0057](0057-drawing-dimensions.md).

For a definition containing a closed spline section swept along a
nonplanar path, use 0.02 mm and 0.18 rad at full size. Multiply the
first by the inverse sheet scale clamped to 0.1–10 and the second by
the square root of that factor, clamped to 0.05–0.25 rad. A closed
spline parameter and a nonplanar control row in the other direction
identify the tube, including after trimming. Planar paths keep the
ordinary settings.

A coil needs samples both along and around the wire. The dense mesh
costs time twice, first during triangulation and then while testing
visibility in each view. Allow about a tenth of the narrowest stroke
(0.18 mm) for chords at full size. Mesh independent faces of these
definitions in parallel. Keep the four projections in order so they
share the mesh without concurrent updates. Chord endpoints and dash
phase can shift slightly.

Previous display settings and tessellations cannot affect the sheet. Curves are chords. This export is for illustrations and
scaled printing, not for recovering exact cutting paths.

The kernel returns visible and hidden intervals in model millimetres,
distinguishing tangent edges from outlines. The wall left beside a
modeled thread states no continuity at its seam. Establish it on the private
copy, or the seam prints as a sharp edge. It checks cancellation during
meshing and between segments of the visibility calculation. Report mesh
progress and the fraction of segments processed in each view. Outline
setup inside OCCT has no progress callback. Take axes from cylindrical surfaces,
independently of the visibility of their seams.

A shared drawing job orders, joins and places the lines. Place views in
third-angle order, with the top view above the front and the right view
to its right. The isometric view looks from positive X, negative Y and
positive Z. Apply scale once, during placement. Keep line weights, dash
lengths, gutters and captions in sheet millimetres. Refuse overflow
instead of adjusting the chosen scale. The SVG viewBox uses the same
coordinates as the preview. Neither the camera nor screen DPI affects it.

An SVG is a separate export. There is no new saved object, cache or
document version. Publish through the same atomic path as STEP.
