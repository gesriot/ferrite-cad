# Assemblies

An assembly places reusable components into one scene and joins instances with
tree-structured mates attached to durable named geometry
([ADR 0064](decisions/0064-assemblies.md)).

## Components, instances and mates

- **Component** – a reusable part definition backed by one of three sources:
  - `local_body` – a Body in the same `.fcad` document.
  - `step_definition` – a part definition inside an `ImportedStep` object of
    the same document.
  - `external_part` – an embedded snapshot of an external `.fcad` file stored
    in `assembly_sources` together with its file name and BLAKE3 hash. The
    assembly always opens even if the external file is moved or deleted; when
    the file beside the assembly changes on disk, `inspect` reports
    `changed_on_disk` and `update_component` pulls the new snapshot.
- **Instance** – one occurrence of a component with a rigid 3x4 placement
  matrix, optional `grounded` flag and `visible` flag. Repeated instances share
  one evaluated shape and one tessellated mesh. Moving an instance or editing a
  mate offset or angle changes no part history and invokes no kernel geometry
  rebuilds.
- **Mate** – one kinematic relation between two distinct instances using named
  anchors (`circle_center`, `face`, `axis` or `point`) addressed by durable
  ADR 0007 references (`selection: "one"`):
  - `rigid` – 0 DOF, fixed relative placement with optional `offset` and `angle`.
  - `revolute` – 1 DOF, rotation about the mate Z axis with optional `offset`,
    `angle` and `angular_limits`.
  - `slider` – 1 DOF, translation along the mate Z axis with optional `offset`,
    `angle` and `linear_limits`.
  - `cylindrical` – 2 DOF, translation and rotation along and about the mate Z
    axis with optional `offset`, `angle`, `linear_limits` and `angular_limits`.
  - `planar` – 3 DOF, translation along local X and Y (`slide_x`, `slide_y`) and
    rotation (`angle`) about the mate Z normal with optional `offset`.

Mates form a forest of trees rooted at grounded instances. Closed mate loops and
two grounded instances connected by mates are refused with participant names.

## Assembly tab

Open a part document and choose **Assembly**.

1. **Insert** lists usable bodies and STEP definitions in the document.
   **From file…** embeds a single-body `.fcad` part. Dropping the file into
   the window with this tab selected does the same. The first instance is
   grounded at the model origin. Later instances start beside the model.
2. Select an instance in the tree or the view. **Duplicate** shares the
   component, **Ground** toggles its fixed position and **Move** shows the
   three axes for a free instance. Drag an arrowhead or click it for one
   step. The panel also offers signed steps.
3. Choose **Mate**, click the first anchor and hover over a second instance
   to preview the result. Choose the joint type, offset, angle and any
   travel limits. **Flip** reverses the alignment. Click to commit.
4. For a screw, click the hole rim and then the shank. A unique shoulder
   supplies the seating circle. If there are multiple shoulders, pick the
   desired rim explicitly. Choose **Repeat mate** and click the next hole
   to place another instance and its mate as one undoable edit.

Double-click an instance or choose **Edit in place** to dim the other
instances. On a local body, selecting a face and starting a sketch or a
hole also enters this view. The feature belongs to the shared body. Use
**Return to assembly** to leave the component view.

To refresh an embedded part, select its instance and choose **Update…**.
The source file stays untouched. If an anchor disappears, the previous
snapshot stays in place. Select the affected mate and choose **Mate** to
replace its two anchors before retrying. If the new geometry exists only
in the replacement, remove the mate, update and pick the new anchors.

## CLI edits

All assembly changes run through [`ferritecad edit`](edit-transactions.md):

- `rename_assembly` – create or rename the assembly (`id`, `name`).
- `remove_assembly` – remove the assembly and reclaim embedded external snapshots.
- `add_component` – register a `local_body`, `step_definition` or `external_part`
  component (`id`, optional `name`, `source`).
- `update_component` – refresh an `external_part` snapshot from disk (optional
  `file`, optional `body`). Existing mates keep their anchors through durable
  names; if an edited part deletes a referenced face, edge or vertex, the edit
  is refused unless the affected mate is repaired or removed in the same
  transaction.
- `remove_component` – remove a component that has no instances.
- `add_instance` – place an occurrence (`id`, `component`, optional `name`,
  optional rigid 3x4 `placement`, `grounded`, `visible`).
- `move_instance` – update `placement` or apply a rigid `delta`, or change
  `grounded`, `visible` or `name`.
- `remove_instance` – remove an unmated instance.
- `add_mate`, `update_mate`, `remove_mate` – create, adjust or delete mates.
  All lengths and angles carry explicit units (`{"value": 45, "unit": "deg"}`).

## Inspection and export

- `ferritecad inspect model.fcad` and `ferritecad inspect model.fcad --json`
  report the assembly components, external disk status (`current`,
  `changed_on_disk`, `missing_on_disk`), instances with parent, mate, solved
  `world_placement` and `remaining_dof`, and all mates.
- `ferritecad rebuild model.fcad --cold --json` includes solved placements,
  remaining degrees of freedom and durable entity names for external `.fcad`
  and STEP components under `result.assembly`.
- `ferritecad export-step` writes the assembly root with shared component
  definitions and placed occurrences.
- `ferritecad export-3mf`, `ferritecad export-stl` and `ferritecad export-fbx`
  write solved instance placements, sharing meshes per component definition.
- A drawing of the assembly is refused for now. Its bodies can be drawn one by one
  with `--body`.

Part documents without an assembly create neither `assembly` nor
`assembly_sources` tables and remain byte-for-byte compatible with older builds.
