//! The PTX ISA's rules beyond execution order, as custom checks of the event graph
//! (`revolta_graph::GraphBuilder::add_check`): this module registers every check a PTX run has
//! and labels the recorder's events with the keys it gets back. The graph checks know no PTX
//! rule but these, and nothing here decides one.
//!
//! | Rule                   | Builtin | Scope      | Keys <- events                                               | Registered            |
//! |------------------------|---------|------------|--------------------------------------------------------------|-----------------------|
//! | proxy fence            | THROUGH | address    | write; `fence.proxy.async`; read through the other proxy     | once, per space and direction |
//! | tensor-map fence       | THROUGH | address    | generic write; release; acquire; a TMA's read of its map     | once                  |
//! | TMEM allocation order  | ORDERED | CTA        | `tcgen05.alloc`                                              | once                  |
//! | TMEM allocation permit | BEFORE  | CTA        | `tcgen05.alloc`; `relinquish_alloc_permit`                   | once                  |
//! | TMEM lifetime          | BETWEEN | allocation | `tcgen05.alloc`; accesses of its columns; `tcgen05.dealloc`  | at each `tcgen05.alloc` |
//! | TMEM reallocation      | BEFORE  | allocation | the earlier `tcgen05.dealloc`; the `tcgen05.alloc`           | at each reuse of columns |
//! | barrier lifetime       | BETWEEN | barrier    | `mbarrier.init`; operations on it; `mbarrier.inval`          | at each `mbarrier.init` |
//! | barrier prefix         | PREFIX  | generation | the phase's updates, with their counter deltas               | at each `mbarrier.init` |
//!
//! [`Rules::declare`] registers the once-per-run checks; each other method is the recorder
//! reporting one event (`record.rs` calls it where it records the event), which labels it and,
//! for a new resource, registers that resource's checks.

use std::collections::HashMap;

use revolta_graph::{
    AccessMode, AsyncOpKind, Before, BeforeKeys, Between, BetweenKeys, Delta, End, EventId,
    FenceKind, GenerationId, GraphBuilder, Ordered, OrderedKeys, Placement, Prefix, PrefixKeys,
    Proxy, Scope, Space, SyncObjectId, Through, ThroughKeys,
};

use crate::eval::value::MbarrierId;

const PROXY_FENCE: &str = "proxy fence";
const TENSOR_MAP_FENCE: &str = "tensor-map fence";
const TMEM_ALLOCATION_ORDER: &str = "TMEM allocation order";
const TMEM_ALLOCATION_PERMIT: &str = "TMEM allocation permit";
const TMEM_LIFETIME: &str = "TMEM lifetime";
const TMEM_REALLOCATION: &str = "TMEM reallocation";
const BARRIER_LIFETIME: &str = "barrier lifetime";
const BARRIER_PREFIX: &str = "barrier prefix";

/// Whether the observed completion of an async op is a proxy fence for its effects (the bulk
/// copies, TMA loads and CLC responses of PTX ISA 9.7.9.25.2): its writes need no other.
pub(in crate::eval) fn implies_proxy_fence(kind: AsyncOpKind) -> bool {
    matches!(
        kind,
        AsyncOpKind::BulkCopy | AsyncOpKind::TensorCopy | AsyncOpKind::ClcResponse
    )
}

/// One byte space's proxy-fence checks (PTX ISA 9.7.14.4): a write read through the other
/// proxy needs a `fence.proxy.async` between them, on either side's thread.
#[derive(Debug)]
struct ProxyFences {
    generic_to_async: ThroughKeys,
    async_to_generic: ThroughKeys,
}

impl ProxyFences {
    fn declare(graph: &mut GraphBuilder) -> ProxyFences {
        let mut through = || {
            let fence = Through {
                via: vec![Placement::OnEither],
            };
            graph.add_check(PROXY_FENCE, fence, Scope::Address)
        };
        ProxyFences {
            generic_to_async: through(),
            async_to_generic: through(),
        }
    }
}

/// One `tcgen05.alloc`: its columns, its lifetime check, and the `tcgen05.dealloc` freeing it.
#[derive(Debug)]
struct Allocation {
    col: u16,
    cols: u16,
    lifetime: BetweenKeys,
    freed: Option<EventId>,
}

impl Allocation {
    fn columns(&self) -> (u32, u32) {
        (
            u32::from(self.col),
            u32::from(self.col) + u32::from(self.cols),
        )
    }
}

/// One mbarrier lifetime's checks.
#[derive(Debug)]
struct Barrier {
    lifetime: BetweenKeys,
    prefix: PrefixKeys,
}

/// The checks of one PTX run and the keys the recorder's events are labeled with.
#[derive(Debug)]
pub(in crate::eval) struct Rules {
    global: ProxyFences,
    shared: ProxyFences,
    tensor_map: ThroughKeys,
    allocation_order: OrderedKeys,
    allocation_permit: BeforeKeys,
    /// Every `tcgen05.alloc` so far, in trace order.
    allocations: Vec<Allocation>,
    barriers: HashMap<MbarrierId, Barrier>,
}

impl Rules {
    /// Register the checks a run has from its start.
    pub(in crate::eval) fn declare(graph: &mut GraphBuilder) -> Rules {
        let release_then_acquire = Through {
            via: vec![Placement::OnFirst, Placement::OnSecond],
        };
        Rules {
            global: ProxyFences::declare(graph),
            shared: ProxyFences::declare(graph),
            tensor_map: graph.add_check(TENSOR_MAP_FENCE, release_then_acquire, Scope::Address),
            allocation_order: graph.add_check(TMEM_ALLOCATION_ORDER, Ordered, Scope::Cta),
            allocation_permit: graph.add_check(TMEM_ALLOCATION_PERMIT, Before, Scope::Cta),
            allocations: Vec::new(),
            barriers: HashMap::new(),
        }
    }

    fn proxy_fences(&self, space: Space) -> Option<&ProxyFences> {
        match space {
            Space::Global => Some(&self.global),
            Space::Shared => Some(&self.shared),
            Space::Tensor => None,
        }
    }

    // =====================================================================
    // Memory proxies
    // =====================================================================

    /// `event` accesses bytes of `space` through `proxy`; `fenced` says its op's observed
    /// completion fences it ([`implies_proxy_fence`]).
    pub(in crate::eval) fn byte_access(
        &self,
        graph: &mut GraphBuilder,
        event: EventId,
        (space, proxy, mode): (Space, Proxy, AccessMode),
        fenced: bool,
    ) {
        let Some(fences) = self.proxy_fences(space) else {
            return;
        };
        match (proxy, mode) {
            (Proxy::Generic, AccessMode::Write) => {
                graph.label(event, fences.generic_to_async.first);
                graph.label(event, self.tensor_map.first);
            }
            (Proxy::Generic, AccessMode::Read) => {
                graph.label(event, fences.async_to_generic.second)
            }
            (Proxy::Async, AccessMode::Read) => graph.label(event, fences.generic_to_async.second),
            (Proxy::Async, AccessMode::Write) if !fenced => {
                graph.label(event, fences.async_to_generic.first)
            }
            (Proxy::TensorMap, AccessMode::Read) => graph.label(event, self.tensor_map.second),
            (Proxy::Async | Proxy::TensorMap, AccessMode::Write) => {}
        }
    }

    /// `event` is a fence of `kind`: a `fence.proxy.async` fences the spaces it covers, a
    /// tensor-map release and acquire are the two steps of the tensor-map fence.
    pub(in crate::eval) fn fence(&self, graph: &mut GraphBuilder, event: EventId, kind: FenceKind) {
        match kind {
            FenceKind::ProxyAsync { space } => {
                let covered = [Space::Global, Space::Shared]
                    .into_iter()
                    .filter(|&s| space.is_none_or(|only| only == s));
                for fences in covered.filter_map(|s| self.proxy_fences(s)) {
                    graph.label(event, fences.generic_to_async.via[0]);
                    graph.label(event, fences.async_to_generic.via[0]);
                }
            }
            FenceKind::TensormapRelease => graph.label(event, self.tensor_map.via[0]),
            FenceKind::TensormapAcquire { .. } => graph.label(event, self.tensor_map.via[1]),
            FenceKind::Tcgen05BeforeThreadSync | FenceKind::Tcgen05AfterThreadSync => {}
        }
    }

    // =====================================================================
    // Tensor Memory
    // =====================================================================

    /// The allocations that are the latest of some column of `[col, col + cols)`, latest first.
    fn latest_allocations(&self, (col, cols): (u16, u16)) -> Vec<usize> {
        let mut uncovered = vec![(u32::from(col), u32::from(col) + u32::from(cols))];
        let mut latest = Vec::new();
        for (index, allocation) in self.allocations.iter().enumerate().rev() {
            let (start, end) = allocation.columns();
            if uncovered.iter().any(|&(s, e)| s < end && start < e) {
                latest.push(index);
                let rest = uncovered
                    .iter()
                    .flat_map(|&(s, e)| [(s, e.min(start)), (s.max(end), e)]);
                uncovered = rest.filter(|(s, e)| s < e).collect();
            }
        }
        latest
    }

    /// `event` is a `tcgen05.alloc` of `columns`: a new lifetime, after the deallocation of
    /// the allocations it reuses columns of.
    pub(in crate::eval) fn tmem_alloc(
        &mut self,
        graph: &mut GraphBuilder,
        event: EventId,
        columns: (u16, u16),
    ) {
        graph.label(event, self.allocation_order.member);
        graph.label(event, self.allocation_permit.first);
        let (col, cols) = columns;
        let scope = Scope::Allocation { col, cols };
        let reused = self.latest_allocations(columns).into_iter();
        for freed in reused.filter_map(|index| self.allocations[index].freed) {
            let reallocation = graph.add_check(TMEM_REALLOCATION, Before, scope);
            graph.label(freed, reallocation.first);
            graph.label(event, reallocation.second);
        }
        let end = End::Required;
        let lifetime = graph.add_check(TMEM_LIFETIME, Between { end }, scope);
        graph.label(event, lifetime.start);
        self.allocations.push(Allocation {
            col,
            cols,
            lifetime,
            freed: None,
        });
    }

    /// `event` accesses cells of `columns`: an effect of the latest allocation of each
    /// column, live or not.
    pub(in crate::eval) fn tmem_access(
        &self,
        graph: &mut GraphBuilder,
        event: EventId,
        columns: (u16, u16),
    ) {
        for index in self.latest_allocations(columns) {
            graph.label(event, self.allocations[index].lifetime.effect);
        }
    }

    /// `event` is a `tcgen05.dealloc` of `columns`: the end of the latest allocation of each.
    pub(in crate::eval) fn tmem_dealloc(
        &mut self,
        graph: &mut GraphBuilder,
        event: EventId,
        columns: (u16, u16),
    ) {
        for index in self.latest_allocations(columns) {
            let allocation = &mut self.allocations[index];
            graph.label(event, allocation.lifetime.end);
            allocation.freed.get_or_insert(event);
        }
    }

    /// `event` is a `tcgen05.relinquish_alloc_permit`.
    pub(in crate::eval) fn tmem_relinquish(&self, graph: &mut GraphBuilder, event: EventId) {
        graph.label(event, self.allocation_permit.second);
    }

    // =====================================================================
    // mbarriers
    // =====================================================================

    /// `init` is the `mbarrier.init` of `object`, expecting `arrivals` per phase: a new
    /// lifetime, and a counter whose phases must not complete early.
    pub(in crate::eval) fn mbarrier_init(
        &mut self,
        graph: &mut GraphBuilder,
        id: MbarrierId,
        object: SyncObjectId,
        init: EventId,
        arrivals: u64,
    ) {
        let end = End::Optional;
        let lifetime = graph.add_check(BARRIER_LIFETIME, Between { end }, Scope::Barrier(object));
        graph.label(init, lifetime.start);
        let counter = Prefix { arrivals };
        let prefix = graph.add_check(BARRIER_PREFIX, counter, Scope::Generation(object));
        self.barriers.insert(id, Barrier { lifetime, prefix });
    }

    /// `event` is an operation on mbarrier `id` (an arrival, a wait, a tracked copy's issue).
    pub(in crate::eval) fn mbarrier_use(
        &self,
        graph: &mut GraphBuilder,
        id: MbarrierId,
        event: EventId,
    ) {
        graph.label(event, self.barriers[&id].lifetime.effect);
    }

    /// `event` is the `mbarrier.inval` of `id`.
    pub(in crate::eval) fn mbarrier_inval(
        &self,
        graph: &mut GraphBuilder,
        id: MbarrierId,
        event: EventId,
    ) {
        graph.label(event, self.barriers[&id].lifetime.end);
    }

    /// `event` moves the counter of `id`'s `phase` by `delta`: an `arrive` of `c` is
    /// `(-c, 0)`, an `expect_tx` of `n` bytes `(0, +n)`, an `arrive.expect_tx` `(-c, +n)`, a
    /// `complete_tx` or the completion of an `n`-byte copy `(0, -n)`.
    pub(in crate::eval) fn mbarrier_update(
        &self,
        graph: &mut GraphBuilder,
        id: MbarrierId,
        event: EventId,
        phase: GenerationId,
        delta: Delta,
    ) {
        if delta.arrivals != 0 || delta.bytes != 0 {
            graph.label_update(event, self.barriers[&id].prefix.update, phase, delta);
        }
    }
}
