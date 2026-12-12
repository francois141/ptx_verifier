"""End-to-end PTX functional equivalence and refutation tests through `revolta`.

Checks pre-compiled CUDA PTX kernels against `.spec` formulas through `revolta.solve`,
given each launch as a `dict` of launch-file keys.
"""

import revolta

from pipeline_test_support import build_config, load_fixture


# Test that `vector_add` is proved race-free and equivalent to elementwise addition.
def test_vector_add_matches_addition_spec():
    fixture = load_fixture("vector_add")

    # PTX analysis runs CTA (0, 0, 0), so one 32-thread block writes all 32 elements.
    n = 32
    config = build_config(
        block=(n, 1, 1),
        arrays=[
            ("a", "in", n),
            ("b", "in", n),
            ("out", "out", n),
        ],
        params=[
            {"ptr": "a"},
            {"ptr": "b"},
            {"ptr": "out"},
            {"int": n},
        ],
    )

    # `solve` aggregates graph verification and elementwise equivalence into ACCEPT.
    solved = revolta.solve(
        fixture.ptx_path,
        config=config,
        kernel="vector_add",
        spec=fixture.spec,
        dims={"N": n},
    )
    assert solved.race_verified is True
    assert solved.verdict == "ACCEPT"


# Test that `vector_sub` is numerically refuted on all elements against addition.
def test_vector_sub_refuted_against_addition_spec():
    fixture = load_fixture("vector_add")

    # Bind the same 32-element layout used by `vector_add` to select `vector_sub`.
    n = 32
    config = build_config(
        block=(n, 1, 1),
        arrays=[
            ("a", "in", n),
            ("b", "in", n),
            ("out", "out", n),
        ],
        params=[
            {"ptr": "a"},
            {"ptr": "b"},
            {"ptr": "out"},
            {"int": n},
        ],
    )

    # `verify_numeric=True` confirms the difference with random inputs; `solve` verifies
    # race freedom, so REJECT comes specifically from equivalence.
    solved = revolta.solve(
        fixture.ptx_path,
        config=config,
        kernel="vector_sub",
        spec=fixture.spec,
        dims={"N": n},
        verify_numeric=True,
    )
    assert solved.race_verified is True
    assert solved.verdict == "REJECT"


# Test that max-shifted warp-shuffle softmax proves equivalent to unshifted softmax.
def test_warp_softmax_matches_unshifted_spec():
    fixture = load_fixture("softmax")

    # One 32-lane warp reduces the row max and denominator via butterfly shuffles.
    n = 32
    config = build_config(
        block=(n, 1, 1),
        arrays=[
            ("x", "in", n),
            ("y", "out", n),
        ],
        params=[
            {"ptr": "x"},
            {"ptr": "y"},
        ],
    )

    # `__expf(x - max)` lowers to `exp(x - max)` and cancels `exp(-max)` in the ratio.
    solved = revolta.solve(
        fixture.ptx_path,
        config=config,
        kernel="warp_softmax",
        spec=fixture.spec,
        dims={"N": n},
    )
    assert solved.race_verified is True
    assert solved.verdict == "ACCEPT"


# Test that 2D shared-memory tiled matmul proves equivalent to `C = A @ B`.
def test_tiled_matmul_matches_spec_across_tiles():
    fixture = load_fixture("matmul")

    # A 4x4 thread block computes C (4x4) across two 4x2 and 2x4 shared-memory K-tiles.
    m, n, k = 4, 4, 4
    config = build_config(
        block=(n, m, 1),
        arrays=[
            ("A", "in", m * k),
            ("B", "in", k * n),
            ("C", "out", m * n),
        ],
        params=[
            {"ptr": "A"},
            {"ptr": "B"},
            {"ptr": "C"},
            {"int": m},
            {"int": n},
            {"int": k},
        ],
    )

    # Both barriers per tile iteration order shared loads/reuses and match `A @ B`.
    solved = revolta.solve(
        fixture.ptx_path,
        config=config,
        kernel="tiled_matmul",
        spec=fixture.spec,
        dims={"M": m, "N": n, "K": k},
    )
    assert solved.race_verified is True
    assert solved.verdict == "ACCEPT"


# Test that an untyped `0x7fffffff` bit mask on an FP32 difference lifts to `abs`.
def test_fp32_sign_bit_mask_lifts_to_abs():
    fixture = load_fixture("sign_bit_abs")

    n = 32
    config = build_config(
        block=(n, 1, 1),
        arrays=[
            ("a", "in", n),
            ("b", "in", n),
            ("out", "out", n),
        ],
        params=[
            {"ptr": "a"},
            {"ptr": "b"},
            {"ptr": "out"},
            {"int": n},
        ],
    )

    # Because `a[i] - b[i]` is FP32-typed, `& 0x7fffffff` lifts to `abs(a[i] - b[i])`.
    solved = revolta.solve(
        fixture.ptx_path,
        config=config,
        kernel="fp32_sign_bit_abs",
        spec=fixture.spec,
        dims={"N": n},
    )
    assert solved.race_verified is True
    assert solved.verdict == "ACCEPT"


# Test that activation rewrites equate FP32-rounded `tanh.approx` FastGELU with its
# reference spec, whereas `rewrites=False` lets the numeric oracle reject the mismatch.
def test_fast_gelu_tanh_substitution_lifting():
    fixture = load_fixture("gelu_approx")

    n = 32
    config = build_config(
        block=(n, 1, 1),
        arrays=[
            ("x", "in", n),
            ("y", "out", n),
        ],
        params=[
            {"ptr": "x"},
            {"ptr": "y"},
            {"int": n},
        ],
    )

    # With activation rewrites enabled, both rounded kernel and spec lift to `Gelu`.
    accepted = revolta.solve(
        fixture.ptx_path,
        config=config,
        kernel="fast_gelu_tanh",
        spec=fixture.spec,
        dims={"N": n},
        rewrites=True,
    )
    assert accepted.race_verified is True
    assert accepted.verdict == "ACCEPT"

    # With `rewrites=False`, exact `gelu` and the FP32-rounded `tanh` form differ numerically.
    unrewritten = revolta.solve(
        fixture.ptx_path,
        config=config,
        kernel="fast_gelu_tanh",
        spec=fixture.spec,
        dims={"N": n},
        rewrites=False,
    )
    assert unrewritten.race_verified is True
    assert unrewritten.verdict == "REJECT"
