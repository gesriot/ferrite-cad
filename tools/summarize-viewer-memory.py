#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Summarize the driver's quiescent samples and the watchdog's independent samples."""
import json
import math
from pathlib import Path
import statistics
import sys

MIB = 1024**2
COUNTERS = ("occt_shapes", "egui_textures", "buffers", "textures", "sessions", "files", "file_bytes")


def load(path):
    with path.open() as source:
        return [json.loads(line) for line in source]


def fit(x, y):
    """OLS slope and its residual standard error for observations in MiB."""
    xm, ym = statistics.mean(x), statistics.mean(y)
    xx = sum((i - xm) ** 2 for i in x)
    slope = sum((i - xm) * (v - ym) for i, v in zip(x, y)) / xx
    residuals = sum((v - ym - slope * (i - xm)) ** 2 for i, v in zip(x, y))
    return slope, math.sqrt(residuals / ((len(x) - 2) * xx))


def summary(path):
    data = load(path)
    guard = load(path.with_name(f"{path.stem}-guard.jsonl"))
    iterations = [r for r in data if r["phase"] == "iteration"]
    tail = iterations[len(iterations) // 2:]
    slope = se = lower = heap_slope = None
    ledger_slopes = {}
    if len(tail) >= 3:
        x = [r["iteration"] for r in tail]
        slope, se = fit(x, [r["phys_footprint"] / MIB for r in tail])
        lower = slope - 2 * se
        # Historical series measured only the footprint.
        if all("malloc" in r for r in tail):
            heap_slope, _ = fit(x, [r["malloc"]["size_in_use"] / MIB for r in tail])
            for key in tail[0]["ledger"]:
                ledger_slopes[key], _ = fit(x, [r["ledger"][key] / MIB for r in tail])
    exit_record = next((r for r in reversed(guard) if r["event"] == "exit"), {})
    closed = next((r for r in reversed(data) if r["phase"] == "closed"), None)
    empty = next((r for r in data if r["phase"] == "empty"), None)
    samples = [r for r in guard if r["event"] == "sample"]
    complete = closed and empty and exit_record.get("returncode") == 0 and not exit_record["aborted"]
    outcome = "incomplete"
    if complete and lower is not None and heap_slope is not None:
        owners_changed = any(closed[key] != empty[key] for key in COUNTERS)
        grew = owners_changed or heap_slope > 0.01 or lower > 0.05
        outcome = "growth" if grew else "plateau"
    return {
        "case": path.stem, "iterations": len(iterations), "outcome": outcome,
        "sample_peak_mib": max((r["phys_footprint"] / MIB for r in data), default=None),
        "slope_mib_per_iteration": slope, "slope_se": se, "slope_lower": lower,
        "malloc_slope_mib_per_iteration": heap_slope, "ledger_slopes": ledger_slopes,
        "watchdog_samples": len(samples),
        "counts": {phase: {k: r[k] for k in COUNTERS} for phase, r in
                   (("empty", empty), ("last_iteration", iterations[-1] if iterations else None),
                    ("closed", closed)) if r},
        "watchdog_peak_mib": max((r["footprint_sum"] / MIB for r in samples), default=None),
        "pressure": sorted({r["pressure"] for r in samples}),
        "returncode": exit_record.get("returncode"), "aborted": exit_record.get("aborted"),
        "undo": sum(r["phase"] == "undo" for r in data), "redo": sum(r["phase"] == "redo" for r in data),
    }


if __name__ == "__main__":
    if not sys.argv[1:]:
        sys.exit("usage: summarize-viewer-memory.py CASE.jsonl ...")
    for arg in sys.argv[1:]:
        print(json.dumps(summary(Path(arg))))
