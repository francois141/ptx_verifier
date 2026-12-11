//! Recording the candidate execution into its event graph (`revolta_graph`). The interpreter
//! calls these at the points where it performs an effect or a synchronization; nothing here
//! feeds back into execution, and no property of the trace is checked.

use std::collections::HashMap;

use revolta_graph::{
    AccessMode, ArrivalOrdering, Assumption, AsyncOpId, AsyncOpKind,
    BarrierArrivals as GraphArrivals, BarrierWait, BlockedOn, BlockedThread, BulkWaitScope,
    CollectiveSide, ContributionKind, Delta, Effect, EventId, FenceKind, Footprint,
    GenerationEvidence, GenerationId, GenerationKind, GroupWait, MbarrierState, MemberOrdering,
    OperandRole, OrdinaryAccess, Parity, ProgramPoint, Proxy, Space, StoredValue, SyncObjectId,
    SyncObjectKind, ThreadIx, Value as Property,
};

use crate::eval::declarations::{TCGEN05_ACCUMULATOR, TCGEN05_OPERAND, TCGEN05_PIPELINE};
use crate::eval::interp::{BarrierArrivals, Interpreter, Status};
use crate::eval::rules::implies_proxy_fence;
use crate::eval::value::{MbarrierId, Value};
use crate::eval::{ThreadId, WARP_SIZE};
use crate::ir::{InstrId, LoweredInstr, MemSpace};

/// Who performs a memory access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::eval) enum AccessOrigin {
    /// The thread's own synchronous access.
    Thread,
    /// An effect of asynchronous operation `op` on its `role` operand, through `proxy`.
    Async {
        op: AsyncOpId,
        proxy: Proxy,
        role: OperandRole,
    },
    /// The deferred application of an effect recorded at issue (a landing `cp.async`).
    Applied,
}

/// A Tensor Memory rectangle: first lane, lanes, first column, columns.
type TmemRectangle = (u32, u32, u32, u32);

/// Which `tcgen05.wait` completes an async Tensor Memory op.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::eval) enum Tcgen05Wait {
    Ld,
    St,
}

/// An mbarrier object's graph identity: one lifetime, the phase before its phase 0, and its
/// phases by index.
#[derive(Debug)]
struct MbarrierRecord {
    object: SyncObjectId,
    pre_init: GenerationId,
    phases: Vec<GenerationId>,
}

/// One warp's collective object and its next instance number.
#[derive(Debug, Clone, Copy)]
struct CollectiveObject {
    object: SyncObjectId,
    next: u32,
}

/// A collective instance whose entry generation is forming.
#[derive(Debug, Clone, Copy)]
struct FormingCollective {
    entry: GenerationId,
    index: u32,
    object: SyncObjectId,
    ordering: MemberOrdering,
}

/// Producer-side graph bookkeeping: the forming generation of every synchronization object the
/// builder does not track and the async ops awaiting a completion association. Execution never
/// reads it.
#[derive(Debug, Default)]
pub(in crate::eval) struct Recording {
    warps: HashMap<u32, CollectiveObject>,
    forming_warp_ops: HashMap<(u32, InstrId, u32), FormingCollective>,
    mbarriers: HashMap<MbarrierId, MbarrierRecord>,
    issued_mmas: HashMap<ThreadId, Vec<AsyncOpId>>,
    /// The accumulator effects of the `tcgen05.mma` being recorded.
    accumulator_effects: Vec<(EventId, AccessMode, TmemRectangle)>,
    /// Each accumulator chain, by its issuing thread and the rectangles its MMAs write.
    accumulator_chains: HashMap<(ThreadId, Vec<TmemRectangle>), i64>,
    tcgen05_pending: HashMap<(u32, Tcgen05Wait), Vec<AsyncOpId>>,
    cluster: Option<ClusterRecord>,
    /// Each thread's latest release fence since its last cluster arrival: the event before it.
    cluster_fences: HashMap<ThreadId, EventId>,
}

/// The cluster barrier's graph identity: its object and its phases by index, the last forming.
#[derive(Debug)]
struct ClusterRecord {
    object: SyncObjectId,
    phases: Vec<GenerationId>,
}

impl Recording {
    /// `t`'s thread fence after event `before` releases what precedes it.
    pub(in crate::eval) fn note_cluster_fence(&mut self, t: ThreadId, before: EventId) {
        self.cluster_fences.insert(t, before);
    }
}

pub(in crate::eval) fn tix(t: ThreadId) -> ThreadIx {
    ThreadIx(t.0)
}

pub(in crate::eval) fn point(pc: InstrId) -> ProgramPoint {
    ProgramPoint(pc.0)
}

/// The graph space of a recorded access; local memory is thread-private and not recorded.
fn graph_space(space: MemSpace) -> Option<Space> {
    match space {
        MemSpace::Global => Some(Space::Global),
        MemSpace::Shared => Some(Space::Shared),
        MemSpace::Local | MemSpace::Param | MemSpace::Const => None,
    }
}

fn stored(value: Value) -> StoredValue {
    match value {
        Value::Scalar(e) => StoredValue::Scalar(e),
        Value::Pair(lo, hi) => StoredValue::Pair(lo, hi),
        Value::Quad(b0, b1, b2, b3) => StoredValue::Quad([b0, b1, b2, b3]),
        Value::Mbarrier(_) => StoredValue::Opaque,
    }
}

fn graph_arrivals(arrivals: BarrierArrivals) -> GraphArrivals {
    match arrivals {
        BarrierArrivals::FullCta => GraphArrivals::FullCta,
        BarrierArrivals::Count(n) => GraphArrivals::Count(n),
    }
}

impl Interpreter<'_> {
    /// Record a byte-addressed memory effect (`value` for writes).
    #[allow(clippy::too_many_arguments)]
    pub(in crate::eval) fn record_mem_access(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        space: MemSpace,
        addr: u64,
        width: u64,
        value: Option<Value>,
        origin: AccessOrigin,
    ) {
        let effect = match value {
            Some(value) => Effect::Write(stored(value)),
            None => Effect::Read,
        };
        self.record_access(t, pc, space, addr, width, effect, origin);
    }

    /// Record `t`'s operation on mbarrier `id`, the 8-byte object at shared address `addr`.
    pub(in crate::eval) fn record_mbarrier_access(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        id: MbarrierId,
        addr: u64,
    ) {
        let (space, effect) = (MemSpace::Shared, Effect::Mbarrier);
        let event = self.record_access(t, pc, space, addr, 8, effect, AccessOrigin::Thread);
        if let Some(event) = event {
            self.rules.mbarrier_use(&mut self.graph, id, event);
        }
    }

    /// Record `t`'s `mbarrier.inval` of `id`, after its write of the object's bytes.
    pub(in crate::eval) fn record_mbarrier_inval(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        id: MbarrierId,
    ) {
        let object = self.rec.mbarriers[&id].object;
        let event = self.graph.object_inval(tix(t), point(pc), object);
        self.rules.mbarrier_inval(&mut self.graph, id, event);
    }

    /// Record `t`'s fence of `kind`.
    pub(in crate::eval) fn record_fence(&mut self, t: ThreadId, pc: InstrId, kind: FenceKind) {
        let event = self.graph.fence(tix(t), point(pc), kind);
        self.rules.fence(&mut self.graph, event, kind);
    }

    /// Record `t`'s write of an object Revolta keeps outside the byte memory (a tensor map)
    /// over its bytes `[addr, addr + width)`.
    pub(in crate::eval) fn record_opaque_write(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        space: MemSpace,
        addr: u64,
        width: u64,
    ) {
        let effect = Effect::Write(StoredValue::Opaque);
        self.record_access(t, pc, space, addr, width, effect, AccessOrigin::Thread);
    }

    #[allow(clippy::too_many_arguments)]
    fn record_access(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        space: MemSpace,
        addr: u64,
        width: u64,
        effect: Effect,
        origin: AccessOrigin,
    ) -> Option<EventId> {
        let space = graph_space(space)?;
        let mode = match effect {
            Effect::Read => AccessMode::Read,
            Effect::Write(_) | Effect::Reduce(_) | Effect::Mbarrier => AccessMode::Write,
        };
        let footprint = Footprint::Bytes {
            addr,
            width: width as u32,
        };
        let access = |proxy, role| OrdinaryAccess {
            space,
            footprint,
            proxy,
            role,
            effect,
        };
        let (event, proxy, fenced) = match origin {
            AccessOrigin::Thread => {
                let access = access(Proxy::Generic, OperandRole::Plain);
                let event = self.graph.ordinary_thread_access(tix(t), point(pc), access);
                (event, Proxy::Generic, false)
            }
            AccessOrigin::Async { op, proxy, role } => {
                let event = self
                    .graph
                    .ordinary_async_effect(op, tix(t), access(proxy, role));
                let fenced = implies_proxy_fence(self.graph.graph_so_far().async_op(op).kind);
                (event, proxy, fenced)
            }
            AccessOrigin::Applied => return None,
        };
        let access = (space, proxy, mode);
        self.rules
            .byte_access(&mut self.graph, event, access, fenced);
        Some(event)
    }

    /// Record one Tensor Memory effect of `op`: lanes `[lane, lane + lanes)` x columns
    /// `[col, col + cols)`, attributed to `t`.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::eval) fn record_tmem_effect(
        &mut self,
        op: AsyncOpId,
        t: ThreadId,
        (mode, role): (AccessMode, OperandRole),
        lane: u32,
        lanes: u32,
        col: u32,
        cols: u32,
    ) {
        let effect = match mode {
            AccessMode::Read => Effect::Read,
            AccessMode::Write => Effect::Write(StoredValue::Opaque),
        };
        let access = OrdinaryAccess {
            space: Space::Tensor,
            footprint: Footprint::Tensor {
                lane: lane as u8,
                lanes: lanes as u8,
                col: col as u16,
                cols: cols as u16,
            },
            proxy: Proxy::Async,
            role,
            effect,
        };
        let event = self.graph.ordinary_async_effect(op, tix(t), access);
        let columns = (col as u16, cols as u16);
        self.rules.tmem_access(&mut self.graph, event, columns);
        self.graph.assume(Assumption::Tcgen05AfterThreadSyncFenced);
        match (self.graph.graph_so_far().async_op(op).kind, role) {
            (AsyncOpKind::Tcgen05Ld | AsyncOpKind::Tcgen05St, _) => {
                let warp = i64::from(t.0 / WARP_SIZE);
                self.graph
                    .annotate(event, TCGEN05_PIPELINE, Property::Int(warp));
            }
            (AsyncOpKind::Tcgen05Mma, OperandRole::Accumulator) => {
                let rectangle = (lane, lanes, col, cols);
                self.rec.accumulator_effects.push((event, mode, rectangle));
            }
            (AsyncOpKind::Tcgen05Mma, _) => {
                let marked = Property::text("tmem");
                self.graph.annotate(event, TCGEN05_OPERAND, marked);
            }
            _ => {}
        }
    }

    /// Record `op`'s effect on the cells `(lane_base + lane, col_base + col)` of `cells`, merging
    /// runs of consecutive columns of one lane into one rectangle.
    pub(in crate::eval) fn record_tmem_cells(
        &mut self,
        op: AsyncOpId,
        t: ThreadId,
        effect: (AccessMode, OperandRole),
        lane_base: u32,
        col_base: u32,
        cells: impl Iterator<Item = (u32, u32)>,
    ) {
        let mut run: Option<(u32, u32, u32)> = None;
        for (lane, col) in cells {
            let (lane, col) = (lane_base + lane, col_base + col);
            run = match run {
                Some((l, c, n)) if l == lane && c + n == col => Some((l, c, n + 1)),
                Some((l, c, n)) => {
                    self.record_tmem_effect(op, t, effect, l, 1, c, n);
                    Some((lane, col, 1))
                }
                None => Some((lane, col, 1)),
            };
        }
        if let Some((l, c, n)) = run {
            self.record_tmem_effect(op, t, effect, l, 1, c, n);
        }
    }

    /// Record `op`'s effect over lanes `lanes` (ascending) x columns `[col, col + cols)`, as
    /// one rectangle per run of consecutive lanes.
    pub(in crate::eval) fn record_tmem_lanes(
        &mut self,
        op: AsyncOpId,
        t: ThreadId,
        effect: (AccessMode, OperandRole),
        lanes: &[u32],
        (col, cols): (u32, u32),
    ) {
        let mut i = 0;
        while i < lanes.len() {
            let start = lanes[i];
            let mut end = i + 1;
            while end < lanes.len() && lanes[end] == lanes[end - 1] + 1 {
                end += 1;
            }
            self.record_tmem_effect(op, t, effect, start, (end - i) as u32, col, cols);
            i = end;
        }
    }

    /// `t` allocates Tensor Memory columns `[col, col + cols)` under the CTA's permit.
    pub(in crate::eval) fn record_tmem_alloc(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        col: u16,
        cols: u16,
    ) {
        let event = self.graph.tmem_alloc(tix(t), point(pc), col, cols);
        self.rules.tmem_alloc(&mut self.graph, event, (col, cols));
    }

    /// `t` frees Tensor Memory columns `[col, col + cols)`.
    pub(in crate::eval) fn record_tmem_dealloc(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        col: u16,
        cols: u16,
    ) {
        let event = self.graph.tmem_dealloc(tix(t), point(pc), col, cols);
        self.rules.tmem_dealloc(&mut self.graph, event, (col, cols));
    }

    /// `t`'s warp gives up the CTA's allocation permit.
    pub(in crate::eval) fn record_tmem_relinquish(&mut self, t: ThreadId, pc: InstrId) {
        let event = self.graph.tmem_relinquish(tix(t), point(pc));
        self.rules.tmem_relinquish(&mut self.graph, event);
    }

    // =====================================================================
    // Named barriers
    // =====================================================================

    /// `t` arrives at named barrier `id`, waiting there for `bar.sync`.
    pub(in crate::eval) fn record_barrier_arrival(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        id: u32,
        arrivals: BarrierArrivals,
        wait: BarrierWait,
    ) {
        let arrivals = graph_arrivals(arrivals);
        self.graph
            .barrier_arrive(tix(t), point(pc), id as u8, arrivals, wait);
    }

    /// Named barrier `id` fires, releasing the threads blocked in it; a full-CTA barrier also
    /// counts every exited thread.
    pub(in crate::eval) fn record_barrier_fire(&mut self, id: u32) {
        self.graph.barrier_fire(id as u8);
    }

    // =====================================================================
    // Warp collectives
    // =====================================================================

    /// `t` arrives at the warp op at `pc` over `mask`.
    pub(in crate::eval) fn record_warp_op_arrival(&mut self, t: ThreadId, pc: InstrId, mask: u32) {
        let warp = t.0 / WARP_SIZE;
        let key = (warp, pc, mask);
        let forming = match self.rec.forming_warp_ops.get(&key) {
            Some(&f) => f,
            None => {
                let collective = self
                    .rec
                    .warps
                    .entry(warp)
                    .or_insert_with(|| CollectiveObject {
                        object: self
                            .graph
                            .sync_object(SyncObjectKind::WarpCollective { warp }),
                        next: 0,
                    });
                let index = collective.next;
                collective.next += 1;
                let object = collective.object;
                let ordering = match self.program.instruction(pc) {
                    Some(LoweredInstr::BarWarpSync { .. }) => MemberOrdering::Synchronizing,
                    _ => MemberOrdering::ExecutionOnly,
                };
                let entry = self.graph.open_generation(
                    object,
                    index,
                    GenerationKind::Collective {
                        pc: point(pc),
                        mask,
                        side: CollectiveSide::Entry,
                        ordering,
                    },
                );
                let f = FormingCollective {
                    entry,
                    index,
                    object,
                    ordering,
                };
                self.rec.forming_warp_ops.insert(key, f);
                f
            }
        };
        self.graph
            .contribute(tix(t), point(pc), forming.entry, ContributionKind::Blocking);
    }

    /// A collective fires: its entry completes (exited `lanes` counted), its live `members`
    /// resume into the op, and its exit generation opens for the op's completions.
    fn record_collective_entry(
        &mut self,
        forming: FormingCollective,
        (pc, mask): (InstrId, u32),
        members: &[ThreadId],
        lanes: impl Iterator<Item = u32>,
    ) -> GenerationId {
        self.graph
            .contribute_exited_threads(forming.entry, lanes.map(ThreadIx));
        self.graph
            .complete_generation(forming.entry, GenerationEvidence::default());
        for &m in members {
            self.graph.resume(tix(m), point(pc), forming.entry);
        }
        self.graph.open_generation(
            forming.object,
            forming.index,
            GenerationKind::Collective {
                pc: point(pc),
                mask,
                side: CollectiveSide::Exit,
                ordering: forming.ordering,
            },
        )
    }

    /// The warp op at `pc` over `mask` fires for its live `members`; returns its exit
    /// generation.
    pub(in crate::eval) fn record_warp_op_entry(
        &mut self,
        pc: InstrId,
        mask: u32,
        members: &[ThreadId],
    ) -> GenerationId {
        let warp = members[0].0 / WARP_SIZE;
        let forming = self
            .rec
            .forming_warp_ops
            .remove(&(warp, pc, mask))
            .expect("a firing warp op was arrived at");
        let (base, n_threads) = (warp * WARP_SIZE, self.n_threads);
        // Lanes past the CTA's last thread are no graph threads: they never ran, so never
        // exited either.
        let lanes = (0..WARP_SIZE)
            .filter(move |lane| mask & (1 << lane) != 0)
            .map(move |lane| base + lane)
            .filter(move |&tid| tid < n_threads);
        self.record_collective_entry(forming, (pc, mask), members, lanes)
    }

    /// The op's live `members` leave through its `exit` generation.
    pub(in crate::eval) fn record_collective_exit(
        &mut self,
        exit: GenerationId,
        pc: InstrId,
        members: &[ThreadId],
    ) {
        for &m in members {
            self.graph
                .contribute(tix(m), point(pc), exit, ContributionKind::Blocking);
        }
        self.graph
            .complete_generation(exit, GenerationEvidence::default());
        for &m in members {
            self.graph.resume(tix(m), point(pc), exit);
        }
    }

    // =====================================================================
    // mbarriers
    // =====================================================================

    /// `mbarrier.init` created object `id` at `addr`: a new lifetime, its pre-init phase
    /// complete and phase 0 forming.
    pub(in crate::eval) fn record_mbarrier_init(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        id: MbarrierId,
        addr: u64,
        expected_arrivals: u64,
    ) {
        let object = self.graph.sync_object(SyncObjectKind::Mbarrier {
            addr,
            expected_arrivals,
        });
        let init = self.graph.object_init(tix(t), point(pc), object);
        self.rules
            .mbarrier_init(&mut self.graph, id, object, init, expected_arrivals);
        let pre_init = self
            .graph
            .open_generation(object, 0, GenerationKind::MbarrierPreInit);
        self.graph
            .complete_generation(pre_init, GenerationEvidence::default());
        let phase0 = self
            .graph
            .open_generation(object, 0, GenerationKind::MbarrierPhase);
        self.rec.mbarriers.insert(
            id,
            MbarrierRecord {
                object,
                pre_init,
                phases: vec![phase0],
            },
        );
    }

    /// The forming phase of mbarrier `id`.
    pub(in crate::eval) fn forming_phase(&self, id: MbarrierId) -> GenerationId {
        *self.rec.mbarriers[&id]
            .phases
            .last()
            .expect("an mbarrier always has a forming phase")
    }

    /// After an arrival or transaction update on `id`, close every phase the table completed
    /// since `phases_before` and open the next one.
    pub(in crate::eval) fn record_mbarrier_progress(&mut self, id: MbarrierId, phases_before: u64) {
        let now = self.mbarriers.completed_phases(id);
        for _ in phases_before..now {
            let record = &self.rec.mbarriers[&id];
            let (object, forming) = (record.object, *record.phases.last().unwrap());
            let index = record.phases.len() as u32;
            let pending_tx = self.mbarriers.pending_tx(id);
            self.graph.complete_generation(
                forming,
                GenerationEvidence {
                    surplus_arrivals: 0,
                    pending_tx,
                },
            );
            let next = self
                .graph
                .open_generation(object, index, GenerationKind::MbarrierPhase);
            self.rec.mbarriers.get_mut(&id).unwrap().phases.push(next);
        }
    }

    /// `t` arrives on `id` with `count` arrivals and `expect_tx` expected bytes, releasing what
    /// `ordering` says.
    pub(in crate::eval) fn record_mbarrier_arrival(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        id: MbarrierId,
        (count, expect_tx): (u64, u64),
        ordering: ArrivalOrdering,
    ) {
        let phase = self.forming_phase(id);
        let arrival = ContributionKind::Arrival {
            count,
            expect_tx,
            ordering,
        };
        let delta = Delta {
            arrivals: -(count as i64),
            bytes: expect_tx as i64,
        };
        self.record_mbarrier_update(t, pc, id, phase, arrival, delta);
    }

    /// `t` updates the counter of `id`'s forming `phase` by `delta`.
    fn record_mbarrier_update(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        id: MbarrierId,
        phase: GenerationId,
        kind: ContributionKind,
        delta: Delta,
    ) {
        let event = self.graph.contribute(tix(t), point(pc), phase, kind);
        self.rules
            .mbarrier_update(&mut self.graph, id, event, phase, delta);
    }

    /// `t`'s `mbarrier.expect_tx` of `bytes`: an announcement without an arrival.
    pub(in crate::eval) fn record_mbarrier_expect_tx(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        id: MbarrierId,
        bytes: u64,
    ) {
        let phase = self.forming_phase(id);
        let delta = Delta {
            arrivals: 0,
            bytes: bytes as i64,
        };
        self.record_mbarrier_update(
            t,
            pc,
            id,
            phase,
            ContributionKind::ExpectTx { bytes },
            delta,
        );
    }

    /// `t`'s explicit `mbarrier.complete_tx` of `bytes`.
    pub(in crate::eval) fn record_mbarrier_complete_tx(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        id: MbarrierId,
        bytes: u64,
    ) {
        let phase = self.forming_phase(id);
        let delta = Delta {
            arrivals: 0,
            bytes: -(bytes as i64),
        };
        self.record_mbarrier_update(
            t,
            pc,
            id,
            phase,
            ContributionKind::CompleteTx { bytes },
            delta,
        );
    }

    /// `t` starts waiting on `id` for parity `phase_parity`.
    pub(in crate::eval) fn record_mbarrier_wait(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        id: MbarrierId,
        phase_parity: bool,
    ) {
        let object = self.rec.mbarriers[&id].object;
        let parity = if phase_parity {
            Parity::Odd
        } else {
            Parity::Even
        };
        self.graph.wait_start(tix(t), point(pc), object, parity);
    }

    /// `t`'s wait on `id` returns, bound to the latest completed phase (the pre-init phase
    /// before phase 0 completes); ops that phase tracks are thereby observed.
    pub(in crate::eval) fn record_mbarrier_wake(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        id: MbarrierId,
    ) {
        let record = &self.rec.mbarriers[&id];
        let phase = match self.mbarriers.completed_phases(id) {
            0 => record.pre_init,
            completed => record.phases[completed as usize - 1],
        };
        self.graph.resume(tix(t), point(pc), phase);
    }

    // =====================================================================
    // Cluster barrier
    // =====================================================================

    /// The cluster barrier's forming phase, creating the object on first use.
    fn forming_cluster_phase(&mut self) -> GenerationId {
        if self.rec.cluster.is_none() {
            let object = self.graph.sync_object(SyncObjectKind::ClusterBarrier);
            let phase0 = self
                .graph
                .open_generation(object, 0, GenerationKind::ClusterBarrierPhase);
            self.rec.cluster = Some(ClusterRecord {
                object,
                phases: vec![phase0],
            });
        }
        let record = self.rec.cluster.as_ref().expect("created above");
        *record.phases.last().expect("a forming phase")
    }

    /// `t` arrives at the cluster barrier, releasing what `ordering` says; a relaxed arrival
    /// also releases what precedes `t`'s latest release fence since its last arrival.
    pub(in crate::eval) fn record_cluster_arrival(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        ordering: ArrivalOrdering,
    ) {
        let phase = self.forming_cluster_phase();
        let fence = self.rec.cluster_fences.remove(&t);
        if let (ArrivalOrdering::Relaxed, Some(before)) = (ordering, fence) {
            self.graph.contribute_fence_release(phase, before);
        }
        let arrival = ContributionKind::Arrival {
            count: 1,
            expect_tx: 0,
            ordering,
        };
        self.graph.contribute(tix(t), point(pc), phase, arrival);
    }

    /// The forming phase completes, `exited` (exited threads that did not arrive) counted as
    /// arrived, and the next one opens.
    pub(in crate::eval) fn record_cluster_phase_complete(&mut self, exited: &[ThreadId]) {
        let phase = self.forming_cluster_phase();
        self.graph
            .contribute_exited_threads(phase, exited.iter().map(|&t| tix(t)));
        self.graph
            .complete_generation(phase, GenerationEvidence::default());
        let record = self.rec.cluster.as_mut().expect("a forming phase exists");
        let index = record.phases.len() as u32;
        let next =
            self.graph
                .open_generation(record.object, index, GenerationKind::ClusterBarrierPhase);
        record.phases.push(next);
    }

    /// `t`'s `barrier.cluster.wait` returns, released by completed `phase`.
    pub(in crate::eval) fn record_cluster_wake(&mut self, t: ThreadId, pc: InstrId, phase: u64) {
        let record = self
            .rec
            .cluster
            .as_ref()
            .expect("a waited phase was arrived at");
        let generation = record.phases[phase as usize];
        self.graph.resume(tix(t), point(pc), generation);
    }

    /// The blocked-thread record of `t` for a stuck terminal state.
    pub(in crate::eval) fn blocked_record(&self, t: ThreadId) -> BlockedThread {
        let state = &self.threads[t];
        let on = match state.status {
            Status::AtBarrier { id, .. } => BlockedOn::Barrier {
                generation: self
                    .graph
                    .forming_barrier(id as u8)
                    .expect("a blocked thread's barrier is forming"),
            },
            Status::AtWarpOp { mask } => {
                let warp = t.0 / WARP_SIZE;
                let forming = self.rec.forming_warp_ops[&(warp, state.pc, mask)];
                let base = warp * WARP_SIZE;
                let missing = (0..WARP_SIZE)
                    .filter(|lane| mask & (1 << lane) != 0)
                    .map(|lane| ThreadId(base + lane))
                    .filter(|&m| {
                        (m.0 as usize) < self.threads.len()
                            && !matches!(self.threads[m].status, Status::Exited)
                            && !(self.threads[m].status == state.status
                                && self.threads[m].pc == state.pc)
                    })
                    .map(tix)
                    .collect();
                BlockedOn::Collective {
                    generation: forming.entry,
                    missing,
                }
            }
            Status::AtClusterBarrier { phase } => BlockedOn::Barrier {
                generation: self
                    .rec
                    .cluster
                    .as_ref()
                    .expect("an arrived cluster barrier")
                    .phases[phase as usize],
            },
            Status::AtMbarrier { id, phase_parity } => {
                let (completed_phases, arrived, expected, pending_tx) =
                    self.mbarriers.forming_state(id);
                BlockedOn::Mbarrier {
                    object: self.rec.mbarriers[&id].object,
                    parity: if phase_parity {
                        Parity::Odd
                    } else {
                        Parity::Even
                    },
                    state: MbarrierState {
                        completed_phases: completed_phases as u32,
                        arrived,
                        expected,
                        pending_tx,
                    },
                }
            }
            Status::Ready | Status::Exited => unreachable!("only blocked threads are recorded"),
        };
        BlockedThread {
            thread: tix(t),
            pc: point(state.pc),
            on,
        }
    }

    // =====================================================================
    // Asynchronous operations
    // =====================================================================

    pub(in crate::eval) fn record_async_issue(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        kind: AsyncOpKind,
    ) -> AsyncOpId {
        self.graph.async_issue(tix(t), point(pc), kind)
    }

    /// `op`'s completion counts `tx_bytes` on mbarrier `id`'s forming phase.
    pub(in crate::eval) fn record_tracked_by_mbarrier(
        &mut self,
        op: AsyncOpId,
        id: MbarrierId,
        tx_bytes: u64,
    ) {
        let phase = self.forming_phase(id);
        self.graph.track(op, phase, tx_bytes);
        let completion = self.graph.async_complete(op);
        let delta = Delta {
            arrivals: 0,
            bytes: -(tx_bytes as i64),
        };
        self.rules
            .mbarrier_update(&mut self.graph, id, completion, phase, delta);
    }

    /// A new `tcgen05.mma` (or `.cp`) of `t`: every later commit of `t` tracks it, even once
    /// some thread observed it complete (PTX ISA 9.7.16.12.1: a commit tracks "all the prior
    /// asynchronous tcgen05 operations ... initiated by the executing thread").
    pub(in crate::eval) fn record_mma_issued(&mut self, t: ThreadId, op: AsyncOpId) {
        self.rec.issued_mmas.entry(t).or_default().push(op);
        let effects = std::mem::take(&mut self.rec.accumulator_effects);
        let mut written: Vec<TmemRectangle> = effects
            .iter()
            .filter(|(_, mode, _)| *mode == AccessMode::Write)
            .map(|(_, _, rectangle)| *rectangle)
            .collect();
        if written.is_empty() {
            return;
        }
        written.sort_unstable();
        let next = self.rec.accumulator_chains.len() as i64;
        let chain = *self
            .rec
            .accumulator_chains
            .entry((t, written))
            .or_insert(next);
        for (event, _, _) in effects {
            self.graph
                .annotate(event, TCGEN05_ACCUMULATOR, Property::Int(chain));
        }
    }

    /// `tcgen05.commit` by `t` on `id`: the phase forming now tracks every MMA `t` issued.
    pub(in crate::eval) fn record_mma_commit(&mut self, t: ThreadId, id: MbarrierId) {
        let phase = self.forming_phase(id);
        let ops = self.rec.issued_mmas.get(&t).cloned().unwrap_or_default();
        for op in ops {
            self.graph.track(op, phase, 0);
        }
    }

    /// A `tcgen05.ld`/`.st` of `warp` awaits that warp's matching `tcgen05.wait`.
    pub(in crate::eval) fn record_tcgen05_pending(
        &mut self,
        warp: u32,
        wait: Tcgen05Wait,
        op: AsyncOpId,
    ) {
        self.rec
            .tcgen05_pending
            .entry((warp, wait))
            .or_default()
            .push(op);
    }

    /// `warp`'s `tcgen05.wait` completes its pending ops of that kind into `exit`.
    pub(in crate::eval) fn record_tcgen05_wait(
        &mut self,
        warp: u32,
        wait: Tcgen05Wait,
        exit: GenerationId,
    ) {
        let ops = self
            .rec
            .tcgen05_pending
            .remove(&(warp, wait))
            .unwrap_or_default();
        for op in ops {
            self.graph.track(op, exit, 0);
        }
    }

    /// `t`'s `cp.async.wait_group` keeping `keep_pending` groups completed `ops`.
    pub(in crate::eval) fn record_group_wait(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        keep_pending: u32,
        ops: &[AsyncOpId],
    ) {
        let wait = GroupWait::Async { keep_pending };
        self.graph.group_wait(tix(t), point(pc), wait, ops);
    }

    /// `t`'s `cp.async.bulk.wait_group{.read}` keeping `keep_pending` groups completed `ops`.
    pub(in crate::eval) fn record_bulk_group_wait(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        keep_pending: u32,
        scope: BulkWaitScope,
        ops: &[AsyncOpId],
    ) {
        let wait = GroupWait::Bulk {
            keep_pending,
            scope,
        };
        self.graph.group_wait(tix(t), point(pc), wait, ops);
    }

    pub(in crate::eval) fn record_exit(&mut self, t: ThreadId, pc: InstrId) -> EventId {
        self.graph.exit(tix(t), point(pc))
    }
}
