#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Compare sweep corpus measurements across platforms and solver modes."""
import csv
import math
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


def compare(root, corpus, keys, numbers, modes=(0, 1)):
    measurements = {}
    for mode in modes:
        for platform in ("linux", "macos", "windows"):
            name = f"{corpus}-{mode}-{platform}.tsv"
            files = list(root.rglob(name))
            if len(files) != 1:
                raise ValueError(f"expected one {name}, found {len(files)}")
            measurements[(mode, platform)] = read(files[0], keys, numbers)
    reference = measurements[(modes[0], "linux")]
    for identity, rows in measurements.items():
        if rows.keys() != reference.keys():
            raise ValueError(f"{identity}: corpus cases differ")
        for case, expected in reference.items():
            for key, value in expected.items():
                actual = rows[case][key]
                # Use the document's default linear tolerance (1e-7 mm) at any distance
                # from the origin. Integration over trimmed faces can amplify roundoff,
                # so allow a relative difference of 1e-7 for volumes and areas.
                if key in COUNTS or key in IDENTITIES:
                    equal = actual == value
                elif key in ("volume", "area"):
                    equal = math.isclose(actual, value, rel_tol=1e-7, abs_tol=0)
                else:
                    equal = abs(actual - value) <= 1e-7
                if not equal:
                    raise ValueError(f"{identity} {case} {key}: {actual} != {value}")


def main():
    # The ten-section ruled Loft carries over a thousand entity histories
    # in one field. Compare every binding, including its full descendant set.
    csv.field_size_limit(4 * 1024 * 1024)
    root = Path(sys.argv[1])
    compare(root, "through-all", KEYS, NUMBERS)
    compare(root, "combine", ("case",), ("volume", "area", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "projected-edges", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "datum-planes", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "normal-sections", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "hollow-sections", ("case",),
            ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "move-body", ("case",),
            ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "import-body", ("case",),
            ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "split-body", ("case",),
            ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "sweep-path", ("case",), ("volume", "area", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "shell", ("case",), ("volume", "area", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "pattern", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "hole", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "draft", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "loft", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "helix", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "variable-fillet", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "move-faces", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "move-blended-faces", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "delete-faces", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "shell-offset", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    compare(root, "sketch-splines", ("case",), ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"))
    # Only the solver build can rebuild sketches with dimensions on arcs.
    compare(root, "sketch-arcs", ("case",),
            ("volume", "xmin", "xmax", "ymin", "ymax", "zmin", "zmax"), modes=(1,))
    print("ThroughAll bounds, tool lengths, volume, topology and set names "
          "and Shell, Pattern, Hole, Draft, Loft, Helix, Sweep, Combine and variable fillet measurements and named topology agree across platforms and runtimes. "
          "Sketch splines agree across runtimes and constrained arcs across solver builds.")


if __name__ == "__main__":
    main()
