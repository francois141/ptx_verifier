//! The producer's [`revolta_graph::Unchecked`] and [`revolta_graph::InOrder`] declarations, each
//! event's matches computed once.

use std::collections::HashMap;

use revolta_graph::{EventGraph, EventId, Scope, Value};

/// The events some `Unchecked` declaration matches, with the first such declaration's name.
pub struct UncheckedEvents<'g> {
    by_event: HashMap<EventId, &'g str>,
}

impl<'g> UncheckedEvents<'g> {
    pub fn of(graph: &'g EventGraph) -> Self {
        let declarations: Vec<_> = graph.unchecked().collect();
        let by_event = graph
            .events()
            .iter()
            .filter_map(|(e, _)| {
                let d = declarations.iter().find(|d| graph.matches(e, &d.events))?;
                Some((e, d.name.as_str()))
            })
            .collect();
        UncheckedEvents { by_event }
    }

    pub fn declaration(&self, event: EventId) -> Option<&'g str> {
        self.by_event.get(&event).copied()
    }
}

/// Per `InOrder` declaration, its matching events and their scope value.
pub struct InOrderPairs<'g> {
    graph: &'g EventGraph,
    declarations: Vec<(&'g Scope, HashMap<EventId, Option<Value>>)>,
}

impl<'g> InOrderPairs<'g> {
    pub fn of(graph: &'g EventGraph) -> Self {
        let declarations = graph
            .in_order()
            .map(|d| {
                let members = graph
                    .events()
                    .iter()
                    .filter(|(e, _)| graph.matches(*e, &d.events))
                    .map(|(e, _)| {
                        let value = match &d.scope {
                            Scope::SameValue(key) => graph.property(e, key),
                            Scope::Overlap => None,
                        };
                        (e, value)
                    })
                    .collect();
                (&d.scope, members)
            })
            .collect();
        InOrderPairs {
            graph,
            declarations,
        }
    }

    /// Whether a declaration says the hardware performs `x`, then `b`, in that order.
    pub fn ordered(&self, x: EventId, b: EventId) -> bool {
        self.declarations.iter().any(|(scope, members)| {
            let (Some(vx), Some(vb)) = (members.get(&x), members.get(&b)) else {
                return false;
            };
            match scope {
                Scope::SameValue(_) => vx.is_some() && vx == vb,
                Scope::Overlap => self.graph.overlaps(x, b),
            }
        })
    }
}
