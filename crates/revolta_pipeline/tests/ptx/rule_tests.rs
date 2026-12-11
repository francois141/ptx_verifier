//! Kernels that break an ordering rule the PTX frontend declares (`eval/declarations.rs`): the
//! rule stage must fail, naming the rule and the pair it relates.

use crate::common;

use revolta_graph::{AccessMode, AsyncOpKind, EventId, EventKind, Space};
use revolta_graph_check::races::rules::RuleViolation;
use revolta_ptx_analysis::AnalysisConfig;

use common::*;

/// The violations of `module`'s execution of the rule named `rule`; panics if none.
fn violations(module: &Ptx, config: AnalysisConfig, rule: &str) -> (Checked, Vec<RuleViolation>) {
    let checked = check(module, None, config);
    let found: Vec<RuleViolation> = checked
        .report
        .rules
        .violations()
        .iter()
        .filter(|v| v.name == rule)
        .cloned()
        .collect();
    assert!(
        !found.is_empty(),
        "expected `{rule}` to fail, got: {:?}",
        checked.report.rules
    );
    (checked, found)
}

fn thread(checked: &Checked, e: EventId) -> u32 {
    checked
        .analysis
        .graph
        .acting_thread(e)
        .expect("a rule's event acts for a thread")
        .0
}

/// Thread 0 copies the tensor map to global memory with `tensormap.cp_fenceproxy`, whose
/// release is there, but its TMA reads the map with no acquire; or it writes the map's fields
/// and acquires it with no release; or it acquires another map than the one the copy reads.
#[test]
fn test_tma_tensor_map_read_without_release_then_acquire() {
    for (name, src) in [
        ptx_case!("check_failure/tma_without_tensormap_acquire_fence"),
        ptx_case!("check_failure/tma_without_tensormap_release_fence"),
        ptx_case!("check_failure/tma_acquires_another_tensor_map"),
    ] {
        let (checked, vs) = violations(
            &parse(&src),
            tma_config(32),
            "generic write before tensor-map read",
        );
        let g = &checked.analysis.graph;
        let [v] = &vs[..] else {
            panic!("{name}: expected one violation, got {vs:?}");
        };
        let tensor_map = v.second.expect("the pair's tensor-map read");
        assert_eq!(
            side(g, v.first),
            Side::plain(0, AccessMode::Write),
            "{name}"
        );
        assert_eq!(
            side(g, tensor_map),
            Side::effect(0, AccessMode::Read, AsyncOpKind::TensorCopy),
            "{name}"
        );
        let EventKind::Access(a) = g.event(v.first).kind else {
            unreachable!("the side is an access");
        };
        assert_eq!(g.access(a).space, Space::Global, "{name}");
    }
}

/// Warp 1's `relinquish_alloc_permit` is unordered with warp 0's `tcgen05.alloc`: the schedule
/// that relinquishes first allocates illegally.
#[test]
fn test_tcgen05_relinquish_unordered_with_other_warps_alloc() {
    let (checked, vs) = violations(
        &ptx!(parse "check_failure/tcgen05_relinquish_unordered_with_other_warps_alloc"),
        AnalysisConfig::new((64, 1, 1)),
        "tcgen05.alloc before every relinquish_alloc_permit",
    );
    let pairs: Vec<(u32, u32)> = vs
        .iter()
        .map(|v| {
            (
                thread(&checked, v.first),
                thread(&checked, v.second.unwrap()),
            )
        })
        .collect();
    assert_eq!(pairs, [(0, 32)], "warp 0's allocation, warp 1's relinquish");
}

/// Warp 0's 64-column and warp 1's 32-column allocations are unordered: the schedule that runs
/// warp 1's first grows the column count.
#[test]
fn test_tcgen05_alloc_sizes_unordered() {
    let (checked, vs) = violations(
        &ptx!(parse "check_failure/tcgen05_alloc_sizes_unordered"),
        AnalysisConfig::new((64, 1, 1)),
        "the CTA's tcgen05.allocs in one order, so their column counts never grow",
    );
    let pairs: Vec<(u32, u32)> = vs
        .iter()
        .map(|v| {
            (
                thread(&checked, v.first),
                thread(&checked, v.second.unwrap()),
            )
        })
        .collect();
    assert_eq!(pairs, [(0, 32)], "warp 0's allocation, then warp 1's");
}

/// `tcgen05.dealloc` with an un-waited `tcgen05.ld`/`.st` still outstanding on the range: the
/// use is not ordered before the deallocation.
#[test]
fn test_tcgen05_dealloc_with_an_unwaited_ld_or_st_is_rejected() {
    for (expected, (name, src)) in [
        (
            Side::effect(0, AccessMode::Read, AsyncOpKind::Tcgen05Ld),
            ptx_case!("check_failure/tcgen05_dealloc_with_an_unwaited_ld_or_st_is_rejected_ld"),
        ),
        (
            Side::effect(0, AccessMode::Write, AsyncOpKind::Tcgen05St),
            ptx_case!("check_failure/tcgen05_dealloc_with_an_unwaited_ld_or_st_is_rejected_st"),
        ),
    ] {
        let (checked, vs) = violations(
            &parse(&src),
            AnalysisConfig::new((32, 1, 1)),
            "each use of a cell before the tcgen05.dealloc of its column",
        );
        let g = &checked.analysis.graph;
        assert!(
            vs.iter().any(|v| {
                let use_ = side(g, v.first);
                use_.op == expected.op && use_.mode == expected.mode
            }),
            "{name}: expected a freed {expected:?}, got: {vs:?}"
        );
    }
}

/// A `tcgen05.wait::ld` after a `bar.sync`, or a `tcgen05.wait::st` after an `mbarrier.arrive`,
/// orders its warp's Tensor Memory accesses, but neither kernel frees its 32 columns.
#[test]
fn test_tcgen05_allocation_never_freed_is_rejected() {
    for (name, src) in [
        ptx_case!("check_failure/tcgen05_wait_ld_after_bar_sync_is_rejected"),
        ptx_case!("check_failure/tcgen05_wait_st_after_mbarrier_arrive_is_rejected"),
    ] {
        let (checked, vs) = violations(
            &parse(&src),
            AnalysisConfig::new((32, 1, 1)),
            "each tcgen05.alloc freed by a tcgen05.dealloc of its columns",
        );
        let allocs: Vec<(u32, u16)> = vs
            .iter()
            .map(|v| {
                assert_eq!(v.second, None, "{name}");
                let EventKind::TmemAlloc { num_cols, .. } =
                    checked.analysis.graph.event(v.first).kind
                else {
                    panic!("{name}: event {} is not an allocation", v.first.0);
                };
                (thread(&checked, v.first), num_cols)
            })
            .collect();
        assert_eq!(allocs, [(0, 32)], "{name}: warp 0's allocation never freed");
    }
}
