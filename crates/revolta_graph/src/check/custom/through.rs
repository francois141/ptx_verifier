//! `THROUGH(k1, k_via, k2)`: whenever an event labeled `k1` precedes one labeled `k2` in scope,
//! a path runs between them through one event of each via key, in order (PTX: a
//! `fence.proxy.async` between a generic write and an async-proxy read; a tensor-map release,
//! then an acquire, between a generic write and a TMA's read of its map).
//!
//! ```text
//! for all b labeled k2, actors with events labeled k1 in scope with b:
//!     a <- the actor's latest such event with a <_H b, if any
//!     F <- {a}
//!     for all via keys v, in order:
//!         F <- on each thread v's placement allows, the earliest event e labeled v,
//!              in scope with b, with some x in F, x <_H e
//!     if no x in F has x <_H b then VIOLATION(a, b)
//! ```
//!
//! The latest ordered `a` covers its actor's earlier ones: a path from it is a path from them.
//! On one thread "follows `F`" is upward closed and "precedes `b`" downward closed, so the
//! earliest candidate is the best. An unordered pair is the race check's, not this one's.

use std::collections::BTreeMap;

use crate::{CustomCheck, EventGraph, EventId, Placement, Scope, ThreadIx, ThroughKeys};

use crate::check::custom::Outcome;
use crate::check::custom::scope::{InScope, by_actor, fences};
use crate::check::synchronization::order::HappensBefore;

/// One via key: where its event must run, and its thread events per thread in program order.
struct Step {
    placement: Placement,
    by_thread: BTreeMap<ThreadIx, Vec<EventId>>,
}

impl Step {
    fn of(graph: &EventGraph, events: &[EventId], placement: Placement) -> Step {
        let mut by_thread: BTreeMap<ThreadIx, Vec<EventId>> = BTreeMap::new();
        for &e in events {
            if let Some(t) = graph.thread_of(e) {
                by_thread.entry(t).or_default().push(e);
            }
        }
        Step {
            placement,
            by_thread,
        }
    }

    fn allows(&self, graph: &EventGraph, thread: ThreadIx, a: EventId, b: EventId) -> bool {
        let (first, second) = (graph.acting_thread(a), graph.acting_thread(b));
        match self.placement {
            Placement::Anywhere => true,
            Placement::OnFirst => first == Some(thread),
            Placement::OnSecond => second == Some(thread),
            Placement::OnEither => first == Some(thread) || second == Some(thread),
        }
    }
}

pub(crate) fn check(
    order: &HappensBefore<'_>,
    check: &CustomCheck,
    keys: &ThroughKeys,
    via: &[Placement],
) -> Outcome {
    let graph = order.graph();
    let firsts = InScope::new(graph, check.scope, check.events(keys.first));
    let labels = keys.via.iter().zip(via);
    let steps: Vec<Step> = labels
        .map(|(&label, &placement)| Step::of(graph, check.events(label), placement))
        .collect();
    let mut outcome = Outcome::default();
    for &b in check.events(keys.second) {
        let view = order.view(b);
        let earlier = firsts.with(graph, b).into_iter().filter(|&a| a < b);
        for events in by_actor(graph, earlier).into_values() {
            let Some(&a) = events.iter().rev().find(|&&a| view.precedes(a)) else {
                continue;
            };
            outcome.record(runs(order, check.scope, &steps, a, b), a, Some(b));
        }
    }
    outcome
}

/// A chain `a < v1 < ... < vn < b` through one event of each step.
fn runs(order: &HappensBefore<'_>, scope: Scope, steps: &[Step], a: EventId, b: EventId) -> bool {
    let graph = order.graph();
    let mut frontier = vec![a];
    for step in steps {
        let threads = step.by_thread.iter();
        let allowed = threads.filter(|(t, _)| step.allows(graph, **t, a, b));
        let next: Vec<EventId> = allowed
            .filter_map(|(_, events)| {
                let follows = |e: EventId| frontier.iter().any(|&x| order.precedes(x, e));
                let mut candidates = events.iter().copied();
                candidates.find(|&e| fences(graph, scope, e, b) && follows(e))
            })
            .collect();
        if next.is_empty() {
            return false;
        }
        frontier = next;
    }
    frontier.iter().any(|&x| order.precedes(x, b))
}
