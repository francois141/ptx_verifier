# revolta_trainium_analysis

AWS Trainium kernel analysis for Revolta, parallel to `revolta_ptx_analysis` and
`revolta_amd_analysis`. Its input is an NKI kernel: a Python function decorated
with `@nki.jit` that moves tiles between device memory (HBM) and the on-chip
buffers (SBUF, PSUM) and computes on them with `nki.isa` instructions.

The directories mirror the other analyses' stages:

- `src/frontend/`: NKI source parsing, or tracing under CPython (`frontend::trace`).
- `tracer/`: the tracer's Python: `trace.py` and the stand-in `nki` package.
- `src/ir/`: the instruction representation used by execution.
- `src/lower/`: conversion from parsed kernels to that representation.
- `src/eval/`: symbolic execution.

The frontend is public; the other stages are private.

## Tracing under CPython

`frontend::trace::Tracer::trace(file, search_path, kernel, call)` runs a kernel call
under real Python and returns the same `ast::Kernel` that `parse_kernel_for_call` does,
so lowering, execution and the graph are unchanged. The Rust parser reads a subset of
Python; production libraries such as AWS's nki-library use far more (dataclasses, enums,
conditional expressions, f-strings, relative imports), which the tracer gets for free.
NKI itself has two frontends, one parsing the kernel's source and one tracing it, and
nkilib's comments show both accept only a subset of Python (no `set`, `sorted` or
`getattr`, for one), so kernels written for NKI stay in Python whose meaning CPython
gives exactly; the tracer accepts more than NKI does, never less.

`tracer/trace.py` (run as `python -I`, reading a JSON request on stdin) puts the stand-in
`nki` package first on `sys.path`, imports the kernel's module (by its dotted name under
the `search_path` root holding it, so relative imports resolve, else as a top-level
module beside its own directory), calls the kernel with a `Tensor` for each parameter
the call shapes, and prints the trace as JSON, which `frontend::trace` validates into an
`ast::Kernel`. Kernel output goes to stderr, so `print` cannot corrupt it. The stand-in:

- `nl.ndarray`, `nl.zeros` and the tile-returning functions declare tensors and emit
  instructions exactly as the parser's rewrites do (the table above). A tensor is named
  after its assignment target, read from the calling frame's position in its source
  (`name=` overrides it), prefixed `function[call].` for each helper call it is declared
  in and suffixed by each enclosing NKI loop's index, then `~n` if taken. The tensor the
  kernel returns takes the name of the kernel's one variable bound to it (read from its
  frame on return), so an output a helper declared is named as the parser names a tensor
  a helper returns.
- Calling any `nisa.<opcode>` records that instruction, its operands by keyword
  (positionally only where the parser's `POSITIONAL` allows), for lowering to accept or
  reject; any other `nl`/`nisa` member (`nl.add`, `nisa.engine.vector`) is a `Member`
  passed by its dotted path. `nisa.get_nc_version()` is unsupported: which NeuronCore
  Revolta models is not decided.
- `nl.affine_range`, `sequential_range` and `static_range` record each iteration in the
  instructions' `Origin`, a new `LoopId` per loop entered; `nl.no_reorder()` numbers its
  outermost block. Plain Python loops are not recorded: since each entry of an inner loop
  is a new `LoopId`, `in_different_affine_iterations` reaches the same answer without them.
- Tensors, regions and views have NKI's view methods (`NkiTensor`'s `slice`, `select`,
  `reshape`, `reshape_dim`, `permute`, `flatten_dims`, `squeeze_dim`, `expand_dim`,
  `broadcast`, `ap`, `get_pattern`, `is_contiguous`, `strides`, `offset`, ...), each an
  element offset and `[step, count]` pairs over the base tensor's row-major layout, as the
  NKI docs define a view, emitted as an `ast::Operand::Pattern`; on-chip, dimension 0 is the
  partitions and stays first. `reshape` needs a contiguous view; reinterpreting bits
  (`view(dtype)`), `rearrange` and runtime selects are unsupported. Subscripts take `...`.
- Instructions take positional operands in the order AWS's `nki.isa` reference declares.
- `nisa.get_nc_version()` is the call's `KernelCall::nc_version` (`NcVersion::Gen3`, Trn2's,
  by default); `nisa.nc_version.gen<n>` compare by generation, with each other and with
  integers. `nl.tile_size.psum_fmax` is a 2 KiB PSUM bank's 512 fp32 elements and
  `total_available_sbuf_size` is `sbuf_fmax_bytes`. Dtypes print as their bare names
  (`str(nl.float32)` is `float32`), as nkilib's allocator compares them.
- `nl.private_hbm` tensors are HBM tensors like `nl.shared_hbm` ones: one traced program
  is alone on its core (`SingleNkiInstance`).
- Subscripts take steps (`t[a:b:2]`, through a view); a step of 1 is none.
- `nl.tile_size` constants the docs name without a value (`sbuf_min_align`, ...) are
  unsupported unless a wrapper states one: `nl.tile_size.assumed["sbuf_min_align"] = 32`.
  `psum_bank_fmax` is `psum_fmax`'s 512.
- `nki.isa.constants`, `nki.language.opcode`, `nki.dtype` and `nki.collectives` re-export the
  members of `nki.isa` and `nki.language` (collectives are unsupported when used).
- `Tracer::stubbing(&["torch", ...])` replaces host-only modules a kernel's module imports
  but does not install with inert stubs; a stub reaching an operand is `Unsupported`.
- A kernel failure is a `KernelFailure`: `Unsupported` (NKI the stand-in does not model),
  `Kernel` (NKI misused), `Assertion` or `Python`, at its innermost line of kernel code.

`Tracer::from_env()` runs `$REVOLTA_PYTHON`, else `python3`. Kernel modules import what
they import, numpy for most, so that interpreter needs it: `just python-env` makes
`target/revolta-python`, which the `just` recipes export as `REVOLTA_PYTHON`.

## The tile-returning `nki.language` API

v1 is written with `nki.language` functions that return a new tile rather than
writing a `dst`. The parser rewrites each into a tile declaration, named after the
assigned variable, and the one `nki.isa` instruction NKI lowers it to, so lowering
and execution see only `nki.isa`:

| Call | Tile | Instruction |
|---|---|---|
| `x = nl.load(src)` | SBUF, `src`'s region shape | `dma_copy` |
| `nl.store(dst, value)` | (none) | `dma_copy(dst, src=value)` |
| `p = nl.matmul(x, y, transpose_x=True)` | PSUM `[x.free, y.free]` | `nc_matmul(stationary=x, moving=y)` |
| `m = nl.max(x, axis, keepdims=False)` | SBUF, `x`'s shape less `axis` | `tensor_reduce(op=maximum)` |
| `s = nl.sum(x, axis, keepdims=False)` | SBUF, `x`'s shape less `axis` | `tensor_reduce(op=add)` |
| `e = nl.exp(x)` | SBUF, `x`'s shape | `activation(op=exp)` |
| `r = nl.reciprocal(x)` | SBUF, `x`'s shape | `reciprocal` |
| `t = nl.transpose(x)` | PSUM `[F, P]` | `nc_transpose` |
| `b = nl.broadcast_to(x, shape)` | SBUF `shape` | `tensor_copy(src=nl.broadcast_to(x, shape))` |

`t = nl.shared_identity_matrix(n, dtype=...)` declares an `n` x `n` SBUF tile and sets it to
the identity (`LoweredInstr::Identity`, `.ir`'s `identity`); the docs place the constant in
shared HBM, but every nkilib caller uses it as an on-chip matmul or transpose operand. The
tracer also takes `dst=`, writing an existing tile.
`t = nl.zeros(shape, dtype, buffer=nl.sbuf)` declares an on-chip tile and a `memset` of it
to zero, so a later `nc_matmul` into it accumulates onto zeros: the accumulator
v3 and v4 contract into over a loop. `nl.load` reads and `nl.store` writes device
memory only. `transpose_x=False`, where
NKI inserts a transpose, is rejected, as are `dtype=` and `mask=`. `nl.max` and
`nl.sum` reduce trailing free axes of a tile, a region or an access-pattern view
(`nl.sum(pool_view, axis=[3, 4])`), `keepdims=True` keeping them as extents of 1.
`nl.broadcast_to` follows numpy's rule, each extent of `x` matching `shape` or 1, the
partitions included (mamba's one-partition `B_i` to 128); the docs say it returns a
tile, so it is a copy into one, its source an `ast::Operand::Broadcast` that lowering
reads through a pattern stepping 0 along each repeated dimension (`dtype=` is
rejected). A region's `.shape` (its kept extents) and `.dtype` are values, as a
tensor's are. `True` and `False` are values. `t.indirect(index, num_elem=count)` is an
`ast::Operand::Indirect`, a tensor-indirection view that only `tensor_copy`'s `src`
takes (see below); the docs' further `*index` tiles are unsupported.

## Instructions

Lowering accepts twenty `nki.isa` instructions: `dma_copy`, `tensor_copy`,
`tensor_copy_predicated`, `iota`, `range_select`,
`memset`, `tensor_tensor`, `tensor_scalar`, `tensor_scalar_reduce`, `activation`,
`activation_reduce`, `tensor_reduce`, `tensor_tensor_scan`, `scalar_tensor_tensor`,
`tensor_scalar_cumulative`, `tensor_partition_reduce`, `reciprocal`, `nc_matmul`,
`nc_transpose` and `dma_transpose`. `tensor_copy_predicated` is
`LoweredInstr::CopyPredicated`: each `dst` element becomes `src`'s where `predicate`'s is
nonzero (`Copied::Nonzero`; zero under `reverse_pred=True`), else keeps its value, so it reads
`dst` too. A concrete predicate picks its side at once; a symbolic one is a `select`. A float
literal may be infinite (`ast::Scalar` rejects only NaN), as nkilib's `memset(...,
value=-np.inf)` before a predicated copy; the parser reads `numpy.inf` and `math.inf`, and
the tracer sends an infinity as `{"infinity": "negative"}`, JSON having none.
`iota` is `LoweredInstr::Iota`: `dst[p, f] = offset + p * channel_multiplier + sum(step *
i)`, `f` taken row-major over its `pattern`'s `[step, count]` pairs (`ast::Operand::Pairs`,
steps possibly negative). `range_select` is `LoweredInstr::RangeSelect`: `dst[p, f]` is
`on_true_tile[p, f]` where `range_start + f` passes `comp_op0` against `bound0[p]` and
`comp_op1` against `bound1[p]` (`ir::Comparison`, `nl.equal` to `nl.greater_equal`), else
`on_false_value` (float32's lowest by default), with an optional `reset_reduce` reduction;
concrete bounds decide at once, symbolic ones give a `select`. These build nkilib
`attention_cte`'s causal mask. The tracer's stand-in `nl.NKIObject` takes a `@dataclass`
subclass's unannotated class attributes as fields too, as NKI does and nkilib's
`SectionParams(section_idx=...)` needs.
`tensor_partition_reduce` is
`LoweredInstr::PartitionReduce`: each `dst[0, f]` folds `add` or `maximum` over `data`'s
partitions at `f` (the docs give no output shape; nkilib reduces `[P, 1]` into `[1, 1]`).
`tensor_reduce` takes `keepdims`; `nl.max` is `nl.maximum`, as nkilib passes it.
`scalar_tensor_tensor` is `LoweredInstr::ScalarTensorTensor`, the docs' `(data op0
operand0) op1 operand1`, `reverse0`/`reverse1` swapping an op's operands, with an optional
`reduce_op`/`reduce_res` row reduction. `tensor_scalar_cumulative` is
`LoweredInstr::Cumulative`, along each partition `acc = op1(op0(src[i], imm0), acc)` and
`dst[i] = acc` from `op1`'s identity (`reduce_cmd.reset_reduce`, the default) or from `imm1`
(`load_reduce`, a literal or a `[partitions, 1]` tile), as nkilib's `cumsum` carries its sum
across column tiles.
`tensor_scalar` takes `reverse0`/`reverse1`, swapping a step's operands (`ScalarStep::order`).
`dma_transpose` reads a region in any memory, HBM included, its `axes` `(1, 0)` or omitted;
with the docs' default axes (`(1, 0)`, `(2, 1, 0)`, `(3, 1, 2, 0)`) it swaps the first and
last dimensions of a region and keeps the others in place (`Transpose::middle`, their
element count): `dst[c, m, a] = src[a, m, c]`, as nkilib's `rmsnorm_tkg` and `mlp` load with.
An instruction's `engine=` (`nisa.engine.vector`, `scalar`, `gpsimd`, `tensor` or `unknown`,
the compiler's choice, or the older `nisa.vector_engine`, `scalar_engine`, `gpsimd_engine`
and `tensor_engine`) is accepted and dropped,
since the engine does not change the result; only tensor indirection, which the docs
run on the vector or scalar engine, rejects `gpsimd`. A DMA's `dge_mode=`
(`nisa.dge_mode.unknown`, the default, `none`, `hwdge` or `swdge`, the first two also as their values
0 and 3 as nkilib writes them) is kept as `ir::Descriptors` (`.ir` renders
`dma[dge_mode=none]`), which only the graph's `OutOfBandDmas` reads; `hwdge` and `swdge`
(descriptors generated by software at run time) are ordered like the default, there being no
evidence either way. `engine=nisa.engine.sync`, a DMA queue, is
dropped, as are `nc_matmul`'s `tile_position` and `tile_size`, a placement on the Tensor
engine's array; any other mode is `StatementError::UnsupportedDgeMode`. Their
`nki.language` operands come from `ArithOp` (`nl.add`, `nl.subtract`,
`nl.multiply`, `nl.maximum`, `nl.minimum`) and `ActivationFunc` (`nl.sigmoid`, `nl.relu`,
`nl.square`, `nl.rsqrt`, `nl.exp`, `nl.copy`, the identity, `nl.sqrt`, `nl.abs`,
`nl.reciprocal`, `nl.silu` as `x * sigmoid(x)`); a new member
means a variant in the enum's
`ALL` array, not a case in lowering. Binary ops take their operands in NKI's
order: `tensor_tensor` computes `data1 op data2` and `tensor_scalar` `data op
operand`, so `nl.subtract` is `data - operand`.

`tensor_reduce` folds `op` over `axis`, which must be its data region's trailing
free axes (`1`, `(1,)`, `(2,)` of a 3-D region, `[3, 4]`), NKI reducing free axes
only: each element of `dst`, the region's other dimensions, is the fold of one run of
consecutive elements of its `[partitions, free]` view, seeded with the run's first
element, so `nl.maximum` needs no `-inf`. Reducing every free axis leaves one element
per partition, `t[:, 0:1]` or `t[:, 0]`; `negate=True` negates the result
(`ir::Sign`). `reciprocal` is elementwise `1 / x`: it lowers to an `Activation` of
`ActivationFunc::Reciprocal`, which `activation`'s `op` may also name: its docs do not
list it, but nkilib's kernels (`ssd`, the norms) pass it.

`activation` computes `op(data * scale + bias)`, as its docs' pseudo-code does, `scale`
and `bias` optional operands broadcast like a `tensor_scalar` one (a literal or a
`[partitions, 1]` tile, mamba's `scale=A_i`), and may reduce its result: with `reduce_op`, `reduce_res` and
`reduce_cmd=nisa.reduce_cmd.reset_reduce` all given, each `reduce_res[p, 0]` is the
fold of `reduce_op` over partition `p` of the result, seeded with its first element
(an `ir::Reduction`). The other `reduce_cmd`s carry the accumulator registers across
instructions, which is not modelled, so they are lowering errors.
`activation_reduce` is the same instruction, as the NKI docs define it, and lowers to
the same `Activation`. `tensor_scalar_reduce` is a one-step `tensor_scalar` with such
a reduction (`reduce_cmd`, if given, must be `reset_reduce`, its default).

`tensor_tensor_scan` is `LoweredInstr::Scan`, the docs' recurrence along each partition
of matrix regions: `dst[p, i] = op1(op0(data0[p, i], dst[p, i - 1]), data1[p, i])`,
`initial` (a literal or a `[partitions, 1]` tile, v3's carried `scan_init`) standing
for `dst[p, -1]`; `reverse0=True` and `reverse1=True` swap their op's operands
(`ir::Order`). Its rank-3 form is rejected: the docs do not say how two free
dimensions are ordered for the scan.

`tensor_copy(dst, data.indirect(index, num_elem=count))` is `LoweredInstr::Gather`,
tensor indirection (Trn3 and later): `dst[p, i] = data[p, offset]` for each of its
`count` columns (by default the index's size, as the docs give it, at most its 16
offsets per column), `data` a matrix tile and `index` an SBUF matrix of its
partitions, which must be whole 16-partition groups. The docs read offset `i` from
`index[i % 16, i // 16]`; the tutorial's docstring reads it from the rows of each
partition's 16-partition group (`index[start + i % 16, i // 16]`), and the docs do not
say which data partitions an index row serves. A gather is defined only where both
readings agree, as when every group holds the same offsets, which the tutorial
replicates; elsewhere it is `EvalError::IndirectReadings`. An offset must be a concrete
integer below `data`'s free size (`EvalError::IndirectOffset`), so the index's values
come from the call (`KernelCall::contents`, below); a symbolic one is that error too. A
scatter, `dst=t.indirect(...)`, is rejected.

`nc_matmul(is_transpose=True)` is the Tensor Engine's transpose mode (`ir::MatmulPass`),
defined only when `moving` is the identity: the run checks that it holds the concrete
identity (else `EvalError::NotIdentity`), where the product is the transpose.
`nc_matmul`'s moving operand and result may have several free dimensions, flattened
row-major (conv3d's 3-D access patterns); its stationary operand is a matrix.
`nc_matmul` takes `accumulate=` as the NKI docs define it (`ir::Accumulation`):
`False` overwrites `dst`, `True` adds to it (an unwritten element is undefined, so
an output it reaches is an `UninitializedRead`), and `None`, the
default, overwrites an element's first write and adds to later ones: first through
`dst`'s own tile, so bytes another placed tile wrote before it are overwritten, while its
own sum clobbered since is a `ClobberedRead`.
`dma_transpose` with `axes=(1, 0)` is a 2-D transpose of one tile region into
another, the same `Transpose` as `nc_transpose`; other `axes` are errors.

A tile's `dtype` is recorded but not modelled: every value is a real, so a kernel
that keeps scores in `nl.bfloat16`, as v7 to v8a do, is checked over the reals, and
the rounding it introduces is outside the check.

Each activation is built from `revolta_expr`'s primitives rather than an opaque
node, so the decision procedure can reason through it: `nl.rsqrt` becomes
`rcp(sqrt(x))` and `nl.relu` becomes `max(x, 0)`.

## Shapes and compile-time integers

`@nki.jit` specializes a kernel to the shapes of the arguments it is called
with, so `parse_kernel(source, name, shapes)` takes each parameter's shape, e.g.
`&[("q", &[128, 128]), ...]`: a missing, unknown, repeated or empty shape is a
`ParseError::ParamShape`. A `KernelCall` (`parse_kernel_for_call(source, modules,
name, call)`) also gives parameter dtypes by `nki.language` name, e.g. `("q",
"bfloat16")`, and the tile sizes; a parameter's dtype is needed only when the kernel
compares it, as v10's allocator does to size its tiles. A parameter the call gives
no shape is not a tensor: it takes the call's `KernelCall::constants` value (a
`Constant`: an integer, a tuple of integers or a bool), else its default, as the
matrix multiplication tutorial's `TILES_IN_BLOCK_M=16` does. `KernelCall::contents`
gives a tensor parameter's elements, row-major, as integers (`ast::Param::contents`,
`ir::Initial::Integers`), as PTX's `IndexInput` does but with chosen values: a gather's
offsets, which address another tensor and so must be concrete. An `nki.isa`
instruction's operands are by keyword, except the leading ones of `dma_copy` and
`tensor_copy` (`dst`, `src`), `nc_matmul` (`dst`, `stationary`, `moving`) and
`nc_transpose` (`dst`, `data`), which may come by position in that order, as their
docs declare them. The parser then evaluates
everything that depends only on the call, as NKI's tracer does:

- `d_head, seqlen_q = q.shape` and `seqlen_kv = seqlen_q` bind integers; `t.shape`
  is a tuple of `t`'s extents, so `nl.ndarray(q.shape, ...)` works too.
- Integers are signed: `+`, `-`, `*`, `//`, `%`, `&`, unary `-` and `~`, and `+=`
  and the like, `//` and `%` rounding as Python's do. `/` is true division, of
  integers (within 2^53, which convert exactly) or floats, to the f64 quotient, so
  `1.0 / (pool_size * pool_size)` is the float literal it computes. `nl.tile_size.pmax` (128),
  `gemm_stationary_fmax` (128), `gemm_moving_fmax` (512) and `sbuf_fmax_bytes`
  (a tile's largest SBUF free size in bytes: a Trn2 partition's 192 KiB, a value the
  docs do not state) are the hardware's
  limits, `TileSizes::HARDWARE`. A `KernelCall` may give others, so a tiled kernel
  such as v3 runs its loops on small inputs with small tiles, tiled exactly as at
  full size.
- Comparisons are values: integers by any of `==`, `!=`, `<`, `<=`, `>` and `>=`,
  chained, and other values (tuples, bools, floats, `None`, objects by identity,
  dtypes, `q.dtype` by the call's dtype) by `==` and `!=`; `and`, `or` and `not`
  take Python's truth of a bool, an integer or `None`.
- `assert`s are checked rather than kept, any message (any expression, e.g. a
  parenthesized f-string) skipped unread. A false one is a
  parse error, naming the comparison if it is one, e.g. ``assertion fails for
  this call: `64 == 128` is false``.
- An `if`, `elif` and `else` runs its taken branch only, and a `return` may come
  anywhere, a bare one returning `None`. `with nl.no_reorder():` runs its body: it
  only keeps the instructions in program order, which they always are here.

Names bind and rebind as in Python: to tensors (an alias `b = a` included),
integers, tuples, lists, `None` and objects, and a name a function assigns anywhere is local
throughout it, so reading it first is an error. Every tensor gets a name of its
own: a name declared again, as `x = nl.exp(x)` does, takes a version suffix Python
cannot write (`x~1`, `x~2`). `asserted_shapes(source,
name)` reads the shapes a kernel's own `assert param.shape == (extent, ...)`
statements state, for running a kernel without a caller, as `revolta_pipeline`'s NKI
frontend does.

## Modules and helper functions

A kernel's file is read whole, but a function only when it is reached, so code no
kernel calls may use any Python. The lexer therefore tokenizes all of Python, strings (docstrings included), every
bracket and `\` continuations; what the subset does not support becomes an
`Unsupported` token, an error only in code that is parsed. A module's top level
may hold imports, `from module import name`s, functions, classes (each read when
first instantiated), docstrings and an `if __name__ == "...":` block, skipped
unread: a script's driver, which does not run where the module is imported, as NKI
imports a kernel's.

`parse_kernel_with_modules(source, modules, name, shapes)` also takes the modules
the file imports from, as `(module name, source)`; `parse_kernel` takes none. A
`from nki.language import add` needs no source. A call to a helper function,
`scores = softmax_isa(qk_sbuf)`, runs its body in a frame of its own: arguments by
position or keyword, defaults (`axis=(1,)`, evaluated in the helper's module), and
its value from a `return`. Its tiles take the call as a prefix,
`softmax_isa[0].row_max`, so two calls declare distinct tiles, but a tensor it
declares in a `return nl.ndarray(...)` takes the name its caller assigns it to, so
`bufs.q_sbuf = sb.create_ndarray(...)` declares `q_sbuf`. Calls nest at most 32
deep. An error inside a helper names it and its module, its line being that
module's.

A class, `class Buffers(nl.NKIObject):` (`nl.NKIObject` is the only base allowed),
holds attributes assigned in its body (`q_sbuf = None`) and methods. Calling it makes
an object, run through its `__init__` if it has one; objects are shared like lists
(`Value::Object` is an index into the trace). An attribute reads the object's own,
else its class's, else a method bound to the object, and `obj.name = value` assigns
the object's own, a tensor call included (named `name`). A method call `sb.allocate(n)`
runs like a helper call with `self` bound, its tiles prefixed
`SBLinearAllocator.allocate[0].`.

The helpers may use `list(...)`, `tuple(...)` and `len(...)`, list literals (`[]`),
item reads and writes (`shape[a] = 1`), slices of a tuple or list (`shape[1:]`),
`items.append(value)` and `for` over a tuple or list.
An appended tensor call, `qk_tiles.append(nl.ndarray(...))` as v4 writes, declares
a tile named after its item, `qk_tiles[0]`. Lists are shared, as in Python:
they live in the trace and a `Value::List` is an index into it, so every name bound
to one sees a change.

## Loops and regions

A `for` over `nl.affine_range(count)`, `nl.sequential_range(count)`,
`nl.static_range(count)`, `range([start,] stop)`, a tuple or a list is unrolled while the
kernel is resolved, since execution has no control flow; each iteration's tiles are
named after its index (`x.0`, `x.1`), so they stay distinct, while other names
rebind as in Python (`n = n + i` accumulates, and the loop variable keeps its last
value). The count is any compile-time integer, e.g. `seqlen_kv // 4`.

Unrolling keeps program order, but how the compiler may reorder an instruction depends
on where it was emitted, so each instruction carries an `ast::Origin`, which lowering
keeps as `LoweredKernel::origins`: its enclosing loop iterations, outermost first and
across helper calls (`LoopIteration`: a `LoopId` per execution of a `for`, so an inner
loop is a new one each time it is entered, its `LoopKind` and the iteration index), and
which `nl.no_reorder()` block encloses it (`Reordering::Forbidden { block }`, a
`NoReorderId` per execution of the outermost block, so a helper's block entered twice is
two blocks). `.ast` and `.ir` render it after the instruction
(`# in affine_range#0[1] > static_range#3[0] > no_reorder#0`).
A copy's or transpose's `ir::Mover` says whether a DMA (`dma_copy`, `dma_transpose`,
`nl.load`/`nl.store`; `.ir`'s `dma`, `dma_transpose`) or a compute engine
(`tensor_copy`, `nc_transpose`; `mov`, `transpose`) moves its data.

A subscript such as `a[0:4, :]` or `qk[i, j, :, :]` names a rectangular region:
each index is a slice, an omitted bound meaning the tensor's own edge, or an
integer, which selects one position and drops the dimension, as in numpy;
`nl.ds(start, size)` is the slice `start:start + size`. A
subscript may omit trailing dimensions, which it then selects whole, so
`norm_row[i]` is `norm_row[i, :, :]`; an empty slice or an index outside its
dimension is an error. `ast::resolve_region` resolves a subscript for both the
parser (an `nl.load`'s tile takes the region's shape) and lowering.

Every instruction operand may be a region, as v3 and v4 write `dst=row_max_kv[:,
j:j+1]`, `stationary=q_sbuf[0:PMAX, ...]` or `operand0=inverse_sum_row[:, i]`:
lowering resolves each one into an `ir::TensorRegion`, and every shape rule is a
rule on the regions' shapes with their indexed dimensions dropped, not on their
tensors'; operands that must agree also agree once free dimensions of extent 1 are dropped,
since an engine pairs free elements in row-major order (nkilib's `[[8, 128], [8, 1], [1, 4]]`
view against a `[128, 4]` tile). So `dma_copy(dst=qk[i, j, :, :], src=qk_sbuf)` copies a `[PMAX, FMAX]`
tile, and a broadcast operand or reduction result needs one element per partition:
`t[:, 0:1]` and `t[:, 0]` both qualify. A whole tensor is the region from zero over
its own shape, which `.ir` prints as the bare name; an indexed dimension prints as
its position (`stats[0:2, 0]`). An instruction reads every operand before writing
any element, so regions of one tile may overlap: `t[:, 1:4] = mov(t[:, 0:3])`
shifts the old values. Hardware limits on where a region may start (e.g. partition
offsets) are not checked.

An operand may also be an access-pattern view, `t.ap(pattern, offset=0)`, which
the docs liken to `torch.as_strided`: `pattern` is `[step, count]` pairs, one
dimension of the view each, and the element at `local` is the one at position
`offset + sum(step * local)` of `t`'s row-major layout (`ir::Layout::Pattern`;
rectangles are `Layout::Rectangle`, and `TensorRegion::element` maps either). It must
stay within `t`, and on a tile its first pair is the partitions, so its step must be
the tile's free size and every other element must stay in the partition it starts in
(`StatementError::AccessPattern`, a `PatternProblem`). The `ap` parameters for
dynamic or reinterpreted views (`scalar_offset`, `vector_offset`, `indirect_dim`,
`dtype`) are rejected. `.ir` prints a view as `t.ap([[step, count], ...], offset=o)`.

A tile has its partitions and one or more free dimensions, e.g. v4's
`nl.ndarray((PMAX, seqlen_kv // PMAX, d_head), buffer=nl.sbuf)`. A tile region must
slice its partition dimension. Instructions see each tile region as `[partitions,
free]`, its other dimensions flattened row-major into one free axis, so an
elementwise instruction pairs `v_sbuf_t[:, i, :]` with a `[PMAX, d_head]` tile;
`nc_matmul`, `nc_transpose` and an instruction's reduction take regions of exactly
one free dimension once indexed ones and free ones of extent 1 are dropped, and a result's
shape may differ from the one expected by free dimensions of extent 1. Copies pair their regions' elements in row-major order.

v3 to v8a and v10 parse, lower and run unmodified at the size they assert (`q`, `k`
and `v` of `[128, 512]`; v10's in `bfloat16`), each in about ten seconds in release;
`revolta_pipeline` checks them there and at reduced tile sizes.

## Outputs

A kernel's outputs are the arguments it writes, such as an `out` parameter, and
the tensor it returns. A kernel may end with `return t`, where `t` is an HBM
tensor it allocates with `nl.ndarray(shape, dtype, buffer=nl.shared_hbm)`, of
any rank; returning an argument or a tile is a lowering error, and `return`
anywhere but the last statement is a parse error. The returned tensor's output
array is named after it (`kernel_out` in the attention samples).

Each tensor records what its unwritten elements hold (`ir::Initial`): an
argument's are its input symbols, or the integers its call gives, while an unwritten
element of a tile or of a kernel-allocated HBM tensor reads a fresh `Undefined`. The
run is an `EvalError::UninitializedRead`, at that read, only if an output reaches it, as
PTX's: nkilib's conv3d evicts whole PSUM tiles, unwritten columns included, and refills
those columns afterwards (`success/refilled_gap.py`).

## Placed tiles

`nl.ndarray(shape, dtype, buffer, address=(partition, offset))` places an on-chip
tile itself, as attn_fwd_v10's allocators do: its partitions from `partition`, each
holding the tile's free elements row-major from byte `offset` (`ast::Address`,
`Tensor::address`). Elements take their dtype's size, `float32` 4 bytes and
`bfloat16` or `float16` 2, so the dtype must be known (a `q.dtype` from the call's
dtypes); any other dtype is an error. The tile must fit in its buffer: 128 partitions
of `nl.tile_size.sbuf_fmax_bytes` in SBUF, or of 16 KiB in PSUM (eight 2 KiB banks,
as v10 assumes). `address=` on an HBM tensor and `name=` are errors, and a kernel
places all its on-chip tiles or none (`LowerError::MixedAllocation`), since the
compiler could place an unplaced tile anywhere.

Two placed tiles may overlap, as v10's `v_psum_t` and `qk_psum` share PSUM bank 0.
The interpreter finds each pair of tiles whose bytes overlap (`eval/alias.rs`), and a write
through one clobbers every element of the other that covers any of its bytes: reading a
clobbered element before writing it again is an `EvalError::ClobberedRead`, which names the
write, so `evaluate` reports every read through one live tile of bytes another overwrote
(nkilib's `max_pooling_3d` allocator overlap was found this way). `evaluate_sharing_aliases`
instead gives an element covering exactly the bytes written (the same element size,
aligned) the value written, as the shared memory does, so such a kernel runs to the outputs
the hardware would give, for a spec to refute; a partly covered element is still clobbered.
This holds in program order. Whether the compiler orders
accesses through two tiles placed over each other the docs do not say; the event graph's
baseline policy assumes it does, by address (see Event graph).

## Footprints

`footprints(kernel)` gives each instruction's `Access`es, its reads in operand order
then its writes, the locations an event graph's accesses will carry. Each is a `Mode`
(`Read`, `Write`, or `Accumulate(Reducer)`: `Matmul` for an `nc_matmul` that adds into
`dst`, `Elementwise(op)` for a `tensor_tensor` whose `dst` is one of its operands' regions
under `add`, `multiply` or `maximum`, the associative and commutative ops (an exhaustive
`match`, so a new `ArithOp` needs a decision), the other operand then its only read), its tensor,
a `Location` and ascending, disjoint, non-adjacent runs. Only `address=` puts two tensors
over the same storage, so only placed tiles share a location, their memory, by byte
(`partition * PARTITION_STRIDE + byte`); every other tensor is a location of its own, by
row-major element offset. Footprints are static: a gather reads its whole `data` and
`index` regions, a superset of the elements its offsets select.

## Event graph

`record_graph(kernel, policy, execution)` (`eval/record.rs`) is the kernel's `revolta_graph`
event graph, for the graph branch's checks. It ends as the kernel's program-order run did
(`Execution::of(&evaluate(&kernel))`): an aborted run's graph stops after the failing
instruction's accesses with `Terminal::Aborted`, as PTX's and AMD's do, so its checks are
inconclusive unless a race already shows in the prefix. NKI source has no synchronization: the Neuron
compiler inserts semaphores "based on data dependencies", which the docs do not define.
So each instruction is a graph thread (`ThreadUnit::Instruction`), its accesses those of
`footprints` (an accumulation a read, then a write), and an `OrderingPolicy` says which
earlier instructions the compiler orders it after: it resumes from each one's
`Dependency` generation, then signals its own. `MemoryConflict` reports every conflicting
pair no chain of dependencies orders.

A policy is five independent choices, each adding an `Assumption` the graph records; every
policy orders read after write (`Assumption::NkiReadAfterWriteOrder`: an instruction follows
the latest earlier writer of each location it reads) and write after read
(`NkiWriteAfterReadOrder`: it follows the readers of each location it writes since that
location's latest write), unless
the two are in different iterations of one `affine_range`, which declares its iterations
independent. The `affine_range` docs exempt "associative reductions", naming `nc_matmul`
accumulating into one buffer: every policy records an adding `nc_matmul` as one
`Reduction(Add)` effect (`NkiMatmulAccumulationsCommute`), which `MemoryConflict` lets
commute with other `Reduction(Add)`s. The recorder keeps, per offset, the latest ordinary
write and the reductions since, so a later read or write follows all of them, while a read
of a partial sum inside the loop stays unordered with the other iterations' accumulations
and races (R8). `OrderingPolicy::BASELINE`, the pipeline's, tracks hazards by address, lets
`tensor_tensor` add accumulations commute too, and orders nothing more (see Assumptions
below for why):

- `WriteAfterWrite::Ordered` (`NkiWriteAfterWriteOrder`): a write also follows the latest
  earlier writer of what it writes. Without it, two writes with no read between them race;
  with a read between, read after write and write after read order them already.
- `PlacedTiles::ByAddress` (`NkiHazardsByPlacedAddress`), the baseline's: the compiler
  tracks those hazards through the bytes `address=` tiles share, as it must for its own
  reuse of on-chip memory across tensors, and as v10, AWS's direct-allocation sample,
  relies on. The docs do not state it; the Direct Allocation Guide's warning that the
  compiler's race and lifetime checking is limited is read as not flagging a clobbered
  tile, which the evaluator's `ClobberedRead` catches in program order. `ByTensor` orders
  only accesses through one tensor and records no placement assumption.
- `NoReorder::ProgramOrder` (`NkiNoReorderInProgramOrder`): each instruction of a
  `no_reorder` block also follows the block's previous one, its loops' iterations included.
  The API page says the block guarantees operations "execute in program order"; the
  scheduling guide says only that it inserts "dependency edges between every instruction",
  without saying whether they are hardware semaphores or scheduling hints. A block orders
  nothing against the instructions before or after it.
- `Reductions::MatmulAndAdd` (`NkiTensorTensorAddsCommute`), the baseline's: a
  `tensor_tensor` add whose `dst` is one of its operands' regions is a `Reduction(Add)` too,
  as mamba's `scanC_accum` needs. `Reductions::Matmul` keeps it an ordinary read and write.
  Accumulations under `multiply` or `maximum` are ordinary under both: no sample relies on
  them commuting.
- `OutOfBandDmas::Ordered` (`NkiOutOfBandDmasOrdered`): a DMA whose descriptors are
  generated out of band (`dge_mode.none`, `ir::Descriptors::OutOfBand`) follows the DMAs it
  conflicts with as any other instruction does. The baseline's `Unordered` drops every
  dependency between two DMAs at least one of which is out of band, as AWS's own
  `gpsimd_topk` audit found: such a store is taken "off the GpSIMD engine, which is exactly
  why nothing then orders that store against the phase-2 reload of the SAME private_hbm
  region". DMAs against compute instructions keep their ordering: the audit says nothing of
  them.

`OrderingPolicy::ALL` lists the thirty-two combinations; `revolta_pipeline`'s
`trainium/ordering_policies.txt` tabulates every NKI kernel's verdict under each.

Locations are disjoint address ranges, one per `Location` (`1 << 40` apart): HBM tensors
in `Space::Global`, SBUF and PSUM in `Space::Shared`. Each run is one byte-range access;
an element of an unplaced tensor is one byte.

## Assumptions

Every verdict on an NKI kernel holds only under the assumptions below. The first table is
what the Neuron compiler is taken to do: the docs say only that it synchronizes "based on
data dependencies", so each is a named `Assumption` the event graph records, and the
switchable ones are `OrderingPolicy` choices. Where the docs are silent, AWS's own samples
are evidence: a sample that races without an assumption, and works, needs it. That is
weaker than documentation (a racy kernel can pass tests by luck, and a sample shows only
its own pattern), so the baseline takes exactly the assumptions some sample needs.

| Assumption (`Assumption::`) | In `BASELINE` | Evidence |
|---|---|---|
| `NkiReadAfterWriteOrder`: an instruction follows the latest earlier writer of what it reads | always | The docs' "based on data dependencies"; no sample is correct without it |
| `NkiWriteAfterReadOrder`: an instruction follows the readers of what it writes since its latest write | always | Attention v10 (its PSUM bank reuse); v1 to v8a and the tutorials pass without it |
| Neither of the two across iterations of one `affine_range` | always | The `affine_range` docs: iterations have no loop-carried dependency |
| `NkiMatmulAccumulationsCommute`: `nc_matmul` accumulations into one location run one at a time, in some order | always | The `affine_range` docs' example of an exempt associative reduction; the four tiled matmul tutorials |
| `NkiTensorTensorAddsCommute`: so do `tensor_tensor` add accumulations | yes (`Reductions::MatmulAndAdd`) | The docs' "associative reductions"; mamba v1 to v3. Off: `Reductions::Matmul` |
| `NkiHazardsByPlacedAddress`: hazards are tracked through the bytes `address=` tiles share | yes (`PlacedTiles::ByAddress`) | Attention v10 (`v_psum_t` and `qk_psum` share PSUM bank 0), and the compiler's own reuse of on-chip memory across tensors. Off: `ByTensor` |
| `NkiWriteAfterWriteOrder`: a write follows the latest earlier writer of what it writes | no | None: no sample needs it. On: `WriteAfterWrite::Ordered` |
| `NkiNoReorderInProgramOrder`: a `no_reorder` block's instructions run in program order | no | The API page says so, the scheduling guide leaves it open; no sample needs it. On: `NoReorder::ProgramOrder` |
| `NkiOutOfBandDmasOrdered`: a `dge_mode.none` DMA is ordered against the DMAs it conflicts with | no | Contradicted by nkilib's `experimental/topk/gpsimd_topk.py`, whose store/reload race (wrong token ids at 128 ranks) was fixed by leaving the mode to the compiler. On: `OutOfBandDmas::Ordered` |

nkilib's comments also bear on `NkiHazardsByPlacedAddress`: `experimental/mla/glm/
glm_indexer_topk.py` says "`close_scope` releases addresses but the compiler cannot see that
the next scope's tensor aliases the previous one", so a DMA in flight read the next
iteration's writes. That is evidence for `PlacedTiles::ByTensor` over the baseline's
`ByAddress` for tiles nkilib's allocator places, not yet acted on.

v10 is the only sample needing write-after-read and by-address tracking, and it has another
explanation the policies do not model: a `no_reorder` block also ordered after the code
before it. A compiled NEFF would settle all of these.

The second table is how kernels are modelled, the same under every policy. The four that
limit what the race check covers are recorded in every NKI graph too (the recorder's
`MODELLING`, ahead of the policy's), as AMD records `SingleWorkgroupAnalyzed`, so every
verdict prints them; the rest only shape values, or only add conflicts.

| Modelling assumption | Effect |
|---|---|
| One core, one kernel instance (`SingleNkiInstance`) | Races across cores or SPMD instances are not checked; the tracer launches without a grid (`nl.program_ndim()` 0, `num_programs` 1, `program_id` 0) |
| Kernel arguments are distinct HBM tensors (`NkiArgumentsDistinct`) | An output aliasing an input is not modelled (R4) |
| Instructions are unordered unless an assumption orders them | DMA asynchrony needs no model of its own |
| An instruction reads all its operands before writing any (`NkiInstructionReadsBeforeWrites`) | Overlapping `src` and `dst` regions of one instruction read old values (R5, not checked against the hardware) |
| Unplaced tiles never overlap; a tile declared in a loop iteration is that iteration's (`NkiCompilerAllocation`) | The compiler's own allocation is correct |
| Footprints are static: a gather reads its whole `data` and `index` regions | Over-approximates, so it can only add conflicts |
| Values are exact reals; `dtype` only sizes placed tiles | `bfloat16` rounding is not checked, and reordered reductions give equal values |
| `sbuf_fmax_bytes` is a Trn2 partition's 192 KiB | Bounds placed SBUF tiles; the docs do not state it |
| Hardware restrictions on region starts (partition offsets) | Not checked |

## Fixtures

This crate keeps no tests of its own: its fixtures live in
`revolta_pipeline/tests/trainium/`, and the paths below are relative to it. `success/` holds
the kernels expected to run, `check_failure/` the race fixtures, and `execution_error/` the
`*_errors.py` kernels the analysis must reject. `revolta_pipeline`'s `trainium/accepted_tests.rs` runs each success fixture for
one call, giving each parameter's shape (`common::trainium::check(name, kernel, shapes)`,
or `check_importing` with the fixture modules it imports from), and
`trainium/rejected_tests.rs` requires each error; the fixtures' own shape `assert`s check
those shapes. Before comparing outputs, `check` requires a `success/` fixture's event graph
to be `Verified` under `OrderingPolicy::BASELINE`, and a `check_failure/` one's `Rejected`.
Besides `.ast`, `.ir` and `.out`, the race fixtures and `sequential_carried`,
`affine_matmul_accumulate`, `affine_vector_sum`, `placed_tiles`,
`access_patterns`, `indirect` and `loop_origins` (`common::trainium`'s `FOOTPRINTS`) have
a `.footprints`: one line per instruction, a placed tile's runs as `p<partition>:<bytes>`,
any other's as element offsets.

`check_failure/` holds kernels that race under `BASELINE`, each naming what would make it
race free; `accepted_tests.rs` runs them in program order, and `trainium/graph_tests.rs`
checks their graphs' conflicting pairs. `back_to_back_dmas` is two DMAs writing one tile
(R0, ordered only if the compiler orders write after write), as is `sequential_overwrite`
over a `sequential_range`'s iterations; `affine_overwrite` and `affine_carried` overwrite
or carry a tile across `affine_range` iterations (R1), racing under every policy, while
`success/sequential_carried`, the latter's `sequential_range` twin, is ordered by read
after write and write after read; `success/affine_vector_sum` sums rows into one tile with
`tensor_tensor`, as mamba does, race free unless only `nc_matmul` accumulations commute
(`Reductions::Matmul`), and `success/affine_matmul_accumulate` accumulates matmuls into
PSUM, the reduction the docs allow across `affine_range` iterations, race free under every
policy;
`affine_matmul_partial_read` also copies the accumulator out inside the loop, a read of a
partial sum racing the other iteration's matmul (R8) under every policy.
`scan` (below) overwrites its `nl.zeros` tile `scale` with a DMA before any read: two
writes with no read between them, race free only once write after write is ordered.
`out_of_band_dma_reload` loads a row into a tile with a `dge_mode.none` DMA and copies it
out with two more, the pattern of vllm-neuron's `_permute_one_token_nki`, and
`out_of_band_dma_buffer_reuse` reuses one tile per row, the next row's out-of-band load
overwriting the tile the previous row's out-of-band store reads, the pattern of nkilib's
`_rmsnorm_tkg_dloc`: both race free only under `OutOfBandDmas::Ordered`.
`no_reorder_back_to_back_dmas` and `no_reorder_affine` put R0 and R1 inside a
`no_reorder` block, race free once blocks run in program order; `no_reorder_boundary`
rewrites inside a block a tile written before it, a race unless write after write is
ordered.

`success/nki_samples/` holds the NKI samples' `attention_kernels.py` and
`attention_kernel_utils.py` unmodified, from `aws-neuron/nki-samples` at
`ef43bf3` (`src/nki_samples/tutorials/attention_fwd_performance/`, MIT No
Attribution), and the other tutorials' kernel files the same way, each with a
`.spec` of its reference beside the fixtures: `tensor_addition_nki_kernels.py`
(`tensor_addition.spec`, `a + b`), `matrix_multiplication_nki_kernels.py`
(`matrix_multiplication.spec`, `lhsT.T @ rhs`), `transpose2d_nki_kernels.py`
(`transpose2d.spec`, each row's `[X, Y]` matrix transposed, its arrays viewed as
`[P, X, Y]` and `[P, Y, X]` since a spec index is affine) and
`average_pool2d_nki_kernels.py` (`average_pool2d.spec`, the mean of each `S x S`
window) and `mamba_nki_kernels.py` (`mamba.spec`, `mamba_torch.py`'s `mamba_layer`, its
scan unrolled into causal sums) and `tensor_indirection_nki_kernels.py`
(`tensor_indirection.spec`, `data[:, index[0]]`, its index an index array). `attn_fwd_v2.ast` and `.ir` are v2's parsed and lowered forms at the
128 x 128 size it asserts (`common::trainium::check_lowering`, no `.out`: its outputs are
checked against `attention.spec` instead).

`success/language_api.py` calls each tile-returning `nki.language` function
on 2 x 2 inputs: a row max of `a.T @ b`, a reciprocal of row sums of `exp(a)`, and
a transpose through PSUM, stored with `nl.store`. `attn_fwd_v1.ast` and `.ir`
snapshot v1, whose lowered form is v2's algorithm.

`success/accumulate.py` computes `matmul.py`'s product with its contraction
split in two chunks of rows over a `range(2)` loop, accumulated into an
`nl.zeros` PSUM tile, so its `.expected` is `matmul.expected`; it then copies the
result through a list of two tiles built with `.append`.

`success/regions_softmax.py` and `regions_matmul.py` compute `softmax.py`'s
and `matmul.py`'s math with every operand a region of a wider tile, so their
`.expected` files are those fixtures'. Between them every instruction takes a
region: the softmax's input sits in the middle columns of a scratch tile and is
reduced one column at a time (v3's two-level max), its statistics share one
`[rows, 2]` tile and broadcast from its columns; the matmul's operands share one
SBUF tile, its contraction runs in two partition chunks accumulated into a
`memset` region of a wider PSUM tile, and its result is transposed there and back
through regions.

`success/subscripts_softmax.py` and `subscripts_matmul.py` compute the same
two fixtures' math through integer and partial subscripts and N-D tiles, so their
`.expected` files are again `softmax.expected` and `matmul.expected`: the softmax
writes its statistics to `stats[:, 0]` and `stats[:, 1]`, stores an intermediate as
`norm_row[0]` of a 3-D HBM tensor and loads it back, and keeps its exponentials in
a `(rows, 1, cols)` tile; the matmul stages each contraction chunk at `staged[i]` in
HBM and `sb[:, i, :]` of a 3-D SBUF tile, multiplies `sb[:, i, 0:rows]` by
`sb[:, i, rows:]`, and stores through a 4-D HBM tensor, as v3 and v4 do.

`success/fused_softmax.py` computes softmax over a 2 x 4 tile as v8 does, in
two chunks of columns: `tensor_scalar_reduce` (a multiply by `1.0`) takes each
chunk's max, `tensor_reduce` with `negate=True` folds them into the negated row max,
and `activation` exponentiates each chunk with that as its `bias` and a
`reset_reduce` sum; its `.expected` is written out by hand, and `revolta_pipeline`
proves it equal to `softmax.spec`.

`success/pipelined_scale.py` doubles a 6 x 4 tensor as v10 schedules its
work: an allocator class sizing two tiles from the call's `bfloat16` dtype, a buffers
object, and three stages, each skipping the tile indices outside the tensor, called
in a software-pipelined `range(0, count + 2)` inside `with nl.no_reorder()` (its
`.expected` is hand-written).
`success/placed_tiles.py` computes `matmul.py`'s product transposed with every
tile placed by `address=`, including a PSUM tile placed over the accumulator once it
is dead: `accumulate=(i != 0)` over two contraction chunks, twice, so the second
pass's `accumulate=False` must overwrite the first's sum, then `engine=` copies and a
`dma_transpose` (a hand-written `.expected`, `matmul.expected` transposed); `again`
recomputes the product with a default-accumulate matmul into PSUM over the dead
`staged` tile's bytes, which it must overwrite (as nkilib's conv3d reuses its PSUM banks).
Nothing orders that reuse but placement, so the fixture races under `PlacedTiles::ByTensor`.
`execution_error/placement_errors.py` holds kernels `trainium/rejected_tests.rs` expects to fail:
a read of the bytes a `bfloat16` tile overwrote in one column of a `float32` one
(`ClobberedRead`, at exactly that column), `accumulate=True` into unwritten PSUM copied out, a
kernel placing only some tiles, and a tile past the end of PSUM.
`success/fused_scan_ops.py` computes `b - 2a` with `scalar_tensor_tensor` (`reverse1`, a
row-sum reduction), its running row sums with `tensor_scalar_cumulative` (from zero, and with
`load_reduce` from each row's sum), `1 - 2s` by a `tensor_scalar` with `reverse1`, and `a`'s
transpose with `dma_transpose`s from HBM with default `axes`, 2-D and 3-D (a generated
`.expected`).
`success/norm_ops.py` covers `nl.abs` and `nl.sqrt`, a `keepdims` `tensor_reduce` under
`nl.max` and `tensor_partition_reduce`, as nkilib's foreach norms use them, and an
`activation` with `op=nl.reciprocal`.
`success/aliased_tiles.py` writes through one placed `float32` tile and reads the same bytes
through another: a `ClobberedRead` under `evaluate`, the value written under
`evaluate_sharing_aliases`.
`success/causal_mask.py` builds a causal mask by `iota` and `range_select` with row maxima,
an `iota` over two free dimensions, and a `range_select` against a symbolic bound.
`success/predicated_copy.py` copies under a symbolic mask into a tile set to `-inf`, takes
its row maxima, and copies with `reverse_pred` into a zeroed tile.
`success/mlp_ops.py` transposes a `[3, 2, 4]` view by `dma_transpose` around its middle
dimension, applies `nl.silu`, and `nc_transpose`s into a `[4, 1, 3]` tile.
`success/clip_ops.py` clips by `nl.minimum` and `nl.maximum` in a `tensor_scalar`, then takes a
`tensor_tensor` minimum of a `[2, 1, 4]` tile and a `[2, 4]` one.
`success/dma_modes.py` is `matmul.py`'s product through `hwdge` and `swdge` DMAs on the sync engine and a
matmul with `tile_position`/`tile_size`, its first operand loaded a column at a time from
`[4, 1]` views into indexed `[4]` columns: a DMA's shapes need only agree once extent-1
dimensions are dropped, as its elements move in row-major order (nkilib's depthwise_conv1d).
`success/refilled_gap.py` evicts a PSUM tile whose last columns no matmul wrote and copies
out only its written ones, the rest from a zeroed tile (a hand-checked `.expected`).
`nisa.nc_stream_shuffle(src, dst, shuffle_mask)` is `LoweredInstr::Shuffle`: within one
32-partition quadrant, `dst` partition `p` takes `src` partition `shuffle_mask[p]`, and a 255
leaves it unwritten; its footprint is both whole regions, which can only add conflicts. The
parser evaluates Python's list and tuple `+` and `*` (nkilib's `[0] * 32` masks) and passes
a list operand as integers. `success/stream_shuffle.py` broadcasts a row by an all-zero mask
and permutes rows with 255s (a hand-checked `.expected`).
`success/identity_transpose.py` transposes a 2 x 3 tile by the Tensor Engine's transpose
mode, a matmul with `is_transpose=True` against `nl.shared_identity_matrix(2)` (a hand-checked
`.expected`); `execution_error/transpose_errors.py`'s kernel must fail, its moving operand
not the identity.
`success/access_patterns.py` transposes each row's 2 x 3 matrix into a 3-D
tile through a strided HBM view, sums it over `axis=(2,)` and copies a column out
through a tile view with an offset, and computes `t[:, 0, :].T @ t` by a matmul whose
moving operand and result keep two free dimensions, flattened (a hand-written `.expected`);
`pattern_errors.py`'s kernels must fail to lower: a tile view whose first step is not
the free size, one leaving its partition, one past its tensor's end, and a
`tensor_reduce` over a leading axis.
`check_failure/scan.py` scans each row of a 2 x 3 tile with a one-partition row
`nl.broadcast_to` both partitions, from a `[2, 1]` tile (`acc = a * acc + b`) and from
`1.0` with both ops reversed (`acc = b - (acc - a)`), and takes `exp(a * c)` through
`activation`'s `scale`, its `scale` tile an `nl.zeros` without a `buffer` (a
hand-written `.expected`); a test widens its parsed broadcast to a shape its row
cannot take, which lowering rejects (`StatementError::BroadcastShape`).
`success/indirect.py` gathers three columns, one offset repeated, of each of a
32-row tile's two 16-partition groups on `nisa.engine.scalar`, its index replicated
across them from a call's `contents` (an `.expected` computed from `a[p, idx[i]]`);
`indirect_errors.py`'s kernels must fail: groups holding different offsets
(`IndirectReadings`), an offset past the data or not given (`IndirectOffset`), and at
lowering a gather on `gpsimd`, a scatter, a `num_elem` beyond the index's 16 per
column, partitions short of a group and an index of other partitions; a call's
`contents` of the wrong length, given twice or for a non-tensor are parse errors.
`success/helper_call.py` imports `row_sums` from `success/helpers.py`
and calls it twice, by default and by keyword argument; `row_sums` builds its
`[partitions, 1]` shape with `list`, a `for` over its `axes` and an item write, as
`softmax_isa` does. Both modules also hold code no call reaches, using syntax the
subset lacks (a conditional expression, a dict, an f-string as a value), which is
never parsed.

`success/add.py` adds two 16 x 16 tensors elementwise: it copies `a`
and `b` from HBM into SBUF tiles (`nisa.dma_copy`), adds the tiles
(`nisa.tensor_tensor` with `op=nl.add`), and copies the sum back to `out` in
HBM.

`success/gemm_relu.py` computes `relu(a_t.T @ b)`: the activation reads
the matmul's PSUM tile directly, fusing the move to SBUF with the relu
instead of a separate `tensor_copy`.

`success/rms_norm.py` normalizes each partition of a 4 x 8 tensor by
`rsqrt(mean(x^2) + eps)`: `nisa.activation_reduce` squares the tile and sums
each partition into a `(4, 1)` tile, `nisa.tensor_scalar` scales and biases it,
`nisa.activation` takes its reciprocal square root, and a second
`nisa.tensor_scalar` broadcasts that `(4, 1)` tile back across the free axis.

`success/tiled_copy.py` copies an 8 x 4 tensor through SBUF one `(4, 4)`
tile of rows at a time: `nl.affine_range(2)` unrolls into two iterations, each
with its own SBUF tile, copying `a[i * 4:(i + 1) * 4, :]` in and back out to the
matching rows of `out`.

`success/loop_origins.py` doubles a 2 x 4 tensor one column pair at a time
under `affine_range` and `static_range`, through a helper looping over
`sequential_range` in a `no_reorder` block: its `.ast` and `.ir` show every loop kind in
an origin, the inner loop's new id on each entry, and the block across the call.

`success/returned_output.py` multiplies two 2 x 4 tensors elementwise
into `kernel_out`, an HBM tensor it allocates with `nl.shared_hbm` and returns.

`success/call_shapes.py` opens like the attention kernels: it unpacks
`a.shape` into `rows, cols`, aliases `width = cols`, reads `nl.tile_size.pmax`
and checks chained, `<=` and `>=` `assert`s. It then adds two 2 x 4 tensors one
`(rows, cols // 2)` tile of columns at a time.

`success/softmax.py` is `attention_kernel_utils.softmax_isa`'s body
written inline over a 2 x 3 tile: a `tensor_reduce` max, a `tensor_scalar`
subtract of that `[2, 1]` row max, `activation` with `nl.exp`, a `tensor_reduce`
sum, `reciprocal` and a `tensor_scalar` multiply. `success/softmax.spec`
states softmax along each row.

`success/matmul.spec` and `success/gemm_relu.spec` state the
`matmul` and `gemm_relu` kernels' math over the kernels' own array names, with
`a_t` as A transposed (`[K, M]`), the layout `nc_matmul`'s stationary operand
takes. `revolta_pipeline`'s `trainium/equivalence_tests.rs` checks each kernel
against its spec by the decision procedure rather than by text, and `gemm_relu`
against `matmul.spec` (the product without the clamp) as a negative test.
They also check `softmax` against `softmax.spec`, and, as a negative test,
against the softmax of `-x`, which a `subtract` with its operands reversed would
compute. `just trainium` runs them, in release, after the fixture suites.

`success/attention.spec` is the reference for the NKI attention samples
(`attention_fwd_v1` onward): `numpy_attention` from their `test_attention.py`
transcribed, in their layout, with `q`, `k` and `v` as `[D, N]` (head dimension
by sequence length) and the kernels' `kernel_out` as `[N, D]`. In
`revolta_pipeline`'s `trainium/equivalence_tests.rs`, v2, read
from its own file with `softmax_isa` inlined, is proved equal to it on the first row
of 128 outputs by default and on all 16,384 by an ignored test (about a minute in
release), and attention with `q` and `k` swapped is refuted. v1 is proved equal to
it the same way, and to v2 directly, kernel against kernel, on their first row.
