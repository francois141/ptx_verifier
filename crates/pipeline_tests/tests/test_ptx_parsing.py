"""End-to-end fixture layout and `revolta.parse` validation tests."""

import revolta

from pipeline_test_support import CUDA_DIR, PTX_DIR, SPECS_DIR, load_fixture


# Test that every `.cu` source has matching `.ptx` and `.spec` files and parses cleanly.
def test_ptx_fixtures_paired_and_parseable():
    cu_stems = sorted(p.stem for p in CUDA_DIR.glob("*.cu"))
    ptx_stems = sorted(p.stem for p in PTX_DIR.glob("*.ptx"))
    spec_stems = sorted(p.stem for p in SPECS_DIR.glob("*.spec"))

    # Require 1-to-1 fixture pairing with no missing or orphaned files.
    assert cu_stems, "expected at least one .cu fixture"
    assert ptx_stems == cu_stems
    assert spec_stems == cu_stems

    # Every committed PTX file must pass `revolta.parse` without syntax errors.
    for stem in ptx_stems:
        fixture = load_fixture(stem)
        revolta.parse(fixture.ptx)
