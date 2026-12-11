//! `BEFORE(k1, k2)`: every event labeled `k1` precedes every event labeled `k2` in scope (PTX:
//! each `tcgen05.alloc` before every `relinquish_alloc_permit`, a `tcgen05.dealloc` before the
//! reallocation of its columns).
//!
//! ```text
//! for all b labeled k2, actors with events labeled k1 in scope with b:
//!     a <- the actor's latest such event
//!     if not a <_H b then VIOLATION(a, b)
//! ```
//!
//! An actor's latest event covers its earlier ones (see [`super::ordered`]); one later than
//! `b` in the trace cannot precede it, so it is the violation.

use crate::{BeforeKeys, CustomCheck};

use crate::check::custom::Outcome;
use crate::check::custom::scope::{InScope, by_actor};
use crate::check::synchronization::order::HappensBefore;

pub(crate) fn check(order: &HappensBefore<'_>, check: &CustomCheck, keys: BeforeKeys) -> Outcome {
    let graph = order.graph();
    let firsts = InScope::new(graph, check.scope, check.events(keys.first));
    let mut outcome = Outcome::default();
    for &b in check.events(keys.second) {
        let view = order.view(b);
        for events in by_actor(graph, firsts.with(graph, b)).into_values() {
            let latest = *events.last().expect("an actor has events");
            outcome.record(view.precedes(latest), latest, Some(b));
        }
    }
    outcome
}
