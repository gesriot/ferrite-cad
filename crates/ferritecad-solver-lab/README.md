# Sketch solver comparison

The lab runs the same generated two-dimensional constraint problems against
a Levenberg–Marquardt implementation and the optional pinned PlaneGCS library.
For the solver used by the product and the reasons for the choice, see
[ADR 0001](../../docs/decisions/0001-sketch-solver.md).

The corpus includes a fixed rectangle, chains of adjoining rectangles,
dimensioned polygons, brackets, an underconstrained sketch and a redundant
constraint. The tests check geometry, remaining degrees of freedom, redundant
equations, convergence, and the residual after dragging a corner through 50
steps. The residual bound is numeric: lengths are in mm while dot products,
cross products and equal-length residuals can be in mm². The suite also
reports iterations and elapsed time. These timings measure the solver, with
no window or rendering in the loop.

Run the default candidate from the repository root:

```sh
cargo test --release -p ferritecad-solver-lab -- --nocapture --test-threads=1
```

For both candidates, [build PlaneGCS](../../docs/build-planegcs.md), set
`FCAD_PLANEGCS_DIR` to its build directory, and make its shared library available
to the process. With the usual local layout on macOS:

```sh
export FCAD_PLANEGCS_DIR="$PWD/vendor/planegcs"
export DYLD_LIBRARY_PATH="$FCAD_PLANEGCS_DIR"
export FERRITECAD_REQUIRE_PLANEGCS=1
cargo test --release -p ferritecad-solver-lab --features planegcs -- --nocapture --test-threads=1
```

The [PlaneGCS pin workflow](../../.github/workflows/planegcs-pin.yml) requires
the shared solver, checks the native dependency and compares semantic results
across Linux, macOS and Windows. Machine timings are reported separately from
the facts that must agree.
