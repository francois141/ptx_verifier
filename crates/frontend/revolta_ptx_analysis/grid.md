# Bounded PTX grid analysis

`analyze_grid(module, kernel, config, max_ctas)` executes every CTA of a small
grid. `revolta_pipeline::verify_grid` checks their graphs and cross-CTA global
effects, and its `solve` method checks the union of outputs against a spec.
The existing single-CTA APIs and command-line behavior remain unchanged.

## State and control flow

The kernel is lowered once. Each CTA gets a fresh interpreter with its own
registers, predicates, shared and thread-local memory, scheduling state,
barrier generations, mbarriers, async groups, TMA state, Tensor Memory and
tensor-core operations. `%ctaid` selects the actual coordinates; `%nctaid`
continues to describe the full grid. Each cluster still contains one CTA, as
required by the existing lowering rules.

CTAs may follow different control flow. Every CTA executes and is checked;
there is no representative-CTA argument. A bounds check in a tail tile, a
CTA-dependent early exit, or a deadlock in a later CTA is observed directly.
Existing unsupported instructions still fail lowering or execution. A partial
or aborted execution cannot supply complete grid outputs.

The expression arena is append-only and moves from one interpreter to the
next, so all graphs and outputs use one expression identity space. Input
symbols keep their configured array names and element indices. Sharing this
arena does not share mutable interpreter state or reuse another CTA's work.

## Graphs and global memory

Each CTA retains its entire event graph in a separate namespace, including its
terminal state. Its ordinary graph checks run on that graph. Equal shared
addresses, thread numbers, barrier IDs and Tensor Memory coordinates in two
CTAs therefore cannot alias or accidentally synchronize.

Every CTA starts from the launch's original global inputs and module-global
values. Enumeration order introduces no inter-CTA happens-before edges and
does not let one CTA consume another's writes. A separate conservative check
finds the first overlapping pair of global byte footprints in different CTAs
with at least one writer. It includes async effects and accesses to inputs
and module globals, even when they are not designated outputs. Read/read
overlap is allowed; read/write and write/write overlap is rejected, including
equal-value writes. The witness identifies both CTA-local graph events and
their intersecting bytes.

This supports independent tiles with shared read-only inputs and disjoint
writes. Inter-CTA producer/consumer communication, atomics and multi-CTA
clusters are outside the supported model. Executing an atomic aborts
interpretation; multi-CTA clusters are rejected by lowering. A plain cross-CTA
communication pattern is rejected by the global conflict check. No new
modeling-assumption list is introduced: the current graph and verdict APIs have
removed that mechanism.

## Outputs and verdicts

The output footprint is the sorted union of the indices every CTA actually
wrote. Duplicate writers make the combined outputs unavailable instead of
selecting one value. An execution or extraction failure also makes the grid
outputs unavailable; the graphs remain available for diagnosis.

The canonical spec check requires the complete expected index set before
sampling, so an unwritten tile cannot disappear behind a sampled prefix.
ACCEPT requires equivalence on the requested elements, every CTA graph
verified, and no cross-CTA global conflict. A graph rejection, deadlock or
global conflict produces REJECT; an incomplete execution without a refutation
produces UNKNOWN. Sampling is still sampling and the evidence states its
coverage. The grid API currently exposes the canonical solver only.

## Bounds and future sharing

The caller supplies `max_ctas`; zero-size grids, multiplication overflow,
counts exceeding that bound, nonzero single-CTA selections and blocks outside
1 to 1024 threads are rejected before execution. `config.max_instructions`
is a total grid budget. An exhausted budget leaves later CTA executions
aborted, never successfully skipped. The interpreter's instruction statistic
also counts the attempted instruction that detects exhaustion.

This implementation executes each CTA separately and keeps all graphs and
the common arena. Execution and retained state therefore grow with the grid;
the cross-CTA interval scan can be quadratic for overlapping footprints. It
does not claim AMD's varying-location performance benefit. The end-to-end
fixture `grid_gemm.ptx` uses 2 by 2 shared-memory tiles, repeated K tiles,
CTA barriers and predicated M/N/K tails, checking all outputs against the
existing matrix-multiplication spec.

AMD-style sharing remains a possible optimization: uniform register and
predicate values could have one base value plus CTA-specific overrides, and
uniform straight-line operations could run once. PTX's divergent program
counters and synchronization generations would still need independent state
or explicit fallback to per-CTA execution. Sharing a representative graph
would additionally require proving synchronization and footprint invariance;
concrete uniform values alone do not establish it. The independent-CTA path
provides a correctness reference for such an optimization.
