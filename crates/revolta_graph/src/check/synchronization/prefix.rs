//! Phase 3, prefix completion: no generation of a counted object can complete before all its
//! updates are applied, in any execution the extracted order allows.
//!
//! ```text
//! H <- the extracted order
//! for all counted generations k with counter (Φ0, U):
//!     if k completed in the trace and Φ0 + w(U) != 0 then return UNBALANCED(k)
//!     for all candidates m (k completed: each maximal update; k open: none):
//!         I <- the minimum-weight ideal of (U, <_H) excluding m       -- one minimum cut
//!         if Φ0 + w(I) <= 0 then return PREMATURE(k, I)
//! ```
//!
//! The updates applied when `k` completes form an ideal of `(U, <_H)`: phase 1 keeps every
//! other generation's updates out of it. A proper ideal excludes some maximal update, so the
//! minimum over each maximal `m` is the minimum over proper ideals; an open generation must
//! not complete on any ideal, unless the trace aborted before it could. `Φ ≤ 0` is a
//! completion or an over-arrival (see `counter`).

use crate::{EventId, GenerationId, Terminal};

use crate::check::result::{PropertyResult, Unresolved};
use crate::check::synchronization::counter::{Counter, counter, sequences};
use crate::check::synchronization::flow::WeightedOrder;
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

/// Phase 3 over `order`'s admitted counted generations.
pub fn check_prefixes(order: &HappensBefore<'_>) -> PrefixResult {
    let graph = order.graph();
    let mut evidence = PrefixEvidence {
        generations: 0,
        cuts: 0,
    };
    let mut violations = Vec::new();
    let mut unresolved = Vec::new();
    let aborted = matches!(graph.terminal(), Terminal::Aborted { .. });
    for (object, generations) in sequences(graph) {
        if order.refused().0.contains(&object) {
            continue;
        }
        for g in generations {
            let Some(counter) = counter(graph, g) else {
                continue;
            };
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
