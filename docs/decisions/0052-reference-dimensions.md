# 0052 – Reference dimensions

Accepted

## Context

A drawing can already determine the width a reader wants to see. Another
distance equation can make the drawing redundant or inconsistent. Storing
the displayed number would also require invalidation on a solve or drag.

## Decision

Store a new `reference` rule in the sketch's ordered constraint records.
It has the usual stable ID and a `measurement` with just a kind and operands.
This reuses deletion, curve ownership and undo. An extra field on the sketch
could disappear silently on an older reader's next save. An older reader
rejects the unknown rule instead. Sketches without references retain their
existing representation.

Skip references before allocating equation indices. A reference alone
does not require a solver. Measure the presentation at display time,
including the current drag sample. Inspect uses the rebuilt sketch, or a
local solve if the sketch does not need projections. A missing solution
has no measured value. There is no expression slot or parameter name.

Conversion preserves the ID. Releasing a driving dimension discards its
expression and keeps the visible geometry as the starting position.
Promotion takes the current measurement as a constant, including the
current side for a signed distance. Normal driving validation and solver
checks apply. A failed edit leaves the previous dimension intact.

## Consequences

Reference values can change when geometry moves and never drive other
values. A radius difference can measure zero even though a driving wall
must be positive. Diameter remains a display choice for a radius.
