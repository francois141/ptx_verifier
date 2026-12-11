//! Kernels whose `tcgen05.mma` is used while in flight: its effects are ordered only before
//! what observes its completion (a wait on its commit's mbarrier), so each must be rejected.
//! `tcgen05.fence::after_thread_sync` alone is not checked
//! (`Assumption::Tcgen05AfterThreadSyncFenced`).

use crate::common;

use revolta_graph::{Assumption, GraphConclusion, Key, Value};
use revolta_ptx_analysis::AnalysisConfig;

use common::*;

#[test]
fn test_tcgen05_mma_is_ordered_by_its_completion() {
    let two_warps = || AnalysisConfig::new((64, 1, 1));
    let mma = Some(Value::text("tcgen05.mma"));
    for (name, src) in [
        ptx_case!("check_failure/tcgen05_mma_bar_sync_before_completion_orders_nothing"),
        ptx_case!("check_failure/tcgen05_mma_fenced_bar_sync_before_completion_orders_nothing"),
        ptx_case!(
            "check_failure/tcgen05_mma_read_after_commit_without_waiting_is_an_inflight_hazard"
        ),
        ptx_case!("check_failure/tcgen05_mma_bar_sync_between_issue_and_commit_orders_nothing"),
        ptx_case!("check_failure/tcgen05_mma_operand_write_after_bar_sync_is_an_inflight_hazard"),
    ] {
        let checked = check(&parse(&src), None, two_warps());
        let graph = &checked.analysis.graph;
        let races = checked.report.conflicts.violations();
        let of_mma = |e| graph.property(e, &Key::ASYNC) == mma;
        assert!(
            races.iter().any(|r| of_mma(r.earlier) || of_mma(r.later)),
            "{name}: expected a race with an effect of the MMA, got {races:?}"
        );
    }

    let (name, src) = ptx_case!("check_failure/tcgen05_dealloc_with_an_mma_in_flight_is_rejected");
    let checked = check(&parse(&src), None, two_warps());
    let graph = &checked.analysis.graph;
    let violations = checked.report.rules.violations();
    assert!(
        violations.iter().any(|v| {
            v.name == "each use of a cell before the tcgen05.dealloc of its column"
                && graph.property(v.first, &Key::ASYNC) == mma
        }),
        "{name}: expected the MMA's use unordered before the dealloc, got {violations:?}"
    );

    let (name, src) = ptx_case!(
        "check_failure/tcgen05_mma_bar_sync_reader_without_fence_after_thread_sync_is_rejected"
    );
    let checked = check(&parse(&src), None, two_warps());
    let assumed = Assumption::Tcgen05AfterThreadSyncFenced;
    assert!(
        checked.analysis.graph.provenance().assumes(assumed),
        "{name}"
    );
    assert_eq!(
        checked.report.conclusion(),
        GraphConclusion::Verified,
        "{name}"
    );
}
