//! Kernels whose `tcgen05.mma` or `tcgen05.cp` operands the PTX frontend declares unchecked, as
//! the paper leaves tensor-core operations out: no stage checks their effects, so no such
//! kernel is verified on the strength of their order, though one may still fail elsewhere.

use crate::common;

use revolta_graph_check::{GraphConclusion, Verdict};
use revolta_ptx_analysis::{AnalysisConfig, ArrayDef, ArrayKind, ParamValue};

use common::*;

fn out_config() -> AnalysisConfig {
    let mut config = AnalysisConfig::new((32, 1, 1));
    config.arrays = vec![ArrayDef {
        name: "out".to_string(),
        base: 0x20000,
        elem_width: 4,
        len: 1,
        kind: ArrayKind::Output,
    }];
    config.params = vec![ParamValue::ArrayPtr("out".to_string())];
    config
}

#[test]
fn test_tcgen05_mma_operands_are_unchecked() {
    let two_warps = || AnalysisConfig::new((64, 1, 1));
    for ((name, src), config) in [
        (
            ptx_case!("check_failure/tcgen05_mma_bar_sync_before_completion_orders_nothing"),
            two_warps(),
        ),
        (
            ptx_case!("check_failure/tcgen05_mma_fenced_bar_sync_before_completion_orders_nothing"),
            two_warps(),
        ),
        (
            ptx_case!(
                "check_failure/tcgen05_mma_read_after_commit_without_waiting_is_an_inflight_hazard"
            ),
            two_warps(),
        ),
        (
            ptx_case!("check_failure/tcgen05_mma_bar_sync_between_issue_and_commit_orders_nothing"),
            two_warps(),
        ),
        (
            ptx_case!(
                "check_failure/tcgen05_mma_bar_sync_reader_without_fence_after_thread_sync_is_rejected"
            ),
            two_warps(),
        ),
        (
            ptx_case!(
                "check_failure/tcgen05_mma_operand_write_after_bar_sync_is_an_inflight_hazard"
            ),
            two_warps(),
        ),
        (
            ptx_case!("check_failure/tcgen05_dealloc_with_an_mma_in_flight_is_rejected"),
            two_warps(),
        ),
        (
            ptx_case!("check_failure/tcgen05_st_then_mma_without_thread_sync_fences_is_rejected"),
            out_config(),
        ),
    ] {
        let checked = check(&parse(&src), None, config);
        let (graph, report) = (&checked.analysis.graph, &checked.report);
        let unchecked = graph.events().iter().any(|(e, _)| {
            graph
                .unchecked()
                .any(|d| d.name == "tcgen05.mma" && graph.matches(e, &d.events))
        });
        assert!(unchecked, "{name}: expected unchecked tcgen05.mma effects");
        assert_ne!(report.conclusion(), GraphConclusion::Verified, "{name}");
        if report.conflicts.verdict() == Verdict::Unknown {
            assert!(
                report.conflicts.unresolved()[0]
                    .reason
                    .starts_with("tcgen05.mma is outside the checked fragment"),
                "{name}: {:?}",
                report.conflicts
            );
        }
    }
}
