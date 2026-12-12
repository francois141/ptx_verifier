# pipeline_tests

End-to-end Python integration tests over the `revolta` package (`revolta_py` -> `revolta_pipeline`).

- `cuda/`: readable `.cu` sources and `cuda_shim.h` (standalone NVVM device declarations).
- `ptx/`: committed `.ptx` fixtures compiled from `cuda/*.cu` + `cuda/cuda_shim.h` with Homebrew LLVM Clang 21.1.8 (`--cuda-gpu-arch=sm_90`, `+ptx86`).
- `specs/`: mathematical `.spec` files paired with each fixture.
- `pipeline_test_support/`: shared helpers (`config.py`, `fixtures.py`).
- `tests/`: `pytest` suites (`test_ptx_parsing.py`, `test_ptx_equivalence.py`, `test_ptx_synchronization.py`).

## Running the tests

`just test-python` (also included in `just test`) syncs the locked `uv` workspace environment, rebuilds `revolta_py` in release, and runs `pytest`:

```sh
just test-python
```

## Regenerating `ptx/*.ptx` fixtures

After editing any file under `cuda/`, regenerate `ptx/*.ptx` with LLVM Clang (defaults to `/opt/homebrew/opt/llvm@21/bin/clang`; override with `REVOLTA_CLANG=/path/to/clang`):

```sh
just compile-cuda
```
