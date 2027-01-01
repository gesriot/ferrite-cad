<!-- SPDX-License-Identifier: MIT -->
# 64. Assemblies

**Status** proposed.

## Decision

An assembly places reusable components into one scene without duplicating their
geometry, history or tessellation. Part documents without an assembly store no
assembly rows or tables and remain byte-for-byte identical to existing files.

## Components and instances

An assembly holds three durable collections: components, instances and mates.

- **Component** (`ObjectId`): one reusable part definition sourced from a Body
  in the same document, a part definition in an embedded STEP import, or a Body
  inside an embedded snapshot of another `.fcad` document. One component owns
  one geometry and one tessellation across all of its instances.
- **Instance** (`OccurrenceId`): one placement of a component, carrying a
  proper rigid transform (`R^T R = I`, `det R = +1`), display name, grounded
  flag and visibility flag. Moving an instance changes only its placement; it
  never appends a `MoveBody` step to any part history and never rebuilds or
  re-tessellates unchanged component geometry.

When a document contains an assembly, Bodies and STEP definitions claimed by
assembly components are presented and exported through their visible instances
rather than duplicated at the model origin.

## External `.fcad` snapshots

An external part is stored as an embedded copy of its `.fcad` bytes inside an
optional `assembly_sources` table, deduplicated by BLAKE3 digest, together with
the original file name (never an absolute path), byte length, content hash and
the target Body UUID.

- If the source file is moved or missing on disk, the assembly opens, rebuilds
  and exports from its embedded snapshot.
- If a sibling file with the stored name exists beside the assembly and its
  BLAKE3 hash differs, inspection and the model tree mark the component as
  changed on disk.
- Explicit update replaces the embedded snapshot in one transaction, verifies
  that the referenced Body still exists, reclaims unreferenced bytes, and
  re-resolves every mate anchor by its [ADR 0007](0007-generative-topological-naming.md)
  name against the updated Body's shown result. If an anchor is missing or
  ambiguous, the update is refused with the affected mate and instance names
  unless a replacement anchor is supplied in the same edit transaction.

## Mates and anchors

One mate connects two distinct instances through two named anchors. References
never use coordinates or traversal ordinals.

- **Circle centre** (`circle_center`): a named circular edge (`Selection::One`).
  Origin is the circle centre. The primary axis `z` is the outward normal of
  the unique incident planar face when one exists, and otherwise the circle
  axis.
- **Planar face** (`face`): a named planar face (`Selection::One`). Origin and
  in-plane `x` axis come from `FacePlane::sketch_plane`; `z` is the outward
  solid normal.
- **Axis** (`axis`): a named cylindrical face or straight/circular edge
  (`Selection::One`). Origin and unit direction `z` come from the cylinder axis
  or canonical edge line.
- **Point** (`point`): a named vertex (`Selection::One`). Origin is the vertex
  position, with component local axes.

For each resolved anchor, `(O, x, y, z)` forms a right-handed orthonormal frame
`F` in component coordinates. Let `W_a = T_a F_a` and `W_b = T_b F_b` be the
anchor frames in world coordinates. A mate defines the exact relative transform
`W_b = W_a M`, where:

```text
M = Trans(slide_x, slide_y, offset) * Rot_Z(angle) * R_align(flipped)
```

When both anchors are oriented (`face`, `circle_center`, `axis`), the default
(`flipped = false`) opposes their primary directions (`R_align = Rot_X(pi)`, so
`z_b = -z_a` and `x_b = x_a`), seating mating faces and hole-to-screw pairs
face-to-face. Setting `flipped = true` aligns them co-directionally
(`R_align = I`). When either anchor is an unoriented `point`, `flipped = false`
preserves orientation (`R_align = I`) and `flipped = true` applies `Rot_X(pi)`.

Five mate kinds determine the remaining freedom and permitted limits:

| Kind | Remaining local DOF | Driven coordinates | Permitted limits |
| --- | --- | --- | --- |
| `rigid` | 0 | fixed `offset`, `angle` | none |
| `revolute` | 1 rotation about `z` | `angle` | `angular_limits` |
| `slider` | 1 translation along `z` | `offset` | `linear_limits` |
| `cylindrical` | 1 translation + 1 rotation on `z` | `offset`, `angle` | `linear_limits`, `angular_limits` |
| `planar` | 2 translations in XY + 1 rotation about `z` | `slide_x`, `slide_y`, `angle` | `angular_limits` |

Any coordinate outside its declared `[min, max]` limits is refused.

## Picking and editing in place

The pick buffer supplies the occurrence as well as the shared definition.
Only the occurrence UUID and the unique geometry name enter a mate.
For a rigid mate from a circular rim to a shank, a single adjacent annular
shoulder identifies its inner rim. Ambiguous shoulders require an explicit
rim pick. The choice is stored as a named circle, independent of mesh density.

A cylindrical face uses the direction of its adjacent named extrusion caps
through single-source edits, falling back to the directed surface parameter
when the caps do not determine an end. Choosing the positive world axis
would reverse a mate when the component turns through 180 degrees in history.

During local editing, transform the camera and every draw by the inverse
solved placement of the active occurrence. The displayed part stays in
place and its features use the original body coordinates. Bound a sketch by
the face in that body, excluding its other placements. Restore the original
draws on exit. This view shares geometry and pick identities and adds no
document state.

## Direct tree evaluation and degrees of freedom

Each connected component of the mate graph must be a tree containing at most
one grounded instance.

- A closed mate loop or parallel mates between the same pair are refused with
  the cycle's instance and mate names.
- Two grounded instances linked by mates are refused with both instance names.
- From each root (the grounded instance, or the first instance in storage order
  when a component is ungrounded), BFS evaluates every child directly:
  `T_child = T_parent F_parent M F_child^-1` (or with `M^-1` when traversed
  from `second` to `first`). Rotation parts are re-orthonormalised so repeated
  edits stay accurate within `1e-9` mm without drift.
- Remaining world-space degrees of freedom (`0..=6`) for a grounded tree are
  computed as the rank of the 6-row spatial twist Jacobian of ancestor mate
  axes along the path from ground; ungrounded instances report `6` DOF.

## Storage and interchange

The assembly payload lives in an optional `assembly` table (single CBOR row
with a 32-byte BLAKE3 checksum) and external `.fcad` bytes live in an optional
`assembly_sources` table, both created lazily only when an assembly exists and
dropped when removed. Existing tables (`objects`, `deps`, `imported_sources`)
and part-only files stay unchanged.

- **STEP** writes an assembly root product with one shared XDE shape definition
  per component and placed component occurrences under [ADR 0042](0042-step-export.md).
- **3MF** and **FBX** reuse `ExportScene` with one mesh definition per
  component and one placed node per visible instance carrying its durable
  `OccurrenceId`.
- **STL** tessellates each referenced component once and applies each visible
  instance's solved rigid transform to vertex positions and normals.

## Deferred

Flexible sub-assemblies, closed kinematic loops, collision detection during
motion and standard fastener libraries are deferred to later slices.
