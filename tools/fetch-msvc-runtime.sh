#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# Fetches the pinned Visual C++ runtime and unpacks its release DLLs.
#
#   tools/fetch-msvc-runtime.sh --output vendor/msvc-runtime
#
# The digest is checked before anything is unpacked. Which of the DLLs the
# delivery carries is decided by the import tables, not here.
set -euo pipefail

die() {
    echo "fetch-msvc-runtime: $*" >&2
    exit 1
}

output=''
while [ $# -gt 0 ]; do
    case "$1" in
        --output) output="${2:-}"; shift 2 ;;
        *) die "unknown argument $1" ;;
    esac
done
[ -n "$output" ] || die 'no --output'

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=tools/msvc-runtime/pin.env
. "$here/msvc-runtime/pin.env"
# shellcheck source=tools/native/lib.sh
. "$here/native/lib.sh"

# vcvars says which toolset links the product. A program may use a newer
# runtime than its toolset, never an older one.
if [ -n "${VCToolsVersion:-}" ]; then
    awk -v tools="$VCToolsVersion" -v pin="$FCAD_MSVC_RUNTIME_VERSION" 'BEGIN {
        split(tools, t, "."); split(pin, p, ".")
        exit !(p[1] > t[1] || (p[1] == t[1] && p[2] >= t[2]))
    }' || die "the toolset is $VCToolsVersion and the pinned runtime is $FCAD_MSVC_RUNTIME_VERSION; raise tools/msvc-runtime/pin.env"
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
curl --fail --silent --show-error --location --retry 5 --retry-all-errors \
    --output "$work/runtime.vsix" "$FCAD_MSVC_RUNTIME_URL"
digest="$(native_sha256 "$work/runtime.vsix")"
[ "$digest" = "$FCAD_MSVC_RUNTIME_SHA256" ] \
    || die "the runtime package hashes to $digest and the pin says $FCAD_MSVC_RUNTIME_SHA256"

rm -rf "$output"
mkdir -p "$output"
# A VSIX is a ZIP. The debug DLLs in it may not be distributed.
python3 - "$work/runtime.vsix" "$output" <<'PY'
import pathlib, re, sys, zipfile

package, output = sys.argv[1], pathlib.Path(sys.argv[2])
wanted = re.compile(r"Contents/VC/Redist/MSVC/[\d.]+/x64/Microsoft\.VC\d+\.CRT/(\w+\.dll)")
with zipfile.ZipFile(package) as archive:
    for name in archive.namelist():
        if match := wanted.fullmatch(name):
            (output / match[1]).write_bytes(archive.read(name))
PY
[ -s "$output/vcruntime140.dll" ] || die 'the package holds no release runtime'
echo "fetch-msvc-runtime: $FCAD_MSVC_RUNTIME_VERSION in $output:"
ls "$output"
