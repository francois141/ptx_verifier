//! Which labeled events a check's scope relates, and who performs them.

use std::collections::{BTreeMap, HashMap};

use crate::{AsyncOpId, EventGraph, EventId, ExecContext, Footprint, Scope, Space, ThreadIx};

/// Who performs an event: a thread's events are in its program order, an async op's share
/// their predecessors (its issue's) and their successors (its completion's observers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Actor {
    Thread(ThreadIx),
    Op(AsyncOpId),
}

fn actor(graph: &EventGraph, e: EventId) -> Option<Actor> {
    match graph.event(e).ctx {
        ExecContext::Thread(t) => Some(Actor::Thread(t)),
        ExecContext::Async(op) => Some(Actor::Op(op)),
        ExecContext::Generation(_) => None,
    }
}

/// `events` by actor, each actor's in trace order.
pub(super) fn by_actor(
    graph: &EventGraph,
    events: impl IntoIterator<Item = EventId>,
) -> BTreeMap<Actor, Vec<EventId>> {
    let mut grouped: BTreeMap<Actor, Vec<EventId>> = BTreeMap::new();
    for e in events {
        if let Some(actor) = actor(graph, e) {
            grouped.entry(actor).or_default().push(e);
        }
    }
    for events in grouped.values_mut() {
        events.sort_unstable();
    }
    grouped
}

/// Granules of 64 bytes (or 64 Tensor Memory columns) a footprint touches.
fn granules(space: Space, footprint: Footprint) -> Vec<(Space, u64)> {
    match footprint {
        Footprint::Bytes { addr, width } => {
            let last = addr + u64::from(width).max(1) - 1;
            (addr / 64..=last / 64).map(|g| (space, g)).collect()
        }
        Footprint::Tensor {
            lane,
            lanes,
            col,
            cols,
        } => {
            let columns = u64::from(col) / 64..=(u64::from(col) + u64::from(cols).max(1) - 1) / 64;
            (u64::from(lane)..u64::from(lane) + u64::from(lanes))
                .flat_map(|l| columns.clone().map(move |c| (space, l << 16 | c)))
                .collect()
        }
    }
}

/// One key's events, indexed by their check's scope.
pub(super) enum InScope<'c> {
    /// One resource: every event relates to every other.
    Resource(&'c [EventId]),
    /// By the granules each event's footprint touches.
    Address(HashMap<(Space, u64), Vec<EventId>>),
}

impl<'c> InScope<'c> {
    pub(super) fn new(graph: &EventGraph, scope: Scope, events: &'c [EventId]) -> InScope<'c> {
        if scope != Scope::Address {
            return InScope::Resource(events);
        }
        let mut index: HashMap<(Space, u64), Vec<EventId>> = HashMap::new();
        for &a in events {
            let Some((space, footprint)) = graph.footprint(a) else {
                continue;
            };
            for g in granules(space, footprint) {
                index.entry(g).or_default().push(a);
            }
        }
        InScope::Address(index)
    }

    /// The indexed events in scope with `b`, in trace order, `b` excluded.
    pub(super) fn with(&self, graph: &EventGraph, b: EventId) -> Vec<EventId> {
        let mut related = match self {
            InScope::Resource(events) => events.to_vec(),
            InScope::Address(index) => {
                let Some((space, footprint)) = graph.footprint(b) else {
                    return Vec::new();
                };
                let mut found: Vec<EventId> = granules(space, footprint)
                    .iter()
                    .filter_map(|g| index.get(g))
                    .flatten()
                    .copied()
                    .filter(|&a| graph.overlaps(a, b))
                    .collect();
                found.sort_unstable();
                found.dedup();
                found
            }
        };
        related.retain(|&a| a != b);
        related
    }
}

/// Whether via event `via` is in `scope` with `b`: a fence naming bytes fences only the events
/// of an address scope that touch them.
pub(super) fn fences(graph: &EventGraph, scope: Scope, via: EventId, b: EventId) -> bool {
    match (scope, graph.fenced_bytes(via), graph.footprint(b)) {
        (Scope::Address, Some(named), Some((_, touched))) => named.overlaps(&touched),
        (Scope::Address, Some(_), None) => false,
        _ => true,
    }
}
