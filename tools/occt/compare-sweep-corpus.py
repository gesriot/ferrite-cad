#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Compare measured sweep geometry, named topology and packed meshes."""
import csv
import math
import re
from pathlib import Path
import sys

KEYS = ("target", "reversed", "operation")
COUNTS = ("faces", "edges", "vertices", "ambiguous", "solids")
IDENTITIES = ("names",)
NUMBERS = ("low", "high", "length", "volume")


def read(path, keys, numbers):
    with path.open(encoding="utf-8", newline="") as stream:
        reader = csv.DictReader(stream, delimiter="\t")
        if reader.fieldnames != [*keys, *numbers, *COUNTS, *IDENTITIES]:
            raise ValueError(f"{path}: unknown measurement schema")
        rows = {}
        for row in reader:
            key = tuple(row[k] for k in keys)
            if key in rows:
                raise ValueError(f"{path}: duplicate case {key}")
            values = {k: float(row[k]) for k in numbers}
            if not all(math.isfinite(v) for v in values.values()):
                raise ValueError(f"{path}: nonfinite measurement")
            values.update({k: int(row[k]) for k in COUNTS})
            values.update({k: row[k] for k in IDENTITIES})
            rows[key] = values
    if not rows:
        raise ValueError(f"{path}: empty corpus")
    return rows


def measurements_for(root, corpus, load):
    measurements = {}
    for mode in (0, 1):
        for platform in ("linux", "macos", "windows"):
            name = f"{corpus}-{mode}-{platform}.tsv"
            files = list(root.rglob(name))
            if len(files) != 1:
                raise ValueError(f"expected one {name}, found {len(files)}")
            measurements[(mode, platform)] = load(files[0])
    return measurements


def compare(root, corpus, keys, numbers):
    measurements = measurements_for(root, corpus, lambda p: read(p, keys, numbers))
    reference = measurements[(0, "linux")]
    for identity, rows in measurements.items():
        if rows.keys() != reference.keys():
            raise ValueError(f"{identity}: corpus cases differ")
        for case, expected in reference.items():
            for key, value in expected.items():
                actual = rows[case][key]
                # Compare geometric measurements at sub-tolerance precision;
                # topology and ambiguity cardinalities must agree exactly.
                equal = (actual == value if key in (*COUNTS, *IDENTITIES) else
                         math.isclose(actual, value, rel_tol=1e-10, abs_tol=1e-8))
                if not equal:
                    raise ValueError(f"{identity} {case} {key}: {actual} != {value}")


def meshes(path):
    fields = ["nodes", "triangles", "faces", "segments", "occurrences"]
    rows = {}
    with path.open(encoding="utf-8", newline="") as stream:
        reader = csv.DictReader(stream, delimiter="\t")
        if reader.fieldnames != ["case", *fields, "hybrid", "watson"]:
            raise ValueError(f"{path}: unknown mesh schema")
        for row in reader:
            key = row.pop("case")
            if not key or key in rows or None in row or None in row.values():
                raise ValueError(f"{path}: invalid or duplicate mesh case {key}")
            if any(int(row[k]) < 0 for k in fields):
                raise ValueError(f"{path}: negative mesh count for {key}")
            for algorithm in ("hybrid", "watson"):
                if not re.fullmatch("[0-9a-f]{64}", row[algorithm]):
                    raise ValueError(f"{path}: invalid {algorithm} hash for {key}")
            rows[key] = row
    if not rows:
        raise ValueError(f"{path}: empty mesh corpus")
    return rows


def compare_meshes(root):
    measurements = measurements_for(root, "mesh", meshes)
    reference = measurements[(0, "linux")]
    differences = 0
    for identity, rows in measurements.items():
        if rows.keys() != reference.keys():
            raise ValueError(f"{identity}: mesh cases differ {rows.keys() ^ reference.keys()}")
        for case, expected in reference.items():
            for key, value in expected.items():
                actual = rows[case][key]
                if actual != value:
                    differences += 1
                    print(f"{identity} {case} {key}: {actual} != {value} (Linux without solver)")
    if differences:
        raise ValueError(f"{differences} unequal mesh fields")
    print(f"{len(reference)} meshes agree bit for bit across all six builds for each algorithm")


def main():
    root = Path(sys.argv[1])
    compare(root, "through-all", KEYS, NUMBERS)
    compare(root, "shell", ("case",), ("volume", "area", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "pattern", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare_meshes(root)
    print("ThroughAll bounds, tool lengths, volume, topology and set names "
          "and Shell and Pattern measurements and named topology agree across platforms and runtimes")


if __name__ == "__main__":
    main()
