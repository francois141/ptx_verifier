# The workspace's recipes first, then one section per ISA: its revolta_pipeline suites. The
# external kernel suites are francois141/revolta_tests, which runs this checkout's CLI and
# Python bindings. `just --list` shows only the comment line right above a recipe, so each
# recipe's one-line summary is its last comment line.

# The interpreter NKI kernels are traced with (`revolta_trainium_analysis`'s `Tracer`).
export REVOLTA_PYTHON := env("REVOLTA_PYTHON", justfile_directory() / "target/revolta-python/bin/python")

# List the recipes
help:
    @just --list --unsorted

# ===== Tests ==================================================================

# Run every Rust unit and integration test of the workspace
test: python-env
    cargo test --release --workspace --no-fail-fast -- --test-threads 16 --color always

# Run revolta_pipeline's end-to-end tests of every ISA (PTX, AMD and Trainium kernels)
all: python-env
    cargo test --release -p revolta_pipeline -- --test-threads 16 --color always

# Kernel modules import numpy, so tracing one needs a Python that has it.
# Create or update target/revolta-python, the Python NKI kernels are traced with
python-env:
    uv venv -q --allow-existing --python ">=3.11" target/revolta-python
    uv pip install -q --python target/revolta-python/bin/python "numpy>=2"

# ===== Static checks and formatting ===========================================

# Run the Rust and Python linters
check: check-rust check-python

# cargo check and clippy over the workspace
check-rust:
    cargo check --workspace
    cargo clippy --workspace

# Lint the Python bindings and the NKI tracer
check-python:
    uv run ruff check crates/revolta_py crates/frontend/revolta_trainium_analysis/tracer

# Format the Rust and Python sources in place
format: format-rust format-python

# rustfmt over the whole workspace
format-rust:
    cargo fmt --all

# Format the Python bindings and the NKI tracer
format-python:
    uv run ruff format crates/revolta_py crates/frontend/revolta_trainium_analysis/tracer

# ===== Tools ==================================================================

# A failing test does not stop the page: it still shows the runs the test recorded.
# Record the event graph of every revolta_pipeline test run into one self-contained viewer page
viz out="target/revolta-viz/revolta-graphs.html": python-env
    rm -rf target/revolta-viz/runs
    -REVOLTA_VIZ_DIR="{{justfile_directory()}}/target/revolta-viz/runs" cargo test --release --no-fail-fast -p revolta_pipeline -- --test-threads 16
    cargo run --release -q -p revolta_cli -- --no-log-file viz target/revolta-viz/runs -o "{{out}}"

# ===== PTX ====================================================================

# Run revolta_pipeline's PTX kernel suites
ptx:
    cargo test --release -p revolta_pipeline --test ptx_tests -- --test-threads 16 --color always

# ===== AMD ====================================================================

# Check the AMD kernels' outputs, expected rejections and functional equivalence
amd:
    @cargo test -q -p revolta_pipeline --test amd_tests -- --test-threads=1 accepted_tests:: rejected_tests:: >/dev/null
    @cargo test -q -p revolta_pipeline --test amd_tests -- --test-threads=1 equivalence_tests::

# Write the AMD sigmoid kernel's Lean challenge to target/lean/sigmoid.lean
extract-lean:
    @cargo test -q -p revolta_pipeline --test amd_tests -- lean_tests:: >/dev/null
    @echo "Wrote target/lean/sigmoid.lean"

# ===== Trainium ===============================================================

# Release, since attention v2 against its spec takes a minute in debug; REVOLTA_BLESS=1 rewrites the snapshots.
# Check the Trainium kernels' .ast, .ir and .out snapshots, expected rejections and spec equivalence
trainium: python-env
    cargo test -q -p revolta_pipeline --test trainium_tests -- accepted_tests:: rejected_tests::
    cargo test -q --release -p revolta_pipeline --test trainium_tests -- equivalence_tests::
