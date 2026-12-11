# The graph checks' frontend interface

This document is for frontend authors: what an interpreter records, and how it declares the
ordering obligations of its ISA, so that the graph checks (`revolta_graph::check_graph`)
can enforce them. How the checks run is in [checks.md](checks.md).

The interface has three layers:

1. **Synchronization**, recorded with the existing `GraphBuilder` calls. The checker
   interprets it generically: it never asks which instruction a barrier came from.
2. **Custom checks.** The frontend registers its ISA's ordering, visibility and lifetime
   rules as builtin checks (`add_check`) and labels the events it records with the keys it
   gets back (`label`). The checks then run automatically.
3. **Hardware orders.** Every event carries key/value properties; over them the frontend
   declares the pairs its hardware performs **in order** (`InOrder`): causal order the
   recorded edges do not show.

The checker has no per-ISA code: no instruction name, async-op kind or lane count appears in
`revolta_graph::check`. Each frontend depends only on `revolta_graph`:

| Frontend | Custom checks | Hardware orders |
|---|---|---|
| PTX | `revolta_ptx_analysis/src/eval/rules.rs`: eight rules | `eval/declarations.rs`: 5 in order |
| AMD | none | `revolta_amd_analysis/src/eval/declarations.rs`: 1 in order |
| NKI | none | none: its ordering policy is graph edges |

## 1. Synchronization the checker understands

A frontend records synchronization objects, their generations, the contributions to each
generation and the releases (resumes) from it, exactly as today. The checker classifies
objects in two groups.

**Counted objects** reuse one counter across generations, so the checker must prove which
generation each operation belongs to:

| Object | Its generations |
|---|---|
| `Mbarrier { expected_arrivals: n }` | `MbarrierPreInit`, then `MbarrierPhase` 0, 1, ... |
| `NamedBarrier` | `Barrier { arrivals }` |
| `ClusterBarrier` | `ClusterBarrierPhase` |

A named barrier and the cluster barrier only count down, so no incomplete set of a
generation's arrivals completes it. An mbarrier's counter rises and falls: its frontend
registers a `PREFIX` check (§2).

**Uncounted objects** have one-shot generations whose membership holds by construction:
warp and warpgroup collectives, the `cp.async`/bulk group waits, and NKI dependencies.

### What each contribution means

| `ContributionKind` | Execution order | Memory order (*joins*) |
|---|---|---|
| `Arrival { .., Release }` | edge | edge |
| `Arrival { .., AsyncTracked }` (`cp.async.mbarrier.arrive`, `tcgen05.commit`) | edge | — |
| `Arrival { .., Relaxed }` (`barrier.cluster.arrive.relaxed`) | edge | — |
| `Blocking` (`bar.sync`, a collective) | edge | edge, except an `ExecutionOnly` collective |
| `ExpectTx`, `CompleteTx` | edge | — |
| `AsyncCompletion { op, .. }` | edge from the op's issue | carries the op's effects and the async effects observed before its issue, never the issuer's own accesses |
| `FenceRelease` | edge | edge |
| `Exited` | edge | — |

An `mbarrier.init` (`GraphBuilder::object_init`) is the only edge into the pre-init phase.
Every release of that phase therefore follows the init.

### Conventions a frontend must keep

* **Parity waits.** Record `wait_start` immediately before the `resume` it ends in, on the
  same object. The checker recognizes waits by this pair.
* **Async completion.** Every async op whose completion someone waits for is attached with
  `track(op, generation, tx_bytes)` to the generation that observes it: an mbarrier phase, a
  group-wait generation, or a collective's exit generation. `tcgen05.ld` and `tcgen05.st` are
  async ops in this sense: their Tensor Memory effects are async effects, and the warp's
  `tcgen05.wait::{ld,st}` exit generation tracks them. They are checked like any async load
  or store.
* **Tensor Memory allocation.** A `tmem_alloc` or `tmem_dealloc` event covers its columns
  in every lane (`EventGraph::footprint`).

## 2. Custom checks

Execution order alone does not make a kernel valid: each ISA has ordering obligations of its
own (a fence between two memory proxies, a resource used only while allocated, a barrier
whose counter must not reach zero early). A frontend states them with two calls and writes
no verification code:

```rust
// keys <- add_check(kind, scope): register a builtin check, get the keys bound to its roles
let lifetime: BetweenKeys =
    graph.add_check("TMEM lifetime", Between { end: End::Required }, Scope::Allocation { col, cols });

// label(e, k): bind an event the frontend recorded to a key
graph.label(alloc_event, lifetime.start);
graph.label(access_event, lifetime.effect);
graph.label(dealloc_event, lifetime.end);
```

A key (`Label`) is one role of one registered check. `check_graph` then enforces every
registered check on the events labeled with its keys, with one algorithm per builtin
(`src/check/custom/`, [checks.md](checks.md)). Ordering means the extracted memory order
`<_H`; `PREFIX` uses the execution order.

### The builtins

| `add_check(name, ..)` | Keys | Requirement on the labeled events in scope |
|---|---|---|
| `Ordered` | `member` | every two distinct `member`s are ordered, either way |
| `Before` | `first`, `second` | every `first` precedes every `second` |
| `Between { end }` | `start`, `effect`, `end` | at most one `start` and one `end`; the start precedes every `effect` and the end; every effect precedes the end |
| `Through { via }` | `first`, `via[..]`, `second` | whenever a `first` precedes a `second`, a path runs between them through one event of each via key, in order |
| `Prefix { arrivals }` | `update` | no incomplete prefix of a generation's updates brings its counter from `(arrivals, 0)` to `(0, 0)` |

Two parameters go beyond the paper's definitions, both defaulting to it:

* `Between { end: End::Required }` also requires the end to exist on a completed trace (a
  resource that must be released). `End::Optional` is the paper's check.
* `Through { via }` gives each via key a `Placement`: `Anywhere` (the paper's check),
  `OnFirst` or `OnSecond` (the thread the first or second event acts for) or `OnEither`.

A `Prefix` key is an `UpdateLabel`: an update is labeled with its counter delta and the
generation it counts in,

```rust
graph.label_update(event, prefix.update, phase, Delta { arrivals: -1, bytes: 128 });
```

and the checker, not the frontend, turns deltas into weights and solves the minimum cut.

### Scopes

A `Scope` says which labeled events of one check relate to each other:

| `Scope` | Related events | Builtins |
|---|---|---|
| `Address` | those whose footprints (`EventGraph::footprint`) share a byte or Tensor Memory cell. A fence relates to every event, unless it names bytes (`EventGraph::fenced_bytes`: a tensor-map acquire), and then only to the events touching them | `Ordered`, `Before`, `Through` |
| `Allocation { col, cols }`, `Barrier(object)`, `Cta` | all of them: the check is about one resource | `Ordered`, `Before`, `Between`, `Through` |
| `Generation(object)` | the updates of each generation of `object`, separately | `Prefix` |

A rule about every address is one check over `Scope::Address`, registered once. A rule about
a resource is one check per resource, registered when the frontend records the resource's
first event: its keys are fresh, so its events are exactly that resource's.

### The PTX rules (`revolta_ptx_analysis/src/eval/rules.rs`)

`Rules::declare(&mut graph)` registers the once-per-run checks when the interpreter creates
its graph builder. Every other method of `Rules` is the recorder (`record.rs`) reporting one
event it just recorded; the method labels it and, for a new resource, registers that
resource's checks.

| Rule | Builtin | Scope | Keys <- events | Registered by |
|---|---|---|---|---|
| proxy fence (PTX ISA 9.7.14.4) | `Through { via: [OnEither] }` | `Address` | `first` <- a write through one proxy; `via` <- `fence.proxy.async` over the space; `second` <- a read through the other proxy | `declare`: per space (global, shared) and direction |
| tensor-map fence | `Through { via: [OnFirst, OnSecond] }` | `Address` | `first` <- generic write; `via` <- release, then acquire of that map; `second` <- a TMA's read of its map | `declare` |
| TMEM allocation order | `Ordered` | `Cta` | `member` <- `tcgen05.alloc` | `declare` |
| TMEM allocation permit | `Before` | `Cta` | `first` <- `tcgen05.alloc`; `second` <- `relinquish_alloc_permit` | `declare` |
| TMEM lifetime | `Between { end: Required }` | `Allocation` | `start` <- `tcgen05.alloc`; `effect` <- accesses of its columns; `end` <- `tcgen05.dealloc` | `tmem_alloc` |
| TMEM reallocation | `Before` | `Allocation` | `first` <- the earlier `tcgen05.dealloc`; `second` <- the `tcgen05.alloc` reusing its columns | `tmem_alloc` |
| barrier lifetime | `Between { end: Optional }` | `Barrier` | `start` <- `mbarrier.init`; `effect` <- operations on it; `end` <- `mbarrier.inval` | `mbarrier_init` |
| barrier prefix | `Prefix { arrivals }` | `Generation` | `update` <- the phase's updates | `mbarrier_init` |

| Recorder event | `Rules` method | Labels |
|---|---|---|
| a byte access (`record_access`) | `byte_access(event, (space, proxy, mode), fenced)` | the proxy-fence and tensor-map keys of its space, proxy and mode; an async write whose op's observed completion is a fence (bulk copies, TMA loads, CLC responses) gets none |
| a fence (`record_fence`) | `fence(event, kind)` | the via key of each space a `fence.proxy.async` covers; the tensor-map release or acquire key |
| `tcgen05.alloc` | `tmem_alloc(event, columns)` | allocation order and permit; registers the allocation's lifetime, and a reallocation check per freed allocation it reuses |
| a Tensor Memory effect | `tmem_access(event, columns)` | `effect` of the latest allocation of each column |
| `tcgen05.dealloc` | `tmem_dealloc(event, columns)` | `end` of the latest allocation of each column |
| `relinquish_alloc_permit` | `tmem_relinquish(event)` | permit `second` |
| `mbarrier.init` | `mbarrier_init(id, object, init, arrivals)` | registers the lifetime and the prefix; lifetime `start` |
| an mbarrier operation | `mbarrier_use(id, event)` | lifetime `effect` |
| `mbarrier.inval` | `mbarrier_inval(id, event)` | lifetime `end` |
| a counter update | `mbarrier_update(id, event, phase, delta)` | prefix `update`, with its delta |

The mbarrier deltas `(Δr, Δt)`: an `arrive` of `c` is `(-c, 0)`, an `expect_tx` of `n` bytes
`(0, +n)`, an `arrive.expect_tx` `(-c, +n)`, a `complete_tx` or the completion of an `n`-byte
copy `(0, -n)`. Each phase starts at `(arrivals, 0)`.

### Adding a rule

1. Find its builtin. A new rule of an existing family needs no checker change.
2. In the frontend's rules module, register it: once in `declare` for a rule about every
   address or the whole block, or in the method that reports a resource's first event.
3. Label the events where the recorder records them.

A broken check is reported as `RuleViolation { check, name, first, second }` (`Rules`
stage) or a `PrefixViolation` (`Prefixes` stage). Obligations about counts rather than order
stay with the interpreter, which sees the one order: for example, the allocator's
non-increasing `tcgen05.alloc` column counts, once `Ordered` has made that order the only one.

## 3. Properties and hardware orders

`EventGraph::property(event, &key) -> Option<Value>` gives an event's value for a key. A
`Value` is `Text` or `Int`.

### Intrinsic properties

The graph derives intrinsic properties itself (`revolta_graph/src/properties.rs`). Their keys
are reserved: `GraphBuilder::annotate` panics on them.

| Key | Events | Values |
|---|---|---|
| `Key::KIND` | every event | `access`, `contribute`, `wait`, `resume`, `complete`, `issue`, `async_complete`, `commit`, `fence`, `init`, `inval`, `tmem_alloc`, `tmem_dealloc`, `tmem_relinquish`, `exit` |
| `Key::INSTRUCTION` | events with a pc | the provenance's instruction kind (the instruction's name) |
| `Key::MODE` | accesses | `read`, `write` |
| `Key::ORDERING` | accesses | `ordinary`, `atomic`, `reduction`, `mbarrier` |
| `Key::PROXY` | accesses | `generic`, `async`, `tensormap` |
| `Key::SPACE` | accesses | `global`, `shared`, `tensor` |
| `Key::ADDRESS` | byte accesses, tensor-map acquires | `Int`: the first byte address, or the acquired map |
| `Key::FENCE` | fences | `proxy.async`, `tcgen05.before_thread_sync`, `tcgen05.after_thread_sync`, `tensormap.release`, `tensormap.acquire` |
| `Key::FENCE_SPACE` | `proxy.async` fences | `global`, `shared`, `tensor`, `all` |
| `Key::ASYNC` | async events and issues | the op kind's name (`cp.async.bulk.tensor`, ...) |
| `Key::ISSUER` | thread and async events | `Int`: the thread that performs the event, or issued its async op |

### Annotations

A frontend adds its own properties to any event it recorded:

```rust
let event = self.graph.tmem_alloc(tix(t), point(pc), col, cols);
self.graph.annotate(event, Key::of("tmem_permit"), Value::text("cta"));
```

An annotation names a fact the ISA gives the frontend and the graph does not otherwise show.
The PTX frontend annotates three, in `record.rs` with their keys in `declarations.rs`:
`tcgen05_pipeline` (a `tcgen05.ld`/`st` effect's warp), `tcgen05_accumulator` (a
`tcgen05.mma` accumulator effect's chain) and `tcgen05_operand` (an MMA's Tensor Memory
operand reads).

### InOrder

```rust
pub struct InOrder {
    pub name: String,
    pub first: Pattern,
    pub second: Pattern,
    pub scope: Pairing,           // Overlap, or SameValue(key)
    pub through: Option<Path>,    // only where this path runs from the first's issue
}
```

A `first` event and a later `second` event related by `scope` are performed by the hardware
in trace order: the race stage never reports them. A `Pattern` is a conjunction of
`Condition`s (`Present(key)`, `Absent(key)`, `Equals(key, value)`). Use it only for an order
the ISA guarantees, declared once with `GraphBuilder::declare`: a PTX warp's pipelined
`tcgen05.ld`/`st`, a thread's `tcgen05.mma` chain on one accumulator, AMD's DS instructions
of one wave.

## 4. The AMD declaration (`revolta_amd_analysis/src/eval/declarations.rs`)

The LDS performs one wave's DS instructions in issue order:

```rust
InOrder {
    name: "a wave's DS instructions, which the LDS performs in issue order".to_string(),
    first: ds.clone(),   // Pattern::new().with(Key::KIND, "access").with(Key::ASYNC, "ds")
    second: ds,
    scope: Pairing::SameValue(Key::ISSUER),
    through: None,
}
```
