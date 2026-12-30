# Delete and move faces

A supplier has moved a bolt hole. Fill the old hole, then place the new one
with [Hole](holes.md). If only the plate thickness changed, move a face.
Both operations add a step to the Body's history. You can edit that step
later, even if the original part came from a STEP file.

## Start with a solid

For a STEP assembly, expand the import above the tree and choose the
occurrence you want. Click **Make body**, then **Apply**. The other copies
keep their original geometry. A part left in the imported scene has no Body
to edit. See [Machine a STEP part](step-bodies.md).

Click a face and choose **Delete faces…** or **Move faces…**, or right-click
the face. You can also
start from a Body in the tree and click faces with the form open.

## Fill a hole

1. Click the cylindrical wall inside the hole. Choose **Delete faces…**.
2. For a plain through hole, that wall is enough. For a counterbore,
   include the shoulder and the wider wall above it. For a countersink,
   include the cone.
3. Hover over **Select group** to see the proposed faces. Click the button
   to add them together. Check the count. Click any unwanted face again to
   remove it. You can also browse the selection with the arrows and choose
   **Remove face**.
4. Check the preview and click **Apply**. The surrounding faces extend
   across the opening. One **Undo** brings the hole back.

![Counterbore wall, shoulder and bore highlighted on the imported plate](images/delete-group.png)

![Plate after filling the hole](images/delete-result.png)

For a pocket, include the bottom, the walls and any island you want to
remove. For a boss, include the top and the walls. For a chain of rounds,
include the patches where the rounds meet. A suggestion follows the
boundaries and joins of the displayed faces. It can miss a detail or
include more than you intended. You control the final list. Clear
**Preview** to check the original part while selecting.

If a selected face would survive or the neighbouring faces cannot meet,
the operation fails. Removing the entire top of a box would open the solid.
To make it shorter, move the top inward instead.

## Add or remove material

Select a plane or a cylindrical face and choose **Move faces…**. A cone,
sphere or spline cannot be offset with this command. Drag the arrow along
the face normal or enter a signed **Distance** in the document's length
unit. You can also type a length such as `2 mm`, a length parameter such as
`allowance`, or a formula such as `2 * allowance`. The arrow is available
for numeric distances. Turn the view if the arrow points straight at the
camera.

![Distance field and arrow on the selected face](images/move-distance.png)

A positive distance adds material. Moving the top of a 10 mm plate by
`2 mm` makes it 12 mm thick. Moving the wall of a 14 mm bore by the same
amount makes the diameter 10 mm. A negative distance widens the bore.
Each selected face follows its own normal. Use [Move](move-bodies.md) to
translate the whole part.

A constant-radius round between intersecting planes can follow a moving
wall while keeping its radius. Leave the round out of the selection.
A slot end between parallel walls cannot follow this way. The operation
also stops if a wall would cross another wall or a spline intersection
cannot be rebuilt safely. When the refusal identifies a unique blocking
face, the view highlights it. Try a smaller distance or revise the
selection.

## Revise an edit

Open the saved operation in the tree. Pick on the Body as it was just
before that step. Later features return after **Apply**. **Cancel** drops
the trial and keeps the accepted model. The same operations are available
in CLI edit requests for [deletion](edit-transactions.md#delete-faces)
and [offset](edit-transactions.md#move-faces).
