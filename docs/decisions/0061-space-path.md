<!-- SPDX-License-Identifier: MIT -->
# 61. Pipe and spatial paths

**Status** accepted.

## Document and editing

Store `feature.pipe` in the current envelope. A Pipe owns its path and either
a round section or one sketch region. A spatial Sweep uses the sketch choice.
Keep the planar [Sweep](0040-sweep-path.md) payload and evaluation unchanged.

Use ordered point IDs, three length expressions, an optional reference and
an optional local radius per station. Add the three model-space offsets to
the [datum point](0044-geometric-datum-planes.md) or circular edge centre. Without a
reference they are absolute coordinates. Close by connecting the last
station to the first. A model edge instead identifies the seed in a saved
result. Order its ends by vertex name, extend at both ends over shared
vertices with a unique directed tangent, then apply reversal. Use only
lines and circular edges. Refuse a branch rather than choose by traversal order.

## Transport and length

For unit directions u and v take the positive turn θ about u × v, with
θ = atan2(|u × v|, u · v). Trim each incident segment by R tan(θ/2).
Use the contact point plus R times the inward normal as centre. Omit a
straight interval of zero residual length. Collinear forward stations
introduce no rotation. Reject a reversal.

Use rotation-minimizing transport (parallel transport). A straight interval
translates the section. A bend revolves it by θ around the fixed bend axis.
There is no spin about the local tangent. A closed nonplanar chain can
return a rotated frame. A round section is invariant. A sketch boundary
must join at the seam, with no distributed twist correction.

Sew only the outside caps and swept walls. Join inner contours by the
[common hollow assembly](0040-sweep-path.md#hollow-sections). For a round
section, verify the material volume against π (r² − inner²) L within a
relative 1e-6 before a boolean. L is the sum of straight lengths and Rθ.
The developed length follows the centreline, with no allowance for
material stretch. Zero wall thickness denotes a solid rod.

## Clearance

Enclose a sketch section by a disk about the path start. Reject a bend
whose radius cannot clear the disk. For a pair of stations with total
absolute turn below π, project onto the tangent halfway through that
turn. Each half advances at least the minimum bend radius times the sine
of the half turn, by integrating the tangent projection. This exceeds the
corresponding disk projection. Straight intervals advance strictly along
the tangent. On a loop either direction can certify separation.

For other pairs, bound the distance from below by the chord distance
minus both sagittas. Bisect the larger sagitta until separated, locally
ordered, or within the refusal tolerance. Include pairs one bend apart.
This conservative test may reject a narrow section or two nearby flat ends.

## History

Use the Sweep naming operation. Qualify the profile curves by their
support and the path curves by the owning feature. Derive a line label
from both station IDs, a bend label from its vertex, and a model run from
its edge name. Keep the two concentric contours distinct. Transfer the
generated wall, rail and rim witnesses through sewing. Recompute the
resolved axes and roots before cache lookup. Key the tool by kernel,
tolerance, profile, closure and directed, labelled geometry.
