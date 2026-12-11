//! The result shape every stage returns, and the stages themselves.

use crate::EventId;

/// The three verdicts a check can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verdict {
    Pass,
    Fail,
    Unknown,
}

impl Verdict {
    pub fn name(self) -> &'static str {
        match self {
            Verdict::Pass => "PASS",
            Verdict::Fail => "FAIL",
            Verdict::Unknown => "UNKNOWN",
        }
    }
}

/// An obligation a check could not discharge, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unresolved {
    /// The events the obligation concerns, in trace order; empty when it concerns the graph.
    pub events: Vec<EventId>,
    pub reason: String,
}

impl Unresolved {
    pub fn at(event: EventId, reason: impl Into<String>) -> Self {
        Unresolved {
            events: vec![event],
            reason: reason.into(),
        }
    }

    pub fn between(earlier: EventId, later: EventId, reason: impl Into<String>) -> Self {
        Unresolved {
            events: vec![earlier, later],
            reason: reason.into(),
        }
    }

    pub fn global(reason: impl Into<String>) -> Self {
        Unresolved {
            events: Vec::new(),
            reason: reason.into(),
        }
    }
}

/// One check's outcome. `Pass` carries what was established (a vacuous pass only when the
/// check found no applicable obligation); `Fail` carries the violations its algorithm returns;
/// `Unknown` lists every unresolved obligation. A check never turns a missing prerequisite or
/// an unsupported case into `Pass`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropertyResult<E, V> {
    Pass(E),
    Fail(Vec<V>),
    Unknown(Vec<Unresolved>),
}

impl<E, V> PropertyResult<E, V> {
    pub fn verdict(&self) -> Verdict {
        match self {
            PropertyResult::Pass(_) => Verdict::Pass,
            PropertyResult::Fail(_) => Verdict::Fail,
            PropertyResult::Unknown(_) => Verdict::Unknown,
        }
    }

    pub fn violations(&self) -> &[V] {
        match self {
            PropertyResult::Fail(v) => v,
            _ => &[],
        }
    }

    pub fn unresolved(&self) -> &[Unresolved] {
        match self {
            PropertyResult::Unknown(u) => u,
            _ => &[],
        }
    }

    /// `Fail` if any violation, else `Unknown` if any unresolved obligation, else `Pass`.
    pub fn from_findings(evidence: E, violations: Vec<V>, unresolved: Vec<Unresolved>) -> Self {
        if !violations.is_empty() {
            PropertyResult::Fail(violations)
        } else if !unresolved.is_empty() {
            PropertyResult::Unknown(unresolved)
        } else {
            PropertyResult::Pass(evidence)
        }
    }
}

/// The four stages of the check, in the order they run: the first two over the execution
/// order, the last two over the memory order the separated generations induce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Property {
    /// Weft's separation of each counted object's consecutive generations.
    Separation,
    /// The producer's `PREFIX` checks: no incomplete prefix of a generation's updates
    /// completes it.
    Prefixes,
    /// Every two overlapping effects of which one writes are ordered, unless they commute.
    Conflicts,
    /// The producer's `ORDERED`, `BEFORE`, `BETWEEN` and `THROUGH` checks over the events it
    /// labeled.
    Rules,
}

impl Property {
    pub const ALL: [Property; 4] = [
        Property::Separation,
        Property::Prefixes,
        Property::Conflicts,
        Property::Rules,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Property::Separation => "generation separation",
            Property::Prefixes => "barrier prefixes",
            Property::Conflicts => "data races",
            Property::Rules => "custom checks",
        }
    }

    /// How the stage decides its property.
    pub fn algorithm(self) -> &'static str {
        match self {
            Property::Separation => "Weft STARTSEARLY/WAITSLATE",
            Property::Prefixes => "minimum cut",
            Property::Conflicts => "happens-before closure",
            Property::Rules => "happens-before closure",
        }
    }
}
