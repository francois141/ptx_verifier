//! The graph's node, edge and metadata types.

use volta_expr::symbolic_full::ExprId;

use crate::ids::{
    AccessId, AsyncOpId, EventId, GenerationId, ProgramPoint, SyncObjectId, ThreadIx, ValueId,
};

// =========================================================================
// Events
// =========================================================================

/// Where an event happens. Only `Thread` events are in a program order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExecContext {
    /// Issued by (or performed synchronously for) this thread, in its program order.
    Thread(ThreadIx),
    /// An effect or the completion of an asynchronous operation.
    Async(AsyncOpId),
    /// A synchronization generation's completion.
    Generation(GenerationId),
}

/// One event of the candidate trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    pub ctx: ExecContext,
    pub kind: EventKind,
    /// The instruction the event belongs to; `None` for generation completions.
    pub pc: Option<ProgramPoint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    /// A memory effect: synchronous in a `Thread` context, an async op's in an `Async` one.
    Access(AccessId),
    /// The thread contributes to a generation; how is the generation's [`Contribution`].
    Contribute(GenerationId),
    /// The thread starts a wait on an mbarrier phase of parity `parity`, contributing nothing.
    WaitStart {
        object: SyncObjectId,
        parity: Parity,
    },
    /// The thread is released by a completed generation.
    Resume(GenerationId),
    /// A generation completes (a `Generation` context).
    GenerationComplete(GenerationId),
    /// The thread issues an asynchronous operation; the op's effects are `Async` events.
    AsyncIssue(AsyncOpId),
    /// An asynchronous operation completes (an `Async` context).
    AsyncComplete(AsyncOpId),
    /// The thread seals its uncommitted ops of `family` into a new group (`commit_group`).
    GroupCommit(GroupFamily),
    Fence(FenceKind),
    /// A synchronization object's lifetime begins (`mbarrier.init`).
    ObjectInit(SyncObjectId),
    /// A synchronization object's lifetime ends (`mbarrier.inval`).
    ObjectInval(SyncObjectId),
    /// Tensor Memory columns `[start_col, start_col + num_cols)` become allocated.
    TmemAlloc {
        start_col: u16,
        num_cols: u16,
    },
    /// Tensor Memory columns `[start_col, start_col + num_cols)` are freed.
    TmemDealloc {
        start_col: u16,
        num_cols: u16,
    },
    /// The CTA gives up its right to allocate Tensor Memory (`tcgen05.relinquish_alloc_permit`).
    TmemRelinquish,
    /// The thread exits; nothing follows it in its program order.
    Exit,
}

/// The commit-group mechanism a `GroupCommit` belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GroupFamily {
    /// `cp.async.commit_group`, waited on by `cp.async.wait_group`.
    CpAsync,
    /// `wgmma.commit_group`, waited on by `wgmma.wait_group`.
    Wgmma,
    /// `cp.async.bulk.commit_group`, waited on by `cp.async.bulk.wait_group`.
    Bulk,
}

/// An mbarrier phase parity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Parity {
    Even,
    Odd,
}

impl Parity {
    pub fn of_phase(index: u32) -> Parity {
        if index.is_multiple_of(2) {
            Parity::Even
        } else {
            Parity::Odd
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FenceKind {
    /// `fence.proxy.async`: a generic/async proxy fence over `space` (`None` = every space).
    ProxyAsync { space: Option<Space> },
    /// `tcgen05.fence::before_thread_sync`: the thread's prior async `tcgen05` ops, before its
    /// next thread synchronization.
    Tcgen05BeforeThreadSync,
    /// `tcgen05.fence::after_thread_sync`: the thread's prior thread synchronization, before its
    /// later async `tcgen05` ops.
    Tcgen05AfterThreadSync,
    /// `fence.proxy.tensormap::generic.release`, or the release `tensormap.cp_fenceproxy` ends
    /// with: the thread's prior generic-proxy writes, before an acquire ordered after it.
    TensormapRelease,
    /// `fence.proxy.tensormap::generic.acquire [addr], 128`: a release ordered before it, before
    /// the thread's later tensor-map-proxy reads of the tensor map at global `addr`.
    TensormapAcquire { addr: u64 },
}

// =========================================================================
// Memory effects
// =========================================================================

/// A memory space with cross-thread effects (local memory is thread-private).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Space {
    Global,
    Shared,
    /// Tensor Memory, addressed by (lane, column) cells of 32 bits.
    Tensor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccessMode {
    Read,
    Write,
}

/// The memory-model kind of an effect. The PTX analysis records `Ordinary`, `Mbarrier` and, for
/// a relaxed `atom.add`/`red.add`, `Reduction(Add)`, rejecting other atomics; the AMD analysis
/// records `Ordinary` and `Mbarrier`. Checkers must not apply non-atomic rules to `Atomic`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrderingKind {
    Ordinary,
    Atomic,
    /// A read-modify-write folding a value into its footprint with `op`, which the hardware or
    /// compiler performs one at a time: two reductions with one `op` commute, so their order
    /// does not matter. It is a write for every other effect.
    Reduction(ReductionOp),
    /// An mbarrier operation's read-modify-write of its 8-byte object (`arrive`, `expect_tx`,
    /// `complete_tx`, a wait, a commit's or copy's reference to it): the hardware performs
    /// two of them atomically, so they commute, but each is a write for every ordinary effect,
    /// which orders the object's `init` and `inval` and any reuse of its bytes.
    Mbarrier,
}

/// The associative and commutative operation of a reduction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReductionOp {
    Add,
    Multiply,
    Maximum,
}

impl ReductionOp {
    pub fn name(self) -> &'static str {
        match self {
            ReductionOp::Add => "add",
            ReductionOp::Multiply => "multiply",
            ReductionOp::Maximum => "maximum",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Proxy {
    Generic,
    Async,
    /// The tensor-map proxy, through which `cp.async.bulk.tensor` reads its tensor map.
    TensorMap,
}

/// The canonical physical locations an effect touches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Footprint {
    /// Bytes `[addr, addr + width)` of a byte-addressed space; never wraps.
    Bytes { addr: u64, width: u32 },
    /// Tensor Memory lanes `[lane, lane + lanes)` x columns `[col, col + cols)`.
    Tensor {
        lane: u8,
        lanes: u8,
        col: u16,
        cols: u16,
    },
}

impl Footprint {
    /// Whether two footprints share a location (callers compare effects of one space).
    pub fn overlaps(&self, other: &Footprint) -> bool {
        match (*self, *other) {
            (Footprint::Bytes { addr: a, width: aw }, Footprint::Bytes { addr: b, width: bw }) => {
                let (a, b) = (u128::from(a), u128::from(b));
                a < b + u128::from(bw) && b < a + u128::from(aw)
            }
            (
                Footprint::Tensor {
                    lane: al,
                    lanes: an,
                    col: ac,
                    cols: acn,
                },
                Footprint::Tensor {
                    lane: bl,
                    lanes: bn,
                    col: bc,
                    cols: bcn,
                },
            ) => {
                let lanes = u32::from(al) < u32::from(bl) + u32::from(bn)
                    && u32::from(bl) < u32::from(al) + u32::from(an);
                let cols = u32::from(ac) < u32::from(bc) + u32::from(bcn)
                    && u32::from(bc) < u32::from(ac) + u32::from(acn);
                lanes && cols
            }
            _ => false,
        }
    }
}

/// Which operand of its instruction an effect is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OperandRole {
    /// The memory operand of an ordinary load/store or warp-cooperative access.
    Plain,
    /// An async copy's source read.
    Source,
    /// An async copy's destination write.
    Destination,
    /// A matrix-multiply `A` operand read (shared memory or Tensor Memory).
    MmaA,
    /// A matrix-multiply `B` operand read.
    MmaB,
    /// A matrix-multiply accumulator (`D`) read or write in Tensor Memory.
    Accumulator,
    /// A block-scaled matrix multiply's `scale_A` read in Tensor Memory.
    MmaScaleA,
    /// A block-scaled matrix multiply's `scale_B` read in Tensor Memory.
    MmaScaleB,
    /// The Tensor Memory cells of a `tcgen05.ld`/`.st`.
    TmemData,
    /// The 128-byte tensor map a `cp.async.bulk.tensor` reads.
    TensorMap,
}

/// A value stored by a write, as expressions of the producer's arena.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoredValue {
    Scalar(ExprId),
    /// Two packed lanes (low first).
    Pair(ExprId, ExprId),
    /// Four packed byte lanes (lowest first).
    Quad([ExprId; 4]),
    /// A value without an expression form (e.g. an mbarrier handle).
    Opaque,
}

/// One memory effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemAccess {
    pub space: Space,
    pub mode: AccessMode,
    pub ordering: OrderingKind,
    pub proxy: Proxy,
    pub footprint: Footprint,
    pub role: OperandRole,
    /// The thread the effect is attributed to: the issuer, or the lane a collective op
    /// performs it for.
    pub attributed: ThreadIx,
    /// The stored value, for writes.
    pub value: Option<ValueId>,
}

// =========================================================================
// Synchronization objects and generations
// =========================================================================

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SyncObjectKind {
    /// One of the CTA's hardware named barriers (`bar.sync`, `bar.arrive`); an AMD
    /// workgroup's one `s_barrier` is barrier 0.
    NamedBarrier { id: u8 },
    /// One lifetime (`init` to `inval`) of an mbarrier object at a shared address; a
    /// re-initialization is a new object.
    Mbarrier { addr: u64, expected_arrivals: u64 },
    /// The warp-cooperative op instances of one warp.
    WarpCollective { warp: u32 },
    /// The warpgroup-cooperative op instances (`wgmma.mma_async`) of one warpgroup.
    WarpgroupCollective { warpgroup: u32 },
    /// One thread's `cp.async.wait_group` completions; an AMD wave's `s_waitcnt lgkmcnt`
    /// completions of its DS instructions.
    AsyncGroupWait { thread: ThreadIx },
    /// One thread's `cp.async.bulk.wait_group` completions.
    BulkGroupWait { thread: ThreadIx },
    /// The completion of `producer`, an NKI instruction, that the instructions ordered after
    /// it wait for (the semaphore the Neuron compiler would signal).
    Dependency { producer: ThreadIx },
    /// The cluster barrier (`barrier.cluster.arrive`/`wait`) of a one-CTA cluster: every CTA
    /// thread arrives once per phase, so a thread's k-th arrival is phase k by construction.
    ClusterBarrier,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncObject {
    pub kind: SyncObjectKind,
    pub init: Option<EventId>,
    pub inval: Option<EventId>,
}

/// How many arrivals complete a named barrier's generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BarrierArrivals {
    /// Every live thread of the CTA (`bar.sync a`); exited threads count as arrived.
    FullCta,
    /// Exactly this many threads (`bar.sync a, b`, `bar.arrive a, b`).
    Count(u32),
}

/// Which end of a collective instance a generation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CollectiveSide {
    /// Members arrive before the op's effects.
    Entry,
    /// Members leave after the op's effects.
    Exit,
}

/// Whether a collective orders its members' memory effects with each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemberOrdering {
    /// `bar.warp.sync`, which "guarantee[s] memory ordering among threads participating in
    /// barrier" (PTX ISA 9.7.15.2): each member's contribution joins.
    Synchronizing,
    /// Every other collective (`shfl.sync`, `elect.sync`, `ldmatrix`, ...): the members only
    /// wait for each other, so their contributions order execution but no memory.
    ExecutionOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenerationKind {
    Barrier {
        arrivals: BarrierArrivals,
    },
    /// The phase whose index is the generation's `index`.
    MbarrierPhase,
    /// The phase before an mbarrier's phase 0, at index 0: complete at init, with no
    /// contributions. An odd-parity wait on a fresh object returns through it, the PTX ISA's
    /// "immediately preceding phase".
    MbarrierPreInit,
    /// One side of a collective instance over the `mask` lanes, at `pc`.
    Collective {
        pc: ProgramPoint,
        mask: u32,
        side: CollectiveSide,
        ordering: MemberOrdering,
    },
    /// A `cp.async.wait_group n` (or `wait_all`, `n = 0`) completing the groups past `n`; an
    /// AMD `s_waitcnt lgkmcnt(n)` completing the DS instructions past its `n` most recent.
    AsyncGroupWait {
        keep_pending: u32,
    },
    /// A `cp.async.bulk.wait_group{.read} n` completing the bulk groups past `n`.
    BulkGroupWait {
        keep_pending: u32,
        scope: BulkWaitScope,
    },
    /// A `Dependency` object's one generation: its producer's release, which every
    /// instruction ordered after the producer resumes from.
    Dependency,
    /// A phase of the cluster barrier, complete once every non-exited thread arrived; its
    /// releases are the `barrier.cluster.wait`s that observed it.
    ClusterBarrierPhase,
}

/// What a `cp.async.bulk.wait_group` waits for: with `.read`, only that the
/// groups' source reads are done (PTX ISA 9.7.9.25.4.3), not their writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BulkWaitScope {
    SourceReads,
    Complete,
}

/// How a contribution takes part in its generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContributionKind {
    /// The thread waits at this generation until it completes (`bar.sync`, a collective).
    Blocking,
    /// A non-blocking arrival of `count` (`bar.arrive`, `mbarrier.arrive`,
    /// `cp.async.mbarrier.arrive`, `tcgen05.commit`), raising the expected transaction bytes by
    /// `expect_tx`.
    Arrival {
        count: u64,
        expect_tx: u64,
        ordering: ArrivalOrdering,
    },
    /// An exited thread (its `Exit` event), counted as arrived.
    Exited,
    /// An asynchronous operation's completion (its `AsyncComplete` event), with the
    /// transaction bytes it completes on an mbarrier.
    AsyncCompletion { op: AsyncOpId, tx_bytes: u64 },
    /// An `mbarrier.complete_tx` of `bytes`: `.relaxed`, so it orders nothing.
    CompleteTx { bytes: u64 },
    /// An `mbarrier.expect_tx` of `bytes`, an announcement with no arrival: `.relaxed`, so it
    /// orders nothing.
    ExpectTx { bytes: u64 },
    /// The release a thread fence performs through a later `.relaxed` arrival (PTX ISA
    /// 9.7.13.3's `fence; barrier.cluster.arrive.relaxed`): its event is the thread's last one
    /// before the fence, so it releases exactly what precedes the fence. Counts no arrival.
    FenceRelease,
}

/// What an arrival releases of the thread it is attributed to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArrivalOrdering {
    /// The thread's own arrive (`bar.arrive`, `mbarrier.arrive`): a release of everything
    /// before it in the thread's program order.
    Release,
    /// An arrive-on the system performs once the thread's tracked async operations complete
    /// (`cp.async.mbarrier.arrive`, `tcgen05.commit`): ordered with those operations' accesses
    /// alone (PTX ISA, asynchronous operations), so it releases nothing else of the thread.
    AsyncTracked,
    /// `barrier.cluster.arrive.relaxed`: execution order only, "no memory ordering and
    /// visibility guarantees" for the thread's earlier accesses (PTX ISA 9.7.13.3).
    Relaxed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contribution {
    pub event: EventId,
    pub kind: ContributionKind,
}

/// What the producer observed when a generation completed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GenerationEvidence {
    /// Named barriers: arrivals beyond the count present when the generation fired.
    pub surplus_arrivals: u32,
    /// mbarrier phases: net outstanding transaction bytes at completion.
    pub pending_tx: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generation {
    pub object: SyncObjectId,
    /// The logical generation number within the object, from 0.
    pub index: u32,
    pub kind: GenerationKind,
    pub contributions: Vec<Contribution>,
    /// `Resume` events of the threads it released.
    pub releases: Vec<EventId>,
    pub completion: Option<EventId>,
    pub evidence: GenerationEvidence,
}

// =========================================================================
// Asynchronous operations
// =========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AsyncOpKind {
    /// `cp.async` (global to shared), completed by `wait_group` or `cp.async.mbarrier.arrive`.
    CpAsync,
    /// `cp.async.bulk` (global to shared), completed on an mbarrier.
    BulkCopy,
    /// `cp.async.bulk.tensor` (TMA), completed on an mbarrier.
    TensorCopy,
    /// A TMA store's (`cp.async.bulk.tensor` shared to global) shared-memory
    /// reads, completed by any `cp.async.bulk.wait_group` of its bulk group.
    TensorStoreRead,
    /// The same TMA store's global writes, completed only by a
    /// `cp.async.bulk.wait_group` without `.read`.
    TensorStoreWrite,
    /// A `clusterlaunchcontrol.try_cancel` response write, completed on an mbarrier.
    ClcResponse,
    /// `tcgen05.mma`, tracked by later `tcgen05.commit`s of its issuer.
    Tcgen05Mma,
    /// `tcgen05.cp` (shared memory to Tensor Memory), tracked like `tcgen05.mma`.
    Tcgen05Cp,
    /// `tcgen05.ld`, completed by the warp's `tcgen05.wait::ld`.
    Tcgen05Ld,
    /// `tcgen05.st`, completed by the warp's `tcgen05.wait::st`.
    Tcgen05St,
    /// One member's share of a `wgmma.mma_async`; `instance` names the warpgroup op.
    WgmmaMma { instance: u32 },
    /// An AMD DS instruction's LDS accesses, completed by its wave's `s_waitcnt lgkmcnt`. The
    /// LDS performs one wave's DS instructions in issue order: each one's effects follow those
    /// of the wave's earlier ones, and its completion implies theirs.
    Ds,
    /// An AMD vector global/buffer instruction, completed by `s_waitcnt vmcnt`.
    VectorMemory,
    /// An AMD scalar global load, completed by `s_waitcnt lgkmcnt(0)`.
    ScalarMemory,
    /// An AMD buffer load to LDS: its global reads and LDS writes, completed by `s_waitcnt vmcnt`.
    /// Unlike DS instructions, nothing orders it with the wave's DS accesses but that wait.
    LdsLoad,
}

impl AsyncOpKind {
    pub fn name(self) -> &'static str {
        match self {
            AsyncOpKind::CpAsync => "cp.async",
            AsyncOpKind::BulkCopy => "cp.async.bulk",
            AsyncOpKind::TensorCopy => "cp.async.bulk.tensor",
            AsyncOpKind::TensorStoreRead => "cp.async.bulk.tensor (store, shared reads)",
            AsyncOpKind::TensorStoreWrite => "cp.async.bulk.tensor (store, global writes)",
            AsyncOpKind::ClcResponse => "clusterlaunchcontrol.try_cancel",
            AsyncOpKind::Tcgen05Mma => "tcgen05.mma",
            AsyncOpKind::Tcgen05Cp => "tcgen05.cp",
            AsyncOpKind::Tcgen05Ld => "tcgen05.ld",
            AsyncOpKind::Tcgen05St => "tcgen05.st",
            AsyncOpKind::WgmmaMma { .. } => "wgmma.mma_async",
            AsyncOpKind::Ds => "ds",
            AsyncOpKind::VectorMemory => "vector memory",
            AsyncOpKind::ScalarMemory => "scalar memory",
            AsyncOpKind::LdsLoad => "buffer_load (to LDS)",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsyncOp {
    pub kind: AsyncOpKind,
    pub issuer: ThreadIx,
    pub pc: ProgramPoint,
    /// The `AsyncIssue` event, in the issuer's program order.
    pub issue: EventId,
    pub effects: Vec<AccessId>,
    pub completion: Option<EventId>,
    /// Generations listing this op's completion as a contribution (tentative tracking).
    pub tracking: Vec<GenerationId>,
}

// =========================================================================
// Terminal state and provenance
// =========================================================================

/// How the candidate execution ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Terminal {
    /// Every thread exited.
    Completed,
    /// No thread could proceed; every live thread is listed with its wait condition.
    Stuck { blocked: Vec<BlockedThread> },
    /// The producer stopped the execution (unsupported or invalid behavior, a budget).
    Aborted {
        thread: Option<ThreadIx>,
        pc: Option<ProgramPoint>,
        cause: AbortCause,
        reason: String,
    },
}

/// Why the producer stopped an execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbortCause {
    /// Behavior the producer does not model.
    Unsupported,
    /// Anything else: invalid behavior, a launch the producer cannot run, a budget.
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockedThread {
    pub thread: ThreadIx,
    pub pc: ProgramPoint,
    pub on: BlockedOn,
}

/// A blocked thread's wait condition, with the state that disables it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockedOn {
    /// Waiting in a named barrier generation.
    Barrier { generation: GenerationId },
    /// Waiting at a collective instance's entry for the missing live lanes.
    Collective {
        generation: GenerationId,
        missing: Vec<ThreadIx>,
    },
    /// Waiting for an mbarrier phase of parity `parity` to complete.
    Mbarrier {
        object: SyncObjectId,
        parity: Parity,
        state: MbarrierState,
    },
}

/// An mbarrier's forming phase when the execution stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MbarrierState {
    pub completed_phases: u32,
    pub arrived: u64,
    pub expected: u64,
    pub pending_tx: i64,
}

/// A modeling assumption the producer executed under, recorded so verdicts can cite it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Assumption {
    /// Addresses, branch conditions and synchronization parameters are concrete: the
    /// kernel is a structured CTA under the launch configuration.
    StructuredCta,
    /// One CTA (block (0, 0, 0)) is analyzed; the others run the same code.
    SingleCtaAnalyzed,
    /// Only the workgroup at these coordinates is analyzed; no cross-workgroup checks.
    SingleWorkgroupAnalyzed { id: (u32, u32, u32) },
    /// Every cluster holds exactly one CTA.
    SingleCtaCluster,
    /// No `clusterlaunchcontrol.try_cancel` request ever succeeds.
    NeverStealClusterLaunchControl,
    /// An exited thread counts as arrived at full-CTA barriers and warp collectives
    /// (the paper's Sync' rule).
    ExitedThreadsArrive,
    /// Asynchronous operations compute their data at issue; only their completion is
    /// asynchronous.
    EagerAsyncData,
    /// Only shared-memory (LDS) accesses are recorded: global memory is not checked.
    SharedMemoryOnly,
    /// The Neuron compiler orders an NKI instruction after the latest earlier writer of each
    /// location it reads (read after write), except across `affine_range` iterations.
    NkiReadAfterWriteOrder,
    /// The Neuron compiler orders an NKI instruction after the readers of each location it
    /// writes since that location's latest write (write after read), except across
    /// `affine_range` iterations.
    NkiWriteAfterReadOrder,
    /// The Neuron compiler orders an NKI instruction after the latest earlier writer of each
    /// location it writes (write after write), except across `affine_range` iterations.
    NkiWriteAfterWriteOrder,
    /// The Neuron compiler tracks those hazards through the bytes `address=` tiles share,
    /// not only within one tensor.
    NkiHazardsByPlacedAddress,
    /// `nc_matmul` accumulations into one location in different iterations of an
    /// `affine_range` run one at a time, in some order (the docs' associative reductions).
    NkiMatmulAccumulationsCommute,
    /// So do `tensor_tensor` add accumulations (AWS's mamba tutorial relies on them).
    NkiTensorTensorAddsCommute,
    /// An NKI `no_reorder` block's instructions execute in program order (its edges are
    /// hardware synchronization, not scheduling hints).
    NkiNoReorderInProgramOrder,
    /// The Neuron compiler orders a DMA whose descriptors are generated out of band
    /// (`dge_mode.none`) against the other DMAs it conflicts with, as it does compiler-chosen
    /// DMAs; AWS's `gpsimd_topk` audit found it does not.
    NkiOutOfBandDmasOrdered,
    /// One NeuronCore runs one instance of the NKI kernel: races between SPMD instances or
    /// cores are not checked.
    SingleNkiInstance,
    /// An NKI kernel's arguments are distinct HBM tensors: an output aliasing an input is not
    /// modelled.
    NkiArgumentsDistinct,
    /// An NKI instruction reads all its operands before writing any: overlapping source and
    /// destination regions of one instruction are not checked against the hardware.
    NkiInstructionReadsBeforeWrites,
    /// The Neuron compiler's allocation is correct: unplaced tiles never overlap, and a tile
    /// declared in a loop iteration is that iteration's own.
    NkiCompilerAllocation,
    /// The kernel's prerequisite grids completed, their writes visible, before it launched:
    /// `griddepcontrol.wait` returns at once and `launch_dependents` has no effect.
    PrerequisiteGridsComplete,
    /// Every one-shot `mbarrier.{try,test}_wait` (CUTLASS's skip-wait, outside a retry loop)
    /// returns false: a real outcome while its phase is incomplete and the least synchronized
    /// one, since a true result only acquires earlier. Where the phase had completed the
    /// hardware returns true, so the run checks a more weakly ordered execution than it.
    OneShotMbarrierWaitNotComplete,
}

impl Assumption {
    pub fn describe(self) -> &'static str {
        match self {
            Assumption::StructuredCta => {
                "addresses, branch conditions and synchronization parameters are concrete"
            }
            Assumption::SingleCtaAnalyzed => {
                "CTA (0, 0, 0) is analyzed and stands for every CTA of the grid"
            }
            Assumption::SingleWorkgroupAnalyzed { .. } => {
                "only the selected workgroup is analyzed; cross-workgroup interactions are not checked"
            }
            Assumption::SingleCtaCluster => "every cluster holds exactly one CTA",
            Assumption::NeverStealClusterLaunchControl => {
                "no clusterlaunchcontrol.try_cancel request succeeds"
            }
            Assumption::ExitedThreadsArrive => {
                "an exited thread counts as arrived at full-CTA barriers and warp collectives"
            }
            Assumption::EagerAsyncData => {
                "asynchronous operations compute their data at issue; only completion is \
                 asynchronous"
            }
            Assumption::SharedMemoryOnly => {
                "only shared-memory (LDS) accesses are recorded; global memory is not checked \
                 for races"
            }
            Assumption::NkiReadAfterWriteOrder => {
                "the Neuron compiler orders each NKI instruction after the latest earlier writer \
                 of what it reads, except across affine_range iterations"
            }
            Assumption::NkiWriteAfterReadOrder => {
                "the Neuron compiler orders each NKI instruction after the readers of what it \
                 writes since its latest write, except across affine_range iterations"
            }
            Assumption::NkiWriteAfterWriteOrder => {
                "the Neuron compiler orders each NKI instruction after the latest earlier writer \
                 of what it writes, except across affine_range iterations"
            }
            Assumption::NkiHazardsByPlacedAddress => {
                "the Neuron compiler tracks NKI hazards through the bytes address= tiles share"
            }
            Assumption::NkiMatmulAccumulationsCommute => {
                "nc_matmul accumulations into one location across affine_range iterations run \
                 one at a time, in some order"
            }
            Assumption::NkiTensorTensorAddsCommute => {
                "tensor_tensor add accumulations into one location across affine_range \
                 iterations run one at a time, in some order"
            }
            Assumption::NkiNoReorderInProgramOrder => {
                "the instructions of an NKI no_reorder block execute in program order"
            }
            Assumption::NkiOutOfBandDmasOrdered => {
                "the Neuron compiler orders dge_mode.none DMAs against the other DMAs they                  conflict with"
            }
            Assumption::SingleNkiInstance => {
                "one NeuronCore runs one instance of the NKI kernel; races between SPMD \
                 instances or cores are not checked"
            }
            Assumption::NkiArgumentsDistinct => {
                "the NKI kernel's arguments are distinct HBM tensors; an output aliasing an input \
                 is not modelled"
            }
            Assumption::NkiInstructionReadsBeforeWrites => {
                "an NKI instruction reads all its operands before writing any; overlapping \
                 source and destination regions of one instruction are not checked"
            }
            Assumption::NkiCompilerAllocation => {
                "unplaced NKI tiles never overlap, and a tile declared in a loop iteration is \
                 that iteration's own"
            }
            Assumption::PrerequisiteGridsComplete => {
                "prerequisite grids completed before launch (griddepcontrol.wait returns at once)"
            }
            Assumption::OneShotMbarrierWaitNotComplete => {
                "every one-shot mbarrier try_wait/test_wait returns false (phase not complete); \
                 the thread synchronizes at its later blocking wait"
            }
        }
    }
}

/// What one graph thread ([`crate::ThreadIx`]) executes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadUnit {
    /// One CTA thread, by its linearized index.
    CtaThread,
    /// One wave of `lanes` work-items issuing every instruction together: thread `w` is the
    /// wave of work-items `w * lanes` to `(w + 1) * lanes - 1`.
    Wave { lanes: u32 },
    /// One NKI instruction: thread `i` is the kernel's `i`th lowered instruction, and
    /// `block_dim` is `(instructions, 1, 1)`.
    Instruction,
}

/// The launch, target and model the graph was produced under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provenance {
    pub kernel: String,
    pub block_dim: (u32, u32, u32),
    pub unit: ThreadUnit,
    pub grid_dim: (u32, u32, u32),
    pub targets: Vec<String>,
    pub assumptions: Vec<Assumption>,
    /// Per [`ProgramPoint`]: the instruction kind and its source byte span.
    pub instructions: Vec<InstructionInfo>,
}

impl Provenance {
    /// The graph's threads: the block's work-items, grouped into waves for `ThreadUnit::Wave`.
    pub fn threads(&self) -> u32 {
        let work_items = self.block_dim.0 * self.block_dim.1 * self.block_dim.2;
        match self.unit {
            ThreadUnit::CtaThread | ThreadUnit::Instruction => work_items,
            ThreadUnit::Wave { lanes } => work_items.div_ceil(lanes),
        }
    }

    pub fn assumes(&self, assumption: Assumption) -> bool {
        self.assumptions.contains(&assumption)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstructionInfo {
    pub kind: &'static str,
    pub span: Option<(usize, usize)>,
}
