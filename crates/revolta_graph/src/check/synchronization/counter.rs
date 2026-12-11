//! The counted synchronization objects, which reuse one counter across generations, and the
//! contributions that move it. How far each moves it is the producer's declaration (a `PREFIX`
//! check's deltas), not the graph's.

use crate::{
    ContributionKind, EventGraph, EventId, GenerationId, GenerationKind, SyncObjectId,
    SyncObjectKind,
};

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

/// The events that move generation `g`'s counter, in contribution order: none for an uncounted
/// generation (collectives, group waits, NKI dependencies) or an mbarrier's pre-init phase.
pub fn updates(graph: &EventGraph, g: GenerationId) -> Vec<EventId> {
    let generation = graph.generation(g);
    let counted = matches!(
        generation.kind,
        GenerationKind::MbarrierPhase
            | GenerationKind::Barrier { .. }
            | GenerationKind::ClusterBarrierPhase
    );
    let moves = |kind: ContributionKind| match kind {
        ContributionKind::Blocking | ContributionKind::Exited => true,
        ContributionKind::Arrival {
            count, expect_tx, ..
        } => count != 0 || expect_tx != 0,
        ContributionKind::ExpectTx { bytes } | ContributionKind::CompleteTx { bytes } => bytes != 0,
        ContributionKind::AsyncCompletion { tx_bytes, .. } => tx_bytes != 0,
        ContributionKind::FenceRelease => false,
    };
    let contributions = generation.contributions.iter();
    contributions
        .filter(|c| counted && moves(c.kind))
        .map(|c| c.event)
        .collect()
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
