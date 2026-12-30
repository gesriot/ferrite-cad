<!-- SPDX-License-Identifier: MIT -->
# 55. Metric threads on a cylindrical wall

**Status** proposed.

## Decision

Thread consumes one full cylindrical face of the preceding result. Resolve
the saved face meaning as in [ADR 0007](0007-generative-topological-naming.md). Read the material side,
axis, rims and radius again on every changed input. The outward normal
distinguishes a shaft from a bore. Pick an entry at the high end of the
dominant axis coordinate so that matching cylinders start in phase.
Choosing the other end reverses travel and leaves handedness unchanged.

Keep metric sizes and pitches in the screw catalogue. A shaft must match
the nominal diameter. A bore can match the listed tap drill or the basic
minor diameter. Report both the required and measured diameters if the
wall changes. The metric specification stores dimensions in millimetres,
optional length, handedness, entry, chamfer, radial clearance and the
designation-only flag. Future families can supply a different catalogue
and meridian to the same wall operation. No pitch inference is saved in
place of the actual choice.

### Geometry

Use the [ISO 68-1 basic profile](https://www.iso.org/standard/85107.html).
For pitch P and major radius R, the fundamental triangle height H is
√3 P / 2. A period comprises a P/8 flat at R, two 60° flanks with an
axial run of 5P/16 each, and a P/4 flat at R − 5H/8. Clip an internal
crest at the existing drill radius. Move the entire profile radially
inward for external clearance and outward for internal clearance.

At a fixed axial station the angle spans exactly one such period.
Integrate π times the squared radius over its fractions. A flat contributes
its squared radius. Each linear flank between radii a and b contributes
(a² + ab + b²) / 3 over its fraction. This gives volume per unit length
even for a fractional number of turns. Equal coaxial profiles touch at
zero clearance. The pilot can only enlarge the void.

Build each meridian segment as one ruled spline surface per turn. Its
parameters are turns and the fraction along the segment. Height is affine.
Approximate unit rotation on ten spans per turn with a ninth degree
midpoint polynomial. Its remainder is bounded by (π/10)¹⁰ / 10! before
scaling. Reserve one further degree for the linear radius of the 45°
entry chamfer. Both axial limits and the intersection with the chamfer
are straight lines in parameter space. Trim there before sewing the
replacement wall into a copy of the input shell. Keep all other holes
on the end planes. Close a partial cut or drill point with a planar land
of at least 0.0001 mm so the runout cannot touch the original wall along
only a fraction of a circle.

Require full circular rims, a flat entry and a plane or drill point at
the far end of a full cut. Keep the 100-turn limit of [ADR 0027](0027-helix.md)
for modeled geometry. Poll cancellation between turns and during sewing.
Check closure, solid validity and positive removed volume before publishing.

### Identity and presentation

Retain unchanged faces and trace modified ends and any residual cylinder
to their source. Generated faces descend from the wall and a section
of the thread feature. Major, minor, the two flanks, entry and runout
have distinct roles. Repeated turns share the role. Never choose a turn
by enumeration when a single binding is requested.

Designation only preserves the shape and its meanings. Both modes show
the designation in the model and a thin minor-diameter line in drawings.
Use a three-quarter arc in end views. Existing documents acquire no
new fields and CLI reports omit the thread list when empty.

## Measurements

On an M4 with Open CASCADE 8.0.2, a helical pipe trimmed to an M10 × 30 mm
blank and subtracted from it took 2.97 s through the cut, 3.15 s through
solid checks and volume, and 3.28 s through meshing. The direct wall kept
the same basic profile with enough time left for a cold rebuild. One
unoptimized run on 30 mm shafts gave the following cumulative times.

| Size | Cold rebuild and volume | Including mesh |
| --- | ---: | ---: |
| M3 × 0.5 | 0.99 s | 1.06 s |
| M10 × 1.5 | 0.42 s | 0.47 s |
| M24 × 3 | 0.22 s | 0.26 s |

The native checks compare both volumes to the integral, intersect the
coaxial solids at 0 and 0.1 mm clearance per part, and check meridian
sections, paired edges and triangle intersections in binary STL.
