//! What the gfx950 ISA orders beyond the synchronization the graph records, declared over the
//! events' properties (`volta_graph::Declaration`): the graph checks know no AMD rule but these.

use volta_graph::{GraphBuilder, InOrder, Key, Pattern, Provenance, Scope, Value};

pub(super) const VM_COUNTER: Key = Key::of("amd_vm_counter");

/// The graph builder of an AMD run, every declaration made.
pub(super) fn graph_builder(provenance: Provenance) -> GraphBuilder {
    let mut graph = GraphBuilder::new(provenance);
    graph.declare(InOrder {
        name: "a wave's DS instructions, which the LDS performs in issue order".to_string(),
        events: Pattern::new()
            .with(Key::KIND, Value::text("access"))
            .with(Key::ASYNC, Value::text("ds")),
        scope: Scope::SameValue(Key::ISSUER),
    });
    graph.declare(InOrder {
        name: "a wave's vector memory instructions return in issue order (CDNA4 section 4.4)"
            .to_string(),
        events: Pattern::new().with(VM_COUNTER, Value::text("vmcnt")),
        scope: Scope::SameValue(Key::ISSUER),
    });
    graph
}
