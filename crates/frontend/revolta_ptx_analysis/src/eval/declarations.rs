//! What the PTX ISA requires beyond the synchronization the graph records, declared over the
//! events' properties (`revolta_graph::Declaration`): the graph checks know no PTX rule but these.
//! The keys below are the facts the recorder annotates that the intrinsic properties do not
//! show.

use revolta_graph::{
    Agreement, AsyncOpKind, Declaration, GraphBuilder, InOrder, Key, Path, Pattern, Placement,
    Provenance, Requirement, Rule, Scope, Step, Value,
};

/// Marks the effects of an async op whose observed completion is a proxy fence for them (the
/// bulk copies, TMA loads and CLC responses of PTX ISA 9.7.9.25.2).
pub(in crate::eval) const COMPLETION_FENCES_PROXY: Key = Key::of("completion_fences_proxy");

/// The warp of a `tcgen05.ld` or `tcgen05.st` effect, whose pairs PTX ISA 9.7.18.6.2 pipelines.
pub(in crate::eval) const TCGEN05_PIPELINE: Key = Key::of("tcgen05_pipeline");

/// The accumulator chain of a `tcgen05.mma` accumulator effect: its issuing thread and `D`.
pub(in crate::eval) const TCGEN05_ACCUMULATOR: Key = Key::of("tcgen05_accumulator");

/// Marks a `tcgen05.mma`'s Tensor Memory operand reads (`[a-tmem]`, `scale_A`, `scale_B`).
pub(in crate::eval) const TCGEN05_OPERAND: Key = Key::of("tcgen05_operand");

/// Marks the events of the CTA's one Tensor Memory allocation permit.
pub(in crate::eval) const TMEM_PERMIT: Key = Key::of("tmem_permit");

pub(in crate::eval) fn implies_proxy_fence(kind: AsyncOpKind) -> bool {
    matches!(
        kind,
        AsyncOpKind::BulkCopy | AsyncOpKind::TensorCopy | AsyncOpKind::ClcResponse
    )
}

/// The graph builder of a PTX run, every declaration made.
pub(in crate::eval) fn graph_builder(provenance: Provenance) -> GraphBuilder {
    let mut graph = GraphBuilder::new(provenance);
    for declaration in declarations() {
        graph.declare(declaration);
    }
    graph
}

pub(in crate::eval) fn declarations() -> Vec<Declaration> {
    let rules = proxy_rules()
        .into_iter()
        .chain(tensor_memory_rules())
        .map(Declaration::Rule);
    rules
        .chain(tcgen05_pipelines().map(Declaration::InOrder))
        .collect()
}

fn text(t: &'static str) -> Value {
    Value::text(t)
}

fn kind(name: &'static str) -> Pattern {
    Pattern::new().with(Key::KIND, text(name))
}

fn access(proxy: &'static str, mode: &'static str) -> Pattern {
    kind("access")
        .with(Key::PROXY, text(proxy))
        .with(Key::MODE, text(mode))
}

/// PTX ISA 9.7.14.4 and 9.7.9.25.2: a write read through another proxy needs a proxy fence
/// between them, on either side's thread, unless an observed completion fenced it; a generic
/// write of a tensor map read by a TMA needs a release, then an acquire of that map.
fn proxy_rules() -> Vec<Rule> {
    let mut rules = Vec::new();
    for space in ["global", "shared"] {
        let mut fences = Vec::new();
        for fence_space in [space, "all"] {
            for placement in [Placement::OnFirst, Placement::OnSecond] {
                let fence = Pattern::new()
                    .with(Key::FENCE, text("proxy.async"))
                    .with(Key::FENCE_SPACE, text(fence_space));
                fences.push(Path(vec![Step::new(fence, placement)]));
            }
        }
        let in_space = |pattern: Pattern| pattern.with(Key::SPACE, text(space));
        rules.push(Rule {
            name: format!("generic write before async-proxy read ({space})"),
            first: in_space(access("generic", "write")),
            second: in_space(access("async", "read")),
            scope: Scope::Overlap,
            requirement: Requirement::Through(fences.clone()),
        });
        rules.push(Rule {
            name: format!("async-proxy write before generic read ({space})"),
            first: in_space(access("async", "write")).without(COMPLETION_FENCES_PROXY),
            second: in_space(access("generic", "read")),
            scope: Scope::Overlap,
            requirement: Requirement::Through(fences),
        });
    }
    let fence = |name: &'static str| Pattern::new().with(Key::FENCE, text(name));
    rules.push(Rule {
        name: "generic write before tensor-map read".to_string(),
        first: access("generic", "write"),
        second: access("tensormap", "read"),
        scope: Scope::Overlap,
        requirement: Requirement::Through(vec![Path(vec![
            Step::new(fence("tensormap.release"), Placement::OnFirst),
            Step::new(fence("tensormap.acquire"), Placement::OnSecond)
                .agreeing(Agreement::WithSecond(Key::ADDRESS)),
        ])]),
    });
    rules
}

/// The PTX ISA's `tcgen05` memory management: a cell is used only between the allocation and
/// deallocation of its column, which frees it, before any reallocation; allocations are
/// ordered (the interpreter's allocator checks their column counts along the one order) and
/// precede the permit's relinquish.
fn tensor_memory_rules() -> Vec<Rule> {
    let tensor_access = kind("access").with(Key::SPACE, text("tensor"));
    let rule = |name: &str, first: Pattern, second: Pattern, scope: Scope| Rule {
        name: name.to_string(),
        first,
        second,
        scope,
        requirement: Requirement::Before,
    };
    vec![
        rule(
            "tcgen05.alloc before each use of its columns",
            kind("tmem_alloc"),
            tensor_access.clone(),
            Scope::Overlap,
        ),
        rule(
            "each use of a cell before the tcgen05.dealloc of its column",
            tensor_access,
            kind("tmem_dealloc"),
            Scope::Overlap,
        ),
        rule(
            "tcgen05.dealloc before the reallocation of its columns",
            kind("tmem_dealloc"),
            kind("tmem_alloc"),
            Scope::Overlap,
        ),
        Rule {
            requirement: Requirement::FollowedBy,
            ..rule(
                "each tcgen05.alloc freed by a tcgen05.dealloc of its columns",
                kind("tmem_alloc"),
                kind("tmem_dealloc"),
                Scope::Overlap,
            )
        },
        rule(
            "the CTA's tcgen05.allocs in one order, so their column counts never grow",
            kind("tmem_alloc"),
            kind("tmem_alloc"),
            Scope::SameValue(TMEM_PERMIT),
        ),
        rule(
            "tcgen05.alloc before every relinquish_alloc_permit",
            kind("tmem_alloc"),
            kind("tmem_relinquish"),
            Scope::SameValue(TMEM_PERMIT),
        ),
    ]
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
            Scope::SameValue(TCGEN05_PIPELINE),
            None,
        ),
        in_order(
            "a thread's tcgen05.mma chain on one accumulator",
            accumulator.clone(),
            accumulator,
            Scope::SameValue(TCGEN05_ACCUMULATOR),
            None,
        ),
        in_order(
            "a thread's tcgen05.cp, then its tcgen05.mma reading the copy",
            copy(),
            operand(),
            Scope::SameValue(Key::ISSUER),
            None,
        ),
        in_order(
            "a tcgen05.cp, its thread's fence::before_thread_sync, then a tcgen05.mma reading it",
            copy(),
            operand(),
            Scope::Overlap,
            before_thread_sync(),
        ),
        in_order(
            "a thread's tcgen05 operations with its fence::before_thread_sync between them",
            tensor().having(Key::ASYNC),
            tensor().having(Key::ASYNC),
            Scope::SameValue(Key::ISSUER),
            before_thread_sync(),
        ),
    ]
    .into_iter()
}
