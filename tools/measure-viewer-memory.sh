#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Run each case in a fresh process, keeping one device across all its iterations.
set -euo pipefail
if [[ $# -lt 2 || $(uname -sm) != 'Darwin arm64' ]]; then
  echo 'Usage on an Apple Silicon Mac: tools/measure-viewer-memory.sh NEW-DIRECTORY CASE...' >&2
  exit 2
fi
out=$1
shift
mkdir "$out"
out=$(cd "$out" && pwd)
cd "$(dirname "$0")/.."
export FERRITECAD_REQUIRE_GPU=1 FERRITECAD_REQUIRE_OCCT=1 FERRITECAD_REQUIRE_PLANEGCS=1
export OpenCASCADE_DIR="$PWD/vendor/install/lib/cmake/opencascade"
export FCAD_PLANEGCS_DIR="$PWD/vendor/planegcs"
export RUNNER_TEMP="$out/tmp" TMPDIR="$out/tmp"
mkdir "$TMPDIR"
source tools/occt/test-env.sh
RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }--cfg fcad_memory_stress" cargo test --release \
  -p ferritecad-app --all-features --no-run --message-format=json > "$out/build.jsonl"
binary=$(python3 - "$out/build.jsonl" <<'PY'
import json, sys
with open(sys.argv[1]) as events:
    (binary,) = [r["executable"] for line in events if (r := json.loads(line))["reason"]
                 == "compiler-artifact" and r["target"]["name"] == "ferritecad-viewer"
                 and r["profile"]["test"] and r.get("executable")]
print(binary)
PY
)
for scenario in "$@"; do
  FERRITECAD_TABS_DIR=$(mktemp -d "$TMPDIR/tabs.XXXXXXXX")
  export FERRITECAD_TABS_DIR
  export FCAD_MEMORY_STRESS_CASE="$scenario" FCAD_MEMORY_STRESS_OUTPUT="$out/$scenario.jsonl"
  seconds=3600
  if [[ $scenario == step ]]; then seconds=7200; fi
  python3 tools/watch-viewer-memory.py --log "$out/$scenario-guard.jsonl" --limit-mib 1536 \
    --seconds "$seconds" -- /bin/bash -c 'source tools/occt/test-env.sh && exec "$@"' guarded \
    "$binary" --ignored --exact interface_frame::tests::stress::measure_viewer_memory \
    --nocapture --test-threads=1
  python3 - "$FCAD_MEMORY_STRESS_OUTPUT" <<'PYEND'
import json, sys
with open(sys.argv[1]) as samples:
    assert json.loads(list(samples)[-1])["phase"] == "closed", "driver did not complete"
PYEND
done
