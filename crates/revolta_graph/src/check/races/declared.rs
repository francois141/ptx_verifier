//! The producer's [`crate::InOrder`] declarations, each event's matches computed once.

use std::collections::{BTreeMap, HashMap};

use crate::check::synchronization::order::HappensBefore;
use crate::{
    Agreement, EventGraph, EventId, ExecContext, Pairing, Path, Pattern, Placement, Step, ThreadIx,
    Value,
};

/// One `InOrder` declaration: its matching events with their scope value, and its path.
struct Declared<'g> {
    scope: &'g Pairing,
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
        let members = |pattern: &Pattern, scope: &Pairing| {
            graph
                .events()
                .iter()
                .filter(|(e, _)| graph.matches(*e, pattern))
                .map(|(e, _)| {
                    let value = match scope {
                        Pairing::SameValue(key) => graph.property(e, key),
                        Pairing::Overlap => None,
                    };
                    (e, value)
                })
                .collect()
        };
        let declarations = graph
            .in_order()
            .iter()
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
                Pairing::SameValue(_) => vx.is_some() && vx == vb,
                Pairing::Overlap => graph.overlaps(x, b),
            };
            let through = d.through.as_ref();
            in_scope && through.is_none_or(|path| path.runs(order, graph, issue, b))
        })
    }
}

/// A path's steps with their candidate thread events, per thread in program order.
struct Candidates<'p> {
    steps: Vec<(&'p Step, BTreeMap<ThreadIx, Vec<EventId>>)>,
}

impl<'p> Candidates<'p> {
    fn of(graph: &EventGraph, path: &'p Path) -> Candidates<'p> {
        let steps = path
            .0
            .iter()
            .map(|step| {
                let mut by_thread: BTreeMap<ThreadIx, Vec<EventId>> = BTreeMap::new();
                for e in graph.events().iter().map(|(e, _)| e) {
                    if let Some(t) = graph.thread_of(e)
                        && graph.matches(e, &step.pattern)
                    {
                        by_thread.entry(t).or_default().push(e);
                    }
                }
                (step, by_thread)
            })
            .collect();
        Candidates { steps }
    }

    /// A chain `a < s1 < ... < sn < b` through the path's steps.
    fn runs(&self, order: &HappensBefore<'_>, graph: &EventGraph, a: EventId, b: EventId) -> bool {
        let mut frontier = vec![a];
        for (step, by_thread) in &self.steps {
            let (first, second) = (graph.acting_thread(a), graph.acting_thread(b));
            let placed = |t: ThreadIx| match step.placement {
                Placement::Anywhere => true,
                Placement::OnFirst => first == Some(t),
                Placement::OnSecond => second == Some(t),
                Placement::OnEither => first == Some(t) || second == Some(t),
            };
            let agreeing = |e: EventId| match &step.agreement {
                Agreement::Free => true,
                Agreement::WithFirst(key) => {
                    graph.property(e, key).is_some()
                        && graph.property(e, key) == graph.property(a, key)
                }
                Agreement::WithSecond(key) => {
                    graph.property(e, key).is_some()
                        && graph.property(e, key) == graph.property(b, key)
                }
            };
            let threads = by_thread.iter().filter(|(t, _)| placed(**t));
            let next: Vec<EventId> = threads
                .filter_map(|(_, events)| {
                    events
                        .iter()
                        .copied()
                        .find(|&e| agreeing(e) && frontier.iter().any(|&x| order.precedes(x, e)))
                })
                .collect();
            if next.is_empty() {
                return false;
            }
            frontier = next;
        }
        frontier.iter().any(|&x| order.precedes(x, b))
    }
}
