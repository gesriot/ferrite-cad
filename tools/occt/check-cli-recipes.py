#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Run the documented CLI recipes against the built executable."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

RECIPES = [
 ('docs/snap-fit.md', 'SNAP_RECIPE',
  {'no-solver': 'SNAP_OK ', 'solver': 'SNAP_OK ', 'stub': 'SNAP_NO_KERNEL '}),
 ('docs/grids-and-joints.md', 'GRID_RECIPE',
  {'no-solver': 'GRID_OK ', 'solver': 'GRID_OK ', 'stub': 'GRID_NO_KERNEL '}),
 ('docs/lip-and-groove.md', 'LIP_RECIPE',
  {'no-solver': 'LIP_OK ', 'solver': 'LIP_OK ', 'stub': 'LIP_NO_KERNEL '}),
 ('docs/step-bodies.md', 'STEP_BODY_RECIPE',
  {'no-solver': 'STEP_BODY_OK ', 'solver': 'STEP_BODY_OK '}),
 ('docs/holes.md', 'HOLE_RECIPE',
  {'no-solver': 'HOLE_OK ', 'solver': 'HOLE_OK ', 'stub': 'HOLE_NO_KERNEL '}),
 ('docs/projected-edges.md', 'PROJECTION_RECIPE',
  {'no-solver': 'PROJECTION_OK ', 'solver': 'PROJECTION_OK ', 'stub': 'PROJECTION_NO_KERNEL '}),
 ('docs/split-bodies.md', 'SPLIT_RECIPE',
  {'no-solver': 'SPLIT_OK ', 'solver': 'SPLIT_OK ', 'stub': 'SPLIT_NO_KERNEL '}),
 ('docs/combine-bodies.md', 'COMBINE_RECIPE',
  {'no-solver': 'COMBINE_OK ', 'solver': 'COMBINE_OK ', 'stub': 'COMBINE_NO_KERNEL '}),
 ('docs/sweep-path.md', 'PATH_RECIPE',
  {'no-solver': 'PATH_OK ', 'solver': 'PATH_OK ', 'stub': 'PATH_NO_KERNEL '}),
 ('docs/helix.md', 'HELIX_RECIPE',
  {'no-solver': 'HELIX_OK ', 'solver': 'HELIX_OK ', 'stub': 'HELIX_NO_KERNEL '}),
 ('docs/loft.md', 'LOFT_RECIPE',
  {'no-solver': 'LOFT_OK ', 'solver': 'LOFT_OK ', 'stub': 'LOFT_NO_KERNEL '}),
 ('docs/draft.md', 'DRAFT_RECIPE',
  {'no-solver': 'DRAFT_OK ', 'solver': 'DRAFT_OK ', 'stub': 'DRAFT_NO_KERNEL '}),
 ('docs/patterns.md', 'PATTERN_RECIPE',
  {'no-solver': 'PATTERN_OK ', 'solver': 'PATTERN_OK ', 'stub': 'PATTERN_NO_KERNEL '}),
 ('docs/shell.md', 'SHELL_OUTWARD_RECIPE',
  {'no-solver': 'SHELL_OUTWARD_OK ', 'solver': 'SHELL_OUTWARD_OK ',
   'stub': 'SHELL_OUTWARD_NO_KERNEL '}),
 ('docs/shell.md', 'SHELL_RECIPE',
  {'no-solver': 'SHELL_OK ', 'solver': 'SHELL_OK ', 'stub': 'SHELL_NO_KERNEL '}),
 ('docs/cli.md', 'CLI_PLATE_RECIPE',
  {'no-solver': 'CLI_PLATE_OK ', 'solver': 'CLI_PLATE_OK '}),
 ('docs/expressions.md',
  'EXPRESSIONS_RECIPE',
  {'no-solver': 'EXPRESSIONS_NO_SOLVER ', 'solver': 'EXPRESSIONS_SOLVER ',
   'stub': 'EXPRESSIONS_STUB '}),
 ('docs/keep-solids.md',
  'KEEP_SOLIDS_RECIPE',
  {'no-solver': 'KEEP_SOLIDS_OK ', 'solver': 'KEEP_SOLIDS_OK ',
   'stub': 'KEEP_SOLIDS_NO_KERNEL '}),
 ('docs/extrude-and-revolve.md',
  'UP_TO_END_RECIPE',
  {'no-solver': 'SWEEP_ENDS_NO_SOLVER ', 'solver': 'SWEEP_ENDS_SOLVER ',
   'stub': 'SWEEP_ENDS_STUB '}),
 ('docs/datum-planes.md',
  'DATUM_PLANES_RECIPE',
  {'no-solver': 'DATUM_PLANES_OK ', 'solver': 'DATUM_PLANES_OK ',
   'stub': 'DATUM_PLANES_NO_KERNEL '}),
 ('docs/fillets-and-chamfers.md', 'VARIABLE_FILLET_RECIPE',
  {'no-solver': 'VARIABLE_FILLET_OK ', 'solver': 'VARIABLE_FILLET_OK ',
   'stub': 'VARIABLE_FILLET_NO_KERNEL '}),
 ('docs/fillets-and-chamfers.md',
  'NAMED_EDGES_RECIPE',
  {'no-solver': 'NAMED_EDGES_OK ', 'solver': 'NAMED_EDGES_OK ',
   'stub': 'NAMED_EDGES_NO_KERNEL '}),
 ('docs/sketch-constraints.md',
  'SKETCH_ANGLE_RECIPE',
  {'no-solver': 'SKETCH_ANGLE_NO_SOLVER ', 'solver': 'SKETCH_ANGLE_OK '}),
 ('docs/sketch-constraints.md',
  'SKETCH_COLLINEAR_RECIPE',
  {'no-solver': 'SKETCH_COLLINEAR_NO_SOLVER ', 'solver': 'SKETCH_COLLINEAR_OK '}),
 ('docs/sketch-constraints.md',
  'REVOLVE_PROFILE_RECIPE',
  {'solver': 'REVOLVE_PROFILE_OK '}),
 ('docs/sketch-constraints.md',
  'AXIS_CLOSED_REVOLVE_RECIPE',
  {'solver': 'AXIS_CLOSED_REVOLVE_OK '})]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("stub", "no-solver", "solver"))
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    binary = args.binary.with_suffix(".exe") if os.name == "nt" else args.binary
    environment = dict(os.environ, FERRITECAD=str(binary.resolve()),
                       FCAD_EXPECT_SOLVER=str(int(args.mode == "solver")))
    with tempfile.TemporaryDirectory(prefix="ferritecad-recipes-") as directory:
        for index, (document, marker, expectations) in enumerate(RECIPES):
            if args.mode not in expectations:
                continue
            text = Path(document).read_text(encoding="utf-8")
            code = text.split("# " + marker + "\n", 1)[1].split("\n```", 1)[0]
            source = Path(directory) / f"recipe-{index}.py"
            source.write_text(code, encoding="utf-8")
            result = subprocess.run([sys.executable, str(source)], env=environment,
                                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
            print(result.stdout, end="", flush=True)
            if result.returncode or not re.search("^" + expectations[args.mode], result.stdout, re.M):
                raise SystemExit(f"{document}: {args.mode} recipe failed ({result.returncode})")


if __name__ == "__main__":
    main()
