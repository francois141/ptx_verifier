//! A custom check as a producer states it: register a builtin, label events with its keys, and
//! `check_graph` enforces it. No ISA is involved.

use revolta_graph::{
    AsyncOpKind, BarrierArrivals, ContributionKind, Effect, EventGraph, FenceKind, Footprint,
    GenerationEvidence, GenerationKind, GraphBuilder, GraphConclusion, InstructionInfo,
    OperandRole, OrdinaryAccess, Placement, ProgramPoint, Provenance, Proxy, RuleViolation, Scope,
    Space, StoredValue, SyncObjectKind, Terminal, ThreadIx, ThreadUnit, Through, check_graph,
};

const PC: ProgramPoint = ProgramPoint(0);

fn word(proxy: Proxy, effect: Effect) -> OrdinaryAccess {
    OrdinaryAccess {
        space: Space::Shared,
        footprint: Footprint::Bytes { addr: 0, width: 4 },
        proxy,
        role: OperandRole::Plain,
        effect,
    }
}

/// Thread 0 writes a word through the generic proxy, a barrier orders it before thread 1's
/// async copy, which reads it through the async proxy; `fenced` puts a fence after the write.
fn write_then_async_read(fenced: bool) -> (EventGraph, RuleViolation) {
    let mut b = GraphBuilder::new(Provenance {
        kernel: "k".to_string(),
        block_dim: (2, 1, 1),
        unit: ThreadUnit::CtaThread,
        grid_dim: (1, 1, 1),
        targets: Vec::new(),
        assumptions: Vec::new(),
        instructions: vec![InstructionInfo {
            kind: "test",
            span: None,
        }],
    });
    let anywhere = Through {
        via: vec![Placement::Anywhere],
    };
    let keys = b.add_check("proxy fence", anywhere, Scope::Address);
    let write = word(Proxy::Generic, Effect::Write(StoredValue::Opaque));
    let write = b.ordinary_thread_access(ThreadIx(0), PC, write);
    b.label(write, keys.first);
    if fenced {
        let fence = b.fence(ThreadIx(0), PC, FenceKind::ProxyAsync { space: None });
        b.label(fence, keys.via[0]);
    }
    let bar = b.sync_object(SyncObjectKind::NamedBarrier { id: 0 });
    let arrivals = BarrierArrivals::FullCta;
    let g = b.open_generation(bar, 0, GenerationKind::Barrier { arrivals });
    for t in 0..2 {
        b.contribute(ThreadIx(t), PC, g, ContributionKind::Blocking);
    }
    b.complete_generation(g, GenerationEvidence::default());
    for t in 0..2 {
        b.resume(ThreadIx(t), PC, g);
    }
    let copy = b.async_issue(ThreadIx(1), PC, AsyncOpKind::BulkCopy);
    let read = b.ordinary_async_effect(copy, ThreadIx(1), word(Proxy::Async, Effect::Read));
    b.label(read, keys.second);
    for t in 0..2 {
        b.exit(ThreadIx(t), PC);
    }
    let unfenced = RuleViolation {
        check: keys.first.check(),
        name: "proxy fence".to_string(),
        first: write,
        second: Some(read),
    };
    (b.finish(Terminal::Completed), unfenced)
}

#[test]
fn a_through_check_needs_a_labeled_fence_on_the_path() {
    let (graph, unfenced) = write_then_async_read(false);
    let report = check_graph(&graph);
    assert_eq!(report.conflicts.violations(), [], "the barrier orders them");
    assert_eq!(report.rules.violations(), [unfenced]);

    let (graph, _) = write_then_async_read(true);
    assert_eq!(check_graph(&graph).conclusion(), GraphConclusion::Verified);
}
