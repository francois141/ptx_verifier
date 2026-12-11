//! What the PTX ISA requires beyond the synchronization the graph records, declared over the
//! events' properties (`revolta_graph::Declaration`): the graph checks know no PTX rule but these.
//! The keys below are the facts the recorder annotates that the intrinsic properties do not
//! show.

use revolta_graph::{
    Agreement, AsyncOpKind, Declaration, GraphBuilder, InOrder, Key, Path, Pattern, Placement,
    Provenance, Requirement, Rule, Scope, Step, Unchecked, Value,
};

/// Marks the effects of an async op whose observed completion is a proxy fence for them (the
/// bulk copies, TMA loads and CLC responses of PTX ISA 9.7.9.25.2).
pub(in crate::eval) const COMPLETION_FENCES_PROXY: Key = Key::of("completion_fences_proxy");

/// The warp of a `tcgen05.ld` or `tcgen05.st` effect, whose pairs PTX ISA 9.7.18.6.2 pipelines.
pub(in crate::eval) const TCGEN05_PIPELINE: Key = Key::of("tcgen05_pipeline");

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
        .chain(unchecked().map(Declaration::Unchecked))
        .chain([Declaration::InOrder(tcgen05_pipeline())])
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

/// PTX ISA 9.7.18.6.2: a warp's `tcgen05.st` then `tcgen05.ld` or `tcgen05.st`, and its
/// `tcgen05.ld` then `tcgen05.st`, are implicitly pipelined: performed in issue order.
fn tcgen05_pipeline() -> InOrder {
    InOrder {
        name: "a warp's tcgen05.ld and tcgen05.st, implicitly pipelined".to_string(),
        events: kind("access").having(TCGEN05_PIPELINE),
        scope: Scope::SameValue(TCGEN05_PIPELINE),
    }
}

/// The tensor-core operations the paper leaves out: their Tensor Memory and shared-memory
/// operands are not checked.
fn unchecked() -> impl Iterator<Item = Unchecked> {
    ["tcgen05.mma", "tcgen05.cp"]
        .into_iter()
        .map(|op| Unchecked {
            name: op.to_string(),
            events: kind("access").with(Key::ASYNC, text(op)),
        })
}
