//! What the gfx950 ISA orders beyond the synchronization the graph records, declared over the
//! events' properties (`revolta_graph::Declaration`): the graph checks know no AMD rule but these.

use revolta_graph::{GraphBuilder, InOrder, Key, Pattern, Provenance, Scope, Value};

/// The graph builder of an AMD run, every declaration made.
pub(super) fn graph_builder(provenance: Provenance) -> GraphBuilder {
    let mut graph = GraphBuilder::new(provenance);
    let ds = Pattern::new()
        .with(Key::KIND, Value::text("access"))
        .with(Key::ASYNC, Value::text("ds"));
    graph.declare(InOrder {
        name: "a wave's DS instructions, which the LDS performs in issue order".to_string(),
        first: ds.clone(),
        second: ds,
        scope: Scope::SameValue(Key::ISSUER),
        through: None,
    });
    graph
}
