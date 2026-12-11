//! The producer's [`crate::InOrder`] declarations, each event's matches computed once.

use std::collections::HashMap;

use crate::check::races::rules::Candidates;
use crate::check::synchronization::order::HappensBefore;
use crate::{EventGraph, EventId, ExecContext, Pattern, Scope, Value};

/// One `InOrder` declaration: its matching events with their scope value, and its path.
struct Declared<'g> {
    scope: &'g Scope,
    firsts: HashMap<EventId, Option<Value>>,
    seconds: HashMap<EventId, Option<Value>>,
    through: Option<Candidates<'g>>,
}

pub struct InOrderPairs<'g> {
    graph: &'g EventGraph,
    declarations: Vec<Declared<'g>>,
}

impl<'g> InOrderPairs<'g> {
    pub fn of(graph: &'g EventGraph) -> Self {
        let members = |pattern: &Pattern, scope: &Scope| {
            graph
                .events()
                .iter()
                .filter(|(e, _)| graph.matches(*e, pattern))
                .map(|(e, _)| {
                    let value = match scope {
                        Scope::SameValue(key) => graph.property(e, key),
                        Scope::Overlap => None,
                    };
                    (e, value)
                })
                .collect()
        };
        let declarations = graph
            .in_order()
            .map(|d| Declared {
                scope: &d.scope,
                firsts: members(&d.first, &d.scope),
                seconds: members(&d.second, &d.scope),
                through: d.through.as_ref().map(|path| Candidates::of(graph, path)),
            })
            .collect();
        InOrderPairs {
            graph,
            declarations,
        }
    }

    /// Whether a declaration says the hardware performs `x`, then `b`, in that order.
    pub fn ordered(&self, order: &HappensBefore<'_>, x: EventId, b: EventId) -> bool {
        let graph = self.graph;
        let issue = match graph.event(x).ctx {
            ExecContext::Async(op) => graph.async_op(op).issue,
            ExecContext::Thread(_) | ExecContext::Generation(_) => x,
        };
        self.declarations.iter().any(|d| {
            let (Some(vx), Some(vb)) = (d.firsts.get(&x), d.seconds.get(&b)) else {
                return false;
            };
            let in_scope = match d.scope {
                Scope::SameValue(_) => vx.is_some() && vx == vb,
                Scope::Overlap => graph.overlaps(x, b),
            };
            let through = d.through.as_ref();
            in_scope && through.is_none_or(|path| path.runs(order, graph, issue, b))
        })
    }
}
