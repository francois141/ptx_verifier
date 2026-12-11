//! What gfx950 hardware orders beyond the synchronization the graph records, declared over the
//! events' properties (`revolta_graph::InOrder`). The ISA adds no custom check.

use revolta_graph::{GraphBuilder, InOrder, Key, Pairing, Pattern, Provenance, Value};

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
        scope: Pairing::SameValue(Key::ISSUER),
        through: None,
    });
    graph
}
