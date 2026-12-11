//! The orders a generation map induces, and their transitive closures.
//!
//! Edges: program order; an async op's issue before its effects and completion; the
//! contributions of an admitted generation before its completion, and the completion before
//! each release; an mbarrier's `init` before its pre-init phase's completion. In
//! [`Relation::Execution`] every contribution is an edge; in [`Relation::Memory`] only those
//! that [`joins`] (releases, blocking arrivals of synchronizing barriers, async completions),
//! and an async completion carries only the async effects that reached its op's issue, not the
//! issuer's own accesses (PTX ISA 9.7.9.25.2).
//!
//! The closure is kept as vector clocks over the threads, recorded at releases only: a thread
//! event gains predecessors on other threads only at a release, so its clock is its thread's
//! last release clock with its own component raised. An async effect reaches what an observer
//! of its op's completion (a release of an admitted generation the completion joins) reaches,
//! through either clock: `full` orders thread events, `observed` only carries observations.

use std::collections::{HashMap, HashSet};

use id_collections::IdVec;
use revolta_graph::{
    ArrivalOrdering, AsyncOpId, ContributionKind, EventGraph, EventId, EventKind, ExecContext,
    GenerationId, GenerationKind, MemberOrdering, SyncObjectId, ThreadIx,
};

/// Per thread, the latest position known to happen before.
type Clock = Box<[u32]>;

/// A thread event's place in its thread's program order, from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position(pub u32);

/// Which order an extraction builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    /// What must have executed before what: the order generation membership depends on.
    Execution,
    /// What is visible to what: the order data races are judged by.
    Memory,
}

/// The objects whose generations add no edge: those the separation phase refused.
#[derive(Debug, Clone, Default)]
pub struct Refused(pub HashSet<SyncObjectId>);

/// What reaches a point: `full` orders every thread event before it; `observed` additionally
/// holds the releases whose observed async effects reach it, and orders nothing else.
#[derive(Debug, Clone)]
struct Stamp {
    full: Clock,
    observed: Clock,
}

impl Stamp {
    fn zero(threads: usize) -> Stamp {
        Stamp {
            full: vec![0; threads].into_boxed_slice(),
            observed: vec![0; threads].into_boxed_slice(),
        }
    }

    fn join(&mut self, other: &Stamp) {
        join(&mut self.full, &other.full);
        join(&mut self.observed, &other.observed);
    }
}

/// The happens-before closure of one generation map.
#[derive(Debug)]
pub struct HappensBefore<'g> {
    graph: &'g EventGraph,
    /// Per event: its thread and position for a thread event.
    points: Vec<Option<(ThreadIx, Position)>>,
    /// Per thread: the stamp after each release, by the release's position.
    releases: IdVec<ThreadIx, Vec<(Position, Stamp)>>,
    /// Per admitted completed generation: the join of its edges.
    generations: HashMap<GenerationId, Stamp>,
    /// Per async op: the releases observing its completion.
    observers: HashMap<AsyncOpId, Vec<EventId>>,
    refused: Refused,
    relation: Relation,
}

/// Whether a contribution orders the memory effects before it before the generation's
/// releases.
pub fn joins(kind: GenerationKind, contribution: ContributionKind) -> bool {
    match contribution {
        ContributionKind::Blocking => !matches!(
            kind,
            GenerationKind::Collective {
                ordering: MemberOrdering::ExecutionOnly,
                ..
            }
        ),
        ContributionKind::Arrival { ordering, .. } => ordering == ArrivalOrdering::Release,
        ContributionKind::AsyncCompletion { .. } | ContributionKind::FenceRelease => true,
        ContributionKind::Exited
        | ContributionKind::ExpectTx { .. }
        | ContributionKind::CompleteTx { .. } => false,
    }
}

impl<'g> HappensBefore<'g> {
    /// The closure of `graph`'s edges of `relation`, the generations of `refused` objects
    /// adding none.
    pub fn extract(
        graph: &'g EventGraph,
        refused: Refused,
        relation: Relation,
    ) -> HappensBefore<'g> {
        let threads = graph.threads() as usize;
        let mut hb = HappensBefore {
            graph,
            points: vec![None; graph.events().len()],
            releases: IdVec::from_vec((0..threads).map(|_| Vec::new()).collect()),
            generations: HashMap::new(),
            observers: HashMap::new(),
            refused,
            relation,
        };
        let mut counts = vec![0u32; threads];
        let mut current: Vec<Stamp> = (0..threads).map(|_| Stamp::zero(threads)).collect();
        for (e, event) in graph.events().iter() {
            match event.ctx {
                ExecContext::Thread(t) => {
                    let ti = t.0 as usize;
                    counts[ti] += 1;
                    let position = Position(counts[ti]);
                    hb.points[e.0 as usize] = Some((t, position));
                    if let EventKind::Resume(g) = event.kind
                        && let Some(stamp) = hb.generations.get(&g)
                    {
                        current[ti].join(stamp);
                        current[ti].full[ti] = position.0;
                        hb.releases[t].push((position, current[ti].clone()));
                    }
                }
                ExecContext::Generation(g) if hb.admitted(g) => {
                    let stamp = hb.completion_stamp(g);
                    hb.generations.insert(g, stamp);
                }
                ExecContext::Generation(_) | ExecContext::Async(_) => {}
            }
        }
        for (g, generation) in graph.generations().iter() {
            if !hb.generations.contains_key(&g) {
                continue;
            }
            for c in &generation.contributions {
                if let ContributionKind::AsyncCompletion { op, .. } = c.kind {
                    let observers = hb.observers.entry(op).or_default();
                    observers.extend(generation.releases.iter().copied());
                }
            }
        }
        hb
    }

    pub fn graph(&self) -> &'g EventGraph {
        self.graph
    }

    pub fn refused(&self) -> &Refused {
        &self.refused
    }

    pub fn relation(&self) -> Relation {
        self.relation
    }

    fn admitted(&self, g: GenerationId) -> bool {
        !self.refused.0.contains(&self.graph.generation(g).object)
    }

    fn completion_stamp(&self, g: GenerationId) -> Stamp {
        let graph = self.graph;
        let generation = graph.generation(g);
        let mut stamp = Stamp::zero(graph.threads() as usize);
        if generation.kind == GenerationKind::MbarrierPreInit
            && let Some(init) = graph.object(generation.object).init
        {
            stamp.join(&self.stamp_of(init));
        }
        for c in &generation.contributions {
            let async_completion = matches!(c.kind, ContributionKind::AsyncCompletion { .. });
            match self.relation {
                Relation::Memory if async_completion => {
                    let issue = self.stamp_of(c.event);
                    join(&mut stamp.observed, &issue.full);
                    join(&mut stamp.observed, &issue.observed);
                }
                Relation::Memory if !joins(generation.kind, c.kind) => {}
                Relation::Memory | Relation::Execution => stamp.join(&self.stamp_of(c.event)),
            }
        }
        stamp
    }

    /// What reaches `event`, `event` included when it is a thread event; an async event shares
    /// its op's issue's.
    fn stamp_of(&self, event: EventId) -> Stamp {
        let threads = self.graph.threads() as usize;
        let Some((t, position)) = self.points[self.anchor(event).0 as usize] else {
            return Stamp::zero(threads);
        };
        let mut stamp = match self.last_release(t, position) {
            Some((_, release)) => release.clone(),
            None => Stamp::zero(threads),
        };
        stamp.full[t.0 as usize] = position.0;
        stamp
    }

    /// The thread event whose predecessors `event` shares: itself, or an async op's issue.
    fn anchor(&self, event: EventId) -> EventId {
        match self.graph.event(event).ctx {
            ExecContext::Async(op) => self.graph.async_op(op).issue,
            ExecContext::Thread(_) | ExecContext::Generation(_) => event,
        }
    }

    fn last_release(&self, t: ThreadIx, at: Position) -> Option<&(Position, Stamp)> {
        let releases = &self.releases[t];
        let i = releases.partition_point(|(p, _)| *p <= at);
        i.checked_sub(1).map(|i| &releases[i])
    }

    /// The thread and position of a thread event.
    pub fn point(&self, event: EventId) -> Option<(ThreadIx, Position)> {
        self.points[event.0 as usize]
    }

    /// What reaches `event`, from its generation's stamp for a completion.
    fn stamp_at(&self, event: EventId) -> Stamp {
        match self.graph.event(event).ctx {
            ExecContext::Generation(g) => match self.generations.get(&g) {
                Some(stamp) => stamp.clone(),
                None => Stamp::zero(self.graph.threads() as usize),
            },
            ExecContext::Thread(_) | ExecContext::Async(_) => self.stamp_of(event),
        }
    }

    /// `b`'s components of `thread`: the latest positions ordered before it, and observed.
    fn components(&self, b: EventId, thread: ThreadIx) -> (u32, u32) {
        let ti = thread.0 as usize;
        match self.graph.event(b).ctx {
            ExecContext::Generation(g) => self
                .generations
                .get(&g)
                .map_or((0, 0), |s| (s.full[ti], s.observed[ti])),
            ExecContext::Thread(_) | ExecContext::Async(_) => {
                let (t, position) = self.points[self.anchor(b).0 as usize].expect("an anchor");
                let release = self.last_release(t, position);
                let (full, observed) =
                    release.map_or((0, 0), |(_, s)| (s.full[ti], s.observed[ti]));
                (if t == thread { position.0 } else { full }, observed)
            }
        }
    }

    /// `a` happens before `b`, strictly.
    pub fn precedes(&self, a: EventId, b: EventId) -> bool {
        if a == b {
            return false;
        }
        let graph = self.graph;
        let position = |r: EventId| self.points[r.0 as usize].expect("a thread event");
        let ordered = |r: EventId| {
            let (t, p) = position(r);
            self.components(b, t).0 >= p.0
        };
        match graph.event(a).ctx {
            ExecContext::Thread(_) => ordered(a),
            ExecContext::Async(op) => {
                if graph.event(b).ctx == ExecContext::Async(op) {
                    return graph.event(b).kind == EventKind::AsyncComplete(op);
                }
                let observers = self.observers.get(&op).map_or(&[][..], Vec::as_slice);
                observers.iter().any(|&r| {
                    let (t, p) = position(r);
                    let (full, observed) = self.components(b, t);
                    r == b || full >= p.0 || observed >= p.0
                })
            }
            ExecContext::Generation(g) => {
                self.generations.contains_key(&g)
                    && graph
                        .generation(g)
                        .releases
                        .iter()
                        .any(|&r| r == b || ordered(r))
            }
        }
    }

    /// What happens before `b`, for many queries against one `b`.
    pub fn view(&self, b: EventId) -> View<'_, 'g> {
        View {
            hb: self,
            event: b,
            stamp: self.stamp_at(b),
        }
    }

    /// `a` is `b` or happens before it.
    pub fn reaches(&self, a: EventId, b: EventId) -> bool {
        a == b || self.precedes(a, b)
    }

    /// The program predecessor of a thread event.
    pub fn predecessor(&self, event: EventId) -> Option<EventId> {
        let (t, position) = self.point(event)?;
        let index = position.0.checked_sub(2)?;
        Some(self.graph.program_order(t)[index as usize])
    }
}

/// One event's stamp: [`HappensBefore::precedes`] against it in constant time per thread.
#[derive(Debug)]
pub struct View<'h, 'g> {
    hb: &'h HappensBefore<'g>,
    event: EventId,
    stamp: Stamp,
}

impl View<'_, '_> {
    pub fn event(&self) -> EventId {
        self.event
    }

    /// `a` happens before the view's event, strictly.
    pub fn precedes(&self, a: EventId) -> bool {
        let hb = self.hb;
        let graph = hb.graph;
        let b = self.event;
        if a == b {
            return false;
        }
        let position = |r: EventId| hb.points[r.0 as usize].expect("a release is a thread event");
        let ordered = |r: EventId| {
            let (t, p) = position(r);
            self.stamp.full[t.0 as usize] >= p.0
        };
        let observed = |r: EventId| {
            let (t, p) = position(r);
            r == b || ordered(r) || self.stamp.observed[t.0 as usize] >= p.0
        };
        match graph.event(a).ctx {
            ExecContext::Thread(_) => ordered(a),
            ExecContext::Async(op) => {
                if graph.event(b).ctx == ExecContext::Async(op) {
                    return graph.event(b).kind == EventKind::AsyncComplete(op);
                }
                let observers = hb.observers.get(&op).map_or(&[][..], Vec::as_slice);
                observers.iter().any(|&r| observed(r))
            }
            ExecContext::Generation(g) => {
                hb.generations.contains_key(&g)
                    && graph
                        .generation(g)
                        .releases
                        .iter()
                        .any(|&r| r == b || ordered(r))
            }
        }
    }
}

fn join(into: &mut [u32], from: &[u32]) {
    for (a, &b) in into.iter_mut().zip(from) {
        *a = (*a).max(b);
    }
}
