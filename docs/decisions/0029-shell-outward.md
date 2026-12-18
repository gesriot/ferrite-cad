<!-- SPDX-License-Identifier: MIT -->
# 29. Grow a wall outward or enclose a cavity

**Status:** accepted.

## Decisions

1. Extend [Shell](0022-shell.md) with a direction. Omit the default
   `inward` from both the saved payload and the version 1 operation key.
   Include `outward` in both. An empty `faces` list requests a closed
   cavity. The previous reader rejects that list during validation.
2. For openings, run `MakeThickSolidByJoin` once per selected solid,
   retaining the other [members](0008-multibody-results.md). Keep the
   negative offset, arc joins and volume loss check for inward walls.
   Outward walls use a positive offset and intersection joins to preserve
   sharp corners. Check positive signed material volume and reversed
   orientation of every surviving original face. Each changed member
   must be one valid solid with the selected faces removed.
3. Without openings require exactly one solid. Use KeepSolids upstream
   to make that choice. Build the offset with `PerformByJoin` and the
   same direction and join rules. Assemble the outer shell and the
   reversed inner shell with `BRepBuilderAPI_MakeSolid`. Require one
   valid solid with two shells and positive material volume. The offset
   must enclose a positive volume smaller than the original for an
   inward wall and larger for an outward wall.
4. Keep the [naming rules](0007-generative-topological-naming.md).
   Read both builders' history and filter it by result membership.
   A supported sketch on a retained side stays in its original plane.
   With an outward wall that plane is now on the cavity side.
5. Accept `direction` in `add_feature`, change it with `set_shell_direction`
   and change openings with `set_faces`. Draft still requires faces. Keep
   the `shell_thickness` expression. Inspect always reports direction.
   Rebuild reports direction and marks a closed cavity. Invalid inputs,
   unresolved selections or multiple solids for a closed cavity, and
   construction failures use the existing input, topology and kernel
   errors respectively. Reject new failures atomically and open saved
   failures for repair.
6. In **Shell…** and **Edit Shell…**, offer **Inward** and **Outward**.
   Explain at the face list that an empty list closes the cavity and
   allow **Add shell** and **Apply** without openings. Follow
   [ADR 0020](0020-edit-saved-sweeps.md) for untouched text. Submit one
   transaction through the owner. Display the library refusal verbatim
   inside “Could not apply the change: …”. Compare cold reopens with the
   CLI under [ADR 0021](0021-window-and-cli-parity.md).

## Native history

Five runs on macOS arm64 with OCCT 8.0.2 gave the same relations and
incidence despite differences in traversal order. Each triple counts
distinct face, edge and vertex relations. An open example has its top removed.

| Shape | Direction | Openings | Kept | Modified | Generated |
| --- | --- | --- | --- | --- | --- |
| Box | Inward | Top | 5/12/8 | 1/0/0 | 5/4/4 |
| Box | Outward | Top | 5/12/8 | 1/0/0 | 5/12/8 |
| Box | Inward | None | 6/12/8 | 0/0/0 | 6/0/0 |
| Box | Outward | None | 6/12/8 | 0/0/0 | 6/12/8 |
| Cylinder | Inward | Top | 2/3/2 | 1/0/0 | 2/2/2 |
| Cylinder | Outward | Top | 2/3/2 | 1/0/0 | 2/3/2 |
| Cylinder | Inward | None | 3/3/2 | 0/0/0 | 3/1/2 |
| Cylinder | Outward | None | 3/3/2 | 0/0/0 | 3/3/2 |

Each retained face generates its offset. Each top becomes a single
modified rim and keeps its name. Reported edge and vertex descendants
come from the corresponding original edges and vertices. Incidence
identifies new boundaries without direct ancestry. On an inward
cylinder OCCT reports the same generated seam edge twice. Both seam
vertices can generate the same new vertex. Each input to output pair
counts once.

On the extruded rectangle, switching from inward to outward with the
top open preserved 11 face, 16 edge and 12 vertex names. Closing the
outward wall preserved 11, 20 and 12. On the extruded circle these
counts were 5, 5 and 2, then 5, 5 and 3. Changing thickness alone
from 1 to 1.5 mm preserved every name in each mode.

## Geometry on OCCT 8.0.2

For a 40 × 30 × 20 mm box with a 2 mm wall the open material volumes
were 24000 − 36 × 26 × 18 = 7152 mm³ inward and
44 × 34 × 22 − 24000 = 8912 mm³ outward. Opening the top and the
side at y = 0 gave 44 × 32 × 22 − 24000 = 6976 mm³ outward.
Closing the cavity gave 24000 − 36 × 26 × 16 = 9024 mm³ inward and
44 × 34 × 24 − 24000 = 11904 mm³ outward. Comparing material volume
alone with 24000 would reject both outward examples. Arc joins outward
rounded the closed box, giving 10400 + 1112π/3 ≈ 11564.48 mm³.

On a cylinder of radius 10 and height 20 mm with a 1 mm wall the
open volumes were π(2000 − 9² × 19) and π(11² × 21 − 2000) mm³.
Closing the ends changes 19 to 18 and 21 to 22 respectively.
The L section through (0,0), (40,0), (40,12), (15,12), (15,30),
(0,30) in mm has area 750 mm² and perimeter 140 mm. Extruded by
20 mm, its closed outward wall at 2 mm gave
(750 + 140 × 2 + 4 × 2²) × 24 − 750 × 20 = 10104 mm³.
With one vertical box edge rounded to 5 mm, the corresponding volume
was (44 × 34 − q × 7²) × 24 − (40 × 30 − q × 5²) × 20 ≈ 11758.929 mm³,
where q = 1 − π/4.

With no openings the thick solid builder returned one shell. The box
centre was inside the inward result of 14976 mm³. The outward result
had signed volume −35904 mm³. Both passed the validity check. Explicit
assembly gave two shells, with the cavity point outside the material
and the wall point inside.

At 9.9 mm the closed box retained a void of 20.2 × 10.2 × 0.2 mm³.
At 10 mm and its immediate floating-point neighbours the inner shell
was invalid. At 15 mm the builder failed. On a 60 × 40 × 10 mm plate
with a centred 20 × 4 mm through slot, outward walls at 2 mm and both
neighbours failed construction or validity. At 3 mm the offset closed
the gap. The closed wall had volume 66 × 46 × 16 − 23200 = 25376 mm³.

## Why refuse an inverted result

Opening the cylinder top and side left only its bottom. Offsetting
outward by 1 mm gave a disk with signed volume −100π mm³ that passed
the validity check. A point halfway through the disk was outside and
a distant point was inside. In the experiment `OrientClosedSolid`
changed the sign to positive and classified both points correctly.
Opening all but the bottom of the box likewise gave −40 × 30 × 1 mm³.
A folded solid can also pass validity with a misleading signed volume.
Reversing it could hide the defect. Refuse the operation and use
Extrude to model a disk.
