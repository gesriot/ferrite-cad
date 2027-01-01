# Bracket with a rib and screw holes

[Box](box.md) · Bracket · [Shaft](shaft.md) · [Русский](ru/bracket.md)

Reinforce a right angle with a triangular web. Two 5.5 mm holes through
the long leg give normal clearance for M5 screws. The bracket is 24 mm wide
and both legs are 8 mm thick.

Start with no documents open in a [build with Open CASCADE and
PlaneGCS](../../README.md#build-for-use). Ribbon captions omit the ellipsis.
**New sketch…** appears as **Sketch** in the Sketches group.
Hover over an icon to see its caption. In a narrow window, open the
group menu if a command is hidden.

Work in millimetres with **Grid** set to **Auto**. During a sketch, watch
the coordinates in the right panel as you move the pointer. The first
number increases to the right, the second upwards. If the grid skips a
coordinate, zoom in or choose **1 mm**. Click when both numbers match.

When a number opens selected, type its replacement and press Enter to apply.
To change the view while editing, click the model before using a view key.

## Draw one diagonal

1. Click **Angle bracket** under Examples. The unsaved example has an L-shaped end facing up.
2. Pick the **L-shaped face** midway along its longer arm. The entire L lights up.
3. Choose **New sketch…** on Model. The Sketch tab opens and the L faces you.
4. Choose **Line**. The tool is highlighted.
5. Place the start on the bracket at `12, 24`. A line follows the pointer inside the angle.
6. Place the end on the bracket at `24, 12`. The diagonal slopes down to the right.
7. Choose **Finish**. The sketch appears in the tree.

Leave both ends short of the walls. Rib extends the line to the walls
at (8, 28) and (28, 8). Closing a triangle would give it the wrong input.

## Fill the corner

8. Choose **Rib…** in Create. The panel shows **1 line** and a thickness of 3 mm. The sketch lies on the end face, so **Negative** is already selected and the rib grows into the width of the bracket.
9. Press **Enter** to apply. A triangle fills the inside corner.

![A triangular rib spanning the two inner walls](../images/bracket-rib.png)

10. Switch to **View**. The orientation buttons appear.
11. Choose **Iso**. The front of the long leg faces you.
12. Switch to **Model**. The modelling tools return.

## Drill a pair of holes

13. Pick the **front face** of the long leg near its free end. The 50 × 24 rectangle lights up.
14. Choose **New sketch…**. The rectangle faces you with the origin at its lower left.
15. Choose **Point**. The point tool lights up.
16. Place the first point on the front at `38, 6`. One centre appears near the lower right.
17. Place the second point on the front at `38, 18`. Two centres line up 12 mm apart.
18. Press **H** to finish the sketch and open Hole. The panel counts two holes. You can also choose Finish and then Hole.
19. Click **Custom**. The list offers clearance and tapped holes.
20. Click **Clearance for M5**. Check **Normal**, diameter 5.5 mm, **Through all** and **Simple**. The direction reads **Into part**.
21. Click **Apply**. Two circles open through the front face.
22. Switch to **View**. The orientation buttons return.
23. Choose **Iso**. Both openings and the rib are visible.
24. Switch to **Model**. The feature tree remains on the left.

## Thicken the rib

25. Select **Rib 1 · Rib** in the tree. Its row lights up.
26. Press **Enter**. The rib settings open.
27. Type `4` over the selected thickness. The field shows the new width.
28. Press **Enter** to apply. The rib is thicker and both holes remain open.

![A 4 mm rib and two through holes in the long leg](../images/bracket.png)

## Save and print

29. Click **Save**. A file dialog opens.
30. Save as `bracket.fcad`. The tab loses its asterisk.
31. Click **File**. The export commands appear.
32. Click **Export STL…**. The only body is checked.
33. Click **Save STL…**. A file dialog opens.
34. Write `bracket.stl`. The file appears in the chosen folder.

In your slicer, put the L-shaped end with the rib flat on the bed.
Check the first layer for the triangle and the layer preview for two
clear openings. Print at the original scale in millimetres.

Next, [make a shaft with a slot and thread](shaft.md).
