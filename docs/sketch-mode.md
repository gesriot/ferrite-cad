# Sketch a profile

Click a labelled plane in an empty document. You can also choose **Sketch**
on the **Model** tab, then click a base plane or a flat face. With a datum plane
or flat face already selected, **New sketch…** uses that support directly.
While the draft is empty, choose a
[plane and signed offset](datum-planes.md) in the displayed unit. **Finish** creates
the sketch and any missing planes in one edit. To change a saved drawing,
select its sketch in Model and choose **Edit sketch…**.

To cut a pocket, select the top of a box, start a sketch and draw a rectangle
inside the face. Choose **Finish**, then **Extrude…** and **Cut**. The arrow points into the box.
Enter the depth and choose **Apply**. Changing the box height moves the sketch
and the pocket with the top face.

The camera looks down the plane normal with the plane's Y axis up. **Look at sketch**
restores this view. Orbit, pan and zoom use the tab's camera. An edge-on view cannot
place a point. Other bodies and drawings remain visible while you edit.

An empty sketch starts with about 100 mm in view. On a face it frames the face.
Snap to the axes or their intersection. With the solver, placing the first point
at the origin fixes it there. The first typed size fits the drawing if it would
extend off screen. Navigating the view cancels this automatic fit.

## Insert an outline

In a sketch, choose **Import outline…** or drop a DXF or SVG file into the
window. Dropping onto an idle document starts an XY sketch. The preview
shows the file's paths and reports skipped items. **Cancel** or Escape
discards it, including a read still in progress.

**Join gaps up to** sets the largest gap to close in sketch millimetres.
**Auto** uses 0.1% of the larger dimension, up to 0.02 mm. Set zero to
keep only the original numerical snap. Check the joined end count and
largest repaired gap. Rings mark open ends. Click **Zoom** on the open
ends row to inspect them, then adjust the distance or choose **Resume
placement** to return to the previous view. Increasing the distance
can connect separate paths. Keep it below the smallest gap you want to keep.

Exact duplicate lines are skipped automatically. Other overlapping straight
lines appear in orange. **Remove duplicates** keeps
one copy of each shared segment. Check the result before inserting or
choose **Restore original lines**. Red labels identify the lines that
meet at a branch. Choose **Next branch** to inspect another junction.
A fork may still need trimming after duplicate removal.

Choose **Lower left** or **Center** to set the anchor. Enter a width or
height in millimetres. Press Enter or leave the field to scale both axes. The dimensions refer
to the drawing before rotation. Move the pointer and click to insert,
or enter X and Y and choose **Insert**. To rotate about a fixed anchor,
set its coordinates, check **Rotate with mouse** and click in the desired
direction. A numeric rotation is counterclockwise in degrees.

One Undo removes the entire insertion. Check the reported gaps or
intersections before finishing the sketch. [Supported geometry and
limits](decisions/0059-sketch-outline-import.md) also apply to dropped files.

## Type while drawing

Pick the starting point and point in the intended direction. Type a line
length, circle radius, rectangle width and height, or slot centre distance
and full width. For an arc, make both initial picks first and type a radius.
On a three-point arc, point to the side of the chord for the short arc.
Press Tab between sizes and Enter to place. Fractions and explicit units
work together, for example `3/4 in`. A negative length reverses a line or slot.
With the solver, the sizes are driving dimensions. In **Select**, double-click
a driving label, type a replacement and press Enter. Reference labels stay read-only.

## Tools and selection

Click the arrow on a drawing button or right-click it to change method.
The button remembers the last method you chose during this session.

- Choose **Midpoint line** under **Line** to pick the middle, then either
  end. A construction point and a Midpoint rule keep the line centred.
- **Centerline** draws one construction line. With one such line in the
  sketch, Revolve selects it by default. In Mirror, select the curves and
  choose **Mirror about centerline**. With several possible axes, pick one.
- **Line** starts a polyline. Click to add each side. Click its snapped start to close
  it, or its current endpoint to end the chain. Escape ends the chain. A second Escape
  returns to **Select**. With PlaneGCS, each new side and its Coincident joints make one
  draft Undo step, including the closing joint. Without PlaneGCS the sides stay independent.
- **Rectangle** takes two opposite corners. For exact sizes, pick the first corner,
  type the width in the displayed unit, press Tab, type the height and press Enter or click
  **Place rectangle**. The pointer chooses the quadrant. A leading `+` or `-`
  sets the direction of that coordinate explicitly.
  With PlaneGCS, the four sides share four Coincident joints, two Horizontal and two
  Vertical rules. Typed sizes add two Distance rules.
  Undo removes the whole rectangle in one step.
- Open the arrow on **Rectangle** or right-click it for two more methods.
  **Center rectangle** starts at the centre. Pick any corner or enter the full
  width and height. The construction point marks the centre. With PlaneGCS
  a Midpoint rule keeps it halfway between opposite corners.
  **3-point rectangle** starts with the endpoints of one side. The third pick
  sets the perpendicular height on either side of that line. After the second
  pick you can type the width and height instead. Leave the width blank to
  keep the picked length. PlaneGCS keeps the corners square while the first
  side can rotate. Without the solver, both methods place the sized geometry
  without driving rules.
- Press **Space** after drawing a line to continue it with a tangent arc.
  Click the end of the arc, then press **Space** again to resume straight
  segments. **Tangent arc** in the arc menu starts at the end of the last
  regular line. The Tangent rule keeps the joint smooth.
- **3-point arc** takes the start, the end, then a point on the desired side of the
  chord. The preview follows the sweep through that point, including a long arc.
  If the three points lie on one line, pick another third point.
- Choose **Center arc** from the arrow on **3-point arc**. It takes the centre, the start, then the end direction. The start sets
  the radius. The shorter sweep follows the turn from the start to the last pick.
  A half turn goes counterclockwise. Swap the two rim picks to reverse a shorter arc.
- **Spline** passes through the points you pick. Move the pointer to preview
  the next span. With two or more points, press Enter or choose **End spline**
  to leave the curve open. With at least three points, click the ring around
  the first point or choose **Close spline** to make a smooth closed contour.
  **Back**, Backspace or Undo removes the last pick. Escape cancels the stroke.
  If the curve crosses itself, back up and choose a different point.
- **Slot** takes two end centres and a width in the displayed unit. For mouse placement,
  set **Width** before the first pick. The straight length is the distance between centres. The
  overall length is that distance plus the width. Select either dimension to edit it.
- **Polygon** takes a centre and a second point. Enter 3 to 255 sides.
  **Inscribed** places a vertex at the second point and sets the vertex radius.
  **Circumscribed** places the midpoint of a side there and sets the perpendicular
  distance from the centre to that side. The construction circle runs through the
  vertices in both cases. Select the dimension to change size. To change the
  number of sides, undo and place a new polygon.
  When changing the centre-to-side distance, a regular polygon keeps
  its winding. If the first solve folds a side back, the solver retries
  from the same polygon scaled about its centre. No extra dimensions
  are stored.
- Both tools preview the outline after the first pick. Escape cancels it.
  Each finished outline is one undo step. With the solver, the automatic rules
  allow rotation and, away from the origin, translation. Without it, only the outline is added.
  See [CLI examples](edit-transactions.md#slots-and-regular-polygons).
- Under **Circle**, choose **Ellipse**. Click the centre, then the end
  of the first semi-axis. Click to set the perpendicular distance for the
  second. You can also point along the first axis and enter both lengths
  after the centre pick. With the solver these become driving dimensions.
  Use Coincident on the two centres to make a circle concentric with an ellipse.
- **2-point circle** uses the ends of a diameter. **3-point circle** passes
  through three non-collinear points.
- With **2 tangents**, click two lines or circles near the intended contacts,
  then a point on the new circle. With **3 tangents**, pick a third line or
  circle instead. The picks choose the side. The solver keeps one Tangent
  rule per contact. Tangent methods and Midpoint line require the solver.
- **Circle** takes a centre and a point on the rim. Escape cancels the pending circle.
  A zero radius adds nothing. For a ring, draw an outer and an inner circle. To keep them
  concentric when edited, select both centres and choose **Coincident**.
- **Point** places a standalone point. **Construction** marks new geometry as auxiliary.
  For a selection of existing curves, the construction toggle makes them auxiliary, or
  makes them main curves if all were already auxiliary.
- **Select** picks curves, handles or constraint labels. Point handles take priority at
  line and arc ends, arc and circle centres and standalone points. Shift-click adds or
  removes an operand and can reach the other endpoint at a shared corner. Clicking
  empty space clears selection.
  To address a completely obscured curve separately, use its UUID in a CLI edit.
- **Delete** or Backspace removes the selection. The form counts the constraints that
  reference deleted curves and includes their removal in the transaction. You can select
  arcs, delete them and change their construction flag.

Escape cancels a pending rectangle or arc. With PlaneGCS, an arc endpoint snapped
to an existing handle adds a Coincident joint. On a centre arc the end must land
on the rim for this to happen. Without PlaneGCS these tools place the geometry
without adding constraints or dimensions.

## Keep a hole 5 mm from an edge

1. Right-click a planar face and choose **New sketch…**. Choose **Project** and
   point at the model edge. When the edge lights up, click it. A second click
   selects the existing projection. Click a vertex to bring in a point instead.
2. Choose **Circle**. Place its centre near the edge and pick a point on the rim.
   Leave enough room for the hole on the intended side of the edge.
3. With PlaneGCS, choose **Select**, click the centre and Shift-click the
   projected line away from its ends. Choose **Distance**, enter **5** in
   **Value** and choose **Set**. The centre stays 5 mm from the line, on
   that side, even if the edge moves. Add a second distance to another
   edge to locate the centre along the first one.
4. Choose **Finish**, then **Extrude…** and **Cut**. Set the direction into
   the plate, enter the depth and choose **Apply**. Change the plate size
   and reopen the sketch to check the dimension.

For a lid, choose **Project** and click the planar rim of the open box.
**Outer rim** adds the complete outside loop as profile geometry, including
the trimmed lines and arcs at rounded corners. Choose **Holes** for only
the inside loops or **All loops** to include both. The whole selection
is one Undo step. A missing or unsupported edge leaves the sketch unchanged.

Projected geometry is violet when unselected. Individual edge picks start
as construction geometry. Clear **Construction** for a selected edge to
include it in the profile. Points always stay out of the profile. You can snap to a
projection, use it as a boundary for **Trim** or **Extend**, or make a separate
copy with **Offset**. Detach a link before changing the linked geometry itself.

The panel names the source operation and the kind of entity. Choose a straight
edge, a circle or arc parallel to the sketch, an elliptical edge or a vertex. A perpendicular
edge projects to a point, so pick its vertex. Imported STEP geometry and
operations that depend on the drawing cannot supply a link.

You can also link a sketch that already cuts or extends a Body. The picture
shows the finished Body, and the link reads the edge from the Body as it was
before this sketch. An edge that the sketch itself made cannot be picked.

### Repair a projection

If a feature removes an edge, open **Edit sketch…** and use **Lost projections**
to select the affected curve. Its last saved position lets you recognise it.
Choose **Replace…** and click another edge or vertex to keep the curve's ID
and rules. **Detach** keeps the displayed geometry as an ordinary curve.
Both actions are also available by right-clicking the projection.
**Delete** removes the curve and its rules. Repair all lost links before
**Finish**. Each action has its own draft Undo step.

## Edit a spline

In **Select**, drag any marked point to reshape the curve. Click a point
and choose **Insert after** to add a point halfway along the next span's
parameter interval. The last point of an open spline offers **Insert before**.
Drag the new point into place. To remove just one point, select it and choose
**Delete point**. Remove its constraints first. To remove the whole spline,
select the stroke between points and choose **Delete**.

Each completed spline, drag, insertion or deletion takes one Undo step.
Constraints follow their original points when you insert or remove neighbours.
To make a smooth joint, select an end of an open spline and Shift-click
the end of a line or arc. If they already meet, click the same spot twice,
holding Shift for the second click. Choose **Tangent**. Drag the line
or a spline point to reshape the curve. The joint stays smooth. You can
constrain both ends independently. Delete the tangent rule to free an end.

A spline point can lie on a line, circle or arc. The spline itself cannot be
a Point on curve target or an axis. Trim, Extend and Offset
are unavailable on splines. Use a closed spline for an extrusion or cut, or
join an open spline to the rest of the profile.

## Trim and extend

Choose **Trim** and hover over a line, arc, circle or ellipse. Click the red portion to
remove it. The cut stops at the intersections on either side, including those
with construction geometry. On a circle you need two distinct intersections.
For **Extend**, hover near the end of a line or arc to see the added length
in green. Click to extend to the nearest crossing with another drawn curve.

The edit uses the solved drawing. A surviving endpoint keeps its constraints.
A note over the drawing names removed constraints. Released points stay where
you saw them. New ends meet an existing endpoint with **Coincident** or the interior
of a curve with [**Point on curve**](sketch-constraints.md). Contacts need
PlaneGCS. If a solve fails or would move the drawing, the draft stays as it
was. Each click that changes the drawing has its own draft **Undo**.

For a round end, draw a 60 × 20 mm rectangle. Centre a circle on the middle
of the right side and set its rim at the top right corner. Trim the right
side, then the left half of the circle. The three remaining sides and the
outer semicircle now form a closed profile.

## Fillet and Chamfer

Choose **Fillet**, enter the **Radius** and move over a corner. Check the
preview, then click. A new arc touches both shortened sides. Try a 60 × 40 mm
rectangle and click all four corners at 5 mm. The dimensions still measure
the full width and height. With PlaneGCS, the four arcs share **Fillet1**
(or the next free name). Change it in **Parameters** after **Finish**.
Different radii in this draft get separate parameters.

Choose **Chamfer** for a straight cut. Enter **Distance** or enable **Two
distances** and enter **Second** as well. Pick the first side, then the second
to control which gets which distance. A single corner click uses drawing
order. On an arc the distance is a straight chord from the old corner.

Both tools accept lines and arcs meeting at their ends. At a branch, click
the two sides away from the joint. **Esc** clears the first pick. A projected
edge can locate the corner but must be detached before shortening it.
Keep some length on both sides. A radius that consumes either side shows
the limiting size. **Undo** restores one corner, including its rules.

Without PlaneGCS the same picks change the coordinates of an unconstrained
drawing. No rules or shared parameters are created.

## Sketch patterns

To drill a flange, open a sketch on its top face. Choose **Patterns** and
**Bolt circle**. Enter the centre coordinates, the pitch circle diameter
and the hole count. **Add pattern** places the first point on the positive
X side and the rest at equal angles. The centre stays clear. Choose **Finish**,
then [Hole](holes.md) to drill all the points together.

For other layouts, choose **Select** and Shift-click the points or curves
to repeat. Clicking a handle selects its whole curve for the pattern.
Choose **Patterns**, then choose one of the following layouts.

- **Rectangular** uses columns along sketch X and rows along sketch Y.
  Enter signed, nonzero steps. Use one row for a single line of copies.
- **Circular** rotates the selection around the given centre. Leave **Step**
  blank to divide a full turn evenly. For a partial turn use a signed angle
  that keeps the last copy within one turn of the original.

In **Bolt circle** or **Circular**, use **Center** to choose a sketch
point, line end or circle centre. The copies follow it after an edit.
Choose **Coordinates** to enter a fixed position instead. Use a construction
point if the centre should not itself supply a drill position to Hole.

Counts include the original. Each pattern has 2 to 1000 placements. A sketch
can generate up to 100000 curves and spline points. The originals stay
editable. The copies follow their solved positions and construction flags.
Select the saved sketch and open **Parameters…** to edit counts, steps or
bolt diameter. To delete a pattern, open **Patterns** and click **Remove**
beside its name.

In an edit request, use `add_constraint` with a rule like this one.

```json
{"kind":"pattern","pattern":{"layout":"bolt_circle",
 "center":{"x":{"value":0,"unit":"mm"},"y":{"value":0,"unit":"mm"}},
 "diameter":{"value":44,"unit":"mm"},"count":6}}
```

A bolt circle or circular pattern can also carry `center_point`, for example
`{"curve":"01980000-0000-7000-8000-000000000022","at":"center"}`.
Keep the numeric `center` in the request. When linked, the point in the
solved drawing supplies the position.

For `circular`, supply `sources` (an array of curve UUIDs), `center`, `count`
and an optional angle `step`. For `rectangular`, use `sources`, `columns`,
`rows`, `x_step` and `y_step`. Give lengths and angles explicit units.
Use `set_expression` on the sketch with the rule UUID in `constraint`.
The slots are `sketch_count` (columns or circular count), `sketch_rows`,
`sketch_step_x`, `sketch_step_y`, `sketch_step_angle` (explicit steps)
and `bolt_diameter`.

## Mirror

Draw one side of the profile. Use a straight construction line for the axis
if it should stay out of the solid. Choose **Mirror** and click curves to
select or deselect them. Click **Choose axis** and move over a line to
preview the other side in green. Click the line to make the copy. You can
also select curves with **Select** and Shift before choosing **Mirror**.
**Change selection** goes back to the curve picks.

For example, draw half a flange with both open ends on the axis and two
circles for holes. Select the three outer sides and the holes, leaving out
the axis. Mirror them, then drag a hole centre with **Select**. With PlaneGCS
the opposite hole follows. Fix the axis if it must stay still. Ends on the
axis stay joined. Points already on it stay single. Construction geometry
stays construction. **Undo** removes the entire copy in one step.

Without PlaneGCS, Mirror reflects the coordinates once. Subsequent edits
are independent. See [the CLI request](edit-transactions.md#mirror-sketch-curves).

## Offset

Choose **Offset** and enter a positive **Distance** in the displayed unit. Click
a line, arc or circle. The selected chain lights up. Offset follows shared
endpoints in both directions and keeps construction geometry separate.
A branch needs a more specific [CLI selection](edit-transactions.md#offset-a-chain).

Move to either side of the chain. The green preview shows the entire copy.
Click to place it, or press **Esc** to clear the chain. If a curve collapses,
two neighbours cannot meet or the copy crosses itself, reduce the distance
or try the other side. One **Undo** removes the whole copy. Choose **Finish**
to save the sketch. Offset uses PlaneGCS for the [new constraints](sketch-constraints.md#offset-copies).
The default copy has free spacing. To adjust the whole chain later, select
**Keep distance** before placing it. Note the parameter name shown beside
the option. After **Finish**, edit that length in **Parameters**.

For a wall, draw a 40 × 30 mm rectangle, enter 5 mm and pick its bottom edge.
Click inside for a 30 × 20 mm inner boundary. Finish and extrude by 5 mm.
The wall volume is 3000 mm³. With **Keep distance**, reducing the length to
3 mm gives a 34 × 24 mm inner boundary and a wall volume of 1920 mm³.
Placing the initial 5 mm copy outside instead gives 4000 mm³.

## Dragging and snapping

In Select, drag a line endpoint, circle centre or point to move it. Drag the rim of a
circle to resize it around its centre. A dimensioned radius holds the rim in place.
Object snaps, guides and the grid determine the target. An unconstrained joint can
separate even when two stored coordinates are identical. For joined endpoints,
dimensions and constrained movement, see [sketch constraints](sketch-constraints.md#dragging-and-snapping).

## Drawing and profile

An empty sketch, an open chain or a drawing made entirely of points or construction
curves is a built drawing if its plane and sketch solve succeed. A sweep needs more:
every main Line, Arc and Circle must belong to a closed boundary. A dangling main
line invalidates the profile even beside a closed rectangle. Mark a reference line
as construction to exclude it. Points never contribute to the profile.

You can draw segments in either direction and in any order. A stored line end keeps
its identity even when the loop traverses it backwards. An arc follows the signed
difference from its start angle to its end angle. Nested circles produce an analytic
annulus with a genuine hole. Use [Extrude or Revolve](extrude-and-revolve.md#sketch-regions)
on the finished sketch to create a solid.

In **Select**, look for orange rings at both free ends and the distance
between them in the drawing units. Click **Open ends** to face the plane
and frame the gap. A branch marks the joint where a tail starts. Two
crossing lines have a marker at their intersection. Trim the extra segment
or make it construction geometry. On a saved drawing, select the sketch
in Model and click the same link under **Details**. Zooming leaves the
sketch and its Undo history intact. A sketch used by a rib or as a
sweep path can stay open. Its free ends have no warning rings.

## Finish, Cancel and Undo

**Undo** and **Redo** operate on the draft while the form is open. **Finish** submits
all its changes in one document Undo step. It can create an empty sketch. Finishing an
unchanged, solvable saved sketch costs no version. **Cancel** discards the draft.
Tab switching parks it in memory. If the tab accepts a different version, cancel the
stale draft and reopen the sketch. Closing its tab or quitting asks about unfinished work.

A failed sketch on a built plane can be opened at its stored coordinates with its
solver diagnosis. Click a rule in the conflict message to select its highlighted marker.
Edit the dimension or delete the rule. Finish preserves the draft,
its history and the accepted version if the remaining constraints cannot solve or a
previously built feature would fail. For example, a cut that consumes a profile can
prevent you from opening that contour. A build without PlaneGCS cannot open a document
containing sketch constraints.

## On the command line

Read the sketch and curve UUIDs with `inspect --json`. In a [versioned edit](edit-transactions.md#drawing-curves),
`add_sketch` creates the drawing, `add_curve` appends a curve, `set_curve_geometry`
changes its coordinates, `set_construction` changes its role and `remove_curve`
removes it. Keep a curve's UUID and kind to preserve its identity. Include any
constraint removals explicitly. Use `rebuild --cold` to see the profile diagnosis.

For a new XY part, the CLI also provides `create-sketch-extrude`, `create-circle-extrude`
and `create-annular-extrude`. Each takes a JSON request and a new output path. The
polygon request uses `request_version: 1`, `points_mm` and `height_mm`. The circle and
ring requests use `schema_version: 1`, `center_mm` and `height_mm`, with `radius_mm`
or the pair `outer_radius_mm` and `inner_radius_mm`. These create a saved sketch and a
blind extrusion. A later general sketch edit can change either circle by its own UUID.

The polygon template takes 3 to 256 distinct vertices in either winding, with implicit
closure. Repeating the first vertex, a tolerance-sized area, a collinear turn or touching
edges refuse. Its linear tolerance is 0.000001 mm. The templates bound coordinate
magnitudes and extrusion height at 1,000,000 mm. Circle radii must be finite and positive.
The annulus template requires a common centre, a smaller inner radius and a wall at
least 0.001 mm thick. These are input limits of the template commands. Each publishes
a new file without overwriting an existing destination.

[Drawing and profile](decisions/0013-sketch-drawing-and-profile.md) explains what a sweep
reads. [Viewport editing](decisions/0014-sketch-mode.md) defines draft ownership, and
[sketch interactions](decisions/0018-retire-canvas-forms.md) lists routes for editing existing drawings.
