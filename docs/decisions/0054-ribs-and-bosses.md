<!-- SPDX-License-Identifier: MIT -->
# 54. Ribs and bosses from open sketches

**Status** proposed.

## Decision

A reinforcement consumes the previous result of one body and the solved
geometry of one sketch. Construction elements can constrain the drawing
without making material. All dimensions support expressions. Use a single
feature identity across edits. Preserve the existing payloads and naming
tags of earlier features.

### Rib

The sketch describes the exposed edge of the web in section. Require one
open, connected chain of straight segments. Extend the first and last
segments in their own directions. Try each side of the chain in the sketch
plane. Subtract the stock from a web extending beyond the stock bounds.
Reject every component that reaches an artificial closing face. Require
one bounded component that touches the drawn span. Fuse that component
to the original stock. This keeps the complete wall contact across the
width, including at a curved wall. Refuse an ambiguous span.

Thickness is the total width at the chord joining the two endpoints.
Centre it on the sketch or grow it towards one normal. With draft, each
moving side widens towards the foot by depth times the tangent of the
angle. The stationary side of a one-sided rib stays on the sketch.
Name the exposed faces from sketch lines and the broad faces by side.
A change of thickness keeps those inputs.

### Boss

Use all main sketch points. Locate each axis through its solved point,
parallel to the sketch normal. The outside diameter, bore diameter, draft
and root radius belong to the feature. Set the height explicitly or
resolve a single named planar limit at its saved result. Measure to that
plane along each axis. Taper the outside inwards and leave the bore
straight. A zero bore closes the section on the axis and creates a solid
post without an inner face or floor. The root arc meets the sketch plane
and outside wall tangentially.

Require support at each centre and reject overlapping posts or missing
contributions. Fuse the whole set in one edit. Use the persistent point
identity and the meridian section to name the generated faces. Reordering
or adding points must preserve names at the other locations.

### Patterns and mirrors

Retain the trimmed web or the complete set of posts before the fuse when
a pattern uses the feature. After a cache hit, recover the tool against
the original supports only if the pattern itself needs rebuilding.
Transform it with the same instance names as other feature tools.

A copied web must lose every contact face in the fuse. Any surviving
portion exposes a gap at a wall. Check each moved post centre against
the receiving body. When a bore splits the support, the inner contact
ring identifies its floor. Exclude the outer rings from the common
face's split witnesses so adding posts preserves that face's name.
