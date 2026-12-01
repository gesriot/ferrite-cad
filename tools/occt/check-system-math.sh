#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Check the native inputs and the final ELF products. Rust may keep its own
# private math symbols alongside the versioned OCCT imports.
set -euo pipefail
archives=$1
shift
if (( $# == 0 )); then
  echo "Pass the linked toolkit directory and at least one ELF executable." >&2
  exit 2
fi

nm -u -A "$archives"/libTK*.a | awk '
  $NF ~ /^(cbrt|fma|fmod|floor|ceil|round|rint|trunc|sqrt|fmin|fmax|fdim|copysign|fabs)f?$/ {
    if (!unbound++) print "OCCT has an unversioned system math reference: " $0 > "/dev/stderr"
  }
  $NF ~ /^sqrt@GLIBC_/ { seen = 1 }
  END { exit (unbound || !seen) }
'
for binary in "$@"; do
  # These functions are used by reachable code in the pinned kernel. A
  # DT_NEEDED for libm alone also occurs when OCCT calls Rust's private copy.
  nm -D -P --undefined-only "$binary" | awk -v binary="$binary" '
    /^sqrt@GLIBC_[^ ]* U / { sqrt_import = 1 }
    /^fmod@GLIBC_[^ ]* U / { fmod_import = 1 }
    END {
      if (!sqrt_import || !fmod_import) {
        print binary ": missing versioned OCCT sqrt or fmod import" > "/dev/stderr"
        exit 1
      }
    }
  '
  echo "$binary imports OCCT math from GNU libc"
done
