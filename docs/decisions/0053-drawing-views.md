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
(up to 0.25 rad). Previous display settings and tessellations cannot
affect the sheet. Curves are chords. This export is for illustrations and
scaled printing, not for recovering exact cutting paths.

The kernel returns visible and hidden intervals in model millimetres,
distinguishing tangent edges from outlines. It checks cancellation during
meshing and between segments of the visibility calculation. Outline setup
inside OCCT has no progress callback. Take axes from cylindrical surfaces,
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
