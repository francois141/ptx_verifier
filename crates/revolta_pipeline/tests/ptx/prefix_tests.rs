//! Kernels with mbarrier byte announcements: the prefix stage must reject a phase that a subset
//! of its updates can complete before an announcement, and accept the announcements program
//! order puts before the arrival.

use crate::common;

use revolta_graph::{
    ArrivalOrdering, AsyncOpKind, ContributionKind, EventGraph, EventId, EventKind, ThreadIx,
};
use revolta_graph_check::synchronization::prefix::PrefixViolation;
use revolta_graph_check::{GraphConclusion, Property};
use revolta_ptx_analysis::{AnalysisConfig, ArrayDef, ArrayKind, ParamValue};

use common::*;

/// `in` as eight `u32`s (two 16-byte bulk copies) and one `out` word per thread.
fn two_copies_config() -> AnalysisConfig {
    let mut config = AnalysisConfig::new((64, 1, 1));
    config.arrays = vec![
        ArrayDef {
            name: "in".to_string(),
            base: 0x10000,
            elem_width: 4,
            len: 8,
            kind: ArrayKind::Input,
        },
        ArrayDef {
            name: "out".to_string(),
            base: 0x20000,
            elem_width: 4,
            len: 64,
            kind: ArrayKind::Output,
        },
    ];
    config.params = vec![
        ParamValue::ArrayPtr("in".to_string()),
        ParamValue::ArrayPtr("out".to_string()),
    ];
    config
}

/// The contribution event `e` makes to its mbarrier phase.
fn contribution(g: &EventGraph, e: EventId) -> ContributionKind {
    let EventKind::Contribute(phase) = g.event(e).kind else {
        panic!("event {} is no contribution: {:?}", e.0, g.event(e).kind);
    };
    g.generation(phase)
        .contributions
        .iter()
        .find(|c| c.event == e)
        .expect("the phase lists its contribution")
        .kind
}

/// Thread 0 announces each copy with a bare `expect_tx`, thread 1 alone arrives: nothing orders
/// an announcement before the arrival, so the arrival alone completes phase 0 on another
/// schedule, while a copy is still in flight.
#[test]
fn test_announcements_unordered_before_another_threads_arrival_are_rejected() {
    let checked = check(
        &ptx!(parse "check_failure/mbarrier_announcement_unordered_before_another_threads_arrival"),
        None,
        two_copies_config(),
    );
    let g = &checked.analysis.graph;
    let report = &checked.report;
    let [
        PrefixViolation::Premature {
            applied,
            pending: Some(pending),
            potential: 0,
            ..
        },
    ] = report.prefixes.violations()
    else {
        panic!(
            "expected one premature completion, got {:?}",
            report.prefixes
        );
    };
    let EventKind::AsyncComplete(copy) = g.event(*pending).kind else {
        panic!(
            "expected a copy's completion pending, got {:?}",
            g.event(*pending)
        );
    };
    assert_eq!(g.async_op(copy).kind, AsyncOpKind::BulkCopy);
    let [arrival] = applied[..] else {
        panic!("expected the arrival alone, got {applied:?}");
    };
    assert_eq!(g.thread_of(arrival), Some(ThreadIx(1)));
    assert_eq!(
        contribution(g, arrival),
        ContributionKind::Arrival {
            count: 1,
            expect_tx: 0,
            ordering: ArrivalOrdering::Release,
        }
    );
    let GraphConclusion::Rejected { failed, .. } = report.conclusion() else {
        panic!("{:?}", report.conclusion());
    };
    assert_eq!(failed[0].property, Property::Prefixes);
}

/// The same copies announced by the thread that arrives, after both announcements.
#[test]
fn test_announcements_before_the_same_threads_arrival_are_accepted() {
    let output = analyze!(
        "success/mbarrier_announcements_before_the_same_threads_arrival_are_accepted",
        two_copies_config()
    );
    assert_eq!(display_output(&output, "out", 0), "in[4]");
    assert_eq!(display_output(&output, "out", 63), "in[4]");
}
