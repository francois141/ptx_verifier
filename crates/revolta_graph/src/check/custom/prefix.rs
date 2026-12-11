//! `PREFIX(Δr, Δt)`: no generation of a barrier whose counter rises and falls can complete
//! before all its updates are applied, in any execution the extracted order allows (PTX: an
//! mbarrier phase, counting arrivals and transaction bytes).
//!
//! ```text
//! H <- the extracted execution order
//! for all PREFIX checks (n arrivals), generations k with labeled updates U, deltas (Δr, Δt):
//!     λ <- 1 + max(Σ of the positive Δt, Σ of the negated negative Δt)
//!     w(u) <- λ·Δr(u) + Δt(u);  Φ0 <- λ·n
//!     if k completed in the trace and Φ0 + w(U) != 0 then return UNBALANCED(k)
//!     for all candidates m (k completed: each maximal update; k open: none):
//!         I <- the minimum-weight ideal of (U, <_H) excluding m       -- one minimum cut
//!         if Φ0 + w(I) <= 0 then return PREMATURE(k, I)
//! ```
//!
//! The producer declares only the initial count and each update's delta; the weights are this
//! module's. With `λ` above every byte total, `|t| < λ`: the potential `Φ = λ·r + t` is 0
//! exactly when `r = 0` and `t = 0`, and `Φ <= 0` exactly on a completion or an over-arrival.
//!
//! The updates applied when `k` completes form an ideal of `(U, <_H)`: generation separation
//! keeps every other generation's updates out of it. A proper ideal excludes some maximal
//! update, so the minimum over each maximal `m` is the minimum over proper ideals; an open
//! generation must not complete on any ideal, unless the trace aborted before it could.

use std::collections::BTreeMap;

use crate::{Builtin, EventId, GenerationId, Scope, Terminal, Update};

use crate::check::custom::flow::WeightedOrder;
use crate::check::result::{PropertyResult, Unresolved};
use crate::check::synchronization::order::HappensBefore;

/// Updates beyond which the quadratic order of one generation is not built.
const UPDATE_CAP: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrefixViolation {
    /// A generation the trace completed whose updates leave potential `remaining`.
    Unbalanced {
        generation: GenerationId,
        remaining: i128,
    },
    /// `applied`, a downward-closed set of the generation's updates without `pending`, brings
    /// its potential to `potential <= 0`: it can complete (or over-arrive) early.
    Premature {
        generation: GenerationId,
        applied: Vec<EventId>,
        pending: Option<EventId>,
        potential: i128,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrefixEvidence {
    pub generations: usize,
    /// Minimum cuts solved; the others were settled by the bound on negative weights.
    pub cuts: usize,
}

pub type PrefixResult = PropertyResult<PrefixEvidence, PrefixViolation>;

/// One update of a generation's counter: the event that performs it and its weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Weighted {
    event: EventId,
    weight: i128,
}

/// A generation's initial potential and its updates of nonzero weight, in trace order.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Counter {
    initial: i128,
    updates: Vec<Weighted>,
}

impl Counter {
    /// The potential of a generation expecting `arrivals`, moved by the labeled `updates`.
    fn of(arrivals: u64, updates: &[Update]) -> Counter {
        let bytes = |sign: i64| -> i128 {
            let moved = updates.iter().map(|u| i128::from(u.delta.bytes * sign));
            moved.filter(|&b| b > 0).sum()
        };
        let lambda = 1 + bytes(1).max(bytes(-1));
        let weight = |u: &Update| lambda * i128::from(u.delta.arrivals) + i128::from(u.delta.bytes);
        let mut updates: Vec<Weighted> = updates
            .iter()
            .map(|u| Weighted {
                event: u.event,
                weight: weight(u),
            })
            .filter(|u| u.weight != 0)
            .collect();
        updates.sort_by_key(|u| u.event);
        Counter {
            initial: lambda * i128::from(arrivals),
            updates,
        }
    }

    fn total(&self) -> i128 {
        self.initial + self.updates.iter().map(|u| u.weight).sum::<i128>()
    }
}

/// Every registered `PREFIX` check over `order`, the execution order; a barrier whose
/// generations were not separated is skipped.
pub fn check_prefixes(order: &HappensBefore<'_>) -> PrefixResult {
    let graph = order.graph();
    let mut evidence = PrefixEvidence {
        generations: 0,
        cuts: 0,
    };
    let mut violations = Vec::new();
    let mut unresolved = Vec::new();
    let aborted = matches!(graph.terminal(), Terminal::Aborted { .. });
    for (_, check) in graph.checks().iter() {
        let (Builtin::Prefix { arrivals }, Scope::Generation(object)) =
            (&check.builtin, check.scope)
        else {
            continue;
        };
        if order.refused().0.contains(&object) {
            continue;
        }
        let mut by_generation: BTreeMap<GenerationId, Vec<Update>> = BTreeMap::new();
        for update in check.updates() {
            by_generation
                .entry(update.generation)
                .or_default()
                .push(*update);
        }
        for (g, updates) in by_generation {
            let counter = Counter::of(*arrivals, &updates);
            if counter.updates.is_empty() {
                continue;
            }
            evidence.generations += 1;
            let completed = graph.generation(g).completion.is_some();
            if completed && counter.total() != 0 {
                violations.push(PrefixViolation::Unbalanced {
                    generation: g,
                    remaining: counter.total(),
                });
                continue;
            }
            if !completed && aborted {
                continue;
            }
            match premature(order, g, &counter, completed, &mut evidence) {
                Ok(Some(violation)) => violations.push(violation),
                Ok(None) => {}
                Err(reason) => unresolved.push(reason),
            }
        }
    }
    PropertyResult::from_findings(evidence, violations, unresolved)
}

fn premature(
    order: &HappensBefore<'_>,
    g: GenerationId,
    counter: &Counter,
    completed: bool,
    evidence: &mut PrefixEvidence,
) -> Result<Option<PrefixViolation>, Unresolved> {
    let updates = &counter.updates;
    let negative: i128 = updates.iter().map(|u| u.weight.min(0)).sum();
    // Φ0 plus every negative weight but m's bounds each ideal without m from below.
    let reachable = |m: Option<usize>| {
        let kept = m.map_or(0, |i| updates[i].weight.min(0));
        counter.initial + negative - kept <= 0
    };
    let hard: Vec<Option<usize>> = if completed {
        let maximal = |&i: &usize| {
            let above = |j: usize| order.precedes(updates[i].event, updates[j].event);
            !(0..updates.len()).any(above)
        };
        (0..updates.len())
            .filter(|&i| reachable(Some(i)))
            .filter(maximal)
            .map(Some)
            .collect()
    } else {
        [None].into_iter().filter(|&m| reachable(m)).collect()
    };
    if hard.is_empty() {
        return Ok(None);
    }
    if updates.len() > UPDATE_CAP {
        let events = updates.iter().map(|u| u.event).collect();
        let reason = format!("{} updates exceed the prefix check's cap", updates.len());
        return Err(Unresolved { events, reason });
    }
    let below = (0..updates.len())
        .map(|v| {
            let under = |&u: &usize| order.precedes(updates[u].event, updates[v].event);
            (0..updates.len()).filter(under).collect()
        })
        .collect();
    let weighted = WeightedOrder {
        weights: updates.iter().map(|u| u.weight).collect(),
        below,
    };
    for m in hard {
        evidence.cuts += 1;
        let ideal = weighted.minimum_ideal(m);
        let potential = counter.initial + ideal.weight;
        if potential <= 0 {
            return Ok(Some(PrefixViolation::Premature {
                generation: g,
                applied: ideal.members.iter().map(|&i| updates[i].event).collect(),
                pending: m.map(|i| updates[i].event),
                potential,
            }));
        }
    }
    Ok(None)
}
