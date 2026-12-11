//! The producer's declared rules ([`revolta_graph::Rule`]) over the extracted happens-before.
//!
//! ```text
//! for all rules (P1, P2, scope, requirement), events b matching P2,
//!         actors (a thread, or one async op) with events matching P1, earlier than b in the
//!         trace and in scope with b:
//!     Before:      a <- the actor's latest such event;  if not a <_H b then VIOLATION(a, b)
//!     Through(Q):  a <- the actor's latest such event with a <_H b, if any
//!                  if no path of Q runs from a to b then VIOLATION(a, b)
//! for all rules (P1, P2, scope, FollowedBy), on a completed trace, events a matching P1:
//!     if no b matching P2 in scope with a has a <_H b then VIOLATION(a, none)
//! ```
//!
//! One event per actor suffices: a thread's events are ordered by program order and an async
//! op's effects share their successors, so the latest covers the earlier ones, except when a
//! step must agree with the first event's value, where every ordered event is checked. A
//! path's steps are found greedily: on each thread, the earliest event after the previous step.

use std::collections::{BTreeMap, HashMap};

use revolta_graph::{
    Agreement, AsyncOpId, EventGraph, EventId, ExecContext, Footprint, Path, Placement,
    Requirement, Rule, Scope, Space, Step, Terminal, ThreadIx, Value,
};

use crate::races::declared::UncheckedEvents;
use crate::result::PropertyResult;
use crate::synchronization::order::HappensBefore;

/// VIOLATION(a, b) of the rule at `rule` in the graph's declaration order; `second` is `None`
/// when no second event follows `a` as a `FollowedBy` rule requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleViolation {
    pub rule: usize,
    pub name: String,
    pub first: EventId,
    pub second: Option<EventId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleEvidence {
    pub rules: usize,
    /// Pairs whose requirement was shown.
    pub pairs: usize,
}

pub type RuleResult = PropertyResult<RuleEvidence, RuleViolation>;

/// Who performs an event: a thread's events are in its program order, an async op's are not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Actor {
    Thread(ThreadIx),
    Op(AsyncOpId),
}

fn actor(graph: &EventGraph, e: EventId) -> Option<Actor> {
    match graph.event(e).ctx {
        ExecContext::Thread(t) => Some(Actor::Thread(t)),
        ExecContext::Async(op) => Some(Actor::Op(op)),
        ExecContext::Generation(_) => None,
    }
}

pub fn check_rules(order: &HappensBefore<'_>) -> RuleResult {
    let graph = order.graph();
    let mut evidence = RuleEvidence {
        rules: graph.rules().count(),
        pairs: 0,
    };
    let unchecked = UncheckedEvents::of(graph);
    let mut violations = Vec::new();
    for (index, rule) in graph.rules().enumerate() {
        let firsts = matching(graph, &unchecked, rule, &rule.first);
        let seconds = matching(graph, &unchecked, rule, &rule.second);
        let failed = match &rule.requirement {
            Requirement::FollowedBy => followed(order, rule, &firsts, &seconds, &mut evidence),
            Requirement::Before | Requirement::Through(_) => {
                preceded(order, rule, &firsts, &seconds, &mut evidence)
            }
        };
        violations.extend(failed.into_iter().map(|(first, second)| RuleViolation {
            rule: index,
            name: rule.name.clone(),
            first,
            second,
        }));
    }
    PropertyResult::from_findings(evidence, violations, Vec::new())
}

/// The pairs of a `Before` or `Through` rule that fail it.
fn preceded(
    order: &HappensBefore<'_>,
    rule: &Rule,
    firsts: &[EventId],
    seconds: &[EventId],
    evidence: &mut RuleEvidence,
) -> Vec<(EventId, Option<EventId>)> {
    let graph = order.graph();
    let scope = ScopeIndex::new(graph, &rule.scope, firsts);
    let paths: Vec<Candidates> = match &rule.requirement {
        Requirement::Through(paths) => paths.iter().map(|p| Candidates::of(graph, p)).collect(),
        Requirement::Before | Requirement::FollowedBy => Vec::new(),
    };
    let mut failed = Vec::new();
    for &b in seconds {
        let mut by_actor: BTreeMap<Actor, Vec<EventId>> = BTreeMap::new();
        for a in scope.partners(graph, b).into_iter().filter(|&a| a < b) {
            if let Some(actor) = actor(graph, a) {
                by_actor.entry(actor).or_default().push(a);
            }
        }
        let view = order.view(b);
        for (_, mut events) in by_actor {
            events.sort_unstable();
            let unmet = match &rule.requirement {
                Requirement::Through(declared) => {
                    let each = declared.iter().any(agrees_with_first);
                    let ordered = events.iter().rev().filter(|&&a| view.precedes(a));
                    let checked: Vec<EventId> = if each {
                        ordered.copied().collect()
                    } else {
                        ordered.take(1).copied().collect()
                    };
                    checked
                        .into_iter()
                        .find(|&a| !paths.iter().any(|path| path.runs(order, graph, a, b)))
                }
                Requirement::Before | Requirement::FollowedBy => {
                    let latest = *events.last().expect("an actor has events");
                    (!view.precedes(latest)).then_some(latest)
                }
            };
            match unmet {
                Some(a) => failed.push((a, Some(b))),
                None => evidence.pairs += 1,
            }
        }
    }
    failed
}

/// The first events of a `FollowedBy` rule no second event follows; none on an incomplete
/// trace, whose missing events may lie past its end.
fn followed(
    order: &HappensBefore<'_>,
    rule: &Rule,
    firsts: &[EventId],
    seconds: &[EventId],
    evidence: &mut RuleEvidence,
) -> Vec<(EventId, Option<EventId>)> {
    let graph = order.graph();
    if *graph.terminal() != Terminal::Completed {
        return Vec::new();
    }
    let scope = ScopeIndex::new(graph, &rule.scope, seconds);
    let mut failed = Vec::new();
    for &a in firsts {
        let later = scope.partners(graph, a).into_iter().filter(|&b| a < b);
        if later.into_iter().any(|b| order.precedes(a, b)) {
            evidence.pairs += 1;
        } else {
            failed.push((a, None));
        }
    }
    failed
}

fn agrees_with_first(path: &Path) -> bool {
    path.0
        .iter()
        .any(|s| matches!(s.agreement, Agreement::WithFirst(_)))
}

/// The checked events matching `pattern` that can be in `rule`'s scope.
fn matching(
    graph: &EventGraph,
    unchecked: &UncheckedEvents<'_>,
    rule: &Rule,
    pattern: &revolta_graph::Pattern,
) -> Vec<EventId> {
    let in_scope = |e: EventId| match rule.scope {
        Scope::Overlap => graph.footprint(e).is_some(),
        Scope::SameValue(_) => true,
    };
    graph
        .events()
        .iter()
        .map(|(e, _)| e)
        .filter(|&e| in_scope(e) && unchecked.declaration(e).is_none() && graph.matches(e, pattern))
        .collect()
}

/// Granules of 64 bytes (or 64 Tensor Memory columns) a footprint touches.
fn granules(space: Space, footprint: Footprint) -> Vec<(Space, u64)> {
    match footprint {
        Footprint::Bytes { addr, width } => {
            let last = addr + u64::from(width).max(1) - 1;
            (addr / 64..=last / 64).map(|g| (space, g)).collect()
        }
        Footprint::Tensor {
            lane,
            lanes,
            col,
            cols,
        } => {
            let columns = u64::from(col) / 64..=(u64::from(col) + u64::from(cols).max(1) - 1) / 64;
            (u64::from(lane)..u64::from(lane) + u64::from(lanes))
                .flat_map(|l| columns.clone().map(move |c| (space, l << 16 | c)))
                .collect()
        }
    }
}

/// The first events of a rule, indexed by its scope.
enum ScopeIndex {
    Overlap(HashMap<(Space, u64), Vec<EventId>>),
    SameValue(revolta_graph::Key, HashMap<Value, Vec<EventId>>),
}

impl ScopeIndex {
    fn new(graph: &EventGraph, scope: &Scope, firsts: &[EventId]) -> ScopeIndex {
        match scope {
            Scope::Overlap => {
                let mut index: HashMap<(Space, u64), Vec<EventId>> = HashMap::new();
                for &a in firsts {
                    let Some((space, footprint)) = graph.footprint(a) else {
                        continue;
                    };
                    for g in granules(space, footprint) {
                        index.entry(g).or_default().push(a);
                    }
                }
                ScopeIndex::Overlap(index)
            }
            Scope::SameValue(key) => {
                let mut index: HashMap<Value, Vec<EventId>> = HashMap::new();
                for &a in firsts {
                    if let Some(v) = graph.property(a, key) {
                        index.entry(v).or_default().push(a);
                    }
                }
                ScopeIndex::SameValue(key.clone(), index)
            }
        }
    }

    /// The indexed events in scope with `b`, `b` excluded.
    fn partners(&self, graph: &EventGraph, b: EventId) -> Vec<EventId> {
        let mut partners = match self {
            ScopeIndex::Overlap(index) => {
                let Some((space, footprint)) = graph.footprint(b) else {
                    return Vec::new();
                };
                let mut found: Vec<EventId> = granules(space, footprint)
                    .iter()
                    .filter_map(|g| index.get(g))
                    .flatten()
                    .copied()
                    .filter(|&a| graph.overlaps(a, b))
                    .collect();
                found.sort_unstable();
                found.dedup();
                found
            }
            ScopeIndex::SameValue(key, index) => graph
                .property(b, key)
                .and_then(|v| index.get(&v))
                .cloned()
                .unwrap_or_default(),
        };
        partners.retain(|&a| a != b);
        partners
    }
}

/// A path's steps with their candidate thread events, per thread in program order.
struct Candidates<'p> {
    steps: Vec<(&'p Step, BTreeMap<ThreadIx, Vec<EventId>>)>,
}

impl<'p> Candidates<'p> {
    fn of(graph: &EventGraph, path: &'p Path) -> Candidates<'p> {
        let steps = path
            .0
            .iter()
            .map(|step| {
                let mut by_thread: BTreeMap<ThreadIx, Vec<EventId>> = BTreeMap::new();
                for e in graph.events().iter().map(|(e, _)| e) {
                    if let Some(t) = graph.thread_of(e)
                        && graph.matches(e, &step.pattern)
                    {
                        by_thread.entry(t).or_default().push(e);
                    }
                }
                (step, by_thread)
            })
            .collect();
        Candidates { steps }
    }

    /// A chain `a < s1 < ... < sn < b` through the path's steps.
    fn runs(&self, order: &HappensBefore<'_>, graph: &EventGraph, a: EventId, b: EventId) -> bool {
        let mut frontier = vec![a];
        for (step, by_thread) in &self.steps {
            let placed = match step.placement {
                Placement::Anywhere => None,
                Placement::OnFirst => graph.acting_thread(a),
                Placement::OnSecond => graph.acting_thread(b),
            };
            let agreeing = |e: EventId| match &step.agreement {
                Agreement::Free => true,
                Agreement::WithFirst(key) => {
                    graph.property(e, key).is_some()
                        && graph.property(e, key) == graph.property(a, key)
                }
                Agreement::WithSecond(key) => {
                    graph.property(e, key).is_some()
                        && graph.property(e, key) == graph.property(b, key)
                }
            };
            let threads = by_thread
                .iter()
                .filter(|(t, _)| placed.is_none_or(|p| p == **t));
            let next: Vec<EventId> = threads
                .filter_map(|(_, events)| {
                    events
                        .iter()
                        .copied()
                        .find(|&e| agreeing(e) && frontier.iter().any(|&x| order.precedes(x, e)))
                })
                .collect();
            if next.is_empty() {
                return false;
            }
            frontier = next;
        }
        frontier.iter().any(|&x| order.precedes(x, b))
    }
}
