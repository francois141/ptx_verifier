# The graph checks: algorithms and implementation

`revolta_graph::check_graph(&EventGraph) -> GraphReport` runs four stages (`Property`),
in three folders. No other check exists, and no stage holds ISA knowledge: what an ISA adds is
the custom checks its frontend registers and labels ([framework.md](framework.md)).

```
src/check/synchronization/      which generation each operation belongs to
    counter.rs                  the counted objects and the contributions that move a counter
    order.rs                    extraction: execution and memory orders, vector-clock closure
    separation.rs               stage 1 (Separation): Weft's generation separation
src/check/races/                a question of the extracted memory order's closure
    conflict.rs                 stage 3 (Conflicts): data races over overlapping effects
    declared.rs                 the frontend's InOrder declarations
src/check/custom/               the frontend's custom checks, one algorithm per builtin
    ordered.rs                  ORDERED(k)                    \
    before.rs                   BEFORE(k1, k2)                 | stage 4 (Rules),
    between.rs                  BETWEEN(k_start, k_eff, k_end) | over the memory order
    through.rs                  THROUGH(k1, k_via, k2)        /
    prefix.rs                   PREFIX(Δr, Δt): stage 2 (Prefixes), over the execution order
    flow.rs                     Dinic max-flow, minimum-weight ideal as one min cut
    scope.rs                    which labeled events a scope relates; actors
src/check/suite.rs              check_graph(), GraphReport, GraphConclusion
```

```
   HappensBefore::extract(∅, Execution) ──► Separation: separate() ──► refused objects
                       │
   extract(refused, Execution) ──► Prefixes: check_prefixes()
   extract(refused, Memory)    ──► Conflicts: check_conflicts(), Rules: check_custom()
```

A refused object adds no edge to either order, so every stage runs whatever an earlier one
found: an unproved generation can only make later stages fail, never pass.

Every result is a `PropertyResult` (`Pass(evidence) | Fail(violations) | Unknown(unresolved)`).
`GraphReport::conclusion()` decides as follows:

* `Rejected { failed, deadlock }` if any stage fails or the trace is stuck.
* Otherwise `Verified` if the trace completed and all four stages passed.
* Otherwise `Unknown`, with the reasons (an aborted trace, each stage's unresolved findings).

---

## Extraction: the two orders and their closure (`order.rs`)

### Edges

Both orders share three kinds of edge:

* Program order.
* An async op's issue before its effects and its completion.
* An admitted generation's contributions before its completion, and the completion before
  each of its releases (`Resume` events). An `mbarrier.init` precedes its pre-init phase's
  completion.

The two orders differ in which contributions are edges:

* **`Relation::Execution`**: every contribution. This is what *must have executed* before
  what, and generation membership depends on it. An `elect.sync`, a relaxed arrival, an
  async-tracked arrival and a copy's completion all order execution.
* **`Relation::Memory`**: only the contributions that `joins()` accepts. These are release
  arrivals, `Blocking` contributions except an `ExecutionOnly` collective's, `FenceRelease`
  and async completions. An async completion carries the op's own effects and the async
  effects that reached its issue, but never the issuer's own accesses (PTX ISA 9.7.9.25.2).
  A `cp.async.mbarrier.arrive` or a TMA `complete_tx` therefore does not publish the store
  that preceded it.

"mbarriers are program order everywhere" is this model. The only cross-thread memory edges
are init → pre-init phase → its waiters, and the joining contributions → completion → the
blocking waits that resume from it.

The objects that phase 1 *refused* contribute no edge to either extracted order.

### Representation

Events are numbered in trace order, and every edge runs forward. One sweep therefore computes
the closure. It keeps one vector clock per thread over thread positions. Thread `t`'s `k`-th
event has `Position(k)`, counted from 1.

* A thread event gains cross-thread predecessors only at a `Resume`. The sweep records a
  *stamp* at each resume, `releases[t] = [(position, stamp)]`. A thread event's clock is its
  thread's last stamp at or before it, with its own component raised to its position. The
  cost is one clock per release, not one per event.
* At a generation's completion, the sweep joins the stamps of its edge contributions
  (`completion_stamp`), and each of its releases joins the result.
* An async event shares its op's issue's predecessors (`anchor`). It reaches later events
  only through its op's **observers**: the releases of admitted generations its completion
  contributes to.
* A **stamp** has two clocks:
  * `full` orders thread events.
  * `observed` holds the releases whose observed async effects reach the point.

  In the memory order an async completion adds the issue's `full ⊔ observed` to the
  generation's `observed` only. Other joins merge both clocks.

### Queries

`precedes(a, b)` decides `a <_H b` strictly:

* `a` a thread event at `(t, p)`: `full_b[t] ≥ p`.
* `a` an async effect of op `o`: some observer `r = (t, p)` of `o` has
  `full_b[t] ≥ p ∨ observed_b[t] ≥ p` (or `r = b`). Two events of one op are ordered only
  effect → completion.
* `a` a generation completion: one of its releases reaches `b`.

Each query costs one binary search over `b`'s thread stamps. `view(b)` materializes `b`'s
stamp once, for many queries against one `b` (the race check).

---

## Phase 1: generation separation (`separation.rs`)

Phase 1 is Weft's criterion, with one rule for every counted object. It runs over the
*candidate* execution order, which admits every generation. This is how Weft justifies its
own edges: every path used to separate generation `k + 1` from `k` runs forward in the trace,
so it only uses generations already completed, by induction over trace position.

For each counted object and each consecutive pair `(k, k + 1)` of its generations (pre-init,
phase 0, phase 1, ...):

```
for all operations v of k + 1, with program predecessor p:
    ok if some release r of k has r ≤ p                       -- k observed complete
    ok if ENTRIES(k) ≠ ∅ and every e ∈ ENTRIES(k) has e ≤ p   -- k's updates all applied
    else STARTSEARLY(k, v)
for all waits w of k, if UPDATES(k + 1) ≠ ∅:
    ok if some u ∈ UPDATES(k + 1) has w < u
    else WAITSLATE(k, w)
```

* **Operations of `k + 1`** (`operations()`):
  * Its thread contributions.
  * The *issue* of every async op whose completion counts bytes on it. A copy's
    `complete_tx` lands at any time after its issue.
  * The `WaitStart` immediately before each of its releases.
* **Waits of `k`** (`waits()`): the `WaitStart` before each release of `k`.
* **`ENTRIES(k)`**: `k`'s contributions. A pre-init phase's single entry is its `init`, so
  every operation of phase 0 must follow the init.

**Why it suffices.** The `PREFIX` checks show that a generation completes only once *all* its
updates are applied.

* `STARTSEARLY` makes `k`'s completion precede `v`. A release of `k` follows `k`'s
  completion. Alternatively, all of `k`'s updates precede `v`, and then `k` completed before
  `v`. Either way `v` cannot be counted in `k`, and a parity wait of `k + 1` cannot return
  through `k − 1`, the earlier phase of the same parity.
* `WAITSLATE` makes some update of `k + 1` follow `w`. Then `k + 1` cannot complete before
  `w` starts, so `w` cannot bind `k + 2`.

An object with any violation is **refused**: its generations add no edge to the extracted
orders. The stage still runs, with fewer edges and therefore more races.

`Unseparated::StartsEarly { object, previous, next, operation }` and
`Unseparated::WaitsLate { object, previous, next, wait }` name the witnesses.

---

## `PREFIX`: prefix completion by minimum cut (`custom/prefix.rs`, `custom/flow.rs`)

### The counter

A frontend registers one `Prefix { arrivals: n }` check per barrier whose counter rises and
falls (`Scope::Generation(object)`), and labels each update with its delta `(Δr, Δt)` and the
generation it counts in. The checker derives the rest. A generation holds a potential
`Φ = λ·r + t`:

* `r` is the number of arrivals still pending, and `t` the number of transaction bytes still
  pending.
* `Φ` starts at `Φ0 = λ·n`.
* Each update adds its weight `λ·Δr + Δt`.
* `λ = 1 + max(Σ positive Δt, Σ |negative Δt|)` over the generation, so `|t| < λ`.

Therefore `Φ = 0` exactly when `r = 0` and `t = 0`, which is completion. `Φ ≤ 0` exactly
when `r < 0`, an over-arrival, or `r = 0 ∧ t ≤ 0`. Only updates of nonzero weight are kept; a
generation with none is not checked (an mbarrier's pre-init phase has none). A barrier that
only counts down needs no `PREFIX`: an incomplete set of its arrivals stays positive.

### The obligation

In any execution the extracted execution order allows, consider the updates of `k` applied
at any moment. They form an **ideal** (a downward-closed set) of `(U_k, <_H)`. Phase 1 keeps
every other generation's updates out of `U_k`. Hence:

```
for all PREFIX checks, generations k of their barrier with counter (Φ0, U):
    k completed in the trace and Φ0 + w(U) ≠ 0  → UNBALANCED(k)
    k completed: for each maximal update m of U:
        I ← the minimum-weight ideal of (U, <_H) that excludes m
        Φ0 + w(I) ≤ 0                           → PREMATURE(k, I, m)
    k open (and the trace did not abort):
        I ← the minimum-weight ideal of (U, <_H)
        Φ0 + w(I) ≤ 0                           → PREMATURE(k, I)
```

A proper ideal excludes at least one maximal element. The minimum over the maximal `m`
(each `m` forced out) is therefore the minimum over proper ideals. A completed generation
must not complete on a proper ideal. An open one must not complete at all, unless the trace
aborted before it could: a partial graph is inconclusive anyway.

### Minimum-weight ideal = one minimum s-t cut (`WeightedOrder::minimum_ideal`)

This is Picard's reduction, ported from SentryWard's `MinimumWeightIdealSolver`. The network
has one node per update, plus a source `s` and a sink `t`:

* `s → v` with capacity `−w(v)` for `w(v) < 0`, and `v → t` with capacity `w(v)` for
  `w(v) > 0`.
* `v → u` with infinite capacity for every `u <_H v`. If `v` is on the source side, so is
  every element below it, so the source side is an ideal.
* `m → t` with infinite capacity to force `m` out. Every element above `m` follows it out
  through the infinite edges.

For an ideal `I` taken as the source side, the cut costs
`Σ_{v∉I, w<0} |w(v)| + Σ_{v∈I, w>0} w(v) = Σ_{w<0} |w| + w(I)`. The minimum cut is
therefore the minimum-weight ideal. `flow.rs` runs Dinic's algorithm (BFS levels, DFS
blocking flow with per-node edge pointers) and reads the ideal as the residual graph's
source side. The checker recomputes `w(I)` from the members rather than trusting
`maxflow − Σ|neg|`.

### Keeping it cheap

* **Bound first.** For a candidate `m`, `Φ0 + Σ_{u≠m} min(w(u), 0)` bounds every ideal
  without `m` from below. If the bound is positive, no cut is needed. This settles the usual
  `arrive.expect_tx` + TMA phase without a flow.
* **Maximality only for hard candidates.** Maximal updates are only computed among the
  candidates whose bound fails.
* **Size cap.** The order on `U` is quadratic, built from `precedes` queries over the
  execution order. Past 4096 updates the generation is `Unknown`.

`PrefixViolation::Premature { generation, applied, pending, potential }` returns the ideal
itself. It is a concrete early-completion witness: these updates, without `pending`, bring
the counter to `potential ≤ 0`.

---

## Races: transitive-closure queries (`races/conflict.rs`)

Every two overlapping accesses, at least one a write, must be ordered by the memory order,
unless they commute. A location is a byte of global or shared memory, or one Tensor Memory
cell (lane, column). Only `Access` events are effects here; everything else an ISA requires
of other events is a custom check.

**Detection** is one pass in trace order, with a **frontier** per location:

```
for all effects b in trace order, locations l of b:
    for all x in NEEDED(frontier(l), b): if not x <_H b then l is racy
    frontier(l) ← UPDATE(frontier(l), b)
```

| Class of `b` | `NEEDED` | `UPDATE` |
|---|---|---|
| read | the writes | add `b` to the reads, dropping reads `r <_H b` |
| exclusive write (ordinary, atomic) | writes ∪ reads | writes ← {b}, reads ← ∅ |
| commuting write of class `c`, group of class `c` open | the group's `before` ∪ reads | add `b` to the group |
| commuting write of class `c`, otherwise | writes ∪ reads | open a group: `before` ← writes ∪ reads, writes ← {b} |

The commuting classes are reductions with one `ReductionOp`, and mbarrier operations: graph
`OrderingKind`s, not ISA knowledge.

**Why it finds every racy location.** An entry leaves a frontier only when a later entry
`y` with `x <_H y` replaces it. Take a later `b` with `y <_H b`: then `x <_H b` by
transitivity. If `y` and `b` are unordered, `(y, b)` is found instead, at the same location.
So a location holding some unordered conflicting pair is found racy.

**Enumeration.** The frontier hides pairs behind the one it finds (`w0 <_H w2`, `r3`
unordered with both: only `(w2, r3)` meets the frontier). So when a location is racy, a
second pass collects every checked access at the racy locations and reports **every**
unordered conflicting pair there, by location then later effect, each pair once, capped at
4096. Race-free kernels never pay for it.

**Exemptions:**

* Two effects of one async op, which are one instruction.
* Two effects that a frontend's `InOrder` declaration relates (both match its pattern and its
  scope). The hardware performs them in trace order: AMD's DS instructions of one wave, a PTX
  warp's pipelined `tcgen05.ld`/`st`.
* Two unordered atomics are `Unknown`: their order is outside the contract.

Precomputation (`declared.rs`): per `InOrder` declaration, its matching events with their
scope value, so a pair query is two map lookups.

## Custom checks (`custom/`)

`check_custom` runs every registered check but `PREFIX` over the memory order `<_H`, each on
the events labeled with its keys. Three facts keep them linear in the labeled events:

* **Edges run forward in the trace**, so only the earlier event of a pair can precede the
  other.
* **One event per actor.** An *actor* is a thread, or one async op. A thread's events are
  totally ordered by program order; an async op's effects share their predecessors (its
  issue's) and their successors (its completion's observers). To show an actor's events all
  precede `b`, its latest suffices; to show they all follow `s`, its earliest.
* **Scopes** (`scope.rs`). `Scope::Address` indexes one key's events per 64-byte granule (or
  64-column Tensor Memory granule) and space, then filters by exact `Footprint::overlaps`. Any
  other scope is one resource: every labeled event relates to every other.

**`ORDERED(k)`** (`ordered.rs`). For each member `b`, each actor's latest member in scope
earlier than `b` must precede `b`.

**`BEFORE(k1, k2)`** (`before.rs`). For each `second` event `b`, each actor's latest `first`
event in scope must precede `b`. A `first` later than `b` in the trace is the violation.

**`BETWEEN(k_start, k_eff, k_end)`** (`between.rs`). A second `start` or `end` is a
violation (a double allocation or free). With `s` the start and `d` the end: `s` precedes
each actor's earliest effect; each actor's latest effect precedes `d`; `s` precedes `d`. An
effect of a lifetime with no start is a violation, and so is a missing end under
`End::Required`, on a completed trace only (on a prefix it may lie past the end).

**`THROUGH(k1, k_via, k2)`** (`through.rs`). For each `second` event `b` and each actor, take
the actor's latest `first` event `a` in scope with `a <_H b`; it covers the actor's earlier
ordered events, because a path from it is a path from them. An unordered pair is the race
stage's. The path is searched greedily: the frontier starts as `{a}`; for each via key, on
each thread its `Placement` allows, take the **earliest** event labeled with it, in scope
with `b`, that some frontier event precedes. "Follows the frontier" is upward closed along a
thread's program order and "precedes `b`" is downward closed, so the earliest candidate is
the best one. The path exists if some final frontier event precedes `b`.

A failure is `RuleViolation { check, name, first, second }`: the two events the builtin
requires ordered (or connected), `second` being `None` when the event `first` needs is
missing.

---

## Validation

The four stages replace the ten checks of the Revolta v2 design. On every kernel of the
`ptx_tests`, `amd_tests` and `trainium_tests` targets they conclude as the ten did, except:

* **`tcgen05.mma` and `tcgen05.cp` kernels (out of scope, `Unchecked`):** `Unknown`, unless
  a checked obligation fails. The accepted ones still compare their outputs: a run whose only
  unresolved obligations are unchecked effects counts as covered everywhere else.
* **`announcements_unordered_before_another_threads_arrival`:** `Unknown` becomes
  `Rejected`. The prefix check exhibits the early completion: the other thread's arrival
  alone brings `Φ` to 0 while a copy is in flight.

What the ten checks did with dedicated code is now a custom check the PTX frontend registers
(`eval/rules.rs`): the tensor-map and proxy fences, the Tensor Memory lifetime (use between
allocation and deallocation, deallocation before reallocation, every allocation freed), the
total order of allocations, the permit, the mbarrier lifetime and the mbarrier prefix. The
`tcgen05.ld`/`st` pipeline and AMD's in-order DS are `InOrder` declarations.

The PTX suites follow the stages: `separation_tests.rs`, `prefix_tests.rs`,
`memory_conflict_tests.rs` (Conflicts) and `rule_tests.rs` (one test per PTX rule family).
