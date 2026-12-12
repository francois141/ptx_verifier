# The workspace's recipes first, then one section per ISA: its revolta_pipeline suites. The
# external kernel suites are francois141/revolta_tests, which runs this checkout's CLI and
# Python bindings. `just --list` shows only the comment line right above a recipe, so each
# recipe's one-line summary is its last comment line.

# The interpreter NKI kernels are traced with (`revolta_trainium_analysis`'s `Tracer`).
export REVOLTA_PYTHON := env("REVOLTA_PYTHON", justfile_directory() / "target/revolta-python/bin/python")
export REVOLTA_CLANG := env("REVOLTA_CLANG", "/opt/homebrew/opt/llvm@21/bin/clang")

# List the recipes
help:
    @just --list --unsorted

# ===== Tests ==================================================================

# Run every Rust and Python test of the workspace
test: test-rust test-python

# Run every Rust unit and integration test of the workspace
test-rust: python-env
    cargo test --release --workspace --no-fail-fast -- --test-threads 16 --color always

# Rebuild revolta_py in release and run the Python integration tests
test-python:
    uv sync -q --package pipeline-tests
    VIRTUAL_ENV="{{justfile_directory()}}/.venv" .venv/bin/maturin develop -q --release -m crates/integration/revolta_py/Cargo.toml
    uv run --no-sync --package pipeline-tests pytest crates/pipeline_tests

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

# Lint the Python bindings, end-to-end tests and the NKI tracer
check-python:
    uv run ruff check crates/integration/revolta_py crates/pipeline_tests crates/frontend/revolta_trainium_analysis/tracer

# Format the Rust and Python sources in place
format: format-rust format-python

# rustfmt over the whole workspace
format-rust:
    cargo fmt --all

# Format the Python bindings, end-to-end tests and the NKI tracer
format-python:
    uv run ruff format crates/integration/revolta_py crates/pipeline_tests crates/frontend/revolta_trainium_analysis/tracer

# Compile crates/pipeline_tests/cuda/*.cu to ptx/*.ptx with LLVM Clang ($REVOLTA_CLANG)
compile-cuda:
    mkdir -p crates/pipeline_tests/ptx
    for cu in crates/pipeline_tests/cuda/*.cu; do \
        "$REVOLTA_CLANG" -x cuda --cuda-device-only --cuda-gpu-arch=sm_90 \
            -nocudainc -nocudalib -fms-extensions -Xclang -target-feature -Xclang +ptx86 \
            -include crates/pipeline_tests/cuda/cuda_shim.h -O2 -g0 -fno-verbose-asm \
            -S "$cu" -o "crates/pipeline_tests/ptx/$(basename "$cu" .cu).ptx"; \
    done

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
