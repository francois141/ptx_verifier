//! Phase 1, generation separation (Weft's criterion, Sharma, Bauer and Aiken, PLDI'15, with
//! one rule for every counted object): every operation of generation `k + 1` starts after
//! generation `k` completed, and every wait of `k` starts before `k + 1` completes.
//!
//! ```text
//! H <- HAPPENSBEFORE(G, every generation admitted)
//! for all counted objects b, consecutive generations (k, k + 1) of b:
//!     for all operations v of k + 1 with program predecessor p:
//!         if some release r of k has r <=_H p then continue      -- k observed complete
//!         if ENTRIES(k) != {} and every e in ENTRIES(k) has e <=_H p then continue
//!         return STARTSEARLY(k, v)
//!     for all waits w of k, if UPDATES(k + 1) != {}:
//!         if no u in UPDATES(k + 1) has w <_H u then return WAITSLATE(k, w)
//! ```
//!
//! An operation is a thread contribution, the issue of an async op whose completion counts
//! bytes on `k + 1`, or the `WaitStart` before a release of `k + 1`; a wait is such a
//! `WaitStart`. `ENTRIES(k)` are `k`'s updates and, for an mbarrier's pre-init phase, its
//! `init`. Phase 3 shows that a generation completes only once all its updates are applied, so
//! the first rule keeps `v` out of `k` (and a parity wait from returning through `k - 1`), the
//! second keeps a parity wait of `k` from finding `k + 1` complete and binding `k + 2`.

use crate::{ContributionKind, EventGraph, EventId, EventKind, GenerationId, SyncObjectId};

use crate::check::result::{PropertyResult, Unresolved};
use crate::check::synchronization::counter::{counter, sequences};
use crate::check::synchronization::order::{HappensBefore, Refused};

/// A generation pair of `object`, `previous` = k and `next` = k + 1, not shown separated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unseparated {
    /// STARTSEARLY(k, v): `operation`, of `next`, may start before `previous` completes.
    StartsEarly {
        object: SyncObjectId,
        previous: GenerationId,
        next: GenerationId,
        operation: EventId,
    },
    /// WAITSLATE(k, w): `wait`, of `previous`, may start after `next` completes.
    WaitsLate {
        object: SyncObjectId,
        previous: GenerationId,
        next: GenerationId,
        wait: EventId,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeparationEvidence {
    /// Consecutive generation pairs shown separated.
    pub pairs: usize,
    /// Operations and waits bound to their generation.
    pub operations: usize,
}

pub type SeparationResult = PropertyResult<SeparationEvidence, Unseparated>;

/// Phase 1 over `candidate`, the closure admitting every generation. The refused objects are
/// those with an unseparated pair.
pub fn separate(candidate: &HappensBefore<'_>) -> (SeparationResult, Refused) {
    let graph = candidate.graph();
    let mut evidence = SeparationEvidence {
        pairs: 0,
        operations: 0,
    };
    let mut violations = Vec::new();
    let mut refused = Refused::default();
    for (object, generations) in sequences(graph) {
        for pair in generations.windows(2) {
            let (previous, next) = (pair[0], pair[1]);
            let releases = &graph.generation(previous).releases;
            let entries = entries(graph, previous);
            let before = violations.len();
            for v in operations(graph, next) {
                let completed = candidate.predecessor(v).is_some_and(|p| {
                    releases.iter().any(|&r| candidate.reaches(r, p))
                        || (!entries.is_empty() && entries.iter().all(|&e| candidate.reaches(e, p)))
                });
                if completed {
                    evidence.operations += 1;
                } else {
                    violations.push(Unseparated::StartsEarly {
                        object,
                        previous,
                        next,
                        operation: v,
                    });
                }
            }
            let updates: Vec<EventId> = counter(graph, next)
                .map(|c| c.updates.iter().map(|u| u.event).collect())
                .unwrap_or_default();
            if !updates.is_empty() {
                for w in waits(graph, previous) {
                    if updates.iter().any(|&u| candidate.precedes(w, u)) {
                        evidence.operations += 1;
                    } else {
                        violations.push(Unseparated::WaitsLate {
                            object,
                            previous,
                            next,
                            wait: w,
                        });
                    }
                }
            }
            if violations.len() == before {
                evidence.pairs += 1;
            } else {
                refused.0.insert(object);
            }
        }
    }
    let result = PropertyResult::from_findings(evidence, violations, Vec::<Unresolved>::new());
    (result, refused)
}

/// `ENTRIES(k)`.
fn entries(graph: &EventGraph, g: GenerationId) -> Vec<EventId> {
    let generation = graph.generation(g);
    let init = graph.object(generation.object).init;
    let pre_init = generation.kind == crate::GenerationKind::MbarrierPreInit;
    let updates = generation
        .contributions
        .iter()
        .filter(|c| c.kind != ContributionKind::FenceRelease)
        .map(|c| c.event);
    init.filter(|_| pre_init)
        .into_iter()
        .chain(updates)
        .collect()
}

/// The event each operation of generation `g` starts with, in trace order.
fn operations(graph: &EventGraph, g: GenerationId) -> Vec<EventId> {
    let generation = graph.generation(g);
    let mut ops: Vec<EventId> = generation
        .contributions
        .iter()
        .filter_map(|c| match c.kind {
            ContributionKind::AsyncCompletion { op, tx_bytes } => {
                (tx_bytes > 0).then(|| graph.async_op(op).issue)
            }
            ContributionKind::Exited | ContributionKind::FenceRelease => None,
            _ => Some(c.event),
        })
        .collect();
    ops.extend(waits(graph, g));
    ops.sort_unstable();
    ops.dedup();
    ops
}

/// The `WaitStart` before each release of generation `g` that has one.
fn waits(graph: &EventGraph, g: GenerationId) -> Vec<EventId> {
    let generation = graph.generation(g);
    let start = |r: EventId| {
        let order = graph.program_order(graph.thread_of(r)?);
        let at = order.binary_search(&r).ok()?;
        let p = order[at.checked_sub(1)?];
        match graph.event(p).kind {
            EventKind::WaitStart { object, .. } if object == generation.object => Some(p),
            _ => None,
        }
    };
    generation
        .releases
        .iter()
        .filter_map(|&r| start(r))
        .collect()
}
