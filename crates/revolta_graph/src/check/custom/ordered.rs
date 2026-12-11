//! `ORDERED(k)`: every two distinct events labeled `k` in scope are ordered, in either
//! direction (PTX: the CTA's `tcgen05.alloc`s, whose column counts must not grow along it).
//!
//! ```text
//! for all b labeled k, actors with events labeled k in scope with b, earlier in the trace:
//!     a <- the actor's latest such event
//!     if not a <_H b then VIOLATION(a, b)
//! ```
//!
//! Every edge runs forward in the trace, so only the earlier event of a pair can precede the
//! other. One event per actor suffices: a thread's events are ordered by program order and an
//! async op's effects share their successors, so the latest covers the earlier ones.

use crate::{CustomCheck, OrderedKeys};

use crate::check::custom::Outcome;
use crate::check::custom::scope::{InScope, by_actor};
use crate::check::synchronization::order::HappensBefore;

pub(crate) fn check(order: &HappensBefore<'_>, check: &CustomCheck, keys: OrderedKeys) -> Outcome {
    let graph = order.graph();
    let members = check.events(keys.member);
    let related = InScope::new(graph, check.scope, members);
    let mut outcome = Outcome::default();
    for &b in members {
        let view = order.view(b);
        let earlier = related.with(graph, b).into_iter().filter(|&a| a < b);
        for events in by_actor(graph, earlier).into_values() {
            let latest = *events.last().expect("an actor has events");
            outcome.record(view.precedes(latest), latest, Some(b));
        }
    }
    outcome
}
