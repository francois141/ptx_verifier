"""Fixture layout tests: every CUDA source has its compiled PTX and its spec."""

from pipeline_test_support import CUDA_DIR, PTX_DIR, SPECS_DIR


# Test that every `.cu` source has matching `.ptx` and `.spec` files; the equivalence and
# synchronization suites then run every one of them through `revolta.solve`.
def test_ptx_fixtures_paired():
    cu_stems = sorted(p.stem for p in CUDA_DIR.glob("*.cu"))
    ptx_stems = sorted(p.stem for p in PTX_DIR.glob("*.ptx"))
    spec_stems = sorted(p.stem for p in SPECS_DIR.glob("*.spec"))

    # Require 1-to-1 fixture pairing with no missing or orphaned files.
    assert cu_stems, "expected at least one .cu fixture"
    assert ptx_stems == cu_stems
    assert spec_stems == cu_stems
