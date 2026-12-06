# Security policy

## Reporting

Report suspected vulnerabilities privately through GitHub's "Report a
vulnerability" flow on the `ferrite-cad` repository. Please do not open a
public issue for an unfixed vulnerability.

Include the affected version, the platform, and a minimal reproducer file
where possible. If the reproducer is a CAD model you cannot share, a
description of the operation sequence is enough to start.

## Threat model

FerriteCAD is a local desktop application. It does not run a server, does not
require an account, and does not upload models. The realistic attack surface is
**untrusted input files**:

- STEP files parsed by Open CASCADE;
- native `.fcad` documents produced elsewhere;
- cache sidecars (`.fcad-cache`) accompanying a received document.

The corresponding rules:

- The cache reader checks the sidecar's application ID, document UUID and
  kernel identity and version. A mismatch discards the sidecar. A blob whose
  bytes fail its hash check is discarded and rebuilt.
- Opening a document checks its object payloads. An unknown type or an
  unreadable payload refuses the open. The current format has no capability
  negotiation. Inspection uses a read-only SQLite connection; editing a copy
  has additional checks, including refusal of stored SQL triggers.
- CLI import parses a STEP file in the calling process. When the viewer reads
  STEP bytes embedded in a document, its worker thread runs the native reader
  with the viewer's access to memory and files.
  See the [native document format](docs/file-format.md).

## Crash reporting

Crash reporting is opt-in and must never transmit user model data.

## Supply chain

`cargo deny check` runs in CI on every pull request. Third-party C/C++ archives
are pinned by version and checksum. Dependencies under GPL/AGPL are not linked
into the application process.

On 2026-08-20, `arrayref` 0.3.10 appeared in the registry without a
corresponding commit in its official repository and added an unrelated
dependency chain, while the previously clean compatible releases were yanked.
FerriteCAD temporarily patched that crate to the exact official 0.3.9 commit
`f8d0299d863922db6c409d08098941e833b70d69`. By 2026-08-21 the registry index no
longer advertised 0.3.10 and 0.3.9 was available again, so the temporary git
source and its narrow `allow-git` exception were removed. The lock file remains
fixed to the reviewed 0.3.9 registry checksum.
