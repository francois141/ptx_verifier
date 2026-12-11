//! Kernels whose mbarrier operations are not separated from the neighbouring phase's: the
//! separation stage (Weft's STARTSEARLY and WAITSLATE) must fail, with this witness.

use crate::common;

use revolta_graph::{AsyncOpKind, EventKind, GenerationKind, ThreadIx};
use revolta_graph_check::synchronization::separation::Unseparated;
use revolta_ptx_analysis::AnalysisConfig;

use common::*;

/// The separation stage's witnesses for `module`'s execution; panics if the stage passed.
fn unseparated(module: &Ptx, config: AnalysisConfig) -> (Checked, Vec<Unseparated>) {
    let checked = check(module, None, config);
    let witnesses = checked.report.separation.violations().to_vec();
    assert!(
        !witnesses.is_empty(),
        "expected the separation stage to fail, got: {:?}",
        checked.report.separation
    );
    (checked, witnesses)
}

/// Both threads return through the fresh barrier's pre-init phase before thread 1's arrival
/// completes phase 0, which nothing orders after thread 0's wait: on another schedule that
/// wait binds phase 0 and never returns.
#[test]
fn test_mbarrier_pre_init_wait_unseparated_from_the_first_arrival() {
    let (checked, ws) = unseparated(
        &ptx!(parse "check_failure/mbarrier_pre_init_wait_unseparated_from_the_first_arrival"),
        in_out_config(2, 2),
    );
    let g = &checked.analysis.graph;
    let [
        Unseparated::WaitsLate {
            previous,
            next,
            wait,
            ..
        },
    ] = ws[..]
    else {
        panic!("expected one late wait, got {ws:?}");
    };
    assert_eq!(g.generation(previous).kind, GenerationKind::MbarrierPreInit);
    assert_eq!(g.generation(next).kind, GenerationKind::MbarrierPhase);
    assert_eq!(g.generation(next).index, 0);
    assert!(
        matches!(g.event(wait).kind, EventKind::WaitStart { .. }),
        "{:?}",
        g.event(wait)
    );
    assert_eq!(g.thread_of(wait), Some(ThreadIx(0)));
}

/// Copy B, issued for phase 1 before the parity-0 wait, can land first and complete phase 0
/// while copy A still writes `bufA`: its issue does not follow phase 0's release.
#[test]
fn test_bulk_copy_complete_tx_lands_in_earlier_phase() {
    let (checked, ws) = unseparated(
        &ptx!(parse "check_failure/bulk_copy_complete_tx_lands_in_earlier_phase"),
        in_out_config(1, 8),
    );
    let g = &checked.analysis.graph;
    let [
        Unseparated::StartsEarly {
            previous,
            next,
            operation,
            ..
        },
    ] = ws[..]
    else {
        panic!("expected one early operation, got {ws:?}");
    };
    assert_eq!(g.generation(previous).index, 0);
    assert_eq!(g.generation(next).index, 1);
    let EventKind::AsyncIssue(b) = g.event(operation).kind else {
        panic!("expected a copy's issue, got {:?}", g.event(operation));
    };
    assert_eq!(g.async_op(b).kind, AsyncOpKind::BulkCopy);
    assert_eq!(g.async_op(b).tracking, [next]);
}

/// Thread 1 arrives on `mbar` with nothing ordering thread 0's `mbarrier.init` first (in the
/// second kernel, a re-init of the live object): on a schedule where thread 1 runs first, its
/// arrive lands on an uninitialized object, or on one the re-init then wipes.
#[test]
fn test_mbarrier_arrival_unordered_after_the_init() {
    for (name, src) in [
        ptx_case!("check_failure/mbarrier_init_unordered_with_other_threads_arrive"),
        ptx_case!("check_failure/mbarrier_reinit_of_live_object_races_arrive"),
    ] {
        let (checked, ws) = unseparated(&parse(&src), in_out_config(2, 8));
        let g = &checked.analysis.graph;
        let [
            Unseparated::StartsEarly {
                previous,
                next,
                operation,
                ..
            },
        ] = ws[..]
        else {
            panic!("{name}: expected one early arrival, got {ws:?}");
        };
        assert_eq!(
            g.generation(previous).kind,
            GenerationKind::MbarrierPreInit,
            "{name}"
        );
        assert_eq!(
            g.event(operation).kind,
            EventKind::Contribute(next),
            "{name}"
        );
        assert_eq!(g.thread_of(operation), Some(ThreadIx(1)), "{name}");
    }
}

/// Nobody waits on phase 0 (thread 0's `arrive.expect_tx` and bulk copy), so thread 1's
/// parity-1 wait, released by phase 1 in the trace, may return through the pre-init phase
/// while the copy is in flight: phase 1's operations are not separated from it.
#[test]
fn test_inflight_complete_tx_lets_parity_wait_return_early() {
    let (checked, ws) = unseparated(
        &ptx!(parse "check_failure/inflight_complete_tx_lets_parity_wait_return_early"),
        in_out_config(2, 8),
    );
    let g = &checked.analysis.graph;
    for w in &ws {
        let Unseparated::StartsEarly { previous, next, .. } = *w else {
            panic!("expected early operations, got {ws:?}");
        };
        assert_eq!(g.generation(previous).index, 0, "{w:?}");
        assert_eq!(g.generation(next).index, 1, "{w:?}");
    }
}
