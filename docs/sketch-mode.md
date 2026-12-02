# Draw a sketch in the viewport

Choose **Edit sketch…** on a sketch in the Model tree, or **New sketch…** on a
plane. The **New sketch…** button above the tree also opens an empty drawing. For
a new sketch, choose any document plane or an available XY, XZ or YZ plane. The
plane can change while the draft is empty. Finish creates a missing standard plane
with the sketch, using the smallest unused name `Sketch n`.

If a sketch failed and its datum plane was built, **Edit sketch…** opens its stored
curves and constraints and shows the solver's diagnosis. Select a conflicting
constraint label and press **Delete**. The draft accepts the change when the
remaining constraints can be solved. While the drawing cannot be solved, **Finish**
shows the diagnosis and keeps the draft open at the same document version. Repair requires
PlaneGCS because a build without the solver refuses to open a document with saved
sketch constraints.

The camera looks along the sketch normal with its Y axis upwards. **Look at
sketch** restores this view; orbit, pan and zoom work as usual. Drawing from an
edge-on view does not add a curve and shows an explanation. Leaving the form
keeps the camera where it is.

For a ring, draw two circles with a common centre. Select both centres and choose
**Coincident** to keep them concentric. Extruding the finished sketch gives a solid
with a hole.

Turn a finished sketch into a body with [Extrude… and Revolve…](extrude-and-revolve.md).

## Tools and selection

- **Line** starts a polyline. Each further click adds a side. Click its snapped
  start to close it, or its current endpoint to finish without another side.
  With PlaneGCS, each side and its **Coincident** joints form one Undo step,
  including the joint at the start when you close the polyline. Without PlaneGCS,
  Line leaves the sides unconstrained so this build can reopen the document.
  Escape ends the polyline; a second Escape returns to Select.
- **Circle** takes a centre and a point on its circumference. Escape cancels a
  pending circle. A zero radius adds nothing.
- **Point** adds a point at each click.
- **Select** picks a curve, point, or constraint label. Near a line end, circle centre
  or standalone point, the point takes priority over the curve. Shift-click adds to or
  removes from the selection. At a shared corner, Shift-click can pick the other line's
  end. A line fully covered by another line cannot be picked separately. Clicking empty space
  clears the selection.
- The **Construction** checkbox controls new curves. The **Construction** button
  makes the selected curves construction curves, or makes them main curves when
  all are already construction curves.
- **Delete**, Delete and Backspace remove the selected curves and constraints. The form lists how
  many of their constraints Finish will explicitly remove as well.

Existing arcs can be selected, deleted and switched between main and construction
geometry. There is no arc drawing tool. A click in the drawing does not select a
body entity or open its context menu while the form is open.

The draft appears over the model. Construction curves are thinner and paler. Selection and
hover use distinct colours.

## Dragging and snapping

In **Select**, drag a circle rim to resize it with or without PlaneGCS. The centre stays
in place. The radius follows the distance to the target, snapping to nearby objects or the grid.
A target at the centre keeps the last radius. If a Radius or Diameter dimension holds the circle,
edit the dimension to resize it. A click on the rim still selects the circle.

Drag a line end, circle centre or standalone point to move it. A point handle takes priority
over a rim. Dragging a line body, arc or empty space orbits the view. Without constraints,
only the handle you pressed moves, even if another curve has an endpoint at the same coordinates.
Drag either end of a polyline corner drawn with PlaneGCS to move both. To join separate lines, select their endpoints and
make them **Coincident**. For a constrained point, the solver moves the drawing to the
reachable position closest to the pointer. A horizontal line with
one fixed end lets its other end slide horizontally. A fixed point stays still. If a sample
fails, the form shows the reason and keeps the last successful position. Dragging a constrained
sketch requires a build with the sketch solver.

Release to record one Undo step. Escape or loss of window focus restores the drawing at the
press. Returning to the starting drawing leaves the history intact. Finish saves the displayed
drawing using the same prediction as other sketch edits.

The snap marker shows the coordinate used for drawing or dragging. A nearby endpoint, centre or
standalone point has first priority. **Guides** can align a line to its last vertex or a point drag to
the position at the press. Choose **Orthogonal** for horizontal and vertical directions or
**Polar 45°** to include diagonals. Away from an object or guide, **Grid** rounds both sketch
coordinates to the selected step. With both controls off, a point away from objects uses the
pointer's exact sketch coordinates. Snapping to another curve or revisiting an intermediate corner
adds no extra joint. Closing the form clears both choices.

## Constraints and dimensions

Select two points for **Coincident**, or a single point for **Fix**. **Horizontal**,
**Vertical** and **Distance** accept either two points or one line. Select two lines
for **Parallel**, **Perpendicular**, **Equal**, **Collinear** or **Angle**. The angle runs
counterclockwise from the first selected line to the second. Select a circle for **Radius**
or **Diameter**. A disabled button explains the selection it needs. Arc ends and centres
can be snapped to but cannot be used as constraint points.

Adding a constraint selects the new rule, so select the curves or points again to add another.
A new dimension starts at its measured value. Click an existing dimension label to select it.
Type a **Value** in millimetres or degrees and press Enter or **Set**. Selecting another item
discards the unsubmitted text. Select **Diameter (Ø)** on a saved radius to enter the full width
with the same constraint UUID. Only the radius is saved, so reopening the sketch shows
**Radius (R)**.
A dimension driven by an expression shows its source instead: edit it in **Parameters**.
Click a marker to select a geometric rule.
The selected marker or dimension is highlighted like a selected curve.
Finish saves the drawing as shown after a constraint is added, removed, replaced or given a
new value. On a sketch with free degrees of freedom, a CLI edit that changes only the rules
solves from the stored coordinates and can produce a different shape.

Each rule change solves the draft immediately. The panel reports remaining degrees of
freedom and redundant rules. If the solver refuses, the message and any conflicting
rules appear below the controls; the drawing and its Undo history stay as they were.
Without a sketch solver, the constraint buttons are unavailable. Drawing and deleting
curves, including their referenced rules, still work.

## Finish, Cancel and Undo

**Undo** and **Redo**, including the usual document history shortcuts, change only
the draft while the form is open. One curve addition, deletion of the selection,
construction toggle, constraint addition or value change is one draft step.

**Finish** sends all changes as one ordinary document transaction and one document
Undo step. Finish predicts the rebuilt sketch from its saved coordinates. It writes
coordinates only where needed to keep the shown drawing, including curves freed by
removing a constraint. If it cannot reproduce the preview, it leaves the form open
and shows `Finish would not keep the drawing as shown; the solver settles elsewhere.`
Finishing an unchanged, solvable sketch closes the form without a version. Finishing
a new empty sketch creates it.

If the rebuild refuses a change, the form shows the full reason and keeps the
draft and its Undo history. For example, removing a side from a profile used by a
built Extrude cannot leave that Extrude unbuilt. **Cancel** discards the draft
without changing the document. Switching tabs parks the draft. If the tab has accepted another
version when you return, the draft stays visible with **Finish** disabled until you **Cancel**
it and reopen the sketch. Closing the tab or quitting asks about the draft like any other open
form. Drafts are not stored on disk.
