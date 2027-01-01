# Navigate the window

With no document open, choose **New**, **Open** or **Import STEP…**. Select
**Plate**, **Washer** or **Angle bracket** to start with a fresh, unsaved
copy. Save it under your own name.

New documents have numbered names such as **Untitled 1**. Hover over a
tab to check its Body and sketch counts, last operation in rebuild order
and how long ago this version was loaded. The recovery list also shows
the contents and age of each copy.

**Recent files** shows the last ten documents opened or saved, their folders
and when they were last used. Hover over a row for the full path or over the
date for the exact time. The
same list is available under **File** while you work. Selecting a file that
has moved or been deleted removes just that entry and shows its name. The
list is separate from the tabs offered by **Reopen** and from crash recovery.

The top row holds **File**, the quick document commands and the document tabs.
Under it, **Model**, **Inspect** and **View** switch the row of commands.
**Sketch** appears and opens by itself while you edit a drawing. Hover over an
icon for its name, purpose and key. In a narrow window, some groups show
only icons or fold into menus. Click the group name to see its commands.
**Model** on the left lists Body history, planes and free sketches.
The right panel shows the part size, body count and mass when available.
The dimensions span the displayed meshes along X, Y and Z, including hidden
bodies. Expand **Visibility** to select or hide a definition. Select a row
or pick geometry for details, actions and material settings.

The window and 3D view follow the system appearance. In **View → Theme**,
choose **Light** or **Dark** for this session, or **System** to follow the
system again. The setting applies to all document tabs.

The interface language can be changed in **View → Language / Язык** or from the
start page (**System**, **English** or **Русский**). The choice applies
immediately across all tabs and is saved between launches. See
[Russian interface](russian-interface.md) for the English–Russian glossary.

The bottom strip uses one line at rest. It expands for progress, questions
and messages. Long messages scroll. The remaining rectangle is the 3D viewport.
A modal decision disables competing actions.

The first window fits the screen. Drag either panel divider to adjust its
width. On exit, FerriteCAD remembers both widths, the window size and its
position in the same user folder as the list of tabs. If you quit while
maximized or in full screen, the next launch uses the last normal size and
position with the latest panel widths. Damaged settings are replaced on
exit. Settings from a newer version are left intact. If a display is
disconnected, the window returns to an available screen. On systems that
control window placement, the desktop chooses the position.

On supported graphics adapters the viewport smooths outlines and sketch
strokes with four samples per pixel. Picking uses the same pixel thresholds
with or without smoothing.

## Close the window

Close the window or choose Quit to [review unsaved work](unfinished-work.md#quit).
Closing cancels pending opens, recovery reads, tab switches, drags, STL options,
replacement questions and manual path entry. Finish or dismiss a system file
chooser first.

If an edit, Undo, Redo, checkpoint operation, creation or export is still running
after 200 ms, choose **Close when finished**, **Stop and close** or **Cancel**.
Waiting includes the completed result in the review. Stopping leaves the last
accepted model available to save and ignores any late result.

During Save or Save As, the window waits for a successful write. **Cancel**
stops closing and lets the write continue. After three seconds **Close without
waiting** lets you leave with the last [recovery copies](document-crash-recovery.md).
A failed save keeps the window open and explains the problem.

## Enter a size or angle

The unit beside a field follows the active document. In an inch document,
`0.25`, `0,25` and `1/4` all mean a quarter inch. Type `25 mm` or `1/4 in` to
choose a different unit for a single entry. You can also enter `90 deg` or
`1.5 rad` in an angle field. Reopening an operation shows its value in the
current units and keeps the original precision until you change the field.

If a dimension is refused, read the value in the document units. For
example, enter `-6.35 mm` as a fillet radius in an inch document and the
message shows `-0.25 in`. Names such as `Plate 25 mm` keep their spelling.

For a dimension that stores an expression, enter a parameter name or a
formula such as `wall / 2`. Use explicit units on lengths inside formulas,
as in `wall + 1 mm`. A number used as a multiplier has no unit.
See [expressions and parameters](expressions.md).

## Export a drawing

1. Choose **File** → **Drawing…**. The sheet uses the accepted model,
   including unsaved changes. Camera position and temporary visibility have
   no effect. Keep **All** or select bodies and STEP imports from the list.
2. Choose views and a landscape sheet from A4 to A2. Set **Scale** to
   `1:2` for half size or `2:1` for double size. Turn off **Hidden edges**
   to remove dashed lines or **Tangent edges** to remove blend boundaries.
3. Choose **Preview**. The top view sits above the front view. Long and
   short dashes mark cylinder axes. If the views do not fit, reduce the
   scale, select fewer views or choose a larger sheet. If STEP geometry
   is missing, hover over the warning for the list of missing parts.
4. Choose **Save SVG…** to write the sheet you previewed. After changing
   a setting, choose **Preview** again before saving. **Stop calculation**
   keeps the settings. **Cancel** closes the drawing without writing a file.

Print at 100% to keep the specified scale. See the [drawing command](cli.md#export-a-drawing)
for the same options on the command line.

## Dimension a saved sheet

For an editable document without a sheet, choose **Create sheet**.
The sheet fits its views to standard paper sizes and scales until you
set your own. Metric sheets start in first angle (E), with Top below
Front and Right on the left. Inch sheets start in third angle (A). Enter the part title and choose **Save sheet**. Switching back
to **3D model** before saving discards the preview. Save the document to
keep **Sheet 1** with the part. **File** → **Drawing…** remains available
for a quick SVG with separate settings.

- **Layout…** sets the projection, paper, scale, general tolerance and
  surface finish. Clear the scale field for automatic sizing. Applying
  the layout arranges the views again.
- **Add view** places an absent view. Use **Select** and drag inside a
  view to move it. Front stays aligned with Top and Right.
- Choose **Section**, then **Vertical cut** or **Horizontal cut**. Click
  an orthographic view to locate A–A. The section includes all material.
  Avoid longitudinal cuts through ribs and fasteners. Drag the section
  to move it. Choose **Section** → **Remove section** to clear it.
- **Auto** places overall sizes, walls, steps, bore locations, depths
  and thread callouts. Check the warnings beside the title block.
  Running it again keeps manual dimensions. A dimension becomes manual
  when you move it.
- Double-click a dimension or select it and choose **Tolerance…**.
  Enter a deviation (`±0.05`), limits (`+0.2/-0.1`) or a fit (`H7`).
  Optional text follows the reading.
- Choose **Leader note…**, enter the text and choose **Apply**.
  Click the tip and then the text position.
- Choose **Length** and click an edge. For **Diameter** or **Radius** pick
  a circle. For **Hole / thread** pick the bore or threaded wall. Click the
  sheet to place the label. **Esc** cancels the current tool.
- For **Distance** pick two parallel edges, two centres or an edge and
  a centre in one view. For **Angle** pick two straight edges. Click to
  place the dimension.
- Choose **Select** and drag the number to move it. Click a number and
  choose **Delete** to remove it. Use the document's **Undo** and **Redo**
  commands to step through changes.

After editing the part, return to **Sheet 1**. Changed readings appear
in blue. Red **? MISSING** marks a reference that no longer resolves.
Delete the mark and pick the correct support again. Check material, mass
and units in the title block, then choose **PDF…** or **SVG…** to export
the current sheet. **Fit**, **150%** and **200%** affect the display only.

## Import a STEP part

Choose **Import STEP…** above Model. With a document open, choose **Current model**
to add the supplier's parts beside your work or **New tab** for a separate model.
With no open document the import starts a new tab. Choose **Browse…** or type
a path and click **Read file**. Check **Reader notes** for any findings.
**Cancel** discards the reading, even if the reader needs time to finish.
**Apply** embeds the file. The original file can then move or disappear.

You can also click a planar face and choose **New sketch…**. In **Make body**,
choose **Apply** to convert just that placement and start on **Selected face**.
For **Hole…**, place the centres on the face and finish the sketch to open
the hole settings. Cancelling before conversion leaves the import unchanged.
If the face cannot be identified, select it again on the converted body.

1. Expand the STEP entry above the model tree. Search by part name or click
   the required copy in the viewport. **Make body** and **Apply** convert that
   placement. To convert every usable part in the file, choose **Make all bodies**
   and review the list of parts left in the scene. The search only filters the
   list. It does not limit this command.
2. For a hole through a flat plate, click the top face of the Body and choose
   **New sketch…**. Place a **Point** inside the face and choose **Finish**.
   Select the sketch in Model and choose [**Hole…**](holes.md). Check the Body,
   diameter and direction, choose **Through all** and click **Apply**.
3. When the supplier sends a revision, expand the STEP entry and choose
   **Replace source…**. Read the new file and check the preview. If a fillet
   or chamfer has lost an edge, select its row under **Lost references**.
   Click an edge on the revised part or search the list by coordinates.
   Check the new result before applying. An unresolved reference can stop
   the edit.

Each **Apply** makes one Undo step. A source revision and its replacement
edges go together. **Cancel** keeps the previous source. Use
[**Save As…**](document-session.md) to keep a separate copy of the model.

## Modelling commands

Start a sketch, sweep it, work on the resulting solid, repeat features or open
the parameter table from the **Model** tab. Combine, [Move and Copy](move-bodies.md) and
[Split](split-bodies.md) are in **Bodies**, [Move and delete faces](direct-edits.md)
in **Faces**.

Select the input first or choose the command first. Without a suitable
selection the form says what to click, and matching geometry lights up under
the pointer. For Extrude and Revolve, click inside a closed region to use that
region or click a line to use the whole sketch. Hover over a disabled button to
see why it cannot run. Press it to read the same reason in the status strip.

Choose **Box**, **Cylinder**, **Sphere**, **Cone** or **Torus** in **Shapes**.
Select a datum plane or a flat face first to work on that support. With
neither selected, the shape starts on XY. On a face, the shape starts
centred between the face bounds. A box stays centred as you type its
length and width. Set **X** or **Y** to position the base corner of a box
or the centre of a round shape in the plane. Both take formulas. Clicking
in the view replaces both coordinates with the picked point. **Snap** sets the
spacing in document units and **Origin** returns to the plane origin.
On a face, choose **New body**, **Add** or **Cut**.

Click a number once to replace it, or again to position the caret.
Tab moves to the next field and selects its value.
Enter sizes or formulas and check the preview. **Apply** creates the sketch,
its driving dimensions and the extrusion or revolution in one undo step.
Edit those features in Model to change the result later. Revolutions on a
selected support also use a construction line and a perpendicular plane.

Choose a Body or one of its features in Model, or pick a face, edge or vertex
in the viewport. Commands use the current result of that Body, including
at a rollback position. **Copy…** can also follow a specific tree operation.
A later tree click takes precedence over the picture pick. With several bodies, select the one to change. Hover over an available
**Fillet…**, **Chamfer…** or **Cut…** button to see the target Body. The form
shows the same name, including the number for Bodies with matching names.

For a [variable fillet](fillets-and-chamfers.md#variable-radius), add one
edge, check **Variable radius**, click the start vertex.
Set **End radius** at the other end. The same controls
appear in **Edit Fillet radius…**.

With a single sketch and no bodies yet, **Extrude…**, **Revolve…** and
[**Helix…**](helix.md) use that sketch directly. For a Helix, set the axis,
pitch, turns and direction in the form.

For [**Loft…**](loft.md), select the first sketch. Add the other sections
in the tree or the form, then check their order before applying.

For [**Sweep…**](sweep-path.md), select the section sketch, then pick a
different sketch for the path in the tree, the list or the view.

Use [**Combine…**](combine-bodies.md) to add, cut or intersect existing
bodies. Pick the blue target and orange tools in the viewport, Model or the
form. Click a tool again to remove it. Model lists the operations
that consumed each tool. Select the tool and follow **Consumed by** to find
**Edit Combine…** and pick on the original bodies.

For [**Hole…**](holes.md), select a sketch with one or more main points.
Check the count and choose the target in the form if several bodies qualify.

Operation forms open in **Actions** beside the model. Scroll the fields to see
more options. The preview controls, message and buttons stay below the fields.
An amber outline marks the active text field. Use Tab to move between fields.
When a dimension opens selected, type to replace it. Press Enter once to
apply a valid change, including from the number field. Finish the digits
after a decimal separator first. To keep editing, click the model before
using a view key. A digit typed into a focused field changes its value.
Press Escape
to cancel after closing any open menu. A draft stays with its tab when you
switch documents. **Parameters…** opens a separate table.

To keep a copy, choose **Apply** and then [**Save As…**](document-session.md).
You can also use [CLI edit](edit-transactions.md) on a saved file.

## Find a saved reference

Point to a face, edge or vertex in the form to light it up through the
solid. Click the name to frame the element without turning the camera.
If a long name has an ellipsis in the middle, pause over it for the full
name. Select a feature in Model to review its inputs in the right panel. Expand
**Identifiers** on a selected element to copy its technical name.

**Top** and **Bottom** refer to the end and start of the original operation.
Turning or moving the part keeps these names. A side names its sketch curve.
An edge can name the two faces that meet there. Instance and part numbers
separate repeated geometry. **Plane 1** and **Sketch 1** are display names
for unnamed inputs. They do not rename stored objects.

**Missing** means that the saved choice no longer resolves at the step
that needs it. Remove the missing entry and pick its replacement before
choosing **Apply**. If the source is gone, only the kind and its original
operation may still be known. For a rejected Sweep section, point to the
unavailable command to see the curves that prevent the profile from closing.

## Preview an operation

Leave **Preview** checked to see the result before you choose **Apply**.
Change a value and pause briefly. During **Calculating preview…** the window
keeps the last successful preview on screen, or the original model if this
is the first change. **Preview shown** means the picture matches the form.

Keep **Preview** on while choosing edges for Fillet or Chamfer and faces
for Shell, Draft, Delete faces or Move faces. Click an edge or face to add
it. Click it again to remove it, even if the preview has rounded the edge
or opened the face. The blue marks show your list on the original body.
Point to a row to highlight its geometry in pale blue, or point to the geometry
to find its row. You can also use **Remove edge** or **Remove face**.

To choose with the keyboard, press Tab until the picking instruction shows
a counter. Use Left and Right to browse the original geometry and Enter or
Space to choose. For a list, choosing the same item again removes it. For a
start vertex or pattern axis, choosing another item replaces the previous one.

In a fillet preview, hover a numbered edge to highlight the rounded surface
it creates. Hover the round to find the corresponding row.

When editing an earlier operation, choose **This step** to pick on its input.
Wait for that body to load. Clear **Preview** to see it, or leave **Preview**
on to see the changed operation. Choose **Whole part** to check how later
features respond while you change dimensions. Return to **This step** to
select geometry. If the input cannot be built, use the list controls to
remove references. **Apply** rebuilds the complete history. **Cancel**
restores the previous view. Neither changes the rollback position.

Only the original body supplies names. To see it without the preview, clear
**Preview**. Apply a change first if you want to pick a newly created edge.

An invalid value or a failed operation also brings back the original model.
Correct the value in the form to try again. If **Identifiers** is available,
expand it to see the underlying errors.

**Cancel** discards the preview. Only **Apply** changes the document and
adds an Undo step. If you apply during calculation, the window uses the
current values in the form.

## Viewing a document

A fresh document view fits the geometry in isometric orientation. Switching
tabs keeps each view, including its projection, zoom and pan. Reopen the last
tabs to restore their views from the window settings. A missing or unreadable
view falls back to the initial fit.

Click **XY**, **XZ** or **YZ** in the empty viewport to start a sketch.
Once a body appears, choose **Sketch** to show these planes again. Click a
plane or a flat face, or use the plane buttons in the right panel.

Drag with the primary button to orbit or with the middle or secondary button
to pan. A drag started in the picture keeps its button when crossing a panel.
Releasing anywhere or losing focus ends the gesture at the current view. A
press started on a panel stays with the interface. The wheel over the model
zooms about the pointer on the camera's target plane. Over a scrollable panel
it scrolls that panel. Resize the viewport without changing model coordinates;
when it has no drawable area it has no picks.

The light follows the camera as you orbit. The indicator in the lower left
shows the positive world axes. Click a letter to look from that axis and
click it again to look from the opposite side. Click the centre for an
isometric view. The turn takes 180 ms, or happens immediately with reduced
motion. An end-on axis has its letter on the rim to keep the centre clear.

Perspective is the initial projection. Press O to switch between perspective
and orthographic while retaining the apparent size, target and orientation.
On macOS the trackpad can pinch to zoom, rotate to roll the view, or double-tap
with two fingers to frame a visible selection or the visible model. A second
double tap can restore the previous camera until another view action or resize.
The reference grid and drawn outlines supply no pickable topology. The
grid fades into the distance and disappears when viewed edge-on. The label
at the lower right gives the small cell size in the document's length unit.
Zooming changes the spacing in steps of 1, 2 and 5 per decade. Every tenth
line is stronger. The soft shadow below the visible model indicates its
extent and has no selectable geometry.

Press **S** to find a command. Type part of its name, for example **fil**,
and press Enter to run the first match. An unavailable command explains
what it needs. Press Esc to dismiss the search. Open **File → Keyboard
shortcuts** or press **?** for the list.

| Context | Keys |
| --- | --- |
| Model | K New sketch, E Extrude, R Revolve, F Fillet, H Hole, W Shell, M Move, C Chamfer, Q Move faces, X Section |
| Sketch | P Point, L Line, R Rectangle, G Center rectangle, C Circle, A 3-point arc, D Distance, T Trim, O Offset, X Construction |

While drawing a new sketch, press **E** to finish and open Extrude or **H**
to finish and open Hole. Use a closed profile for Extrude and points on a
body for Hole. **Finish** alone still returns to the previous tab. Check
the form and press Enter to apply the feature. Escape leaves the finished
sketch in place. Undo removes the applied feature first.

With the model idle, **Space** repeats the last Model command in this
document tab using the current selection. Pick the next input first or
follow the prompt. With no selection, a single body's size and volume
appear beside the model without a tree click.

Select the same geometry you would use with the corresponding button.
While sketching, A and O operate on the sketch. Shift+A and Shift+O
still frame the model and switch projection.

View shortcuts work with Shift, but not with Ctrl, Cmd (Super), or Alt (Option),
while typing in a field, or while a close, quit, or delete question is open.
Shortcuts use the layout's ASCII letter or digit when available and otherwise
the physical key position. On macOS, document shortcuts use the layout's
Command mapping first.

Use Cmd on macOS and Ctrl on Windows and Linux for document shortcuts.
New, Open, Close, and Save also work from a text field. Undo and Redo in a
focused field edit its text.

| Key | Action |
| --- | --- |
| Shift+F | Frame the selected entity in its placements, preserving the viewing direction. |
| A | Frame visible geometry. With no solid geometry, include sketches and plane origins. |
| V | Hide the selected definition in every placement. |
| I | Isolate the selected definition without revealing anything already hidden. |
| U | Show all definitions. |
| O | Switch between perspective and orthographic projection. |
| 1–6 | Look from the front, back, left, right, top, or bottom, respectively. |
| 7 or Home | Switch to the isometric view. |
| Cmd/Ctrl+N | Start a new document. |
| Cmd/Ctrl+O | Open a document. |
| Cmd/Ctrl+W | Close the active tab, with the same questions as its close button. |
| Cmd/Ctrl+S | Save. |
| Cmd/Ctrl+Shift+S | Save As. |
| Cmd/Ctrl+Z | Undo. |
| Cmd/Ctrl+Shift+Z | Redo. |
| Ctrl+Y | Redo on Windows and Linux. |

Each definition row has its own visibility control when geometry is available.
Hiding the selected definition clears its selection. Hidden geometry has no
pixels, hits or framing bounds, but its row stays accessible. **View** → **Restore**
brings back the previous arrangement once. Visibility and view commands do not enter
document Undo or change exports. An imported definition that cannot be meshed
shows the stored finding and current reason in the right panel, with no geometry to hide
or frame. An empty native Body is shown as empty.

## Look inside a solid

1. Choose **Inspect** → **Section**. The first cut crosses the middle of
   the visible model, parallel to XY. Press **7** to see the wall
   of a closed Shell or the bottom of a blind hole.
2. Choose **XY**, **XZ** or **YZ**, or use a datum from the document.
   To use a face, click a planar face and choose **Selected face**.
   A datum or face starts at zero offset. A STEP face sets a fixed plane at
   the clicked placement. The section follows a native face through edits.
   If its reference is lost, the last plane stays in place with a warning.
   Choose another plane to replace it.
3. Drag **Offset** or click the number, type a distance in the displayed
   units and press Enter. **Flip** keeps the plane in place and exchanges
   the visible and hidden sides. If the entire model vanishes or nothing
   appears cut, choose **Centre**. If the cut faces away, orbit or flip.
4. Click a solid patch of section colour to select its Body. A hole exposes
   the faces behind it. For overlapping cuts, smaller bodies take priority.
   Use **Off** or press **Section** again to return to the whole model.

You can move the section while previewing an operation. Pick inputs on the
visible part of the operation's input geometry. Sketches and the grid stay
whole. Measurements, exports, previews and Apply use the complete solids.
Each tab keeps its own view until you close it. Moving a section leaves the
document and its undo history unchanged.

## Model tree

Expand a Body to follow its construction order. The chain follows its tip and
stored predecessor links. A profile under a feature is a reference to its sketch.
A sketch used by a feature appears under that feature. Free sketches and
planes appear under **Other objects**. If the history cannot be read, the
window gives the reason instead of inferring an order. Selection and expansion
follow object identities within their tab. They survive a rebuild when the
object still exists. Selecting a tree row does not highlight its geometry in reverse.

Double-click a sketch or operation to edit it, or select its row and press
Enter. For a cut, Enter opens the extrusion settings. Use **Edit Cut…** in the
row menu for a supported circular tool. Right-click a row, press Shift+F10 or open **Actions** on the right
for the row commands. Press F2 for **Rename…**, then Enter to apply
or Escape to cancel. Undo restores the old name.

Rows with the same name carry numbers in document order. The same numbers
appear in forms and rebuild messages. Expand **Identifiers** for the selected row on the
right to copy its UUID.

Select a Body in Model or the definition list to see its X, Y and Z extents,
material volume, total surface area and solid count in the right panel. Each inner
shell bounds a closed cavity. Their count and combined volume exclude open
pockets and through holes. Choose a face for its surface and area, an edge
for its length or a vertex for its coordinates. Cylinders and circular edges
also show a radius. Expand **Identifiers** to copy a name digest or UUID.

The tab measures the selected geometry in document units and remembers the
answer until the version changes. A selection without measurable geometry
shows the reason. The [CLI report](cli-json-v1.md#measurements) gives the same
properties for every Body and its named entities.

### Measure between two elements

Click the first face, edge or vertex, then Shift-click the second. You can
also start with a Body in the model tree. While a form is open, finish picking
its inputs first. In **Section**, click an exposed face to measure the wall.
Clicking the filled cut selects the whole Body.

The right panel shows the minimum distance and the X, Y and Z changes from the
first point to the second. A line joins these points in the view. For two
holes, pick their cylindrical walls or circular rims. **Axes** gives the
centre spacing and **Minimum** gives the clearance. To measure from a hole
centre to a wall, pick the rim or cylinder and a flat face parallel to the
axis. **Axis to plane** measures to the plane of the wall. Pick a straight
edge parallel to the axis for **Axis to line**. For a 6 mm hole centred
10 mm from a broad wall, the minimum is 7 mm.

Parallel planes and
straight lines give their separation. For inclined planes or straight lines
the arc shows the smaller angle, up to 90°. Click a value to copy the number
without its unit.

The measurement follows a completed preview, Apply and Undo. If an element
disappears from the model, the right panel explains why the measurement was cleared.
Shift-click another element to replace the second pick. Click **Clear** or
make a new selection to start again. Measuring leaves the file and history
unchanged.

### Picking in the view

A selected face has blue diagonal stripes. A face under the pointer is
lighter with a dotted pattern. Selected edges are wider. When you orbit,
covered parts of a selection remain faintly visible through the model.
Hiding a body also hides its marks.

Hover and click use the same circular search in logical screen points. A
visible corner closer than 7 points takes priority over an edge closer than
6 points, then the face and definition directly under the pointer. The nearest
eligible sample wins within each kind. A silhouette edge can be picked from
either side when a face it bounds is visible in the same circle. A corner must
touch a visible face there and end the candidate edge, if there is one. A click
selects the most specific durable identity available. The inspector shows its
feature, type and derivation. Topology highlights appear in every placement of
the definition. A unique producer selects its tree row and expands its ancestors.
An absent or ambiguous producer leaves the tree selection alone and explains why.
Imported entities use their stored import object. Right-click a picked entity for
the commands of its tree row. A named edge also offers **Fillet…** and **Chamfer…**.
A named face offers **Shell…**, [**Draft…**](draft.md),
[**Delete faces…** and **Move faces…**](direct-edits.md) and, on a planar face,
[**New sketch…**](datum-planes.md). These open the same forms with the same
selection as the top buttons. Click elsewhere or press Escape to dismiss.

| Command | Result |
| --- | --- |
| **Delete** | Removes the object if the remaining document builds. Delete and Backspace work when a text field does not own them. |
| **Delete with dependents…** | Also offered when Delete is blocked by other operations. Lists the names and kinds to remove. Confirmation sends one explicit batch and makes one Undo step. Cancel sends nothing. |
| **Suppress** / **Unsuppress** | Changes one history feature and rebuilds its affected successors. Dependents keep their own suppression settings. |
| **Roll back to here** / **Roll to end** | Shows an earlier result or returns to the tip. The marker is part of the document. Later features remain in history and continue to evaluate. |

The deletion list follows profile, plane, support and parameter dependencies,
stored entity producers and presentation children. Removing a history root
includes its successors and leaves an empty Body. Removing the Body includes
its history. Other predecessor links can be spliced. The [edit transaction
reference](edit-transactions.md#removal-and-suppression) describes validation.
A build refusal leaves the version and picture unchanged. The tree marks a
deliberate rollback and later features outside the displayed result. A rebuild
warning takes precedence in the note. See [history rollback](decisions/0012-history-rollback.md)
for insertion at the shown position.

A feature row offers editors for its stored inputs. Select a row to
[edit a sweep](extrude-and-revolve.md), [edit a Shell](shell.md) or [edit a Draft](draft.md).
In **Shell…** and **Edit Shell…**, choose **Inward** or **Outward** and leave
the face list empty for a closed cavity. Use the top
row for [sketch editing](sketch-mode.md) and [parameters](expressions.md).
An open form, gesture or pending operation can disable a command.
The parameter form permits the two deletion commands for a selected parameter.

## Material and mass

Select a Body in Model and expand **Material** in the right panel. Choose a preset
or select **Custom** and enter a name and a positive density. The presets
are starting values. Check the density against the actual grade. Use g/cm³
in metric documents or lb/in³ in inch and foot documents. Choose **Apply
material** and save. **Clear** removes the assignment.

The right panel shows the mass, centre of mass and moments about the X, Y and Z
axes through the centre. Coordinates use the document length unit. Voids
have no mass. The total includes independent bodies, including copies.
Every contributing body needs a material and a valid result.

A copy starts with its source material. You can give it a different one.
Moving a body leaves its material alone. Combine uses the target material
throughout the result. A consumed tool has no separate mass.
See [material and mass of a Body](decisions/0051-body-material.md).

## Sketch drawings and solve reports

Built sketches draw on their evaluated planes, including open drawings and
sketches unused by a solid. Construction curves are distinguished from main
curves. Sketch mode owns selection of drawing elements and its draft. Outside
sketch mode these strokes do not take a definition pick. **Sketch solves** shows
reports for a selected sketch or while sketching. Redundant constraints
and conflicts remain available even with no sketch selected. A failed sketch shows recorded
constraint conflicts in the tree and panel. Reading either does not run the
solver again. See [constraints and dimensions](sketch-constraints.md).

## System file dialogs

Cancelling a file chooser selects no path and starts no operation. If macOS
cannot construct the Open or Save panel, the window shows a separate error
line and keeps the accepted picture, selection, form and job status. You can
retry. The next successfully opened chooser clears the error even if you cancel it.
This handling covers the known null panel constructor. Other panics propagate;
Windows uses the native backend's reported choice or cancellation.

On Linux, install xdg-desktop-portal with a FileChooser backend or zenity.
The window checks the portal descriptors in XDG_DATA_DIRS (by default
`/usr/local/share:/usr/share`) and looks for an executable `zenity` in PATH.
If neither is installed, the window explains the missing chooser and opens
a path field with the suggested directory and filename. This works for Open,
Save As (including the first Save), STEP, FBX, STL and SVG.

An installed chooser can return no file after cancellation or a startup
failure. No operation starts. Click **Type a path…** in the status strip to
enter a path, or take another action to dismiss the offer. The same file
checks apply to typed and selected paths. The window asks before replacing
an existing export. A path typed for Save As has to be a new file.

The [memory measurements](viewer-memory.md#the-september-incident) describe the
separate memory incident and what was observed.

[Tree operations](decisions/0011-tree-operations.md) and the
[document session](decisions/0005-document-session.md) explain which commands
change the model. [Viewport sketch interactions](decisions/0018-retire-canvas-forms.md)
describes gesture ownership when editing a drawing.
