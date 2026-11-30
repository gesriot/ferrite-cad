<!-- SPDX-License-Identifier: MIT -->
# 19. Link Open CASCADE statically

**Status:** accepted, 2026-11-29. Supersedes the dynamic-only OCCT policy in
`docs/build-occt.md` and the OCCT exception to the general linking rule in
`THIRD_PARTY_LICENSES.md`. PlaneGCS remains dynamically linked.

## Context

On an Apple silicon Mac, a matched FerriteCAD release CLI built against pinned
OCCT 8.0.1 took 48.49 ms median for `--help` with shared toolkits and 9.49 ms
with static toolkits, across 31 warm-cache launches each. The model with 20
holes also improved in the same experiment. Both builds passed the targeted
native checks and produced byte-identical STL for six small models. The
shared toolkit closure added 26 dynamic libraries to process startup.

The earlier dynamic-only policy gave this project one build and packaging path
and made the OCCT libraries individually replaceable. It was an engineering
choice, not a restriction of the bridge or of the OCCT build system.

## Decision

Build the pinned OCCT source with `BUILD_LIBRARY_TYPE=Static` on all supported
platforms. The 15 direct bridge toolkits are the additional OCCT build set;
the other modules are disabled and their required dependencies are included
transitively. The C++ bridge remains static; the Rust build links the
imported-target dependency closure as static
archives. The bridge rejects a shared OCCT package. The toolkits are embedded
in the CLI and viewer, while PlaneGCS remains a separate replaceable shared
library. The product staging, package inventory and SBOM record these as
different linkage models.

XDE and XCAF still depend on the Visualization toolkits `TKService` and
`TKV3d` even when the Visualization module and optional viewer backends are
disabled. On macOS, that closure also needs `objc`, `AppKit` and `IOKit` from
the system. Linux CI has the X11 and GL development headers available, while
`USE_XLIB=OFF` disables OCCT's X11 backend. The GNU/Linux link names `dl`,
`pthread`, `stdc++` and `m`. Binding OCCT's math imports to glibc's symbol
versions keeps the kernel's numerical results tied to its C++ toolchain and
the system libm. Rust's `compiler_builtins` can export weak math symbols.
An update that adds another such symbol could otherwise silently change which
implementation an existing toolkit call uses. Windows names `advapi32`,
`gdi32`, `user32`, `wsock32`, `psapi` and `winmm` from the toolkit interfaces.
OCCT's static MSVC archives use the same `/MD` runtime family as Rust.

## Consequences

Each executable and test binary that reaches the OCCT adapter grows because
it contains the linked toolkit code. The separate OCCT runtime files disappear
from the package. Debug and release build directories also grow, and a full
relink may increase CI time. The pull request records measured binary sizes,
build directory sizes and CI timings and stops if the stated limits are met.

OCCT's `LICENSE_LGPL_21.txt` and `OCCT_LGPL_EXCEPTION.txt` remain in the
package. Replacement now means rebuilding FerriteCAD against a build of the
pinned OCCT source. Materials enabling relinking of a distributed binary under
LGPL-2.1 §6 are **not yet provided**; this decision does not claim otherwise.
Those materials are a separate distribution task.

No model, transaction, file-format or CLI command contract changes here.
