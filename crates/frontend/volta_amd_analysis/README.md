# volta_amd_analysis

Experimental AMD kernel analysis for Volta.

`frontend::parse::parse_kernel(source, name)` parses Clang assembly;
`lower_kernel(&kernel)` validates the supported gfx950 instruction forms and
produces an AMD `LoweredKernel`. The lowering API and IR types are exported
from the crate root.

The IR represents AMD instructions for symbolic execution. It preserves
physical register identities, explicit waits, and launch metadata. The evaluator
initializes registers from the descriptor and launch inputs, tracks symbolic
register values, and executes scalar instructions once per wave and vector instructions
for individual lanes. Scalar loads read the concrete kernel argument buffer or symbolic
global inputs and keep their destinations unavailable until `s_waitcnt lgkmcnt(0)`.
Scalar execution requires XNACK to be disabled; partial LGKM waits with pending scalar
loads are rejected. `ds_bpermute_b32` exchanges register values across a wave without
accessing LDS memory; its results remain pending until an LGKM wait completes them.
Launch initialization supports full waves in 1D, 2D, and 3D workgroups, matching
[AMD's X/Y/Z launch interface](https://releases.llvm.org/21.1.0/docs/AMDGPUUsage.html#initial-kernel-execution-state),
with an optional kernarg pointer and enabled workgroup IDs. `WorkgroupLaunch` selects a
concrete X/Y/Z workgroup ID within nonzero grid dimensions; `analyze` executes only that
workgroup. `analyze_grid` runs every workgroup along one shared control flow, keeping each
workgroup's concrete words and real expressions in its registers and LDS. Instructions that
read differing values run once per workgroup, using the same evaluators as `analyze`.
Different branch outcomes, active lanes or LDS access addresses abort the run with
`DependsOnWorkgroup`.
The shared event graph records the LDS accesses and synchronization common to every workgroup,
plus every workgroup's global byte footprints. It checks conflicts within each workgroup's
shared control flow; it does not establish cross-workgroup ordering. Written output values are
exported separately for each workgroup, and duplicate output stores across workgroups are reported
separately from the graph checks.
Disabled ID axes consume no SGPR. Work-items are ordered
with X advancing first, then Y, then Z, following
[AMD's execution model](https://rocm.docs.amd.com/projects/HIP/en/latest/understand/programming_model.html#hierarchical-thread-model).
Unsupported instructions and launch layouts return `EvalError`.

EXEC is each wave's concrete mask of active lanes (CDNA4 §3.3). A 64-bit scalar move or
operation may write it from concrete masks. So may the `saveexec` and `wrexec` operations
(§12.3), which combine a source with EXEC through the same operations and copy the old or the
new EXEC to their destination. `v_cmpx` is rejected.
Vector, memory and LDS instructions run in the active lanes only: an inactive lane keeps its
registers and accesses no memory. A comparison or a multiply-add carry writes its whole mask,
with a clear bit for each inactive lane (§3.9). `v_readfirstlane_b32` reads the lowest active
lane, or lane 0 when none is active; a lane exchange delivers 0 from an inactive source lane;
matrix multiplies run in every lane (§7.1). A DS read's or lane exchange's destinations
complete only in the lanes that ran it.
Integer and bitwise operations require concrete words: symbolic values are floats and
represent the math, not bit patterns. This rejects integer arithmetic on symbolic values and
sign-mask tricks for negation and absolute value; floating-point arithmetic and transfers,
including lane exchanges, remain supported. A select between two different constant words
under a symbolic condition is rejected, since the words could encode floats or integers.
Negated select sources use floating-point semantics, so they are not ambiguous.
A select on real arms goes through `volta_expr::arithmetic::reading::select` (a clamp as
`max`/`min`, LLVM's `expf` range guard, OCML's scaled roots) and `v_frexp_*`/`v_ldexp_f32`
through `reading::exponent`, the readings the PTX frontend shares; so do a word read as an f32 or
as bf16 halves and the fp8 packing of `v_cvt_pk_{fp8,bf8}_f32` (`reading::encoding`), `v_bitop3`
(`reading::lut`), `v_cmp_eq_u32` of f32 words (`reading::compare`), `v_cvt_{i,u}32_f32` and the
f64 conversions (`reading::convert`) and a bf16 `__hmax` select (`reading::select::ordered_arms`).
F32 e64 comparisons, e64 selects, f32 FMA and three-source f32 operations accept absolute-value
and negation input modifiers on any source; these operate on mathematical expressions.
E64 comparisons write VCC or an SGPR pair.
Scalar and vector NOT require concrete words. Accumulator writes accept VGPRs, SGPRs and inline constants.
Packed f32 add, multiply and FMA share component selection and negation handling;
each register holds one real expression, and either selector reads the same inline constant.
An f64 register pair holds one real expression or two concrete words that encode one. Reading
a half as a word, or a pair whose halves no longer match, is rejected; conversions keep the
exact real. F64 arithmetic, comparisons and conversions share one source reader and modifiers.
F32 conversions read a concrete word as a signed or an unsigned integer, and truncate a concrete
float toward zero, clamping it to the i32 or u32 range.
Packed moves select one word from each source and reuse the 64-bit move execution,
preserving concrete words and symbolic expressions unchanged. An inline constant must use the
low-word selector, because the high word of its 64-bit source is not established.
Comparison masks in VCC or SGPR pairs retain per-lane predicates for selects;
scalar instructions reject symbolic masks.
Negated f32 comparisons use the opposite ordered comparison because NaN is excluded.

`ArrayDef` marks each global-memory array `Input` or `Output(OutputType)`, and its `element`
layout: `Word`, one 32-bit word per element, or `Bf16`, two bf16 reals per word, the lower
address in the low half (a bf16 output must be `F32`). Output
stores decode `F32` constants into mathematical reals and preserve existing real
expressions; `U32` outputs require concrete 32-bit words. Invalid values abort at
the store. A workgroup can load an output word it has already written in full. On completion, `AnalysisResult.symbolic_outputs`
holds the interpreted values that execution wrote; an aborted run has none.

A VGPR or LDS word (`eval::word::Word`) holds one value or two bf16 halves, each an exact
real: a bf16 input word loads as its two element symbols, and `v_cvt_pk_bf16_f32` packs two
f32s without rounding. Moves, selects under a concrete condition, `v_permlane32_swap_b32`, LDS
and buffer stores keep either form; `v_and_b32 0xffff0000` and `v_lshlrev_b32 16` read a half
as its f32, and an instruction that reads whole words rejects halves (`Bf16Halves`). Concrete
words read as bf16 halves decode their bits. `v_mfma_f32_32x32x16_bf16` follows the CDNA4 ISA's
layout (§7.1.4); `ds_read_b64_tr_b16` and `v_permlane32_swap_b32` require every lane active,
the transposing read's lane mapping taken from Triton's and FlyDSL's CDNA4 backends, which
the ISA describes only in prose (§11.4). A buffer load with `lds` writes each active lane's
words to LDS at `M0[17:0] + 4 * words * lane` (§9.1.9); the event graph records it as an
`AsyncOpKind::LdsLoad`, completed by the `s_waitcnt vmcnt` that drains it from every lane.
Buffer addresses add an SGPR or inline scalar offset. `s_setprio` is a no-op; `expcnt` waits
are ignored, since no modeled instruction exports.

Global and buffer accesses, including 16-bit forms and the global source of a load to LDS,
record their actual byte footprints in `Space::Global`. Out-of-buffer accesses record no global
effect. Vector operations complete through `vmcnt`; scalar global loads through `lgkmcnt(0)`.
Kernel-argument scalar loads remain read-only launch data. A wave's VMEM operations return in
issue order (CDNA4 §4.4), including loads to LDS; scalar memory is not given that order.
`s_barrier` alone does not complete pending memory operations (§12.5). Stores by different lanes
of one instruction to overlapping bytes raise `EvalError::GlobalRace` unless they store the same
value; 16-bit stores compare only the selected half. Duplicate global stores use a local,
iterative proof over complete typed expression DAGs, including separately built logarithms
and deeply commuted sums/products. Keys preserve input indices, symbol identity and operation
metadata; only add, multiply, min and max permit operand exchange. The memo lasts one store
instruction in one workgroup, and cross-wave equal-value writes still conflict.
This is a structural proof, not a complete semantic equality procedure: mixed scalar/packed
representations and raw float bits versus real expressions remain conservatively distinct.
Global footprints require an exclusive byte end representable in `u64`, matching launch regions;
an access ending beyond that limit aborts before it enters the event graph.

Supported operand forms follow the [CDNA4 ISA](https://www.amd.com/content/dam/amd/en/documents/instinct-tech-docs/instruction-set-architectures/amd-instinct-cdna4-instruction-set-architecture.pdf)
(§6.2, §12.6, §12.7, §12.10, §12.11, §12.12); scalar addressing and completion follow §8.2–8.3. Operand checks
also follow LLVM 21.1.8's
[operand validation](https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/llvm/lib/Target/AMDGPU/AsmParser/AMDGPUAsmParser.cpp)
and [counter widths](https://github.com/llvm/llvm-project/blob/llvmorg-21.1.8/llvm/lib/Target/AMDGPU/Utils/AMDGPUBaseInfo.cpp).
Packed f32 low-word selectors also follow LLVM's later
[gfx950 validation fix](https://github.com/llvm/llvm-project/commit/cac3cc2836765f5b039bcb213cda99db2818c11e).
Inline constants follow its [packed-to-scalar regression](https://github.com/llvm/llvm-project/blob/1b2bf711eb920b78c24e31a6c958751d0bdd0007/llvm/test/CodeGen/AMDGPU/unpack-non-coissue-insts-post-ra-scheduler.mir).

The `.amdgcn_target` directive requires exactly one quoted string. Unquoted,
unbalanced and extra-quoted arguments are rejected.

## Tests

This crate keeps only inline unit tests; its kernels are tested end to end in
`volta_pipeline`, from the fixtures in `volta_pipeline/tests/amd/`: `success/` holds the
kernels expected to complete and `execution_error/` those the analysis must reject
(`unsupported`, `lds_race`). A file holding kernels of both kinds (one `.cl` compiles to
one `.s`) sits in `success/`, and its tests name the failing kernels.

`amd/accepted_tests.rs` parses, lowers, and executes the compiled assembly fixtures,
then requires the graph to conclude `Verified` before comparing outputs with the `.out` files.
The `scalar_ops` fixture checks signed arithmetic, 64-bit comparisons and uniform loop branches.
The `vector_int_ops` fixture checks multiplication, bit counts, 64-bit and packed moves,
and signed 64-bit comparisons against a literal bound. `compare64_ops` checks every 64-bit integer comparison
in both encodings, and `scalar_alu_ops` the scalar ALU, comparison and branch families.
The `packed_float_ops` fixture checks paired arithmetic, selectors, negation and destination
overlap against independently derived expressions.
The `f64_ops` fixture checks f64 arithmetic, modifiers, constants, conversions, comparisons and
moves.
`convert_ops` checks the f32 conversions in both signednesses: words with the sign bit set,
truncation toward zero, and clamping at each bound of the result's range.
`exec_ops` runs each kind of instruction under a partial EXEC mask: moves, comparisons, global
and LDS accesses, lane exchanges, first-lane reads, EXEC branches and a multiply-add carry.
Its other kernels require a load to stay pending in lanes that another completion skips, and
a grid run whose workgroups leave different lanes active to be rejected; `amd/graph_tests.rs`
checks that only its active lanes' LDS accesses are recorded.
`saveexec_ops` runs every `saveexec` and `wrexec` opcode on two masks that give each
operation and operand order a different result, and a branch the compiler masks itself.
`accvgpr` checks each source form; the bitwise fixtures check NOT results and scalar SCC.
`lds_sync` includes a pending-read race and its waited control. `workgroup_ids` checks all
three launch coordinates, including a disabled Y axis, and rejects invalid grid coordinates;
a grid run over all its workgroups must match a run of each workgroup alone and report
duplicate stores. It also checks integer data through LDS and lane exchange, uniform branch
outcomes with different VCC masks, and rejection of varying LDS addresses and NaN operands.
`amd/rejected_tests.rs` instead requires a specific lowering or execution error.
`check_failure/global_memory.s` exercises global/buffer races across waves and overlapping lanes,
16-bit footprints and selected halves, output reads, scalar reads, buffer-to-LDS sources, inactive
lanes, out-of-buffer accesses, and waited/barrier controls. Its canonical-solver regression rejects
both possible winner specifications of the two-wave write-write race, even when the interpreted
outputs match one of them.
Its duplicate-store regressions also check independently built logarithms, six levels above a
commuted sum, ordered subtraction, packed bf16 pairs and both selected halves. Distinct input
indices or swapped packed halves still reject, as do equal logarithms written by two waves.
`execution_error/global_address_end.s` covers word, half-word, tuple and scalar accesses whose
exclusive end is `2^64`, including graph checking of their controlled aborted prefixes.
The external FlyDSL P23 masked and barrier-fixed cases reject for global write/write races
on `sorted_experts[0]`; the unmasked kernel's barrier fix addresses its earlier LDS race only.
Specification comparisons live in `amd/equivalence_tests.rs`, each kernel's graph
concluding `Verified` first; CK RMSNorm (`ck_rmsnorm2d`) is checked there and in
`amd/graph_tests.rs`, without a snapshot of its outputs, and CK average pooling
(`ck_avgpool2d`) there alone, also without one. `examples/lean/rmsnorm_amd.json`
launches CK RMSNorm through `volta solve`, listing the fields of CK's by-value argument
struct as flat parameters. `gemm_amd.json` launches CK GEMM on an 8 x 8 x 8 problem and
`fmha_amd.json` CK attention over one batch and one head the same way, and
`avgpool2d_amd.json` launches CK average pooling, listing the words of its two by-value
tensor descriptors. The AMD tests generate the GEMM, attention and average-pooling launch
files from `ck_gemm_params`, `ck_fmha_params` and `ck_avgpool2d_params`, the labelled lists
their own argument bytes come from, and fail when a file differs; `VOLTA_BLESS=1` rewrites
the files. `volta solve` accepts the RMSNorm, `gemm_amd.json`, `fmha_amd.json` and
`avgpool2d_amd.json` runs. `gemm_sigmoid_amd.json` launches the fused GEMM-sigmoid kernel
with the same arguments against `sigmoid_matmul_transposed.spec`. Its compiled sigmoid is not
the formula exactly: it rescales by a rounded constant for large inputs. `volta solve` neither
proves this launch equal nor finds a counterexample, so it concludes `UNKNOWN`, never
`ACCEPT`. `volta extract lean --tolerance 1/1000` states each of the 64 outputs within that
tolerance; these are proof obligations, not a proof. `amd/equivalence_tests.rs` requires the
same kernel with A and B exchanged to be refuted. `volta solve` rejects two launches:
`fmha_amd_swapped_qk.json`, which exchanges the query and key, for outputs that differ from
the formula, and `avgpool2d_amd_larger_output.json`, whose 3 x 3 output extends past CK's
output buffer bound, for the four outputs the kernel never writes. Each runs as
`volta solve crates/volta_pipeline/tests/amd/success/<kernel>.s --config examples/lean/<file>`;
attention needs `--print-outputs 0`, since each of its output expressions holds a softmax row.
`amd/grid_tests.rs` compares CK grid outputs with independent
workgroup runs, checks that their stores do not overlap, and rejects differing control flow.
Run the kernel and equivalence suites, then the graph and grid suites, from the repository root:

```sh
just amd
cargo test -p volta_pipeline --test amd_tests -- graph_tests:: grid_tests::
```

`amd/lean_tests.rs` states the sigmoid fixture's outputs against
`success/sigmoid.spec` (`1 / (1 + exp(-a[i]))`) as a Lean challenge and writes it to
`target/lean/sigmoid.lean` (`just extract-lean`). Each element is claimed within
`1/1000`, not equal: above `a > 87.34` the kernel rescales by the f32 constant nearest
`e^-64`, so over the reals the exact equality is false there.

The cooperative `softmax` fixture uses lane exchanges for row maxima and sums,
as in CK's [FMHA reductions](https://github.com/ROCm/composable_kernel/blob/d80f11f70b1ab154a56b4bb7b4e28062007ccc65/include/ck_tile/ops/fmha/pipeline/block_fmha_pipeline_qr_ks_vs.hpp).
Its XOR reduction follows CK's [block reduction](https://github.com/ROCm/composable_kernel/blob/d80f11f70b1ab154a56b4bb7b4e28062007ccc65/include/ck_tile/ops/reduce/block/block_reduce.hpp),
using the same `ds_bpermute` [shuffle builtin](https://github.com/ROCm/composable_kernel/blob/d80f11f70b1ab154a56b4bb7b4e28062007ccc65/include/ck_tile/core/arch/utility.hpp).

### Regenerating the copy fixture

`volta_pipeline/tests/amd/success/copy.cl` is `out[i] = in[i]`, one element per workitem, and
`copy.s` is the assembly Homebrew clang 21.1.8 produced for it for gfx950
(MI355X). Apple's clang lacks the AMDGPU target; use LLVM's clang (Homebrew
`llvm@21` on macOS). Regenerate it from that directory with:

```sh
clang -x cl -cl-std=CL1.2 --target=amdgcn-amd-amdhsa -mcpu=gfx950 -nogpulib \
  -O2 -g0 -fno-verbose-asm -Xclang -target-feature -Xclang -xnack \
  -S copy.cl -o copy.s
```

### Compiling the CK GEMM fixture

`ck_gemm.hip` contains the same GEMM instance with and without its K-block main loop.
The main-loop tests use M=N=40, K=192 to exercise three K tiles, padding and data exchanged
between both waves.
Use [CK rocm-7.0.0](https://github.com/ROCm/composable_kernel/tree/rocm-7.0.0)
headers, including `ck/config.h` configured for gfx950, and the HIP headers described below:

```sh
clang++ -x hip -std=c++20 -fbracket-depth=1024 \
  --offload-arch=gfx950:xnack- --offload-device-only -nogpulib \
  --hip-path="$HIP_ROOT" -DNDEBUG -Wno-unknown-warning-option \
  -O3 -g0 -fno-verbose-asm -fgpu-flush-denormals-to-zero \
  -fno-hip-fp32-correctly-rounded-divide-sqrt -I "$CK_ROOT/include" \
  -S crates/volta_pipeline/tests/amd/success/ck_gemm.hip \
  -o crates/volta_pipeline/tests/amd/success/ck_gemm.s
```

### Compiling the CK average-pooling fixture

`volta_pipeline/tests/amd/success/ck_avgpool2d.hip` instantiates an fp32 2D average-pooling kernel
from CK `rocm-7.0.0`. It takes the first `DevicePool2dFwd_NHWC_NHWC` configuration from CK's
[pool2d instance list](https://github.com/ROCm/composable_kernel/blob/rocm-7.0.0/library/src/tensor_operation_instance/gpu/pool2d_fwd/pool2d_fwd_instance_common.hpp)
and specializes it to `float` data and `ReduceTensorOp::AVG`, matching CK's
[fp32 average-pooling instances](https://github.com/ROCm/composable_kernel/blob/rocm-7.0.0/library/src/tensor_operation_instance/gpu/pool2d_fwd/device_avg_pool2d_fwd_nhwc_f32_instance.cpp).

Workgroups have 256 work-items, each computing one NHWC output element. A work-item loads its
pooling window one input element at a time, sums the values, and divides by the window size. Tensor
shapes, window dimensions, strides, dilations, and padding are passed as kernel arguments inside
CK's tensor descriptors.

Use Clang 21.1.8 with the GEMM fixture's CK headers (`CK_ROOT`) and HIP headers (`HIP_ROOT`), and
compile from the repository root:

```sh
clang++ -x hip -std=c++20 -fbracket-depth=1024 \
  --offload-arch=gfx950:xnack- --offload-device-only -nogpulib \
  --hip-path="$HIP_ROOT" -DNDEBUG -Wno-unknown-warning-option \
  -O3 -g0 -fno-verbose-asm -fgpu-flush-denormals-to-zero \
  -fno-hip-fp32-correctly-rounded-divide-sqrt -I "$CK_ROOT/include" \
  -S crates/volta_pipeline/tests/amd/success/ck_avgpool2d.hip \
  -o crates/volta_pipeline/tests/amd/success/ck_avgpool2d.s
```

Because `-nogpulib` omits ROCm's device library, `ck_avgpool2d.hip` defines the needed OCKL
helpers inline, like `ck_gemm.hip`.

The tests build the kernel's arguments as CK's host code does (`ck_avgpool2d_params` in
`volta_pipeline/tests/common/amd.rs`): the two tensor descriptors of
[`MakeABGridDescriptor_A_M_K_B_M`](https://github.com/ROCm/composable_kernel/blob/rocm-7.0.0/include/ck/tensor_operation/gpu/device/impl/device_pool2d_fwd_nhwc_nhwc.hpp),
the window size, and the scale of 1 and output weight of 0 that `Invoker::Run` passes. That
function gives the output tensor the input's height and width, which sizes the buffer that
bounds the kernel's stores. When padding makes the output extend past that size, the stores
beyond it are dropped; `amd/equivalence_tests.rs` requires such a launch to be rejected for
the outputs it never writes.

### Compiling the CK attention fixture

`volta_pipeline/tests/amd/success/ck_fmha.hip` instantiates CK Tile's fp32 forward-attention device entry at
revision [`fc2862d712`](https://github.com/ROCm/composable_kernel/blob/fc2862d712/example/ck_tile/01_fmha/codegen/ops/fmha_fwd.py):
a 64 x 64 query/key tile, head dimension 64, row-major V and 256 work-items,
without masking, padding, bias, dropout or auxiliary outputs.
Sequence lengths and the attention scale are kernel arguments.

Use Clang 21.1.8, that CK checkout (`CK_ROOT`), and the [HIP 7.0.2 headers](https://repo.radeon.com/rocm/apt/7.0.2/pool/main/h/hip-dev/hip-dev_7.0.51831.70002-56~24.04_amd64.deb) (`HIP_ROOT`,
containing `include/` and `share/hip/version`). On macOS, change the host-only
`std::min(rotating_count, max_rotating_count)` in CK's `host/rotating_buffers.hpp`
to `std::min<uint64_t>(rotating_count, max_rotating_count)` to reconcile Darwin's integer types.
Compile from the repository root:

```sh
clang++ -x hip -std=c++20 -fbracket-depth=1024 \
  --offload-arch=gfx950:xnack- --offload-device-only -nogpulib \
  --hip-path="$HIP_ROOT" -DNDEBUG -Wno-unknown-warning-option \
  -O3 -g0 -fno-verbose-asm -fgpu-flush-denormals-to-zero \
  -fno-hip-fp32-correctly-rounded-divide-sqrt \
  -I "$CK_ROOT/include" -I "$CK_ROOT/example/ck_tile/01_fmha" \
  -S crates/volta_pipeline/tests/amd/success/ck_fmha.hip \
  -o crates/volta_pipeline/tests/amd/success/ck_fmha.s
```

The source supplies OCKL helpers as in `ck_gemm.hip`; `NDEBUG` matches CK's Release build.
Fast exp2 and the denormal flag follow CK's [forward-attention build](https://github.com/ROCm/composable_kernel/blob/fc2862d712/example/ck_tile/01_fmha/CMakeLists.txt);
the division flag permits reciprocal-based normalization.

### Compiling the CK RMSNorm fixture

`volta_pipeline/tests/amd/success/ck_rmsnorm2d.hip` instantiates CK Tile's one-pass forward RMSNorm at the same
revision, in the block-per-row shape its
[generator](https://github.com/ROCm/composable_kernel/blob/fc2862d712/example/ck_tile/10_rmsnorm2d/generate.py)
lists under row length 1,024: 256 work-items in four waves, each work-item handling four
elements of the row, with padding along the row. Its data is fp32, where CK's
[host arguments](https://github.com/ROCm/composable_kernel/blob/fc2862d712/include/ck_tile/ops/rmsnorm2d/kernel/rmsnorm2d_fwd_kernel.hpp)
document fp16 and bf16 inputs. It has no fused add, quantization or saved inverse RMS.
The row count and length, the row strides and epsilon are kernel arguments.

Use the attention fixture's Clang, CK checkout and HIP headers, and compile from the
repository root:

```sh
clang++ -x hip -std=c++20 -fbracket-depth=1024 \
  --offload-arch=gfx950:xnack- --offload-device-only -nogpulib \
  --hip-path="$HIP_ROOT" -DNDEBUG -Wno-unknown-warning-option \
  -O3 -g0 -fno-verbose-asm -fgpu-flush-denormals-to-zero \
  -fno-hip-fp32-correctly-rounded-divide-sqrt -I "$CK_ROOT/include" \
  -S crates/volta_pipeline/tests/amd/success/ck_rmsnorm2d.hip \
  -o crates/volta_pipeline/tests/amd/success/ck_rmsnorm2d.s
```

The source supplies OCKL helpers as in `ck_gemm.hip`, and ROCm 7.0.0's
[`rsqrtf`](https://github.com/ROCm/llvm-project/blob/rocm-7.0.0/amd/device-libs/ocml/src/rsqrtF.cl)
as the device library defines it when denormals are flushed. CK's
[RMSNorm build](https://github.com/ROCm/composable_kernel/blob/fc2862d712/example/ck_tile/10_rmsnorm2d/CMakeLists.txt)
keeps denormals. This command flushes them, with the attention fixture's flag, so that `rsqrtf`
is the instruction alone and the division by the row length is reciprocal-based; the analysis
computes over the reals, which have no denormals.
