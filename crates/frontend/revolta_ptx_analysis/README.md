# revolta_ptx_analysis

The analysis stage: an abstract interpreter for PTX kernels. It takes a parsed
module, a kernel name and a launch configuration, symbolically executes **one
CTA** under **one deterministic schedule**, and returns:

- the **symbolic outputs**: every written output element as an expression over
  the inputs, unfolded (`revolta_expr::FullOutputs`, which callers lower), and
- the **event graph** of that execution (`revolta_graph::EventGraph`): every
  memory effect, synchronization and async operation, in trace order.

It gives no verdict. It runs no race check and no equivalence check. The
pipeline sends the outputs to `revolta_equivalence` and the graph to
`revolta_graph::check`.

The opt-in `analyze_grid(module, kernel, config, max_ctas)` API executes every
CTA of a bounded grid with independent interpreter state and one common
expression arena. It retains each CTA's graph, merges the written output
indices, and refuses combined outputs if any CTA fails or two CTAs write one
element. It gives no grid verdict: `revolta_pipeline::verify_grid` checks every
graph and the cross-CTA global effects. See [the grid design](grid.md) for
control flow, memory isolation, limits and the shared-memory GEMM example.

```rust
let result = revolta_ptx_analysis::analyze(&module, Some("kernel"), config)?;
let graph = result.graph();                 // always present (partial on abort)
let outputs = result.symbolic_outputs()?;   // only if the run completed
```

## Frontend (`frontend/`)

`frontend/` turns PTX source text into a typed AST. It is the one public module
(`revolta_ptx_analysis::frontend::{parse, ast, ...}`), and it imports nothing else of
the crate.

```
PTX text ──lex.rs──► tokens ──parse.rs──► ast::Module ──instr_parse.rs──► ParsedInstruction
                                          (directives,                    (~105 typed variants,
                                           functions, generic              validated modifiers
                                           instructions)                   and operands)
```

### Stages

1. **Lexer** (`lex.rs`): turns source into tokens. The parser drives it with
   `next()`, `peek()` and `expect(kind)`. `ascii.rs` is a vendored copy of
   std's unstable ASCII-character module, so the frontend builds on stable.
2. **Parser** (`parse.rs`): a Pratt parser producing `ast::Module`: version,
   target, address size, module-level variables, and functions (kernels and
   device functions) with their parameters and bodies. The entry point is
   `parse_module()`. Unknown directive names produce a located `InvalidDirective`
   instead of being silently accepted as generic directives.
3. **Mnemonic resolution** (`instr.rs`): `InstrTrie` maps a dotted mnemonic
   such as `cp.async.bulk.tensor.2d.shared::cluster.global.mbarrier...` to an
   `InstrKind` in one pass over the characters. The parser stores each
   instruction as `InstructionOp::Unparsed { kind, modifiers, operands }`.
4. **Typed instruction parsing** (`instr_parse.rs`): converts an `Unparsed`
   instruction into a strongly typed `ParsedInstruction` (defined in `ast.rs`).
   It checks the modifiers allowed for that kind, operand arity
   (`expect_operands`) and operand shapes, so the later stages never parse
   strings. Both `ret` and `ret.uni` require exactly zero operands.
   `exit`, `brkpt`, and `trap` require zero operands and accept no modifiers.
   `mbarrier.arrive` takes two or three operands.

### Key AST types (`ast.rs`)

- `Module`: top level (version, target, address size, directives).
- `Function`: a kernel or device function with params and body statements.
- `Instruction`: a generic instruction (predicate guard, op, operands).
- `ParsedInstruction`: the typed form, one variant per supported instruction
  family.
- `ScalarType`: `Pred`, or `Signed`/`Unsigned`/`Float`/`Bits` with a width.

The frontend accepts more than the analysis supports. For example, `wgmma`
parses, and lowering rejects it.

### Adding an instruction

Add an `InstrKind` variant and its trie entry (`frontend/instr.rs`), then a
`ParsedInstruction` variant and its parser function (`frontend/instr_parse.rs`).
Then lower it (`lower/`) and evaluate it (`eval/`).

## Pipeline inside the crate

```
PTX text ──frontend/──► ast::Function ──lower/──► LoweredProgram ──eval/──► Interpreter::run ──► AnalysisResult
                          (ir/: linear IR,          (round-robin          { arena, graph,
                           resolved ids)             symbolic execution,    outputs?, stats }
                                                     eval/record.rs builds
                                                     the event graph)
```

### 1. Lowering (`lower/` to `ir/`)

Lowering turns the typed AST into a linear program `LoweredProgram =
IdVec<InstrId, LoweredInstr> + SymbolTable + SourceMap`. Registers become
`RegId`s (class + index), labels become `InstrId`s, and shared/local/global
variables get concrete addresses. `ir/` is the only contract between `lower/`
and `eval/`; neither imports the other. Lowering is split by instruction family
(`arith`, `memory`, `control`, `warp`, `mbarrier`, `tma`, `tcgen05`, `clc`),
and the dispatch is in `lower/mod.rs`. Multi-statement idioms collapse here
(`idioms.rs`): the nvcc `__symexpf` call sequence becomes `UnaryOp::Exp`, and
the `mbarrier.try_wait` retry loop becomes one blocking `MbarrierWaitParity`.
Any other `try_wait`/`test_wait` is a one-shot test (`MbarrierWaitOnce`, CUTLASS's skip-wait):
it returns false, a real outcome while the phase is incomplete and the least synchronized one
(a false result acquires nothing, PTX ISA 9.7.13.15.16), so the thread synchronizes at its later
blocking wait. Where the phase had completed the hardware returns true, so the run checks
a more weakly ordered execution than it. A thread repeating one on an unchanged phase is spinning (`EvalError::OneShotMbarrierWaitSpins`). Tests:
`mbarrier_skip_wait`, `mbarrier_skip_wait_access_before_blocking_wait` (a load before the
blocking wait races), `mbarrier_one_shot_wait_spins`.
Features Revolta does not model (`wgmma`, `activemask`, ...)
are rejected as `LowerError`s. An immediate `mbarrier.init` or `mbarrier.arrive`
count outside `[1, 2^20 - 1]` is an invalid operand; a register count outside it
aborts the run with `EvalError::MbarrierCountOutOfRange`.
A `.reg` redeclared in a nested `{}` block is renamed for that block first (`lower/scopes.rs`),
so the flat register table sees PTX's block scoping. Every cluster holds one CTA: `.maxclusterrank` allows it, a `.reqnctapercluster` of several
CTAs is a `LowerError`, and `.explicitcluster` (or `.reqnctapercluster`) makes the program's
`ClusterLaunch` explicit, which `%is_explicit_cluster` reads. `lower_entries` lowers every
kernel entry of a module without running it (`revolta parse --lower`).
`griddepcontrol` lowers to `Nop`s: Revolta runs one grid, as if its prerequisite grids had
completed before launch.
`barrier.cluster.arrive{.release|.relaxed}` and `barrier.cluster.wait{.acquire}` (PTX ISA
9.7.13.3) are the one-CTA cluster's barrier (`eval/cluster_barrier.rs`): an arrive is
non-blocking, a wait blocks until every non-exited thread arrived in the phase of the thread's
own arrival, and arriving twice before waiting, or waiting without arriving, is
`EvalError::ClusterBarrierMisuse`. A `.relaxed` arrival orders no memory; a release thread
fence before it (`fence.{sc,acq_rel,release}`, `membar`: `FenceRelease::Everything`) releases
what precedes the fence through it, and `fence.mbarrier_init.release.cluster`
(`FenceRelease::MbarrierInits`) does only when everything before it in the thread is an
`mbarrier.init` (or an execution-only collective such as `elect.sync`), else nothing.
`.aligned`'s warp convergence is not modeled (it adds no memory ordering). Tests:
`cluster_sync_orders_shared_exchange`, `cluster_arrive_relaxed_after_fence_orders_exchange`,
`cluster_barrier_two_phases`, `cluster_barrier_counts_an_exited_thread`,
`cluster_barrier_publishes_mbarrier_init`; the races
`cluster_arrive_relaxed_does_not_release_a_store`, `cluster_store_after_fence_is_not_released`,
`cluster_mbarrier_init_fence_releases_no_store`; and the misuses
`cluster_barrier_wait_without_arrive`, `cluster_barrier_arrive_twice`.

### 2. Evaluation (`eval/`)

`Interpreter` holds one register file per thread, byte-addressed memories
(global, shared, local, param), Tensor Memory, mbarrier and tensor-map tables,
and an `ExprArena` all values live in. Every value is a symbolic expression.
Inputs become `InputElement` symbols the first time they are read, and
constants fold eagerly.

- **Scheduling** (`schedule.rs`): run one ready thread until it blocks or
  exits, then fire whatever group is complete (a warp rendezvous, an mbarrier
  phase, a named barrier) and wake its waiters. If nothing can run or fire, the
  run ends **stuck** (deadlock). Exited threads count as arrived (Sync').
- **Concreteness**: addresses, branch conditions and sync parameters must be
  concrete, i.e. depend only on thread ids and concrete parameters. Otherwise the
  run fails with `NotConcrete`. One CTA runs, block (0, 0, 0) unless `AnalysisConfig::cta`
  (a launch file's `cta`) names another. This path checks only that CTA;
  `analyze_grid` explicitly enumerates the grid.
- **Families**: `arithm.rs` (ALU, `cvt`, width canonicalization; the float-bit idioms
  through `revolta_expr::arithmetic`), `warp.rs`
  (`shfl`, `ldmatrix`, `mma.sync`, `wmma`, warp-scoped `tcgen05`),
  `cp_async.rs`, `async_bulk.rs` (TMA, `cp.async.bulk`), `mbarrier.rs`,
  `tcgen05.rs` + `tcgen05_mma.rs` (`tcgen05.mma`, and `tcgen05.cp` of a
  descriptor-described shared-memory matrix into Tensor Memory), `tensormap_replace.rs`,
  `cluster_launch_control.rs` (under the never-steal assumption).
- **Errors** (`error.rs`): `EvalError` covers things the execution itself
  cannot continue past: out-of-bounds, uninitialized reads reaching an output,
  `trap`, barrier count mismatches, and so on. Data races are **not**
  `EvalError`s. They are found later by the graph checks.

### 3. Recording the event graph (`eval/record.rs`)

The interpreter calls a `record_*` hook at each effect and sync point. Each
hook translates the event into `revolta_graph::GraphBuilder` calls. A small
`Recording` struct holds producer-side bookkeeping: the forming generation of
each named barrier, warp op and mbarrier, the MMAs awaiting a commit, and the
`tcgen05.ld/st` awaiting a wait. Execution never reads any of it, so recording
cannot change behavior.

| hook                                         | records |
|----------------------------------------------|---------|
| `record_mem_access`, `record_tmem_*`         | a `MemAccess` (thread event, or an async op's effect via `AccessOrigin::Async`) |
| `record_barrier_arrival` / `_fire`           | named-barrier generation: contributions, exited arrivals, completion, resumes |
| `record_warp_op_arrival` / `_entry`, `record_collective_exit` | the `Entry` and `Exit` generations around each warp op |
| `record_mbarrier_init` / `_arrival` / `_expect_tx` / `_complete_tx` / `_progress` | an mbarrier lifetime, its pre-init phase, its phases and their contributions |
| `record_mbarrier_wait` / `_wake`             | `WaitStart`, and `Resume` into the latest completed phase |
| `record_async_issue`, `record_tracked_by_mbarrier`, `record_mma_commit`, `record_tcgen05_wait`, `record_group_wait` | async ops and the generations tracking their completion |
| `record_exit`                                | `Exit` |

See `crates/revolta_graph/README.md` for the full graph model and a worked
example.

### 4. Result (`analysis.rs`)

`AnalysisResult` always holds the arena, the graph, `Stats` and per-kind
op counts. Symbolic outputs are present only if every thread exited and
every output element read back. Otherwise `OutputsUnavailable` says why
(`Aborted`, `Stuck`, `Extraction`). `Provenance` records the launch and
target.

## Configuration (`config.rs`)

`AnalysisConfig`: block/grid dims, positional `ParamValue`s (int, float,
symbolic float, array pointer), `ArrayDef`s (`Input`, `Output`, `InputOutput`,
`IndexInput`), module-global values and dynamic shared size. `validate()`
rejects ambiguous configs. Symbol identity comes only from config names, never
from PTX register names.

`launch_file.rs`: `LaunchFile::from_json` reads a JSON launch file (`revolta
analyze --config`) into the kernel it names and a validated
`AnalysisConfig`. Arrays take a `dtype` and a `shape` and are laid
out on 64 KiB boundaries unless given a `base`; params are `{"int": N}`,
`{"float": X}`, `{"sym": name}` or `{"ptr": array}` with an optional `name`
label; unknown keys are errors. The module docs give the full format.

## Module layout

Every module but `frontend` is private. `lib.rs` re-exports the public API (`analyze`, `lower_entries`,
`AnalysisResult`, `AnalysisConfig`, `EvalError`, `LowerError`, `Stats`,
`write_op_counts`, ...), so dead code is flagged by rustc. Logging (barrier
fires, deadlocks, launch stats) is behind the `logging` feature.

## Tests

Only inline unit tests of internals (e.g. `lower/tests.rs`). Every PTX-driven
test is end-to-end in `revolta_pipeline/tests/`.

### Packed halves in `selp` and `mma.sync` fragments

`selp.b32` with a packed-pair arm selects each half under the predicate (vLLM hadacore's
fragment swap). An `mma.sync`/`wmma` f16 or bf16 fragment half that is a concrete word decodes
at the operand type (a zero-filled tile is +0, hadacore's Hadamard constants `0x38003800` are
0.5), and a never-written shared word gives two undefined halves, an error only if they reach an
output (FlashAttention-2's unloaded tail rows). Tests: `selp_of_packed_pairs`,
`mma_fragment_of_a_constant_word`, `mma_fragment_of_a_zero_filled_word`, and the rejected
`mma_fragment_of_an_unwritten_word_reaches_the_output`.

### Float tests on raw bits

nvcc compares floats against special values on their bits: `setp.eq.b32 x, 0xFF800000` for
`x == -INFINITY`, `and.b32 x, 0x7fffffff` then `== 0` for `fabsf(x) == 0`. When `x` is a typed
float operation, the comparison constant is read as a float of the same width and the mask as
`|x|`: bit equality is value equality except for NaN (outside the model) and the two zeros, which
the reals identify. Test: `float_bit_comparisons` (also `(a + b) == bits(1.0)` is `(a + b) == 1`).
The readings of the bits themselves (the bit equality, the magnitude mask, libdevice's sign
transfer `(x & sign) | y`, its `logf` exponent field and mantissa and its `expf` exponent scale,
an unsigned `<` of a float's bits) are `revolta_expr::arithmetic`'s `compare`, `sign` and
`float_fields`, shared with the AMD frontend, as `selp`'s reading of a clamp as `max`/`min` is
its `select`, `lop3`'s truth table and f16 sign injection its `lut`, `.relu`/`.sat` its `clamp`,
`cvt.rzi`'s rounding and saturation its `convert`, and every concrete bit pattern read at a
float type (`eval/float_bits.rs`, which only maps PTX's types to formats) its `encoding`.

### vote.sync, redux.sync, brev, bfind

`redux.sync` (PTX ISA 9.7.13.11) is a warp collective over its member mask: every member gets
the operation over all members' values (integer add/min/max/and/or/xor, f32 min/max with `.abs`),
symbolic values combined as add/min/max/bit expressions. Test: `redux_sync_ops`.


`vote.sync` (PTX ISA 9.7.13.6) runs as a warp collective over its member mask: `.ballot`
sets bit `i` for mask lane `i` whose predicate (optionally `!`-negated) holds, `.all`/`.any`/`.uni`
reduce the members' predicates; an exited mask lane is an error, since every mask lane must
execute it. `brev` and `bfind{.shiftamt}` (signed operands search for the first bit unlike the
sign; no such bit gives `0xffffffff`) fold concrete words and reject symbolic ones. Tests:
`vote_sync_modes`, `vote_sync_with_an_exited_mask_lane`, `brev_bfind`.

### Float outputs from bit patterns

A launch file's float `dtype`s are kept in `AnalysisConfig::float_arrays`: a concrete integer stored
to such an output (`mov.b32 %r, 0xff800000; st.global.b32`) reads back as the float of that type, so
it compares with a spec's value. Test: `masked_logit_bits_are_minus_infinity`.
