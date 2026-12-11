//! The counted synchronization objects and how each contribution moves their counter.
//!
//! A generation of a counted object holds a potential `Φ = λ·r + t`: `r` arrivals and `t`
//! transaction bytes pending. It starts at `λ·n` and completes when `Φ` reaches 0. Each update
//! adds its weight `λ·Δr + Δt`. With `λ` above every byte total of the generation, `|t| < λ`,
//! so `Φ = 0` exactly when `r = 0` and `t = 0`, and `Φ ≤ 0` exactly when `r < 0`, or `r = 0`
//! and `t ≤ 0`.

use revolta_graph::{
    BarrierArrivals, ContributionKind, EventGraph, EventId, GenerationId, GenerationKind,
    SyncObjectId, SyncObjectKind,
};

/// One update of a generation's counter: the event that performs it and its weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Update {
    pub event: EventId,
    pub weight: i128,
}

/// A counted generation's initial potential and its updates of nonzero weight, in trace order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counter {
    pub initial: i128,
    pub updates: Vec<Update>,
}

impl Counter {
    pub fn total(&self) -> i128 {
        self.initial + self.updates.iter().map(|u| u.weight).sum::<i128>()
    }
}

/// Whether `object` reuses a counter across generations: named barriers, mbarrier lifetimes
/// and the cluster barrier.
pub fn is_counted(kind: &SyncObjectKind) -> bool {
    matches!(
        kind,
        SyncObjectKind::NamedBarrier { .. }
            | SyncObjectKind::Mbarrier { .. }
            | SyncObjectKind::ClusterBarrier
    )
}

/// The counter of generation `g`; `None` for an uncounted generation (collectives, group
/// waits, NKI dependencies) and for an mbarrier's pre-init phase, complete at its `init`.
pub fn counter(graph: &EventGraph, g: GenerationId) -> Option<Counter> {
    let generation = graph.generation(g);
    let contributions = &generation.contributions;
    let threads = i128::from(graph.threads());
    let (initial, lambda) = match (generation.kind, &graph.object(generation.object).kind) {
        (
            GenerationKind::MbarrierPhase,
            SyncObjectKind::Mbarrier {
                expected_arrivals, ..
            },
        ) => {
            let (mut announced, mut completed) = (0i128, 0i128);
            for c in contributions {
                match c.kind {
                    ContributionKind::Arrival { expect_tx, .. } => {
                        announced += i128::from(expect_tx)
                    }
                    ContributionKind::ExpectTx { bytes } => announced += i128::from(bytes),
                    ContributionKind::CompleteTx { bytes } => completed += i128::from(bytes),
                    ContributionKind::AsyncCompletion { tx_bytes, .. } => {
                        completed += i128::from(tx_bytes)
                    }
                    _ => {}
                }
            }
            let lambda = 1 + announced.max(completed);
            (lambda * i128::from(*expected_arrivals), lambda)
        }
        (GenerationKind::Barrier { arrivals }, _) => match arrivals {
            BarrierArrivals::FullCta => (threads, 1),
            BarrierArrivals::Count(n) => (i128::from(n), 1),
        },
        (GenerationKind::ClusterBarrierPhase, _) => (threads, 1),
        _ => return None,
    };
    let updates = contributions
        .iter()
        .filter_map(|c| {
            let weight = match c.kind {
                ContributionKind::Blocking | ContributionKind::Exited => -lambda,
                ContributionKind::Arrival {
                    count, expect_tx, ..
                } => i128::from(expect_tx) - lambda * i128::from(count),
                ContributionKind::ExpectTx { bytes } => i128::from(bytes),
                ContributionKind::CompleteTx { bytes } => -i128::from(bytes),
                ContributionKind::AsyncCompletion { tx_bytes, .. } => -i128::from(tx_bytes),
                ContributionKind::FenceRelease => return None,
            };
            (weight != 0).then_some(Update {
                event: c.event,
                weight,
            })
        })
        .collect();
    Some(Counter { initial, updates })
}

/// Each counted object's generations in order: an mbarrier's pre-init phase, then its phases
/// by index.
pub fn sequences(graph: &EventGraph) -> Vec<(SyncObjectId, Vec<GenerationId>)> {
    let mut by_object: Vec<Vec<GenerationId>> = vec![Vec::new(); graph.objects().len()];
    for (g, generation) in graph.generations().iter() {
        if is_counted(&graph.object(generation.object).kind) {
            by_object[generation.object.0 as usize].push(g);
        }
    }
    by_object
        .into_iter()
        .enumerate()
        .filter(|(_, gs)| !gs.is_empty())
        .map(|(o, mut gs)| {
            gs.sort_by_key(|&g| {
                let generation = graph.generation(g);
                let pre_init = generation.kind == GenerationKind::MbarrierPreInit;
                (!pre_init, generation.index)
            });
            (SyncObjectId(o as u32), gs)
        })
        .collect()
}
