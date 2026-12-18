<!-- SPDX-License-Identifier: MIT -->
# 28. Vary a fillet radius along one named edge

**Status:** accepted.

## Decisions

1. Keep `feature.fillet`. An optional `variable` holds a named start vertex
   and an end radius expression. The existing radius applies at the start.
   Both radii are positive lengths. Require one edge and one vertex, each
   with exact selection. Omit the field for constant fillets. Extend their
   version 1 key only when present, using the vertex meaning and the end
   radius value. The common bridge fingerprint identifies the build.
2. Resolve both references in the predecessor. Require an open single-edge
   contour. Match the start by topological identity and exchange radii
   when the contour starts at the other vertex. Vary the radius linearly
   with distance along the contour. Check the built law at 33 equally
   spaced positions including the ends, within the document's linear
   tolerance. For a constant edge OCCT exposes Radius in place of GetLaw.
3. Use the existing edge builder, validity checks, generated face witness,
   volume difference and [multi-solid rules](0008-multibody-results.md).
   For a variable fillet require each neighbouring face to come from a
   face incident to an endpoint of the selected edge. This includes both
   flanks. Retain [generative names](0007-generative-topological-naming.md)
   across edits, including switching between constant and variable radii.
4. Report invalid values, selection policies, a foreign endpoint, a closed
   edge or a tangent chain as input errors. Unresolved names fail topology.
   A failed build, invalid result, unexpected neighbour or deviation from
   the linear law fails the kernel operation. Reject new failures atomically
   and open a saved failure for repair.
5. Supply both `start` and `end_radius` or neither on creation. Use
   `set_fillet_variable` to replace or clear the pair, `set_edges` for the
   edge and `fillet_radius` and `fillet_end_radius` for expression edits.
   Inspect the reference and both expressions. Report both radii on rebuild.
6. In the Body edge form and **Edit Fillet radius…**, offer **Variable
   radius**, **Use selected vertex** and **End radius**. Preserve untouched
   text under [ADR 0020](0020-edit-saved-sweeps.md). Submit one transaction
   through the owner and display the library refusal verbatim inside
   “Could not apply the change: …”. Compare cold reopens with the CLI
   under [ADR 0021](0021-window-and-cli-parity.md).

## Native history

Five runs on macOS arm64 with OCCT 8.0.2 agreed. On a 60 × 40 × 10 mm
box the selected upper edge generated one face. Four old faces were
modified once and two survived unchanged. Each of the four new vertices
had three incident faces, the round, an end and a flank, without direct
vertex ancestry. The history and incidence of all 7 faces, 15 edges and
10 vertices matched a constant fillet on the same edge. Reversing the
edge left FirstVertex and the radius assignment unchanged. Exchanging
the radii swapped the end contacts. Equal 2 mm radii and a difference
of one ULP both yielded the same cylinder as a constant 2 mm fillet.

A stadium slot propagated to all four tangent edges. On a cylinder the
closed rim with radii 1 and 2 silently produced a constant 1 mm torus.
On the semicircular end of a plate of radius 10 the open arc succeeded.

### Why the two-radius overload is insufficient

With perpendicular planes the normal sections were quarter circles.
For distance fraction t, both Add with two radii and SetRadius with two
radii returned a cubic Law_Interpol with no interior knots on the edge.
Its radius fraction was p(t) = (3t + 12t² − 8t³)/7. Integrating p² gives
607/1715 instead of the linear law's 1/3. Thus the removed volume is
(1 − π/4) L [r₀r₁ + (607/1715)(r₁ − r₀)²]. The quarter points expose the
difference even though the two ends and the midpoint agree.

| Length and radii (mm) | 25% | 50% | 75% | Linear volume (mm³) | Two-radius volume (mm³) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 60, 1 to 3 | 1.392857 | 2 | 2.607143 | 55.796477517 | 56.857599530 |
| 40, 0.5 to 4 | 1.1875 | 2.25 | 3.3125 | 52.219780240 | 54.386237101 |
| 60, 2 to 2 | 2 | 2 | 2 | 51.504440785 | 51.504440785 |

SetRadius with a function crashed during Build in separate processes for
Law_Interpol with exact endpoint derivatives, Law_BSpFunc of degree one
and Law_Linear. All three matched the line before Build. In OCCT 8.0.2,
ChFiDS_FilSpine::SetRadius puts the function in a local Law_Composite
that goes out of scope and clears the parameter and radius sequence.
Reset(false) then reads the empty sequence's first and last entries.
Extending the parameter interval also crashed.

### Sampling and verification

Pass four samples of the same straight line, at the ends and four
linear tolerances inward from each end. A fixed fraction of 10⁻⁷ lost
an interpolation knot on a 1 mm edge and missed the volume by 1.07%.
An absolute offset of 4 × 10⁻⁷ mm at the default tolerance separated
the knots throughout the measured range. Reject an interval that cannot
separate the samples. At a document tolerance well below the default,
the sample knots may merge and the law check then fails the Fillet
with a kernel error. A two-radius substitution missed by up to
0.10986 mm at the 33 check positions on the 60 mm edge.

| Length (mm) | Radii (mm) | Linear volume (mm³) | Removed (mm³) | Max law error (mm) |
| ---: | --- | ---: | ---: | ---: |
| 0.1 | 0.01 to 0.03 | 0.000009299413 | 0.000009292300 | 1.03 × 10⁻⁸ |
| 1 | 0.1 to 0.3 | 0.009299413 | 0.009299237 | 1.03 × 10⁻⁸ |
| 10 | 1 to 3 | 9.299412919 | 9.299414434 | 1.02 × 10⁻⁸ |
| 40 | 0.5 to 4 | 52.219780240 | 52.219780673 | 5.52 × 10⁻⁹ |
| 60 | 1 to 3 | 55.796477517 | 55.796477532 | 1.35 × 10⁻⁸ |
| 100 | 1 to 3 | 92.994129194 | 92.994131322 | 2.69 × 10⁻⁸ |
| 10π, arc | 1 to 2 | 6.591323 to 25.762920 | 15.166422041 | 1.39 × 10⁻⁹ |

The straight reference is (1 − π/4) L (r₀² + r₀r₁ + r₁²)/3. Bound the
arc by the two constant removals π[(10 − r)(1 − π/4)r² + r³/6].
The relative tolerance for removed volume is 10⁻⁶, compared with peak
errors of 5.90 × 10⁻⁸ in the product tests and 8.29 × 10⁻⁹ in the probe
for the 40 and 60 mm rows above, and errors of 1.9% to 4.5% for the
two-radius cubic when including the 1 to 10 mm case.
On the shortest edge, subtracting two body volumes near 40 mm³ to
measure a loss of only 0.0000093 mm³ gave a relative error of
7.65 × 10⁻⁴. Adaptive integration on that body gave 0.000009299416 mm³.

Constant radii 10 and 12 both failed on the 60 mm edge. With 1 to 10,
also one ULP above 10, the contact reached the lower face at one vertex.
With 1 to 12 the analyzer accepted a clipped solid with 673.535079 mm³
removed. The round shared an edge with the lower face, which is outside
the allowed input neighbourhood.
