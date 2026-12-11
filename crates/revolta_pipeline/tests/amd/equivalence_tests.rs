//! Functional equivalence of compiled AMD kernels against mathematical specifications.

use std::collections::HashMap;

use revolta_amd_analysis::OutputType::F32;
use revolta_amd_analysis::{ArrayDef, ArrayKind, Element};
use revolta_equivalence::check::EquivCheckOptions;
use revolta_pipeline::{EquivalenceVerdict, check_equivalence};

use crate::common;

use common::amd::{
    GEMM_A_BASE as A_BASE, GEMM_B_BASE as B_BASE, GEMM_C_BASE as C_BASE, amd_fixture, check_amd,
    gemm_arrays,
};
const MATMUL_SPEC: &str =
    include_str!("../../../backend/revolta_equivalence/tests/specs/matmul.spec");

/// Kernel `kernel_name` of `source` (the fixture `file`) against `spec`'s `C = A @ B` at dims
/// `[M, N, K]`, once its run verified.
fn check_gemm(
    file: &str,
    source: &str,
    kernel_name: &str,
    workitems: u32,
    dims: [u64; 3],
    kernarg: &[u8],
    spec: &str,
) -> EquivalenceVerdict {
    let arrays = gemm_arrays(dims);
    check_gemm_arrays(
        file,
        source,
        kernel_name,
        workitems,
        dims,
        &arrays,
        kernarg,
        spec,
    )
}

/// `check_gemm` with the kernel's `arrays` given, such as bf16 inputs.
#[allow(clippy::too_many_arguments)]
fn check_gemm_arrays(
    file: &str,
    source: &str,
    kernel_name: &str,
    workitems: u32,
    dims: [u64; 3],
    arrays: &[ArrayDef],
    kernarg: &[u8],
    spec: &str,
) -> EquivalenceVerdict {
    let [m, n, k] = dims;
    let actual =
        check_amd(file, source, kernel_name, workitems, kernarg, arrays).verified_outputs();

    // Derive the reference from the specification, independently of the kernel execution.
    let dims = HashMap::from([("M".into(), m), ("N".into(), n), ("K".into(), k)]);
    let reference = revolta_spec::extract_expressions_from_spec(spec, &dims)
        .unwrap()
        .lower()
        .unwrap();

    check_equivalence(
        &reference,
        &actual,
        &["C".into()],
        &EquivCheckOptions::default(),
    )
    .0
}

fn check_matmul(input_bases: [u64; 2]) -> EquivalenceVerdict {
    let kernarg = [input_bases[0], input_bases[1], C_BASE]
        .map(u64::to_le_bytes)
        .concat();
    check_gemm(
        "success/matmul.s",
        amd_fixture!("success/matmul"),
        "matmul",
        64,
        [8, 8, 8],
        &kernarg,
        MATMUL_SPEC,
    )
}

// Test that every output of the compiled matmul agrees with C = A @ B.
#[test]
fn amd_matmul_matches_its_specification() {
    assert_eq!(
        check_matmul([A_BASE, B_BASE]),
        EquivalenceVerdict::Equivalent {
            checked: 64,
            total: 64,
        }
    );
}

// Test that swapping the input pointers is refuted, even though the output indices match.
#[test]
fn amd_matmul_with_swapped_input_arguments_is_refuted() {
    // Keep the array names fixed: this invocation computes B @ A instead of A @ B.
    let verdict = check_matmul([B_BASE, A_BASE]);
    assert!(
        matches!(&verdict, EquivalenceVerdict::Refuted { elements } if !elements.is_empty()),
        "expected a confirmed difference, got {verdict:?}"
    );
}

// Test that the four waves' MFMA tiles form the full 32 x 32 matrix product.
#[test]
fn amd_mfma_matmul_matches_its_specification() {
    let kernarg = [A_BASE, B_BASE, C_BASE].map(u64::to_le_bytes).concat();
    let verdict = check_gemm(
        "success/mfma_matmul.s",
        amd_fixture!("success/mfma_matmul"),
        "mfma_matmul",
        256,
        [32, 32, 8],
        &kernarg,
        MATMUL_SPEC,
    );
    assert_eq!(
        verdict,
        EquivalenceVerdict::Equivalent {
            checked: 1024,
            total: 1024,
        }
    );
}

// Test one v_mfma_f32_16x16x32_bf16 over bf16 inputs, B stored transposed: all 256 outputs are
// the 32-term products of the specification.
#[test]
fn amd_bf16_mfma_matmul_matches_its_specification() {
    let [m, n, k] = [16, 16, 32];
    let arrays = [
        ("A", A_BASE, m * k, ArrayKind::Input, Element::Bf16),
        ("B", B_BASE, n * k, ArrayKind::Input, Element::Bf16),
        ("C", C_BASE, m * n, ArrayKind::Output(F32), Element::Word),
    ]
    .map(|(name, base, len, kind, element)| ArrayDef {
        name: name.into(),
        base,
        len,
        kind,
        element,
    });
    let kernarg = [A_BASE, B_BASE, C_BASE].map(u64::to_le_bytes).concat();
    let verdict = check_gemm_arrays(
        "success/mfma_bf16_matmul.s",
        amd_fixture!("success/mfma_bf16_matmul"),
        "mfma_bf16_matmul",
        64,
        [m, n, k],
        &arrays,
        &kernarg,
        include_str!("../../../backend/revolta_equivalence/tests/specs/matmul_transposed.spec"),
    );
    assert_eq!(
        verdict,
        EquivalenceVerdict::Equivalent {
            checked: 256,
            total: 256,
        }
    );
}
fn check_softmax(workitems: u32, dims: [u64; 2]) -> EquivalenceVerdict {
    // Run the compiled kernel, which normalizes groups of sixteen, at this workgroup size.
    let arrays = [
        ("input", A_BASE, ArrayKind::Input),
        ("output", B_BASE, ArrayKind::Output(F32)),
    ]
    .map(|(name, base, kind)| ArrayDef {
        name: name.into(),
        base,
        len: u64::from(workitems),
        kind,
        element: Element::Word,
    });
    let kernarg = [A_BASE, B_BASE].map(u64::to_le_bytes).concat();
    let actual = check_amd(
        "success/softmax.s",
        amd_fixture!("success/softmax"),
        "softmax",
        workitems,
        &kernarg,
        &arrays,
    )
    .verified_outputs();

    // The reference defines each row's maximum and sum independently of the lane exchanges.
    let [rows, columns] = dims;
    let dims = HashMap::from([("R".into(), rows), ("C".into(), columns)]);
    let spec = include_str!("../../../backend/revolta_equivalence/tests/specs/row_softmax.spec");
    let reference = revolta_spec::extract_expressions_from_spec(spec, &dims)
        .unwrap()
        .lower()
        .unwrap();
    check_equivalence(
        &reference,
        &actual,
        &["output".into()],
        &EquivCheckOptions::default(),
    )
    .0
}

// Test that every softmax row agrees with the formula across one, two, and four waves.
#[test]
fn amd_softmax_matches_its_specification() {
    for rows in [4, 8, 16] {
        let workitems = rows * 16;
        let outputs = u64::from(workitems);
        assert_eq!(
            check_softmax(workitems, [u64::from(rows), 16]),
            EquivalenceVerdict::Equivalent {
                checked: outputs,
                total: outputs,
            },
            "{rows} softmax rows"
        );
    }
}

// Test that normalizing groups of eight instead of sixteen is refuted for the same 128 outputs.
#[test]
fn amd_softmax_with_wrong_row_width_is_refuted() {
    let verdict = check_softmax(128, [16, 8]);
    assert!(
        matches!(&verdict, EquivalenceVerdict::Refuted { elements } if !elements.is_empty()),
        "expected a confirmed difference, got {verdict:?}"
    );
}
