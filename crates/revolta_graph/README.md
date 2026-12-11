# revolta_graph

The typed event graph of **one candidate execution** of a kernel, and the checks over it. The
analysis (`revolta_ptx_analysis`) records the graph while it interprets the kernel; the graph
checks ([`check/`](#graph-checks-check)) read it. The analysis runs no check: only
`revolta_pipeline` calls `check_graph`, and the checks know nothing of the analysis
beyond the graph (plus `revolta_expr`, for stored values).

The graph is a record of what happened in the one schedule the interpreter
ran: which thread did what, which barrier generation each arrival joined,
which async operation each wait observed. It asserts no happens-before
relation. Each check decides for itself which edges order which events.
`SingleWorkgroupAnalyzed` records the selected AMD workgroup ID; the graph does not cover
interactions with other workgroups, even when the launch grid contains more than one.

```
src/
├── ids.rs       typed indices (EventId, ThreadIx, AccessId, GenerationId, ...)
├── model.rs     node, edge and metadata types
├── graph.rs     EventGraph: the finished, immutable graph and its accessors
├── builder.rs   GraphBuilder: append-only construction in trace order
├── validate.rs  EventGraph::validate: representation invariants
├── dump.rs      EventGraph::dump: the deterministic `revolta-graph 1` text form
└── check/       the graph checks (framework.md, checks.md)
```

## The data structure

`EventGraph` is a set of dense, id-indexed tables (`IdVec`s) that point into
each other:

```rust
pub struct EventGraph {
    provenance:    Provenance,                       // launch, targets, assumptions, pc -> source span
    events:        IdVec<EventId, Event>,            // every event, in trace order
    accesses:      IdVec<AccessId, MemAccess>,       // memory effects (pointed to by Access events)
    values:        IdVec<ValueId, StoredValue>,      // values written by writes
    objects:       IdVec<SyncObjectId, SyncObject>,  // barriers, mbarrier lifetimes, collectives
    generations:   IdVec<GenerationId, Generation>,  // one "round" of a sync object
    async_ops:     IdVec<AsyncOpId, AsyncOp>,        // cp.async, TMA, tcgen05.mma/ld/st, ...
    program_order: IdVec<ThreadIx, Vec<EventId>>,    // index: each thread's events in order
    terminal:      Terminal,                         // Completed / Stuck / Aborted
}
```

### Events

An `EventId` *is* the event's position in the trace: event `e5` happened
after `e4` in the schedule the interpreter ran. Each `Event` has:

- `ctx: ExecContext`, the context it happened in:
  - `Thread(t)`: issued by thread `t`. Only these events are in a program
    order (`program_order[t]`).
  - `Async(op)`: an effect or the completion of async operation `op`. It is in
    no thread's program order: an async copy's write is not "after" the
    issuer's next instruction.
  - `Generation(g)`: the completion of synchronization generation `g`.
- `kind: EventKind`, what happened: `Access`, `Contribute`, `WaitStart`,
  `Resume`, `GenerationComplete`, `AsyncIssue`, `AsyncComplete`,
  `GroupCommit`, `Fence`, `ObjectInit`/`ObjectInval`,
  `TmemAlloc`/`TmemDealloc`/`TmemRelinquish`, `Exit`.
- `pc: Option<ProgramPoint>`, the lowered instruction it belongs to (`None`
  for generation completions). `Provenance::instructions[pc]` maps it back to
  the PTX source span.

### Memory effects

An `Access(AccessId)` event points to a `MemAccess`:

| field        | meaning                                                                   |
|--------------|---------------------------------------------------------------------------|
| `space`      | `Global`, `Shared` or `Tensor` (local memory is thread-private and never recorded) |
| `mode`       | `Read` / `Write`                                                          |
| `ordering`   | `Ordinary`, (NKI only) `Reduction(op)`: a read-modify-write commuting with reductions of the same `ReductionOp` (`Effect::Reduce`), or (PTX only) `Mbarrier`: an mbarrier operation on its object's bytes, commuting with the others (`Effect::Mbarrier`); no analysis records `Atomic` |
| `proxy`      | `Generic`, `Async` (TMA, `cp.async.bulk`, `tcgen05`) or `TensorMap`       |
| `footprint`  | `Bytes { addr, width }` or a Tensor Memory `lane x column` rectangle      |
| `role`       | which operand: `Plain`, `Source`, `Destination`, `MmaA`, `MmaB`, `Accumulator`, ... |
| `attributed` | the thread the effect counts for (the issuer, or the lane a warp op acts for) |
| `value`      | for writes, a `ValueId` into `values` (`StoredValue` = arena `ExprId`s)   |

### Synchronization: objects, generations, contributions, releases

Synchronization is modeled uniformly, for every kind of barrier, as:

```
SyncObject ──has many──► Generation ◄──contributions── Contribute / Exit / AsyncComplete events
                             │
                             ├── completion: GenerationComplete event
                             └── releases:   Resume events of the threads it woke
```

- A `SyncObject` (`SyncObjectKind`) is one thing threads synchronize on: a
  named barrier `bar 0..15`, **one lifetime** of an mbarrier (a re-init
  creates a new object), the warp collectives of one warp, the
  warpgroup collectives of one warpgroup, one thread's `cp.async` wait
  groups, the `Dependency` of one NKI instruction (the semaphore the Neuron
  compiler would signal when it finishes), or the `ClusterBarrier` of a
  one-CTA cluster (`barrier.cluster.arrive`/`wait`).
- A `Generation` is one round of that object: a named barrier's k-th firing, an
  mbarrier's k-th phase, one warp op instance. It stores its `index`, its
  `kind` (`GenerationKind`), its `contributions`, its `releases` (the `Resume`
  events), its `completion` event, and `evidence` (surplus arrivals, pending
  transaction bytes).
- A `Contribution` is an event plus how it takes part (`ContributionKind`):
  - `Blocking`: the thread waits here (`bar.sync`, a warp collective)
  - `Arrival { count, expect_tx, ordering }`: a non-blocking arrive. `ordering`
    is `Release` for a thread's own arrive, `AsyncTracked` for an arrive-on
    the hardware performs (`cp.async.mbarrier.arrive`, `tcgen05.commit`),
    `Relaxed` for `barrier.cluster.arrive.relaxed` (execution order only)
  - `FenceRelease`: what a thread fence before a relaxed arrival releases
    through it (PTX ISA 9.7.13.3's `fence; barrier.cluster.arrive.relaxed`); its
    event is the thread's last one before the fence, any kind, and it counts no
    arrival
  - `Exited`: an exited thread counts as arrived (the paper's Sync' rule)
  - `AsyncCompletion { op, tx_bytes }`: an async op's completion counts
    toward this generation
  - `CompleteTx` / `ExpectTx`: relaxed transaction-count updates, which order
    nothing

Special generation kinds:

- `MbarrierPreInit`: the phase "before phase 0" of a fresh mbarrier. It
  completes at `mbarrier.init` with no contributions, so an odd-parity wait on
  a fresh barrier (CUTLASS's first producer wait) has a phase to return
  through.
- `Collective { side: Entry | Exit, ordering }`: every warp op instance is
  two generations, `Entry` (the lanes rendezvous before the op's effects) and
  `Exit` (they leave after). `ordering` is `Synchronizing` only for
  `bar.warp.sync`, which orders its members' memory. Every other collective is
  `ExecutionOnly`: the lanes wait for each other, nothing more.
- `ClusterBarrierPhase`: a phase of the `ClusterBarrier`, complete once every
  non-exited thread arrived (`Exited` contributions for the rest); its releases
  are the `barrier.cluster.wait`s that observed it. Each thread arrives once per
  phase, so no barrier-epoch family includes it.
- `Dependency`: a `Dependency` object's one generation. Its producer
  instruction's `Arrival { Release }` completes it at once, and each instruction
  ordered after the producer resumes from it. No check matches it by kind: it
  orders through `G0` and `G_HB` like any release.

### Asynchronous operations

An `AsyncOp` (`cp.async`, `cp.async.bulk`, TMA, `tcgen05.mma/ld/st`, a CLC
response, ...) is

```
AsyncIssue (issuer's program order) ──spawn──► effect events (Async ctx) ──► AsyncComplete (Async ctx)
                                                                                 │
                                                          contributes to ──► tracking generations
```

`AsyncOp { kind, issuer, pc, issue, effects, completion, tracking }`. `tracking`
lists the generations whose `contributions` include this op's completion: an
mbarrier phase (TMA, `tcgen05.commit`), a warp's `tcgen05.wait` collective,
or a thread's `cp.async.wait_group`.

### Terminal state and provenance

- `Terminal::Completed`: every thread exited.
- `Terminal::Stuck { blocked }`: deadlock. Each live thread with its
  `BlockedOn` condition (the barrier generation, the missing lanes of a
  collective, or the mbarrier's forming-phase state).
- `Terminal::Aborted { cause, reason, .. }`: the analysis stopped (an
  unsupported feature, or an execution error). The graph is partial but still
  valid.
- `Provenance` records the kernel, launch dims, targets, the `Assumption`s the
  analysis ran under (structured CTA, single CTA analyzed, Sync', eager async
  data, prerequisite grids complete for a PDL kernel, one-shot mbarrier waits returning
  false, the NKI ordering policy and the limits of the NKI model, ...) so verdicts can
  cite them; a producer adds one its execution made with `GraphBuilder::assume`. Its
  `ThreadUnit` says what a graph thread is: a CTA thread, an AMD wave of
  `lanes`, or one NKI instruction (`Instruction`, with `block_dim` the
  instruction count).

## How the graph is built

`GraphBuilder` is append-only. Every method pushes events at the end of the
trace, so **every edge automatically points forward** (from a smaller
`EventId` to a larger one). The builder keeps the cross-indexes consistent
(`program_order`, `Generation::contributions/releases/completion`,
`AsyncOp::effects/completion/tracking`, `SyncObject::init/inval`) but decides
nothing about the execution. The interpreter decides; the builder writes down.

The producer is `revolta_ptx_analysis/src/eval/record.rs`: the interpreter calls
`record_*` hooks at each effect and sync point, and those translate to builder
calls:

| Kernel behavior                    | Builder calls                                                    |
|------------------------------------|------------------------------------------------------------------|
| `ld`/`st` to global or shared      | `thread_access(t, pc, MemAccess)`                                |
| `bar.sync` / `bar.arrive`          | first arrival: `sync_object(NamedBarrier)` + `open_generation(Barrier)`; each arrival: `contribute(Blocking \| Arrival)` |
| the barrier fires                  | `contribute_exited` for exited threads (full-CTA only), `complete_generation`, then `resume` for each waiter |
| warp op (`shfl.sync`, `ldmatrix`, `mma.sync`, ...) | per lane `contribute(Blocking)` into the `Entry` generation; at fire: `complete_generation(Entry)`, `resume` each lane, `open_generation(Exit)`; the op's effects; then each lane `contribute` + `complete_generation(Exit)` + `resume` |
| `mbarrier.init`                    | `sync_object(Mbarrier)` + `object_init`, the `MbarrierPreInit` generation opened and completed at once, phase 0 opened |
| `mbarrier.arrive{.expect_tx}`      | `contribute(Arrival)` into the forming phase; if the phase completed, `complete_generation` and open the next phase |
| `mbarrier.try_wait.parity` loop    | `wait_start` when the thread blocks, `resume` into the latest completed phase when it wakes |
| TMA / `cp.async.bulk`              | `async_issue`, `async_effect` per read/write (data lands eagerly), `track(op, phase, bytes)` on the forming mbarrier phase |
| `tcgen05.mma` + `tcgen05.commit`   | `async_issue` + `async_effect`s on Tensor Memory; at commit, `track` each unobserved MMA of the thread into the forming phase |
| `tcgen05.ld/st` + `tcgen05.wait`   | `async_issue` + effects; the wait (a warp collective) `track`s the warp's pending ops into its `Exit` generation |
| `cp.async` + `cp.async.wait_group` | `async_issue` + effects; the wait opens an `AsyncGroupWait` generation, `track`s the completed ops, completes it, resumes the thread |
| fences                             | `fence(t, pc, FenceKind)`                                        |
| `tcgen05.alloc/dealloc/relinquish` | `tmem_alloc` / `tmem_dealloc` / `tmem_relinquish`                |
| NKI instruction (Trainium)         | `resume` from each producer's `Dependency`, its accesses, then `signal` (its own `Dependency`, released and complete) and `exit` |
| thread exits                       | `exit`                                                           |
| end of run                         | `finish(Terminal)`                                               |

`track(op, generation, bytes)` completes `op` now if it has not completed yet
(`async_complete`), adds `generation` to `op.tracking`, and adds an
`AsyncCompletion` contribution to the generation.

### Worked example

Two threads each store to shared memory, meet at `bar.sync 0`, then read the
other's slot and write it to global memory:

```ptx
st.shared.u32 [buf + 4*tid], tid;
bar.sync 0;
ld.shared.u32 %r1, [buf + 4*(tid^1)];
st.global.u32 [out + 4*(tid^1)], %r1;
```

`revolta analyze ex.ptx -k ex -b 2 ... --dump-graph ex.graph` writes:

```
object o0 named-barrier 0 init=- inval=-
generation g0 o0#0 barrier full-cta complete=e4 surplus=0 pending_tx=0
  contrib e1 blocking
  contrib e3 blocking
  release e5 e6
e0 t0 pc4 write ordinary generic shared Plain by t0 [0x0,+4) = n2
e1 t0 pc5 contribute g0
e2 t1 pc4 write ordinary generic shared Plain by t1 [0x4,+4) = n8
e3 t1 pc5 contribute g0
e4 g0 - complete g0
e5 t0 pc5 resume g0
e6 t1 pc5 resume g0
e7 t0 pc9 read ordinary generic shared Plain by t0 [0x4,+4)
e8 t0 pc13 write ordinary generic global Plain by t0 [0x1004,+4) = n8
e9 t0 pc14 exit
e10 t1 pc9 read ordinary generic shared Plain by t1 [0x0,+4)
e11 t1 pc13 write ordinary generic global Plain by t1 [0x1000,+4) = n2
e12 t1 pc14 exit
terminal completed
```

As a picture (program order down each lane, `E_sync` edges through `g0`):

```
 t0                    g0                     t1
 e0 write sh[0x0]                             e2 write sh[0x4]
 e1 contribute ──────►  e4 complete  ◄─────── e3 contribute
 e5 resume     ◄──────       │      ───────►  e6 resume
 e7 read sh[0x4]                              e10 read sh[0x0]
 e8 write gl[0x1004]                          e11 write gl[0x1000]
 e9 exit                                      e12 exit
```

The round-robin scheduler ran `t0` until it blocked at the barrier, then `t1`;
the barrier fired (`e4`) and released both. `n2`/`n8` are `ExprId`s in the
analysis's arena. The check for `e0 -> e10` (write then read of `0x0` by
different threads) finds the path `e0 -> e1 -> e4 -> e6 -> e10`.

## Edge kinds

The graph stores edges implicitly, as the cross-references above:

| edge          | encoded by                                                         |
|---------------|--------------------------------------------------------------------|
| program order | consecutive entries of `program_order[t]`                          |
| contribution  | `Generation::contributions[i].event` -> `Generation::completion`   |
| release       | `Generation::completion` -> each `Generation::releases[i]`         |
| spawn         | `AsyncOp::issue` -> each effect event                              |
| completion    | each effect -> `AsyncOp::completion` -> each `tracking` generation |

`check::relation` turns them into the typed projections
(`G0`, `G_HB`). `check::pipeline` adds `E_pipeline` (implicitly
pipelined `tcgen05` pairs). Neither is stored here.

## Tentative associations

Some links are what this schedule produced, not facts that hold for every
schedule: which generation an arrival or wait landed in, which phase tracks an
async completion, and read-from (the last write before a read in trace order).
The checks must validate these before they rely on them. For example,
`MbarrierEpoch` and `MbarrierOrdering` certify the mbarrier phase joins before
`G_HB` admits them.

## Invariants (`validate.rs`)

`EventGraph::validate()` checks the representation only, never a property of
the execution: contexts and ids in range, thread events only in thread
contexts, program order consistent with `events`, each async op's effects after
its issue and before its completion, contributions before their generation's
completion and releases after it, one generation per `(object, index, slot)`,
consistent terminal state. Most importantly it checks that **every edge runs
forward in trace order**, which makes the relation acyclic and makes trace
order a topological order. Consumers may assume this only after `validate()`
returns `Ok`; it returns every `GraphDefect` it found.

## Text dump (`dump.rs`)

`EventGraph::dump()` / `write_dump()` print the `revolta-graph 1` format shown
above: header and assumptions, then objects, generations (with contributions
and releases), async ops, events, and the terminal state, each in id order.
Equal graphs dump to identical bytes, so diffs of dumps show trace changes.

## Graph checks (`check/`)

The graph branch of the pipeline: ten checks over one `EventGraph`
that decide whether the recorded candidate execution is free of data races,
proxy and tensor-ordering hazards, and synchronization misuse. Seven are the
algorithms of the Revolta v2 design's data-race freedom check (Algorithms 1-7);
three more enforce PTX ISA rules the design leaves out. They read only the graph (and use
`revolta_common` for its logging macros). It never runs
symbolic execution or equivalence checking.

### High-level logic

```
EventGraph ──validate──► typed edge projections (G0, G_HB, D, E_pipeline)
                               │
                               ▼
     the ten checks, in prerequisite order, each returning
     Pass(evidence) | Fail(witnesses) | Unknown(unresolved)
                               │
                               ▼
     GraphReport::conclusion() = Verified | Rejected { failed, deadlock } | Unknown
```

The event graph stores raw, tentative facts: "this arrival joined generation
`g3`", "this TMA completion counted toward phase 2". A check may not trust a
tentative fact until an earlier check has validated it. So the checks form a
chain of **certificates**: a passing check returns a typed evidence value,
and only that value can build the stronger projection the next checks use.
The type system enforces the order. `ValidatedGraph` (`G_HB`) has no public
constructor except `from_certificates(named_epochs, mbarrier_epochs,
mbarrier_ordering)`. `assuming_epochs` exists for isolated tests.

### Building the ordering relation (`relation.rs`)

The graph's edges are grouped into typed sets and never used untyped:

```
E = E_PO ∪ E_causal ∪ E_sync ∪ E_pipeline
```

- **`E_PO`** program order: each thread's `program_order` sequence.
- **`E_causal`**: an async op's `Issue -> each effect -> Complete`. The
  issuer's program order continues from the issue, so nothing orders the
  effects before the issuer's *later* events.
- **`E_sync`**: each generation's joins (contribution -> completion) and
  releases (completion -> `Resume`).
- **`E_pipeline`** (`pipeline.rs`): implicitly pipelined `tcgen05` pairs (see
  below). No projection includes it; only the tensor-order check reads it.

Two **projections** select which `E_sync` joins count. `Admission::joins`
decides each contribution kind:

| contribution                                    | `G0` (execution order) | `G_HB` (memory order) |
|-------------------------------------------------|:----:|:----:|
| `Blocking`, `Arrival { Release }`               | yes  | yes  |
| `Arrival { AsyncTracked }` (`tcgen05.commit`, `cp.async.mbarrier.arrive`) | yes | no |
| `Arrival { Relaxed }` (`barrier.cluster.arrive.relaxed`) | yes | no |
| `FenceRelease` (a thread fence before a relaxed arrival, from its event) | yes | yes |
| `Exited` (Sync' only)                           | yes  | no   |
| `AsyncCompletion` into an mbarrier phase        | no (not yet validated) | yes |
| `AsyncCompletion` into a wait collective / wait-group | yes | yes |
| `CompleteTx`, `ExpectTx` (relaxed)              | no   | no   |
| members of an `ExecutionOnly` collective        | no   | no   |

- **`IndependentGraph` (`G0`)** is what the barrier-epoch and mbarrier-ordering
  checks run on. It holds every join this execution produced except the mbarrier
  phase completion joins, which those checks are still validating. In `G0` an
  async completion also carries what preceded its op's issue.
- **`ValidatedGraph` (`G_HB`)** adds the validated mbarrier completion joins
  and follows the PTX memory model for async ops: an async arrive-on or
  completion is ordered only with *that op's own* memory effects, not with the
  issuer's earlier accesses. So it joins nothing of the thread, and a completion
  carries only its op's effects. An exited thread is also not a barrier
  participant here. `G_HB` is also Algorithm 5's `D`;
  `ValidatedGraph::successors()` returns its explicit successor lists.

#### Reachability by vector-clock sweep

Every edge runs forward in trace order (checked by `EventGraph::validate`), so
trace order is a topological order. `sweep(graph, admission, visit)` walks the
events once in trace order, keeping one vector clock per thread
(`clock[t] = index of the last event of t that reaches here`):

- a thread event increments its own entry;
- a joining `Contribute` merges its thread's clock into the generation's clock;
- a `GenerationComplete` merges the admitted exited threads and (in `G0`) the
  issue clocks of the async ops it tracks;
- a `Resume` merges the generation's clock into the thread's;
- an async event's clock is its op's issue clock.

At each event the callback gets an `HbView`. `thread_hb(ThreadPoint)` answers
"does thread event `(t, i)` reach here" as `clock[t] >= i`.
`effects_hb(op)` answers it for an async op's effects. Every path out of an
effect goes through the op's completion and then a release of a generation that
joins it, so the effects reach the visited event iff one of those **observers**
(`Resume` events) does.

### The checks

`suite::check_graph(&graph)` runs them in `Property::ALL` order. A check whose
prerequisites did not pass is `Unknown`. No check turns an unsupported case into
`Pass`.

| #  | `Property`             | Module                    | Runs on | Question it answers |
|----|------------------------|---------------------------|---------|---------------------|
| 1  | `NamedBarrierEpoch`    | `barrier_epoch.rs`        | `G0`    | Is generation `k` of each named barrier separated from `k+1`? Every synchronization of `k` must reach the program predecessor of every contribution of `k+1` (Weft's criterion). |
| 2  | `MbarrierEpoch`        | `barrier_epoch.rs`        | `G0`    | The same over mbarrier phases (pre-init = phase `-1`). A wait of phase `k+1` instead needs one release of `k` before it. |
| 3  | `MbarrierOrdering`     | `mbarrier_ordering.rs`    | `G0`    | Does each phase's arrival/transaction count balance (`D = n_k`, `T = 0`), and is every `expect_tx` announcement ordered after an arrival of its phase? |
| 4  | `MemoryConflict`       | `memory_conflict.rs`      | `G_HB`  | Is every overlapping pair of effects in domain `M` (global/shared) with a write ordered, except two reductions with one operation, which commute? A per-byte dominance forest reports each unordered pair once. |
| 5  | `ProxyOrder`           | `proxy_order.rs`          | `G_HB`  | Does every ordered generic/async cross-proxy pair have a covering fence (`fence.proxy.async`, or the implicit fence of an observed completion)? Does each tensor-map write reach a TMA's map read through a release/acquire pair? |
| 6  | `TensorOrder`          | `tensor_order.rs`, `sync_search.rs` | `D`, `E_pipeline` | Is every conflicting Tensor Memory pair of distinct ops pipelined, or connected by a `D` path through a source-thread `before_thread_sync` (or tracking commit) and a target-thread `after_thread_sync`? (Algorithm 6, a 3-state DFS.) |
| 7  | `ResourceLifetime`     | `resource_lifetime.rs`    | `G_HB`  | Is every TMEM use inside an allocation that is freed exactly once, with alloc -> use -> dealloc ordered? |
| 8  | `AllocationOrder`      | `allocation_order.rs`     | `G_HB`  | Are the `tcgen05.alloc`s totally ordered, with non-increasing column counts? |
| 9  | `AllocationPermit`     | `allocation_permit.rs`    | `G_HB`  | Does every allocation reach every `relinquish_alloc_permit`? |
| 10 | `MbarrierReleaseOrder` | `mbarrier_release_order.rs` | `G0`  | Do each mbarrier's waits observe its phases in sequence 0, 1, 2, ... (optionally from pre-init), with each phase's releases reaching the next phase's? |

Prerequisites (`Property::prerequisites`): 1, 2, 3 and 10 need nothing; 4 and
6-9 need 1, 2, 3 (to build `G_HB`); 5 also needs 4.

#### Supporting modules

- `domain.rs`: the memory domains obligations are split by. `M` is non-atomic
  global/shared effects, sync or async, including `tcgen05` shared-memory
  operands and reductions. `A` is Tensor Memory effects of `tcgen05` ops. Atomics
  are in neither; they are outside the contract. `commute`: two reductions with
  one `ReductionOp`, or two mbarrier operations, which `MemoryConflict` never pairs.
- `pipeline.rs`: `E_pipeline`, the pairs the PTX ISA (9.7.18.6.2) pipelines
  without explicit sync. These are same-thread `tcgen05.mma` chains on one
  accumulator, a same-thread `tcgen05.cp` then `tcgen05.mma` on the cells the copy
  writes and the MMA reads as an operand (`scale_A`/`scale_B`/`[a-tmem]`; a pair of any two
  threads is `pipelinable`, the ISA's pipelined pattern across threads, 9.7.16.6.4.3), and
  same-warp `st->ld`, `st->st`, `ld->st` pairs separated by the earlier op's own
  `tcgen05.wait`. Each edge keeps its rule, roles and
  covered cells. `pipelinable` is the same pairing without the one-thread and
  wait preconditions; `sync_search` uses it to choose where the search starts.
- `sync_search.rs`: Algorithm 6. A DFS over `D` from the source op's issue
  (pipelinable pairs) or completion (all others), with state
  `0 -before fence-> 1 -after fence-> 2`. It accepts only at the target's issue
  in state 2, and memoizes `(vertex, state)`.
- `result.rs`: `PropertyResult<E, V> = Pass(E) | Fail(Vec<V>) |
  Unknown(Vec<Unresolved>)`, `Property`, `Verdict`.
- `suite.rs`: `check_graph`, `GraphReport` (per-check results and summaries),
  `GraphConclusion`, `Deadlock` (from a `Terminal::Stuck`).

### Conclusion

- **`Verified`**: the trace completed and all ten checks passed. Nothing else
  is consulted.
- **`Rejected { failed, deadlock }`**: some check failed (with its typed
  witnesses), or the trace is stuck (a deadlock).
- **`Unknown`**: nothing failed, but some obligation is unresolved or the trace
  was aborted. The checks still run on a partial graph.

### Tests

`tests/` holds graph-level unit tests built with `GraphBuilder`. End-to-end PTX
tests for each check live in `revolta_pipeline/tests/ptx/<check>_tests.rs` and assert on
the check's typed witness. `memory_conflict_tests.rs` covers the reduction rule: unordered
reductions with one operation pass, with different operations conflict, and a reduction
conflicts with an unordered read or write. NKI kernels exercise it end to end in
`revolta_pipeline/tests/trainium/graph_tests.rs`.
