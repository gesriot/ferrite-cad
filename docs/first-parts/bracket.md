# Bracket with a rib and screw holes

[Box](box.md) · Bracket · [Shaft](shaft.md)

Reinforce a right angle with a triangular web. Two 5.5 mm holes through
the long leg give normal clearance for M5 screws. The bracket is 24 mm wide
and both legs are 8 mm thick.

Start with no documents open in a [build with Open CASCADE and
PlaneGCS](../../README.md#build-for-use). Ribbon captions omit the ellipsis.
**New sketch…** appears as **Sketch** in the Sketches group.
Hover over an icon to see its caption. In a narrow window, open the
group menu if a command is hidden.

Work in millimetres. During a sketch, watch the coordinate
pair in the right panel as you move the pointer. The first number increases
to the right, the second upwards. Click when both match the step.

For the **Set** step, click the old number, select all with Ctrl+A
(Cmd+A on Mac) and type the new value. The next click leaves the field.

## Draw one diagonal

1. Click **Angle bracket** under Examples. The unsaved example has an L-shaped end facing up.
2. Pick the **L-shaped face** midway along its longer arm. The entire L lights up.
3. Choose **New sketch…** on Model. The Sketch tab opens and the L faces you.
4. Choose **Line**. The tool is highlighted.
5. Click **Off** immediately left of **Grid**. The list shows five grid options.
6. Click **1 mm**. The coordinate pair now advances in whole millimetres.
7. Place the start on the bracket at `12, 24`. A line follows the pointer inside the angle.
8. Place the end on the bracket at `24, 12`. The diagonal slopes down to the right.
9. Choose **Finish**. The sketch appears in the tree.

Leave both ends short of the walls. Rib extends the line to the walls
at (8, 28) and (28, 8). Closing a triangle would give it the wrong input.

## Fill the corner

10. Choose **Rib…** in Create. The panel shows **1 line** and a thickness of 3 mm.
11. Click **Negative**. The rib will grow from the end face into the width of the bracket.
12. Click **Apply**. A triangle fills the inside corner.

![A triangular rib spanning the two inner walls](../images/bracket-rib.png)

The orange **Open ends** markers belong to the sketch. Look for the
grey triangle extending beyond both markers to meet the walls.

13. Switch to **View**. The orientation buttons appear.
14. Choose **Iso**. The front of the long leg faces you.
15. Switch to **Model**. The modelling tools return.

## Drill a pair of holes

16. Pick the **front face** of the long leg near its free end. The 50 × 24 rectangle lights up.
17. Choose **New sketch…**. The rectangle faces you with the origin at its lower left.
18. Choose **Point**. The point tool lights up.
19. Click **Off** immediately left of **Grid**. The grid list opens again.
20. Click **1 mm**. The coordinates snap to whole millimetres.
21. Place the first point on the front at `38, 6`. One centre appears near the lower right.
22. Place the second point on the front at `38, 18`. Two centres line up 12 mm apart.
23. Choose **Finish**. The second sketch is selected.
24. Choose **Hole…**. The panel counts two holes.
25. Click **Custom**. The list offers clearance and tapped holes.
26. Click **Clearance for M5**. Check **Normal**, diameter 5.5 mm, **Through all** and **Simple**. Leave **Reversed** clear.
27. Click **Apply**. Two circles open through the front face.
28. Switch to **View**. The orientation buttons return.
29. Choose **Iso**. Both openings and the rib are visible.
30. Switch to **Model**. The feature tree remains on the left.

## Thicken the rib

31. Select **Rib 1 · Rib** in the tree. Its row lights up.
32. Press **Enter**. The rib settings open.
33. Set **Thickness (mm)** from `3` to `4`. The field shows the new width.
34. Click **Apply**. The rib is thicker and both holes remain open.

![A 4 mm rib and two through holes in the long leg](../images/bracket.png)

## Save and print

35. Click **Save**. A file dialog opens.
36. Save as `bracket.fcad`. The tab loses its asterisk.
37. Click **File**. The export commands appear.
38. Click **Export STL…**. The only body is checked.
39. Click **Save STL…**. A file dialog opens.
40. Write `bracket.stl`. The file appears in the chosen folder.

In your slicer, put the L-shaped end with the rib flat on the bed.
Check the first layer for the triangle and the layer preview for two
clear openings. Print at the original scale in millimetres.

Next, [make a shaft with a slot and thread](shaft.md).
