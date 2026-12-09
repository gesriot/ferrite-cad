<!-- SPDX-License-Identifier: MIT -->
# 21. Model the same part in the window and from the command line

**Status:** accepted by the project owner, 2026-09-06.

Recorded from the implementation plan during its retirement.

## Context

A person working in the window and a script following the CLI documentation
must be able to create, edit, check and save the same part. The same principle
applies to assemblies and drawings when those capabilities exist.

## Decision

1. Put model operations in libraries. Both clients use the same validation,
   units, tolerances, document edits, rebuild, exchange and publication rules.
2. Judge equivalence by the saved model, its parameters, constraints and
   semantic references, and by the exported artifact. For assemblies this
   includes structure, and for drawings, drawing content. Gestures, hover,
   panel layout and intermediate frames are presentation details. When a view
   affects a delivered image or drawing, make the camera an explicit input.
3. Run document and geometry operations headlessly, without dialogs, clicks
   or a GPU. An operation producing a rendered image may require a renderer.
   Address objects by document identifiers and semantic references. Screen
   positions, picking IDs and incidental traversal order have no such meaning.
4. Document command arguments and units. Provide file or standard-input paths
   for bulk requests, versioned structured results and stable outcome codes.
   Keep progress separate from results. A caller must be able to distinguish
   success, partial completion, refusal and cancellation, and discover when a
   capability is unavailable. Do not silently substitute an approximation.
5. Apply the same transaction, cancellation and save rules in both clients.
   Refusal publishes no partial document. Explicit partial export reports
   what was omitted. Independent creations can have different UUIDs while
   describing the same model.
6. Design each new modelling operation's library API, CLI route and window
   command together. Compare the two clients after saving and cold reopening
   or rebuilding. Exercise refusal and cancellation as well as publication.

## Consequences

The CLI can create a document, apply an ordered edit request from a file and
rebuild or export it without opening a window. Window acceptance tests compare
saved sweeps with independent CLI creations and check refusal and cancellation
of edits. See [creation](../../crates/ferritecad-app/src/sweeps/tests/creation.rs)
and [editing](../../crates/ferritecad-app/src/sweeps/tests/saved_window.rs).

Structured output covers the operations listed in the [JSON contract](../cli-json-v1.md).
Several readouts still have only text output. Bulk edit requests use files;
the CLI offers neither a standard-input edit request nor a public job
cancellation command and outcome. Assembly and drawing authoring are absent.
