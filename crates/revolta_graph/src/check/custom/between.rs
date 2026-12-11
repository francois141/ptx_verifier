//! `BETWEEN(k_start, k_eff, k_end)`: a resource lifetime (PTX: Tensor Memory columns between
//! `tcgen05.alloc` and `tcgen05.dealloc`, an mbarrier between `mbarrier.init` and
//! `mbarrier.inval`).
//!
//! ```text
//! if two events are labeled k_start, or two k_end then VIOLATION(the first, the other)
//! s <- the event labeled k_start;  d <- the event labeled k_end, if any
//! for all actors with events e labeled k_eff:
//!     if not s <_H (the actor's earliest e) then VIOLATION(s, e)
//!     if d and not (the actor's latest e) <_H d then VIOLATION(e, d)
//! if d and not s <_H d then VIOLATION(s, d)
//! if no d, the end is required and the trace completed then VIOLATION(s, none)
//! ```
//!
//! An actor's earliest effect covers its later ones after `s`, and its latest its earlier ones
//! before `d` (see [`super::ordered`]). An effect of a lifetime with no start is a violation.

use crate::{BetweenKeys, CustomCheck, End, Terminal};

use crate::check::custom::Outcome;
use crate::check::custom::scope::by_actor;
use crate::check::synchronization::order::HappensBefore;

pub(crate) fn check(
    order: &HappensBefore<'_>,
    check: &CustomCheck,
    keys: BetweenKeys,
    end: End,
) -> Outcome {
    let graph = order.graph();
    let (starts, ends) = (check.events(keys.start), check.events(keys.end));
    let effects = by_actor(graph, check.events(keys.effect).iter().copied());
    let mut outcome = Outcome::default();
    for repeated in [starts, ends] {
        for &again in repeated.iter().skip(1) {
            outcome.record(false, repeated[0], Some(again));
        }
    }
    let Some(&s) = starts.first() else {
        for events in effects.values() {
            outcome.record(false, events[0], None);
        }
        return outcome;
    };
    for events in effects.values() {
        outcome.record(order.precedes(s, events[0]), s, Some(events[0]));
    }
    match ends.first() {
        Some(&d) => {
            let view = order.view(d);
            outcome.record(view.precedes(s), s, Some(d));
            for events in effects.values() {
                let latest = *events.last().expect("an actor has events");
                outcome.record(view.precedes(latest), latest, Some(d));
            }
        }
        None if end == End::Required && *graph.terminal() == Terminal::Completed => {
            outcome.record(false, s, None);
        }
        None => {}
    }
    outcome
}
