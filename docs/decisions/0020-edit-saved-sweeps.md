# 20. Edit a saved Extrude or Revolve in the sweep form

**Status:** accepted.

## Problem

A saved sweep may fail because its end, axis or operation no longer produces a
solid. The accepted drawing and the saved feature still describe the work to
repair. A numeric editor alone cannot change those choices.

## Decisions

The sweep form from [ADR 0015](0015-sweep-commands.md) has one draft and one set
of widgets. Its subject is either a new sweep of a sketch or a saved feature.
Edit Extrude and Edit Revolve appear first on their respective feature rows,
including failed features and round cuts. Both require the profile sketch's
drawing from the accepted scene. Without it the command names the sketch to
repair first.

The edit form names its feature, profile and Body. The profile, Body and region
selection are read-only. A root sweep shows New body. Later sweeps offer Add,
Cut and Intersect. Extrude opens at the stored end and direction. A saved face
or vertex end can be kept, left and selected again with its original reference
and offset. Revolve opens on its stored sketch axis or line of the accepted
drawing. Full turn is explicit. Partial and ByAngle extents, with a literal or
a formula, use the angle control.

The form displays a literal distance in millimetres and a literal angle in degrees.
A formula shows its exact source and directs the user to Parameters. Switching
between Blind and Symmetric keeps the expression. A newly needed distance starts
at 10 mm and a newly needed angle at 90 degrees. Compare text with the text shown
at opening first. An untouched field retains the stored expression and extent
variant without converting the value. Retyped text also keeps them when its
millimetres or converted radians match the stored value bit for bit. For example,
typing 137.500 for a saved literal of 137.5 degrees leaves the expression and
version intact.

Apply sends one versioned transaction through the owning session. It includes
only changed fields, in the order operation, end condition, direction, axis and
extent. Returning to the saved choices disables Apply. An accepted version closes
the form and adds one Undo step. A refusal keeps the draft and displays its full
reason. Cancel drops the draft. The form follows the existing tab, Close and Quit
rules for saved objects. The viewport shows the accepted version throughout.

## Alternatives considered

- A separate edit form would duplicate the controls and their ownership rules.
- Inline formula editing would duplicate the Parameters form's expression editor.
- Changing a root operation or moving a feature between bodies would also change
  its predecessor and body membership.
- Comparing parsed numbers would round-trip an untouched radian angle through
  degrees, which can change its stored bits.

## Consequences

[Retirement](#retirement) describes the routes for changing a saved distance or
angle. The kernel decides whether the requested geometry can be built.

## Retirement

Decision, 2026-12-04. Retire the separate height and Revolve angle editors.
Remove their model-tree commands and the Actions panel entries that list
extrusion distances and partial Revolve angles. Select the feature in the
model tree and choose **Edit Extrude…** or **Edit Revolve…**.

| Retired interaction | Available route |
| --- | --- |
| Save an edited distance or angle to a new file from the form | Apply to the document, then use **Save As…**. Document Undo restores the previous version. |
| Confirm an angle draft and undo or redo its local values | Apply each edit for one document Undo step. |
| Choose from all extrusion distances or partial Revolve angles in Actions | Select the feature in the tree and open its sweep form. |
| Read `invalid input: Enter a distance in mm.` for unparseable input | The sweep form reports `invalid input: enter a finite distance in mm`. |
| Change a feature’s distance or angle while its profile sketch has no accepted drawing | Select the feature, open **Parameters…**, enter the value and its unit in Values (such as `8 mm` or `90 deg`) and press **Apply value**. **Edit Extrude…** and **Edit Revolve…** become available after the sketch is repaired. |
| Read the reason for a nonpositive distance or a full turn in the partial-angle field while typing, with Apply disabled | Press **Apply** to see the full reason. The form keeps the typed value and the document keeps its version. |

The copy worker continues to serve Cut, Fillet, Chamfer, Fillet radius and
Chamfer distance. **Edit Cut…** retains its existing behaviour. This retirement
uses the existing sweep form and session publication rules.
