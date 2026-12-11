//! The custom checks: the builtins a producer registers with [`crate::GraphBuilder::add_check`]
//! and binds to its events with [`crate::GraphBuilder::label`], one algorithm per module. A
//! check reads its labeled events and an extracted order, never an instruction.
//!
//! | Builtin                 | Module      | Order     | Stage                       |
//! |-------------------------|-------------|-----------|-----------------------------|
//! | `ORDERED(k)`            | [`ordered`] | memory    | [`crate::Property::Rules`]    |
//! | `BEFORE(k1, k2)`        | [`before`]  | memory    | [`crate::Property::Rules`]    |
//! | `BETWEEN(ks, ke, kd)`   | [`between`] | memory    | [`crate::Property::Rules`]    |
//! | `THROUGH(k1, kvia, k2)` | [`through`] | memory    | [`crate::Property::Rules`]    |
//! | `PREFIX(Δr, Δt)`        | [`prefix`]  | execution | [`crate::Property::Prefixes`] |
//!
//! `PREFIX` runs with the barrier checks, on the execution order, by minimum cut ([`flow`]);
//! the other four run on the memory order once the generations are separated.

pub(crate) mod before;
pub(crate) mod between;
pub(crate) mod flow;
pub(crate) mod ordered;
pub(crate) mod prefix;
mod scope;
pub(crate) mod through;

use crate::{BeforeKeys, BetweenKeys, Builtin, CheckId, EventId, OrderedKeys, ThroughKeys};

use crate::check::result::PropertyResult;
use crate::check::synchronization::order::HappensBefore;

/// A registered check that does not hold: `first` and `second` are the events its builtin
/// requires ordered (or, for `THROUGH`, connected through its via keys). `second` is `None`
/// when the event `first` needs is missing: a lifetime's start, or its required end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleViolation {
    pub check: CheckId,
    pub name: String,
    pub first: EventId,
    pub second: Option<EventId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleEvidence {
    pub checks: usize,
    /// Obligations shown: one per event pair, or per pair of an event and a thread or async op.
    pub pairs: usize,
}

pub type RuleResult = PropertyResult<RuleEvidence, RuleViolation>;

/// What one check found: the obligations it showed and the pairs that break it.
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    pub(crate) shown: usize,
    pub(crate) broken: Vec<(EventId, Option<EventId>)>,
}

impl Outcome {
    pub(crate) fn record(&mut self, holds: bool, first: EventId, second: Option<EventId>) {
        if holds {
            self.shown += 1;
        } else {
            self.broken.push((first, second));
        }
    }
}

/// Every registered check but `PREFIX`, over the memory order `order`.
pub fn check_custom(order: &HappensBefore<'_>) -> RuleResult {
    let graph = order.graph();
    let mut evidence = RuleEvidence {
        checks: 0,
        pairs: 0,
    };
    let mut violations = Vec::new();
    for (id, check) in graph.checks().iter() {
        let outcome = match &check.builtin {
            Builtin::Ordered => ordered::check(order, check, OrderedKeys::of(id)),
            Builtin::Before => before::check(order, check, BeforeKeys::of(id)),
            Builtin::Between { end } => between::check(order, check, BetweenKeys::of(id), *end),
            Builtin::Through { via } => {
                through::check(order, check, &ThroughKeys::of(id, via.len()), via)
            }
            Builtin::Prefix { .. } => continue,
        };
        evidence.checks += 1;
        evidence.pairs += outcome.shown;
        let broken = outcome.broken.into_iter();
        violations.extend(broken.map(|(first, second)| RuleViolation {
            check: id,
            name: check.name.clone(),
            first,
            second,
        }));
    }
    PropertyResult::from_findings(evidence, violations, Vec::new())
}
