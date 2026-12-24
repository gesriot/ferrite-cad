<!-- SPDX-License-Identifier: MIT -->
# 42. Export exact geometry to STEP

**Status** accepted.

## Result and identity

Use AP214 IS with explicit length units. It carries the boundary geometry,
product tree, placements and colours we exchange today. Keep one schema and
disable tessellated output. No new OCCT toolkits or document records are
required. A STEP file describes the shown result, without feature history.

Each native Body supplies one named product and one placement, including
a compound with several solids under [ADR 0008](0008-multibody-results.md).
The writer passes that compound to XDE without automatic assembly expansion.
An inner shell stays a void. Names are Unicode labels, never keys. A displayed
history rollback selects its earlier result. A fallback after failure only
helps with repairs and must stay out of the file.
A tool Body consumed under [ADR 0041](0041-combine-bodies.md) is part of
its target, so it is neither written nor reported as omitted.

Reconstruct imported XDE trees from the verified embedded STEP sources. This
keeps repeated uses of a definition, parent transforms and occurrence colour
overrides together. Definition keys belong to one source file. After writing
a new file its reader assigns keys from that file's own entities. In OCCT
8.0.2 the root-only lookup can address a transfer map by an out-of-range
model number on a second root. In this case use the search over all mapped
entities and the recorded results.

## Reproducibility

Give each transfer its own XDE document and writer parameters. A common
reader/writer lock covers XDE transfer and teardown, including access to
shared OCCT state. Do not set global unit or schema switches. Keep geometry
in millimetres internally. The writer converts it to the declared unit.
A standalone stored assembly retains its recognised source length unit.

Label order alone left two byte sequences in ten independent writes of the
flat assembly. OCCT registers colour presentations through a shape hash map.
Number their graphs in geometry context order and visit shared styles once.
Assembly usage IDs also count across writers in one process. Assign them in
file order starting at one for each transfer. Use the version's stored
modification time and the application version. Leave personal and path
fields empty. Byte equality applies to repeated writes on one machine.
Across builds and systems compare geometry and assembly meaning.

## Publication

The job owns the read-only snapshot, cold rebuild and native handles. Release
the handles after encoding. Stage the bytes beside the destination and check
for cancellation and source aliases again before atomic publication. Report
every omitted Body and publish the remaining products with exit 6. With all
Bodies omitted the DATA section is empty. A transfer or write failure
publishes nothing.
