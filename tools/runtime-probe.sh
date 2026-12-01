# SPDX-License-Identifier: MIT
# shellcheck shell=bash
#
# How to start a shipped binary and ask whether the files beside it are the
# ones that answered. Sourced, never run.
#
# Two gates need this and they must not answer it differently.
# tools/check-staged-layout.sh asks it of a staging directory and
# tools/check-release-package.sh asks it of an extracted archive; if one of
# them had its own copy, a package could pass the question the other gate would
# have failed it on, and both files would go on looking correct. Everything
# here was measured by the staged gate first and moved rather than rewritten.
#
# A caller sets RUNTIME_PROBE_TOOL to its own name before sourcing, so a
# failure reads as that gate's finding.

# Deliberate dyld failures can show macOS crash dialogs even with --solver-info
# and redirected output. Require an explicit experiment before any gate mutates
# files or starts a process; a refusal is not a passed or skipped negative check.
runtime_probe_require_failure_opt_in() { # platform
    if [ "$1" = macos ] && [ "${FCAD_ALLOW_LOADER_FAILURE_PROBES:-}" != 1 ]; then
        echo "${RUNTIME_PROBE_TOOL:-runtime-probe}: this gate deliberately starts binaries with missing libraries and may show macOS crash dialogs. Run in CI, or explicitly set FCAD_ALLOW_LOADER_FAILURE_PROBES=1 for this experiment. Ordinary app staging does not require this gate." >&2
        exit 1
    fi
}

# A deadline, and a child that is killed and reaped rather than left behind.
# `--solver-info` answers before any window exists, so a run that has not
# returned has not answered; on a machine with a window server the difference
# between those two is a process that waits forever.
# Deliberately does not touch `set -e`. An earlier version restored errexit
# just before returning the child's status, which made every non-zero exit
# kill the caller at the point of the call - including the ones it exists to
# observe. The run that found it left a library renamed away and the next run
# reported the layout as incomplete, which is exactly the confusion a stale
# backup causes.
runtime_probe_run_with_deadline() { # seconds output-file command...
    local seconds="$1" out="$2"; shift 2
    local pid waited=0 status=0
    "$@" > "$out" 2>&1 &
    pid=$!
    while kill -0 "$pid" 2>/dev/null; do
        if [ "$waited" -ge "$seconds" ]; then
            kill -9 "$pid" 2>/dev/null || true
            wait "$pid" 2>/dev/null || true
            echo "TIMEOUT" >> "$out"
            return 124
        fi
        sleep 1
        waited=$((waited + 1))
    done
    wait "$pid" || status=$?
    return "$status"
}

# Take a library away, and require the process to stop. If it does not, the
# library that answered was some other copy and every other check was measuring
# the machine rather than the delivery.
runtime_probe_hidden_must_stop() { # scratch-file library who binary args...
    local scratch="$1" library="$2" who="$3" binary="$4"; shift 4
    local status=0
    mv "$library" "$library.hidden"
    set +e
    runtime_probe_run_with_deadline 60 "$scratch" "$binary" "$@"
    status=$?
    set -e
    mv "$library.hidden" "$library"
    echo "--- with $(basename "$library") hidden, ${who} exited ${status} ---"
    head -5 "$scratch"
    if [ "$status" -eq 0 ]; then
        echo "${RUNTIME_PROBE_TOOL:-runtime-probe}: ${who} ran with $(basename "$library") \
taken away, so some other copy answered and none of this is about the delivery" >&2
        exit 1
    fi
    if grep -q 'sketch solver:' "$scratch"; then
        echo "${RUNTIME_PROBE_TOOL:-runtime-probe}: ${who} answered a question about the solver \
with no library to load; the loader must stop it rather than let it fall back to anything" >&2
        exit 1
    fi
}
