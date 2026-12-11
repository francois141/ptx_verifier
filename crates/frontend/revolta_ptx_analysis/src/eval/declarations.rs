//! The orders PTX hardware performs with no synchronization the graph records, declared over
//! the events' properties (`revolta_graph::InOrder`). The keys below are the facts the recorder
//! annotates that the intrinsic properties do not show. What a kernel must establish itself is
//! a custom check: see `rules.rs`.

use revolta_graph::{
    GraphBuilder, InOrder, Key, Pairing, Path, Pattern, Placement, Provenance, Step, Value,
};

/// The warp of a `tcgen05.ld` or `tcgen05.st` effect, whose pairs PTX ISA 9.7.18.6.2 pipelines.
pub(in crate::eval) const TCGEN05_PIPELINE: Key = Key::of("tcgen05_pipeline");

/// The accumulator chain of a `tcgen05.mma` accumulator effect: its issuing thread and `D`.
pub(in crate::eval) const TCGEN05_ACCUMULATOR: Key = Key::of("tcgen05_accumulator");

/// Marks a `tcgen05.mma`'s Tensor Memory operand reads (`[a-tmem]`, `scale_A`, `scale_B`).
pub(in crate::eval) const TCGEN05_OPERAND: Key = Key::of("tcgen05_operand");

/// The graph builder of a PTX run, every hardware order declared.
pub(in crate::eval) fn graph_builder(provenance: Provenance) -> GraphBuilder {
    let mut graph = GraphBuilder::new(provenance);
    for in_order in tcgen05_pipelines() {
        graph.declare(in_order);
    }
    graph
}

fn text(t: &'static str) -> Value {
    Value::text(t)
}

fn kind(name: &'static str) -> Pattern {
    Pattern::new().with(Key::KIND, text(name))
}

/// PTX ISA 9.7.18.6.2 and 9.7.16.6.3: the `tcgen05` operations performed in issue order with
/// no wait between them. Any other pair is ordered only once the earlier one's completion is
/// observed; `tcgen05.fence::after_thread_sync` is not required.
fn tcgen05_pipelines() -> impl Iterator<Item = InOrder> {
    let before_thread_sync = || {
        let fence = Pattern::new().with(Key::FENCE, text("tcgen05.before_thread_sync"));
        Some(Path(vec![Step::new(fence, Placement::OnFirst)]))
    };
    let tensor = || kind("access").with(Key::SPACE, text("tensor"));
    let loads_stores = kind("access").having(TCGEN05_PIPELINE);
    let accumulator = kind("access").having(TCGEN05_ACCUMULATOR);
    let copy = || tensor().with(Key::ASYNC, text("tcgen05.cp"));
    let operand = || kind("access").having(TCGEN05_OPERAND);
    let in_order = |name: &str, first, second, scope, through| InOrder {
        name: name.to_string(),
        first,
        second,
        scope,
        through,
    };
    [
        in_order(
            "a warp's tcgen05.ld and tcgen05.st, implicitly pipelined",
            loads_stores.clone(),
            loads_stores,
            Pairing::SameValue(TCGEN05_PIPELINE),
            None,
        ),
        in_order(
            "a thread's tcgen05.mma chain on one accumulator",
            accumulator.clone(),
            accumulator,
            Pairing::SameValue(TCGEN05_ACCUMULATOR),
            None,
        ),
        in_order(
            "a thread's tcgen05.cp, then its tcgen05.mma reading the copy",
            copy(),
            operand(),
            Pairing::SameValue(Key::ISSUER),
            None,
        ),
        in_order(
            "a tcgen05.cp, its thread's fence::before_thread_sync, then a tcgen05.mma reading it",
            copy(),
            operand(),
            Pairing::Overlap,
            before_thread_sync(),
        ),
        in_order(
            "a thread's tcgen05 operations with its fence::before_thread_sync between them",
            tensor().having(Key::ASYNC),
            tensor().having(Key::ASYNC),
            Pairing::SameValue(Key::ISSUER),
            before_thread_sync(),
        ),
    ]
    .into_iter()
}
