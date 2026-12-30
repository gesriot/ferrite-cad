# FerriteCAD

FerriteCAD is a desktop application for parametric mechanical design. It runs
locally on Windows, Linux and Apple silicon Macs without an account.

[First parts](docs/first-parts/box.md) · [User guide](https://gesriot.github.io/ferrite-cad/) · [Command line](docs/cli.md#first-steps-on-the-command-line)

![A threaded shaft with a drive slot in FerriteCAD](docs/images/shaft.png)

Sketch with dimensions and constraints, build solids and edit their history.
Import and export STEP, cut holes and threads, export 3MF or STL for printing
or FBX for a scene, and save profiles as DXF or drawing sheets as SVG. The native
`.fcad` format is still changing. Keep the build that created your files.

## Build for use

Install the [pinned Rust toolchain](rust-toolchain.toml), then build
[Open CASCADE](docs/build-occt.md) for solids and
[PlaneGCS](docs/build-planegcs.md) for constrained sketches.
From the repository root, with the library paths from those guides, run

```sh
FERRITECAD_REQUIRE_OCCT=1 FERRITECAD_REQUIRE_PLANEGCS=1 \
FCAD_PLANEGCS_DIR="$PWD/vendor/planegcs" \
OpenCASCADE_DIR="$PWD/vendor/install/lib/cmake/opencascade" \
cargo build --release --features planegcs \
  -p ferritecad-app --bin ferritecad-viewer \
  -p ferritecad-cli --bin ferritecad
```

Set the PlaneGCS loader path in the same shell. On macOS, for example,

```sh
export DYLD_LIBRARY_PATH="$PWD/vendor/planegcs"
target/release/ferritecad-viewer
```

Use `LD_LIBRARY_PATH` on Linux or add the DLL folder to `PATH` on Windows.
See [platforms](docs/platform-support.md), [local packages](docs/runtime-layout.md#build-a-local-application-package)
and [development builds and tests](CONTRIBUTING.md#build-and-run).

## Licence

FerriteCAD uses the [MIT licence](LICENSE). The executables link Open CASCADE
statically under LGPL-2.1 with the Open CASCADE exception. PlaneGCS is a
replaceable shared library under LGPL-2.0-or-later. See [third-party licences](THIRD_PARTY_LICENSES.md).
