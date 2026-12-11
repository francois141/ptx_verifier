//! Data races: every two overlapping effects of which one writes, unless they commute, are
//! ordered by the extracted happens-before.
//!
//! ```text
//! for all effects b in trace order, locations l of b:
//!     for all x in NEEDED(frontier(l), b): if not x <_H b then RACE(x, b)
//!     frontier(l) <- UPDATE(frontier(l), b)
//! ```
//!
//! A location's frontier keeps the writes a later effect must follow (one exclusive write, or
//! the members of a commuting group with what the group followed) and the reads since. An
//! entry leaves the frontier only once a later entry it happens before replaces it, so a pair
//! the frontier no longer holds is ordered or shadows an unordered pair it reports instead:
//! the frontier finds every racy location. A failure then lists every racy pair there.
//! Two effects of one async op (one instruction) never race; any other order outside the
//! graph's edges, and what is not checked, comes from the producer's declarations.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::{
    AccessMode, EventGraph, EventId, EventKind, ExecContext, Footprint, MemAccess, OrderingKind,
    Space,
};

use crate::check::races::declared::{InOrderPairs, UncheckedEvents};
use crate::check::result::{PropertyResult, Unresolved};
use crate::check::synchronization::order::{HappensBefore, View};

/// Races beyond which no more are collected.
const RACE_CAP: usize = 4096;

/// How a conflicting pair's earlier and later effects access their shared location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ConflictKind {
    WriteRead,
    WriteWrite,
    ReadWrite,
}

impl ConflictKind {
    /// The kind of an `earlier` -> `later` pair; `None` for two reads, which never conflict.
    pub fn of(earlier: AccessMode, later: AccessMode) -> Option<ConflictKind> {
        match (earlier, later) {
            (AccessMode::Write, AccessMode::Read) => Some(ConflictKind::WriteRead),
            (AccessMode::Write, AccessMode::Write) => Some(ConflictKind::WriteWrite),
            (AccessMode::Read, AccessMode::Write) => Some(ConflictKind::ReadWrite),
            (AccessMode::Read, AccessMode::Read) => None,
        }
    }
}

/// One byte of global or shared memory. A single CTA is analyzed, so every shared byte has the
/// same owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ByteLocation {
    pub space: Space,
    pub addr: u64,
}

/// One 32-bit Tensor Memory cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TmemCell {
    pub lane: u8,
    pub col: u16,
}

/// One location an effect touches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Location {
    Byte(ByteLocation),
    Cell(TmemCell),
}

impl Location {
    pub fn space(self) -> Space {
        match self {
            Location::Byte(b) => b.space,
            Location::Cell(_) => Space::Tensor,
        }
    }
}

/// RACE(x, b): overlapping effects no order relates, `earlier` first in the trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Race {
    pub kind: ConflictKind,
    pub location: Location,
    pub earlier: EventId,
    pub later: EventId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RaceEvidence {
    pub effects: usize,
    pub locations: usize,
}

pub type RaceResult = PropertyResult<RaceEvidence, Race>;

/// How an effect orders against the others at its locations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Read,
    Exclusive,
    /// Writes that commute with each other: reductions of one operation, mbarrier operations.
    Commuting(OrderingKind),
}

#[derive(Debug, Default, Clone)]
struct Frontier {
    writes: Vec<EventId>,
    group: Option<OrderingKind>,
    /// What every member of the commuting group follows.
    before: Vec<EventId>,
    reads: Vec<EventId>,
}

pub fn check_conflicts(order: &HappensBefore<'_>) -> RaceResult {
    let graph = order.graph();
    let mut frontiers: HashMap<Location, Frontier> = HashMap::new();
    let mut reported: HashSet<(EventId, EventId)> = HashSet::new();
    let mut racy: HashSet<Location> = HashSet::new();
    let mut unresolved = Vec::new();
    let unchecked = UncheckedEvents::of(graph);
    let in_order = InOrderPairs::of(graph);
    let mut skipped = HashSet::new();
    let mut effects = 0;
    for (b, event) in graph.events().iter() {
        let EventKind::Access(a) = event.kind else {
            continue;
        };
        if let Some(declaration) = unchecked.declaration(b) {
            if skipped.insert(declaration) {
                let reason = format!("{} is outside the checked fragment", declaration);
                unresolved.push(Unresolved::at(b, reason));
            }
            continue;
        }
        let access = graph.access(a);
        let (class, locations) = (class(access), locations(access));
        let atomic = access.ordering == OrderingKind::Atomic;
        effects += 1;
        let view = order.view(b);
        for location in locations {
            let frontier = frontiers.entry(location).or_default();
            for x in needed(frontier, class) {
                if view.precedes(x) || same_op(graph, x, b) || in_order.ordered(x, b) {
                    continue;
                }
                if ordering_of(graph, x) == OrderingKind::Atomic && atomic {
                    let reason = "two unordered atomics: their order is outside the contract";
                    if reported.insert((x, b)) {
                        unresolved.push(Unresolved::between(x, b, reason));
                    }
                    continue;
                }
                racy.insert(location);
            }
            update(frontier, class, b, &view);
        }
    }
    let evidence = RaceEvidence {
        effects,
        locations: frontiers.len(),
    };
    let races = match racy.is_empty() {
        true => Vec::new(),
        false => every_race(order, &unchecked, &in_order, &racy),
    };
    PropertyResult::from_findings(evidence, races, unresolved)
}

fn class(access: &MemAccess) -> Class {
    match (access.mode, access.ordering) {
        (AccessMode::Read, _) => Class::Read,
        (AccessMode::Write, OrderingKind::Ordinary | OrderingKind::Atomic) => Class::Exclusive,
        (AccessMode::Write, kind @ (OrderingKind::Reduction(_) | OrderingKind::Mbarrier)) => {
            Class::Commuting(kind)
        }
    }
}

/// The frontier entries `class` must follow.
fn needed(frontier: &Frontier, class: Class) -> Vec<EventId> {
    let mut needed = match class {
        Class::Read => frontier.writes.clone(),
        Class::Commuting(kind) if frontier.group == Some(kind) => frontier.before.clone(),
        Class::Exclusive | Class::Commuting(_) => frontier.writes.clone(),
    };
    if class != Class::Read {
        needed.extend(&frontier.reads);
    }
    needed
}

fn update(frontier: &mut Frontier, class: Class, b: EventId, view: &View<'_, '_>) {
    match class {
        Class::Read => {
            frontier.reads.retain(|&r| !view.precedes(r));
            frontier.reads.push(b);
        }
        Class::Exclusive => {
            *frontier = Frontier {
                writes: vec![b],
                ..Frontier::default()
            };
        }
        Class::Commuting(kind) if frontier.group == Some(kind) => frontier.writes.push(b),
        Class::Commuting(kind) => {
            let mut before = std::mem::take(&mut frontier.writes);
            before.append(&mut frontier.reads);
            *frontier = Frontier {
                writes: vec![b],
                group: Some(kind),
                before,
                reads: Vec::new(),
            };
        }
    }
}

fn ordering_of(graph: &EventGraph, e: EventId) -> OrderingKind {
    match graph.event(e).kind {
        EventKind::Access(a) => graph.access(a).ordering,
        _ => OrderingKind::Ordinary,
    }
}

/// Every unordered conflicting pair at the racy locations, by location, then later effect.
fn every_race(
    order: &HappensBefore<'_>,
    unchecked: &UncheckedEvents<'_>,
    in_order: &InOrderPairs<'_>,
    racy: &HashSet<Location>,
) -> Vec<Race> {
    let graph = order.graph();
    let mut at: BTreeMap<Location, Vec<(EventId, AccessMode, OrderingKind)>> = BTreeMap::new();
    for (b, event) in graph.events().iter() {
        let EventKind::Access(a) = event.kind else {
            continue;
        };
        if unchecked.declaration(b).is_some() {
            continue;
        }
        let access = graph.access(a);
        for location in locations(access) {
            if racy.contains(&location) {
                let effect = (b, access.mode, access.ordering);
                at.entry(location).or_default().push(effect);
            }
        }
    }
    let mut reported = HashSet::new();
    let mut races = Vec::new();
    for (location, effects) in at {
        for (j, &(b, later_mode, later)) in effects.iter().enumerate() {
            let view = order.view(b);
            for &(x, earlier_mode, earlier) in &effects[..j] {
                let Some(kind) = ConflictKind::of(earlier_mode, later_mode) else {
                    continue;
                };
                let both_atomic = earlier == OrderingKind::Atomic && later == OrderingKind::Atomic;
                if both_atomic
                    || commute(earlier, later)
                    || view.precedes(x)
                    || same_op(graph, x, b)
                    || in_order.ordered(x, b)
                {
                    continue;
                }
                if races.len() < RACE_CAP && reported.insert((x, b)) {
                    races.push(Race {
                        kind,
                        location,
                        earlier: x,
                        later: b,
                    });
                }
            }
        }
    }
    races
}

/// Two writes that commute: reductions of one operation, or two mbarrier operations.
fn commute(a: OrderingKind, b: OrderingKind) -> bool {
    match (a, b) {
        (OrderingKind::Reduction(x), OrderingKind::Reduction(y)) => x == y,
        (OrderingKind::Mbarrier, OrderingKind::Mbarrier) => true,
        _ => false,
    }
}

/// Two effects of one async op: one instruction, whose effects need no order among them.
fn same_op(graph: &EventGraph, x: EventId, b: EventId) -> bool {
    match (graph.event(x).ctx, graph.event(b).ctx) {
        (ExecContext::Async(p), ExecContext::Async(q)) => p == q,
        _ => false,
    }
}

pub fn locations(access: &MemAccess) -> Vec<Location> {
    match access.footprint {
        Footprint::Bytes { addr, width } => (addr..addr + u64::from(width))
            .map(|addr| {
                Location::Byte(ByteLocation {
                    space: access.space,
                    addr,
                })
            })
            .collect(),
        Footprint::Tensor {
            lane,
            lanes,
            col,
            cols,
        } => {
            debug_assert_eq!(access.space, Space::Tensor);
            let lanes = u16::from(lane)..u16::from(lane) + u16::from(lanes);
            lanes
                .flat_map(|l| {
                    (col..col + cols).map(move |c| {
                        Location::Cell(TmemCell {
                            lane: l as u8,
                            col: c,
                        })
                    })
                })
                .collect()
        }
    }
}
