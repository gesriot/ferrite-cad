# Box with a slip-on lid

Box · [Bracket](bracket.md) · [Shaft](shaft.md)

Make a tray for small parts and a shallow cover. The tray measures
60 × 40 × 22 mm. The lid fits over the rim with 0.5 mm of space on each
side. Both pieces print open side up.

Start with no documents open. Close saved tabs with **×** if needed.
Use a [build with Open CASCADE and PlaneGCS](../../README.md#build-for-use).
Ribbon captions omit the ellipsis. For example, **Shell…** appears as
**Shell**. Hover over an icon to see its caption. In a narrow window,
open the group menu if a command is hidden.
For each **Set** step, click the old number, select all with Ctrl+A
(Cmd+A on Mac) and type the new value. The next click leaves the field.
All sizes are in millimetres.

## Hollow a plate

1. Click **Plate** under Examples. A 60 × 40 × 10 block opens in an unsaved tab.
2. Pick the **top face** near its centre. The whole face lights up.
3. Choose **Shell…** on Model. The panel lists one face and shows **Inward**.
4. Set **Thickness (mm)** from `1` to `2`. The field reads 2.
5. Click **Apply**. The centre opens and a 2 mm floor remains.

![The open tray after Shell](../images/box-open.png)

## Build the lid next to the tray

To place the corner in step 7, follow the long bottom edge of the tray
5 mm past its right end. Check the coordinates in the panel after each
click. While Box is open, clicking again moves the same corner.

6. Choose **Box…** in Shapes. The panel shows **XY plane** and a 1 mm snap.
7. Place the corner at `65, 0` on XY. The panel shows X 65 and Y 0.
8. Set **Length (mm)** from `40` to `65`. The length now exceeds the tray by 5 mm.
9. Set **Width (mm)** from `30` to `45`. The width also exceeds the tray by 5 mm.
10. Set **Height (mm)** from `20` to `7`. The lid blank is shallower than the tray.
11. Click **Apply**. A second body named Box appears in the tree.
12. Switch to **View**. The Frame group appears.
13. Choose **Fit all**. Both pieces fit in the viewport with a gap between them.
14. Switch to **Model**. The modelling tools return.
15. Pick the **lid top** on the shorter block. Its broad face lights up.
16. Choose **Shell…**. One face is listed for Box.
17. Set **Thickness (mm)** from `1` to `2`. The wall matches the tray.
18. Click **Apply**. The lid now has a 61 × 41 opening, 5 mm deep.

## Make the tray deeper

19. Select **Extrude1 · Extrude** under Plate in the left tree. Its row is highlighted.
20. Press **Enter**. The extrusion settings open.
21. Set **Distance (mm)** from `10` to `22`. The field shows the new height.
22. Click **Apply**. The tray grows taller, its top stays open and the lid stays shallow.

![The deeper tray and its lid, both open side up](../images/box-lid.png)

## Save and print

23. Click **Save** in the top row. A file dialog opens.
24. Save as `box.fcad`. The asterisk disappears from the tab.
25. Click **File**. The export commands appear.
26. Click **Export STL…**. The panel asks which bodies to write.
27. Click **Plate** in the list. The tray is checked.
28. Click **Box** in the list. Both rows are checked and **Separate files by body name** is selected.
29. Click **Choose folder…**. A folder dialog opens.
30. Write to an empty folder. It now contains `Plate.stl` and `Box.stl`.

Open both files in your slicer in millimetres. Keep both flat bottoms on
the bed. Check the layer preview for two separate shells with solid floors
before printing. Turn the shallow part over to cover the tray.

Next, [make a bracket with a rib and two screw holes](bracket.md).
