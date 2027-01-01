# Shaft with a slot and thread

[Box](box.md) · [Bracket](bracket.md) · Shaft · [Русский](ru/shaft.md)

Make a short shaft with four turns of M20 × 2.5 thread at one end and a
12 × 4 mm drive slot at the other. The slot is a rectangular pocket for
a flat driver.

Start on the page with no document open in a [build with Open CASCADE and
PlaneGCS](../../README.md#build-for-use). Ribbon captions omit the ellipsis.
Hover over an icon to see its caption. In a narrow window, open the
group menu if a command is hidden.
For each **Set** step, click the number once and type its replacement.
Click again to move the caret within a value. Tab selects the next field.
For **Type**, the number is already selected. Enter applies the form.

## Turn the blank into a screw

1. Click **New** on the left. **Empty document** is selected.
2. Click **Create document**. The tab shows an unsaved document and the base planes appear.
3. Choose **Cylinder…** in Shapes. The radius is 10 mm and the height is 20 mm.
4. Press **Enter** to apply. A cylinder stands on XY with its axis through the origin.
5. Pick the **cylindrical wall** halfway up the shaft. Its curved face lights up.
6. Choose **Thread…** in Faces. The panel shows **Shaft**, **M20**, **× 2.5 mm** and **Modeled**.
7. Click **Length**. A field appears with the full length of 20 mm.
8. Set **Length (mm)** from `20` to `10`. Four pitches now fit in the requested length.
9. Click **Other end**. A check mark moves the start of the thread to the bottom.
10. Press **Enter** to apply. Four helical turns appear below a smooth band.

![The lower half of the cylinder after threading](../images/shaft-thread.png)

## Cut the drive slot

Box starts centred on the face. The corner follows the length and
width until you type a coordinate or click on the plane.

11. Pick the **round top** at its centre. Only the flat disk lights up.
12. Choose **Box…**. The panel shows a face of Cylinder and offers three operations.
13. Click **Cut**. The box now goes into the shaft.
14. Set **Length (mm)** from `40` to `12`. The box spans 6 mm either side of centre along X.
15. Set **Width (mm)** from `30` to `4`. The corner now reads X −6 and Y −2.
16. Set **Height (mm)** from `20` to `3`. The cut stops above the thread.
17. Press **Enter** to apply. A rectangular recess appears in the top.

## Deepen the slot

18. Select **Extrude #2 · Cut** in the tree. The row above Box profile lights up.
19. Press **Enter**. The extrusion panel shows **Into part**.
20. Type `4` over the selected distance. The field shows the new depth.
21. Press **Enter** to apply. The bottom of the slot moves down 1 mm and all four turns remain.

![The drive slot above the smooth band and modeled thread](../images/shaft.png)

## Save and print

22. Click **Save**. A file dialog opens.
23. Save as `shaft.fcad`. The tab loses its asterisk.
24. Click **File**. The export commands appear.
25. Click **Export STL…**. Cylinder is already checked.
26. Click **Save STL…**. A file dialog opens.
27. Write `shaft.stl`. The file appears in the chosen folder.

Open the STL in millimetres in your slicer with the slot facing up.
Check that the layer preview shows the helical thread and an open slot.
The nominal profile has zero allowance for a mating part. For a fit
test, see [Gap per side](../holes.md#thread-a-shaft-or-hole).
