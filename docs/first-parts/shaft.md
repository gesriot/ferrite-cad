# Shaft with a slot and thread

[Box](box.md) · [Bracket](bracket.md) · Shaft

Make a short shaft with four turns of M20 × 2.5 thread at one end and a
12 × 4 mm drive slot at the other. The slot is a rectangular pocket for
a flat driver.

Start on the page with no document open in a [build with Open CASCADE and
PlaneGCS](../../README.md#build-for-use). Ribbon captions omit the ellipsis.
Hover over an icon to see its caption. In a narrow window, open the
group menu if a command is hidden.
For each **Set** step, click the old number, select all with
Ctrl+A (Cmd+A on Mac) and type the new value. The next click leaves the field.

## Turn the blank into a screw

1. Click **New** on the left. **Empty document** is selected.
2. Click **Create document**. The tab shows an unsaved document and the base planes appear.
3. Choose **Cylinder…** in Shapes. The radius is 10 mm and the height is 20 mm.
4. Click **Apply**. A cylinder stands on XY with its axis through the origin.
5. Pick the **cylindrical wall** halfway up the shaft. Its curved face lights up.
6. Choose **Thread…** in Faces. The panel shows **Shaft**, **M20**, **× 2.5 mm** and **Modeled**.
7. Click **Length**. A field appears with the full length of 20 mm.
8. Set **Length (mm)** from `20` to `10`. Four pitches now fit in the requested length.
9. Click **Other end**. A check mark moves the start of the thread to the bottom.
10. Click **Apply**. Four helical turns appear below a smooth band.

![The lower half of the cylinder after threading](../images/shaft-thread.png)

## Cut the drive slot

The box tool can remove material from a face. Its corner starts at the
centre of this face. Move it half the length to the left along X and
half the width back along Y. In this view positive X points down and
right, positive Y up and right. Check the X and Y readout after clicking.
Click again to reposition the same corner if needed.

11. Pick the **round top** at its centre. Only the flat disk lights up.
12. Choose **Box…**. The panel shows a face of Cylinder and offers three operations.
13. Click **Cut**. The box now goes into the shaft.
14. Place the corner on the shaft at `-6, -2`. The readout shows X −6 and Y −2.
15. Set **Length (mm)** from `40` to `12`. The box spans 6 mm either side of centre along X.
16. Set **Width (mm)** from `30` to `4`. The box fits inside the top face.
17. Set **Height (mm)** from `20` to `3`. The cut stops above the thread.
18. Click **Apply**. A rectangular recess appears in the top.

## Deepen the slot

19. Select **Extrude #2 · Cut** in the tree. The row above Box profile lights up.
20. Press **Enter**. The extrusion panel shows a reversed cut.
21. Set **Distance (mm)** from `3` to `4`. The field shows the new depth.
22. Click **Apply**. The bottom of the slot moves down 1 mm and all four turns remain.

![The drive slot above the smooth band and modeled thread](../images/shaft.png)

## Save and print

23. Click **Save**. A file dialog opens.
24. Save as `shaft.fcad`. The tab loses its asterisk.
25. Click **File**. The export commands appear.
26. Click **Export STL…**. Cylinder is already checked.
27. Click **Save STL…**. A file dialog opens.
28. Write `shaft.stl`. The file appears in the chosen folder.

Open the STL in millimetres in your slicer with the slot facing up.
Check that the layer preview shows the helical thread and an open slot.
The nominal profile has zero allowance for a mating part. For a fit
test, see [Gap per side](../holes.md#thread-a-shaft-or-hole).
