//! The four stages over one graph, in [`Property::ALL`]'s order: separation and the `PREFIX`
//! checks over the execution order, then data races and the other custom checks over the memory
//! order of the separated objects. A refused object contributes no edge to either order, so
//! every stage runs whatever an earlier one found.
//!
//! The trace generator, not a stage, reports a deadlock or an abort: a stuck trace is a
//! diagnostic, an aborted one inconclusive, and the stages still run on the partial graph.

use std::fmt;
use std::time::Instant;

use crate::{BlockedThread, EventGraph, EventId, Terminal};
use revolta_common::logging::info;

use crate::check::custom::prefix::{PrefixResult, PrefixViolation, check_prefixes};
use crate::check::custom::{RuleResult, RuleViolation, check_custom};
use crate::check::races::conflict::{Race, RaceResult, check_conflicts};
use crate::check::result::{Property, PropertyResult, Unresolved, Verdict};
use crate::check::synchronization::order::{HappensBefore, Refused, Relation};
use crate::check::synchronization::separation::{SeparationResult, Unseparated, separate};

/// Every stage's result for one graph, and how the trace ended.
#[derive(Debug, Clone)]
pub struct GraphReport {
    pub terminal: Terminal,
    pub separation: SeparationResult,
    pub prefixes: PrefixResult,
    pub conflicts: RaceResult,
    pub rules: RuleResult,
}

/// The trace generator's deadlock: no thread can proceed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deadlock {
    pub blocked: Vec<BlockedThread>,
}

/// The graph branch's conclusion for one kernel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphConclusion {
    /// The trace completed and every stage passed.
    Verified,
    /// Some stage failed (those stages, with their witnesses), or the trace deadlocked.
    Rejected {
        failed: Vec<PropertySummary>,
        deadlock: Option<Deadlock>,
    },
    /// Nothing failed, but these obligations are unresolved or the trace was aborted.
    Unknown { reasons: Vec<String> },
}

/// One stage's outcome, without its typed payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertySummary {
    pub property: Property,
    pub verdict: Verdict,
    /// The violations (`Fail`) or unresolved obligations (`Unknown`); empty on `Pass`.
    pub findings: Vec<Finding>,
    /// The `Pass` evidence, rendered.
    pub evidence: Option<String>,
}

/// One violation or unresolved obligation, rendered, with the events it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub text: String,
    /// In the order the witness names them, without duplicates.
    pub events: Vec<EventId>,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl fmt::Display for Deadlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the trace deadlocked with {} blocked thread(s)",
            self.blocked.len()
        )
    }
}

/// A failure names its first witness; an unknown stage names its first finding and how many
/// more there are.
impl fmt::Display for PropertySummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.property.name();

        match (self.verdict, self.findings.as_slice()) {
            (Verdict::Pass, _) => write!(f, "{name} passed"),
            (Verdict::Fail, []) => write!(f, "{name} failed"),
            (Verdict::Fail, [first, ..]) => write!(f, "{name} failed: {first}"),
            (Verdict::Unknown, []) => write!(f, "{name}: unknown"),
            (Verdict::Unknown, [only]) => write!(f, "{name}: {only}"),
            (Verdict::Unknown, [first, rest @ ..]) => {
                write!(f, "{name}: {first} (and {} more)", rest.len())
            }
        }
    }
}

/// A stage's violation type: the events its witness names.
trait Witness: fmt::Debug {
    fn events(&self) -> Vec<EventId>;
}

impl Witness for Unseparated {
    fn events(&self) -> Vec<EventId> {
        match *self {
            Unseparated::StartsEarly { operation, .. } => vec![operation],
            Unseparated::WaitsLate { wait, .. } => vec![wait],
        }
    }
}

impl Witness for PrefixViolation {
    fn events(&self) -> Vec<EventId> {
        match self {
            PrefixViolation::Unbalanced { .. } => Vec::new(),
            PrefixViolation::Premature {
                applied, pending, ..
            } => applied.iter().copied().chain(*pending).collect(),
        }
    }
}

impl Witness for Race {
    fn events(&self) -> Vec<EventId> {
        vec![self.earlier, self.later]
    }
}

impl Witness for RuleViolation {
    fn events(&self) -> Vec<EventId> {
        std::iter::once(self.first).chain(self.second).collect()
    }
}

fn finding(text: String, mut events: Vec<EventId>) -> Finding {
    let mut seen = std::collections::HashSet::new();
    events.retain(|e| seen.insert(*e));
    Finding { text, events }
}

fn summarize<E: fmt::Debug, V: Witness>(
    property: Property,
    result: &PropertyResult<E, V>,
) -> PropertySummary {
    let (evidence, findings) = match result {
        PropertyResult::Pass(e) => (Some(format!("{e:?}")), Vec::new()),
        PropertyResult::Fail(v) => (
            None,
            v.iter()
                .map(|v| finding(format!("{v:?}"), v.events()))
                .collect(),
        ),
        PropertyResult::Unknown(u) => (
            None,
            u.iter()
                .map(|u| finding(render_unresolved(u), u.events.clone()))
                .collect(),
        ),
    };
    PropertySummary {
        property,
        verdict: result.verdict(),
        findings,
        evidence,
    }
}

fn render_unresolved(u: &Unresolved) -> String {
    match u.events.as_slice() {
        [] => u.reason.clone(),
        [e] => format!("event {}: {}", e.0, u.reason),
        events => {
            let events: Vec<String> = events.iter().map(|e| e.0.to_string()).collect();
            format!("events {}: {}", events.join(", "), u.reason)
        }
    }
}

impl GraphReport {
    pub fn summary(&self, property: Property) -> PropertySummary {
        match property {
            Property::Separation => summarize(property, &self.separation),
            Property::Prefixes => summarize(property, &self.prefixes),
            Property::Conflicts => summarize(property, &self.conflicts),
            Property::Rules => summarize(property, &self.rules),
        }
    }

    /// Every stage's summary, in [`Property::ALL`]'s order.
    pub fn summaries(&self) -> Vec<PropertySummary> {
        Property::ALL.iter().map(|&p| self.summary(p)).collect()
    }

    pub fn verdict(&self, property: Property) -> Verdict {
        match property {
            Property::Separation => self.separation.verdict(),
            Property::Prefixes => self.prefixes.verdict(),
            Property::Conflicts => self.conflicts.verdict(),
            Property::Rules => self.rules.verdict(),
        }
    }

    /// The trace generator's deadlock, if the trace is stuck with blocked threads.
    pub fn deadlock(&self) -> Option<Deadlock> {
        match &self.terminal {
            Terminal::Stuck { blocked } if !blocked.is_empty() => Some(Deadlock {
                blocked: blocked.clone(),
            }),
            _ => None,
        }
    }

    pub fn conclusion(&self) -> GraphConclusion {
        let summaries = self.summaries();
        let failed: Vec<PropertySummary> = summaries
            .iter()
            .filter(|s| s.verdict == Verdict::Fail)
            .cloned()
            .collect();
        let deadlock = self.deadlock();
        if !failed.is_empty() || deadlock.is_some() {
            return GraphConclusion::Rejected { failed, deadlock };
        }
        let mut reasons = Vec::new();
        match &self.terminal {
            Terminal::Completed => {}
            Terminal::Stuck { .. } => {
                reasons.push("the trace is stuck without a blocked thread".to_string())
            }
            Terminal::Aborted { reason, .. } => reasons.push(format!(
                "the trace generator aborted, so the graph is only a prefix: {reason}"
            )),
        }
        reasons.extend(
            summaries
                .iter()
                .filter(|s| s.verdict == Verdict::Unknown)
                .map(ToString::to_string),
        );
        if reasons.is_empty() {
            GraphConclusion::Verified
        } else {
            GraphConclusion::Unknown { reasons }
        }
    }

    /// `Fail` if any stage fails, else `Unknown` if any is unknown, else `Pass`. Says nothing
    /// about the trace's end: see `conclusion`.
    pub fn verdict_overall(&self) -> Verdict {
        let verdicts: Vec<Verdict> = Property::ALL.iter().map(|&p| self.verdict(p)).collect();
        if verdicts.contains(&Verdict::Fail) {
            Verdict::Fail
        } else if verdicts.contains(&Verdict::Unknown) {
            Verdict::Unknown
        } else {
            Verdict::Pass
        }
    }
}

/// One stage's progress log: announced when it starts, its verdict and duration when done.
struct StageLog {
    property: Property,
    start: Instant,
}

impl StageLog {
    fn start(property: Property) -> Self {
        info!(
            "[graph] stage {}/{}: {} ({})",
            Self::position(property),
            Property::ALL.len(),
            property.name(),
            property.algorithm()
        );
        StageLog {
            property,
            start: Instant::now(),
        }
    }

    fn finish<E, V>(self, result: &PropertyResult<E, V>) {
        info!(
            "[graph] stage {}/{}: {} in {:.3}s",
            Self::position(self.property),
            Property::ALL.len(),
            result.verdict().name(),
            self.start.elapsed().as_secs_f64()
        );
    }

    fn position(property: Property) -> usize {
        Property::ALL.iter().position(|&p| p == property).unwrap() + 1
    }
}

/// Run every stage on `graph`.
pub fn check_graph(graph: &EventGraph) -> GraphReport {
    let log = StageLog::start(Property::Separation);
    let candidate = HappensBefore::extract(graph, Refused::default(), Relation::Execution);
    let (separation, refused) = separate(&candidate);
    log.finish(&separation);
    let log = StageLog::start(Property::Prefixes);
    let execution = if refused.0.is_empty() {
        candidate
    } else {
        HappensBefore::extract(graph, refused.clone(), Relation::Execution)
    };
    let prefixes = check_prefixes(&execution);
    log.finish(&prefixes);
    drop(execution);
    let memory = HappensBefore::extract(graph, refused, Relation::Memory);
    let log = StageLog::start(Property::Conflicts);
    let conflicts = check_conflicts(&memory);
    log.finish(&conflicts);
    let log = StageLog::start(Property::Rules);
    let rules = check_custom(&memory);
    log.finish(&rules);
    GraphReport {
        terminal: graph.terminal().clone(),
        separation,
        prefixes,
        conflicts,
        rules,
    }
}
