# The graph checks' frontend interface

This document is for frontend authors: what an interpreter records, and how it declares the
ordering obligations of its ISA, so that the graph checks (`revolta_graph_check::check_graph`)
can enforce them. How the checks run is in [checks.md](checks.md).

The interface has two layers:

1. **Synchronization**, recorded with the existing `GraphBuilder` calls. The checker
   interprets it generically: it never asks which instruction a barrier came from.
2. **Properties and declarations.** Every event carries key/value properties. Some are
   intrinsic; the frontend can add more. Over them the frontend declares what its ISA adds
   to the synchronization: ordering **rules**, events the checks leave **unchecked**, and
   pairs its hardware performs **in order**. Declarations are data stored in the graph
   (`EventGraph::declarations`).

The checker has no per-ISA code: no instruction name, async-op kind or lane count appears in
`revolta_graph_check`. Each frontend depends only on `revolta_graph`, and keeps all its
declarations in one module:

| Frontend | Module | Declares |
|---|---|---|
| PTX | `revolta_ptx_analysis/src/eval/declarations.rs` | 11 rules, 2 unchecked, 1 in order |
| AMD | `revolta_amd_analysis/src/eval/declarations.rs` | 1 in order |
| NKI | — | nothing: its ordering policy is graph edges |

## 1. Synchronization the checker understands

A frontend records synchronization objects, their generations, the contributions to each
generation and the releases (resumes) from it, exactly as today. The checker classifies
objects in two groups.

**Counted objects** reuse one counter across generations, so the checker must prove which
generation each operation belongs to:

| Object | Its generations | Initial potential `Φ0` |
|---|---|---|
| `Mbarrier { expected_arrivals: n }` | `MbarrierPreInit`, then `MbarrierPhase` 0, 1, ... | `λ·n` |
| `NamedBarrier` | `Barrier { arrivals }` | `FullCta`: thread count; `Count(b)`: `b` |
| `ClusterBarrier` | `ClusterBarrierPhase` | thread count |

**Uncounted objects** have one-shot generations whose membership holds by construction:
warp and warpgroup collectives, the `cp.async`/bulk group waits, and NKI dependencies.

### What each contribution means

| `ContributionKind` | Counter weight | Execution order | Memory order (*joins*) |
|---|---|---|---|
| `Arrival { count c, expect_tx x, Release }` | `x − λc` | edge | edge |
| `Arrival { .., AsyncTracked }` (`cp.async.mbarrier.arrive`, `tcgen05.commit`) | `x − λc` | edge | — |
| `Arrival { .., Relaxed }` (`barrier.cluster.arrive.relaxed`) | `−λc` | edge | — |
| `Blocking` (`bar.sync`, a collective) | `−λ` | edge | edge, except an `ExecutionOnly` collective |
| `ExpectTx { x }` | `+x` | edge | — |
| `CompleteTx { x }` | `−x` | edge | — |
| `AsyncCompletion { op, x }` | `−x` | edge from the op's issue | carries the op's effects and the async effects observed before its issue, never the issuer's own accesses |
| `FenceRelease` | — | edge | edge |
| `Exited` | `−λ` | edge | — |

`λ` is `1 + max(announced bytes, completed bytes)` of the generation, and is 1 for barriers.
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
  in every lane (`EventGraph::footprint`), so rules can relate it to the accesses of those
  cells with `Scope::Overlap`. PTX does, for the allocation's lifetime.
* **Out of scope** is a declaration, not a convention: see `Unchecked` below.

## 2. Properties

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
The PTX frontend annotates three, all in `record.rs` with their keys in `declarations.rs`:

| Key | On | Value | Why |
|---|---|---|---|
| `completion_fences_proxy` | effects of bulk copies, TMA loads, CLC responses | `proxy.async` | their observed completion is a proxy fence (PTX ISA 9.7.9.25.2) |
| `tmem_permit` | `tcgen05.alloc`, `relinquish_alloc_permit` | `cta` | the CTA's one allocation permit |
| `tcgen05_pipeline` | `tcgen05.ld`/`st` effects | `Int`: the warp | ISA 9.7.18.6.2 pipelines one warp's pairs |

## 3. Declarations

A frontend creates its graph builder and declares, once, before recording:

```rust
pub(in crate::eval) fn graph_builder(provenance: Provenance) -> GraphBuilder {
    let mut graph = GraphBuilder::new(provenance);
    for declaration in declarations() {
        graph.declare(declaration);   // impl Into<Declaration>: a Rule, Unchecked or InOrder
    }
    graph
}
```

```rust
pub enum Declaration {
    Rule(Rule),           // an ordering obligation: the Rules stage enforces it
    Unchecked(Unchecked), // events outside the model: skipped, the graph concludes Unknown
    InOrder(InOrder),     // pairs the hardware orders with no recorded synchronization
}
```

All three select events with a `Pattern`, a conjunction of `Condition`s: `Present(key)`,
`Absent(key)` or `Equals(key, value)`, built as `Pattern::new().with(k, v).without(k)
.having(k)`. A `Scope` relates two events:

* `Overlap`: their footprints (`EventGraph::footprint`) overlap in one space: bytes, or
  Tensor Memory cells, including an allocation's columns. This is the memory-cell case.
* `SameValue(key)`: they carry the same value for `key`, for example the same annotated name.

### Rules

```rust
pub struct Rule {
    pub name: String,
    pub first: Pattern,          // a: the earlier side, in the trace
    pub second: Pattern,         // b: the later side
    pub scope: Scope,            // which (a, b) are related
    pub requirement: Requirement,
}
```

A rule relates every `a` matching `first` and `b` matching `second` in scope, `a` earlier than
`b` in the trace. Ordering means the extracted memory order `<_H`. The `Requirement`:

* `Before`: `a <_H b`.
* `Through(paths)`: if `a <_H b`, at least one path runs between them. A `Path` is a
  sequence of `Step`s: `a <_H s1 <_H ... <_H sn <_H b`, each `si` a thread event matching its
  step's pattern. A pair with `a` and `b` unordered is left to the race stage.
* `FollowedBy`: every `a` has a later `b` in scope with `a <_H b` (existence, for example "is
  freed"), checked on a completed trace only.

A `Step` has a `placement` (`Anywhere`, `OnFirst`: on the thread `a` acts for, `OnSecond`) and
an `agreement` (`Free`, `WithFirst(key)`, `WithSecond(key)`: the step carries the same value
as `a`, or as `b`, for `key`).

### Unchecked

```rust
pub struct Unchecked { pub name: String, pub events: Pattern }
```

The events matching `events` are behavior the checks do not model. The race and rule stages
skip them, and the race stage is `Unknown` with "`name` is outside the checked fragment", so
no graph holding one is `Verified`.

### InOrder

```rust
pub struct InOrder { pub name: String, pub events: Pattern, pub scope: Scope }
```

Two events matching `events`, related by `scope`, are performed by the hardware in trace
order: the race stage never reports them. Use it only for an order the ISA guarantees.

## 4. The PTX declarations (`revolta_ptx_analysis/src/eval/declarations.rs`)

The helpers `kind(name)` (= `Pattern::new().with(Key::KIND, name)`) and
`access(proxy, mode)` (= `kind("access")` with `Key::PROXY` and `Key::MODE`) build every
pattern.

**Proxy fences (PTX ISA 9.7.14.4, 9.7.9.25.2): `proxy_rules()`.** Per space `S` in
{global, shared}, two rules over `Scope::Overlap`, each `Through` four one-step paths: a
`fence.proxy.async` over `S` or over all spaces, on either side's thread:

```rust
Rule {
    name: format!("generic write before async-proxy read ({space})"),
    first:  in_space(access("generic", "write")),
    second: in_space(access("async", "read")),
    scope: Scope::Overlap,
    requirement: Requirement::Through(fences),   // {S, all} × {OnFirst, OnSecond}
}
```

The other direction, `async-proxy write before generic read`, also requires
`.without(COMPLETION_FENCES_PROXY)` of `first`: an observed TMA completion is its own fence.

**Tensor-map release and acquire.** A two-step path: a release on the writer's thread, then
an acquire *of that map* on the TMA's thread:

```rust
Rule {
    name: "generic write before tensor-map read".to_string(),
    first: access("generic", "write"),
    second: access("tensormap", "read"),
    scope: Scope::Overlap,
    requirement: Requirement::Through(vec![Path(vec![
        Step::new(fence("tensormap.release"), Placement::OnFirst),
        Step::new(fence("tensormap.acquire"), Placement::OnSecond)
            .agreeing(Agreement::WithSecond(Key::ADDRESS)),
    ])]),
}
```

**Tensor Memory (`tcgen05` memory management): `tensor_memory_rules()`.** With
`tensor_access = kind("access").with(Key::SPACE, "tensor")`:

| Rule | `first` | `second` | Scope | Requirement |
|---|---|---|---|---|
| tcgen05.alloc before each use of its columns | `kind("tmem_alloc")` | `tensor_access` | `Overlap` | `Before` |
| each use of a cell before the tcgen05.dealloc of its column | `tensor_access` | `kind("tmem_dealloc")` | `Overlap` | `Before` |
| tcgen05.dealloc before the reallocation of its columns | `kind("tmem_dealloc")` | `kind("tmem_alloc")` | `Overlap` | `Before` |
| each tcgen05.alloc freed by a tcgen05.dealloc of its columns | `kind("tmem_alloc")` | `kind("tmem_dealloc")` | `Overlap` | `FollowedBy` |
| the CTA's tcgen05.allocs in one order, so their column counts never grow | `kind("tmem_alloc")` | `kind("tmem_alloc")` | `SameValue(tmem_permit)` | `Before` |
| tcgen05.alloc before every relinquish_alloc_permit | `kind("tmem_alloc")` | `kind("tmem_relinquish")` | `SameValue(tmem_permit)` | `Before` |

The column-count rule needs only the order: along the one order every schedule then shares,
the interpreter's allocator checks the counts never grow.

**The `tcgen05.ld`/`st` pipeline (PTX ISA 9.7.18.6.2).** One `InOrder`: one warp's
`tcgen05.ld` and `tcgen05.st` effects, annotated with their warp, are performed in issue
order:

```rust
InOrder {
    name: "a warp's tcgen05.ld and tcgen05.st, implicitly pipelined".to_string(),
    events: kind("access").having(TCGEN05_PIPELINE),
    scope: Scope::SameValue(TCGEN05_PIPELINE),
}
```

**Out of scope, as in the paper.** Two `Unchecked`: the accesses of `tcgen05.mma` and
`tcgen05.cp`:

```rust
Unchecked { name: op.to_string(), events: kind("access").with(Key::ASYNC, text(op)) }
```

## 5. The AMD declaration (`revolta_amd_analysis/src/eval/declarations.rs`)

The LDS performs one wave's DS instructions in issue order:

```rust
InOrder {
    name: "a wave's DS instructions, which the LDS performs in issue order".to_string(),
    events: Pattern::new().with(Key::KIND, Value::text("access")).with(Key::ASYNC, Value::text("ds")),
    scope: Scope::SameValue(Key::ISSUER),
}
```

## 6. Adding an obligation

1. Decide which events it relates. If intrinsic keys do not single them out, annotate the
   events where the interpreter records them, with a key defined in `declarations.rs`.
2. Choose the scope: overlapping memory, or a shared value.
3. Choose the declaration:
   * an order the program must establish: a `Rule` with `Before`, `Through` a path of
     fences, or `FollowedBy` for an event that must eventually follow;
   * an order the hardware guarantees: `InOrder`;
   * behavior Revolta does not model: `Unchecked`.
4. Add it to the frontend's `declarations()`. The checker reports a broken rule as
   `RuleViolation { rule, name, first, second }`, with no checker change.

Obligations about counts rather than order stay with the interpreter, which sees the one
order: for example, the allocator's non-increasing `tcgen05.alloc` column counts, once the
column-count rule has made that order the only one.
