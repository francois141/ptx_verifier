# revolta_expr

The expression language every other part of Revolta speaks. The interpreter
builds expressions, `revolta_spec` unfolds specs into them, and the equivalence
checker consumes them. It depends on no other Revolta crate, which is how
`revolta_ptx_analysis` (the producer) and `revolta_equivalence` (the consumer) stay
independent of each other.

The language comes in two forms. Producers build `symbolic_full`: every
operation exactly as executed, nothing folded. `lower` turns it into
`symbolic_simplified` (also reachable as `symbolic` and from the crate root),
the constant-folded form the backends decide.

## Full expressions (`symbolic_full/`)

`symbolic_full::ExprArena` has the simplified arena's constructors and node
kinds, plus the operations kernels name that the simplified form spells out (`Exp2`,
`Log2`, `Fma`, `Rcp`, `Tanh`, `Rsqrt`, `Sigmoid`, `Copysign`, `Median3`), and each
constructor pushes its node as given.
An operation also records its *value* (`value`, `value_node`): the constant,
operand or input element lowering replaces it with, else the node itself.
`value.rs` computes it by lowering the operation in a scratch arena, each
operand standing in as its constant value or an opaque symbol, so a value
always agrees with the lowering. Execution decides on values (`as_i64`,
`as_bool`, `is_undefined`, ...): addresses, branches and modelled cases see
the constants they computed, while the outputs keep every operation.

Every operation carries the `Type` its frontend's instruction states (`ty`):
`Float(w)`, `Int(signedness, w)`, `Bits(w)`, `Pred`, or `Real` for a spec's or an
NKI kernel's values, which have no machine width.

## Lowering (`lower.rs`)

`lower(&FullOutputs) -> SymbolicOutputs` (also `FullOutputs::lower`) rebuilds
the nodes an output reaches, children first, with the simplified
constructors. A node with a value takes its value's lowering, so no fold runs
twice. The form each operation is written in comes from `arithmetic/lowering/`
(below); `lower.rs` itself holds only the traversal, the atoms, the `Lowering`
mode (`Folded`, the solver's, or `Exact`, a Lean claim's) and the width guard: a
bitwise operation that stays bitwise must be a 32-bit word (`LowerError::BitwiseWidth`),
since one opaque atom denotes one function at one width. Each input array keeps one string.
Each language defines its own atoms (`Real`, `SymbolId`, `NanError`) in its
`node.rs`: lowering converts a full constant to a simplified one and gives each
machine symbol a fresh simplified one. `revolta_pipeline` lowers every analysis's and spec's outputs before the
equivalence branch; the event graph's stored values stay in the full arena.
`tests/lower_tests.rs` checks that an operation stays as built while its value
and its lowering follow the simplified folds, and that float sign masks lower to `-x`
and `|x|` while untyped bits stay bitwise.

## Arithmetic idioms (`arithmetic/`)

A compiler does not always use the floating-point unit for float work: it flips bit 31 to
negate, shifts a bf16 left by 16 to widen it, subtracts bit patterns to read an exponent,
guards `exp` with a select. Each such idiom is a fact about IEEE 754 or about a compiler's
lowering, never about one instruction set, so every reading of one lives here, shared by the
frontends, under the model all of them use: a symbolic value is a real with no bits, a
concrete integer is a bit pattern until an instruction reads it at a type, and floats are
exact reals (no NaN, one zero, no rounding). The folder has two stages, each knowing only
what is available to it; the third, over the simplified graph, is
`symbolic_simplified/rewrite/` (below).

### `reading/`: during execution, over the full arena

A frontend decodes its operands (which register holds a word, which a float, which lanes a
packed register has) and then calls a reading with the typed values, in the standard
`condition ? then : otherwise` order; the reading builds the real operation or returns
`None`. No reading knows an opcode.

- `encoding.rs`: the float formats a word's bits are read at. `FloatFormat` (`F16`, `Bf16`,
  `F32`, `F64`, `E4m3`, `E5m2`; `F8Format` names the two fp8 ones) decodes bits to the exact
  real they encode and encodes a real back exactly (a magnitude of at most half the least
  subnormal as zero); `read` turns a concrete integer into the float its bits encode (a NaN is
  the error `NanBits`) and leaves anything else alone; `constant` and `decode_pair` (two lanes,
  low first) build the constants. PTX's `decode_float_bits`, AMD's `as_f32`, its bf16 halves and
  its `v_cvt_pk_{fp8,bf8}_f32` go through it.
- `select.rs`: `equal_arms` (`x == y ? y : x` is `x`), `extremum` (a clamp's select, `0 <= v
  ? v : 0`, as `max`/`min`), `ordered_arms` (any ordered select as `max`/`min`, AMD's bf16
  `__hmax`), `exp_range_guard` (LLVM's `expf` returning 0 or +inf past a bound the reals ignore,
  as the exponential it guards), `scaled_root` (OCML's denormal-safe `sqrt`/`rsqrt`, `c ? k *
  r(v * s) : r(v)`, as `r(v)` when `k^2 = s` or `k^2 s = 1`), and `real_arms`, trying the guard,
  the root, then the extremum. AMD's `v_cndmask` and PTX's `selp` call them.
- `exponent.rs`: `frexp` (concrete) and `frexp_exponent` (`floor(log2 |x|) + 1`, typed i32),
  `sum`/`difference` of symbolic exponents and words (exact 32-bit arithmetic), `select` of an
  exponent against a word, `scale_by_power_of_two` (an exact `2^k`) and `scale_by_exponent` (a
  symbolic exponent's integer terms scale exactly, only its symbolic terms pass through `exp2`),
  `accurate_exp` (LLVM's `expf`, `exp2((h - r) + l) * 2^r`, as `exp2(x * (c_hi + c_lo))`) and
  `denormal_exp2_shift` (LLVM's `exp2(rest + (c ? s1 : s0)) * 2^(c ? k1 : k0)` as one `exp2`).
  AMD's `v_frexp_*` and `v_ldexp_f32` call them.
- `float_fields.rs`: integer arithmetic on an f32's bits: libdevice's `logf` exponent field
  `(v - bits(c)) & 0xff800000` as `2^23 * floor(log2(v / c))` and its mantissa `v - field` as
  `v * 2^-k`, and its accurate `expf`'s `bits(j) << 23` with `j = fma(sat t, c, 1.5 * 2^23 + b)`
  as `2^(j - 12583039)`. PTX's untyped `and`, `sub` and `shl` call them.
- `compare.rs`: comparisons of a float's bits as comparisons of its value: `bits_equality` (with
  no NaN and one zero, two words hold the same bits exactly when they hold the same real, so a
  concrete word compares as the float it encodes: nvcc's `setp.eq.b32 x, 0xFF800000` for `x ==
  -INFINITY`, AMD's `v_cmp_eq_u32` of f32 words) and `below_bits` (an unsigned `v < bits(f)` as
  `0 <= v < f`; PTX's `setp.lt.u32`).
- `sign.rs`: `sign_transfer`, libdevice's `(x & sign) | y` as `x < 0 ? -|y| : y`, and
  `abs_mask`, nvcc's `and.b32 x, 0x7fffffff` of a float operation as `|x|`. PTX's `or` and
  `and` call them. (A float-typed sign mask needs no reading: see `lowering/sign_mask.rs`.)
- `lut.rs`: three-input bit tables over words (PTX's `lop3`, AMD's `v_bitop3`): `truth_table`
  folds concrete words, `expand` Shannon-expands a symbolic one bit-exactly (`low ^ (x & (low ^
  high))`), and `signed_ones` reads `(q & 0x80008000) ^ 0xbc00bc00` as the two f16 halves `2 *
  bit - 1`.
- `clamp.rs`: `relu` (`max(x, 0)`) and `saturate` (`min(max(x, 0), 1)`), an instruction's
  `.relu`/`.sat`, and `is_saturated`, the matcher of that one form.
- `convert.rs`: a concrete real converted to an integer type, as every ISA's `cvt` does it:
  `round` by an `IntegerRounding`, `to_integer` rounded then saturated to the type's range (an
  infinity to its bound). PTX's `cvt.rzi`, AMD's `v_cvt_{i,u}32_f32` and its f64 conversions.
- `is_float_value`: a float operation's result or an input element, the judgement every
  reading of an untyped operation makes. `same_value`: one node, or equal constants, inputs or
  parameters, or one commutative operation of the same values in either order, the judgement
  behind `extremum`, `ordered_arms` and AMD's state comparisons.

### `lowering/`: while lowering, on node kind, `Type` and constants

`lower_operation` dispatches each full node to its simplified constructor or to the form it
denotes: `sign_mask.rs` (a float-typed `x ^ sign` as `-x`, `x & !sign` as `|x|`, at the
type's width: AMD's f32 `v_xor_b32`, PTX's FP8 quad `xor 0x80808080`), `base2.rs` (`exp2` as
`exp(a * ln 2)` and `log2` as `log(a) / ln 2`, `ln 2` the exact reciprocal of float32's
`log2(e)`, with the compilers' `exp(v)` idiom `exp2(v * log2 e)` and `log(v)` idiom `log2(v) *
ln 2` folded to the exact functions; `Lowering::Exact` uses the real `log 2`), `functions.rs`
(`fma`, `rcp`, `tanh` through `exp`, `sigmoid`, `copysign` as a select, the median of three as
`max`/`min`, or the clamp a spec states when two operands are constants), `prmt.rs` (a byte
permute as its bytes moved into place) and the bitfield patterns (`bitfield_pattern.rs`,
`bit_delta_pattern.rs`, `word_bits.rs`: a single input bit reached through shifts, masks, xors
and permutes, as `scale * ((word >> offset) & 1)`).

`tests/reading_tests.rs` checks the select readings over the full arena; `encoding.rs`'s unit
tests check every narrow format's codes decode and encode back to themselves.

## Simplified expressions (`symbolic_simplified/`)

Expressions are a **DAG in an arena**. `ExprArena` owns the nodes (and
interned strings); an `ExprId` is a copyable handle into it. A value computed
once and used many times is referenced by the same id, not copied, which keeps
FlashAttention-sized outputs linear in their DAG size. The arena does not
deduplicate structurally equal nodes; the equivalence checker's canonicalizer
does that.

- **Atoms**: `IntConst`, `RealConst(Real)`, `BoolConst`, `Symbol(SymbolId)`,
  `ParamSymbol(StringId)`, `InputElement { array, index }`, `Undefined`.
- **Operators**: arithmetic (`Add`, `Sub`, `Mul`, `Div`, `Rem`, `Neg`),
  transcendental (`Exp`, `Log`, `Sqrt`), bitwise, comparisons, boolean,
  `Select`, `Min`, `Max`, `Abs`, conversions.
- **Exact constants**: a float constant is a `Real` (behind an `Arc`), an
  arbitrary-precision rational (`rug`) or `±inf`. NaN is rejected at every f64 entry point. Floats are modeled as
  reals, not IEEE values.
- **Eager, exact constant folding**: every constructor folds what it can,
  exactly over ℚ. Undefined forms (`inf - inf`, `0 * inf`, `x / 0`) stay
  unfolded, so the canonicalizer reports them instead of hiding them.
- **Symbol identity** (`SymbolRef`: `Param` / `Element` / `Machine`) comes
  only from launch-config names, never from PTX register names. Values with no
  config binding get fresh `Machine` symbols (`SymbolId::fresh()`).

### `symbolic_simplified/rewrite/`: on the simplified graph, both sides of a check

`rewrite_activations` (`Rewrites::Activations`, the solver's default; `Disabled` for a Lean
claim) applies the first matching local rewrite to each reachable node, children first,
copying the arena only on a match: PyTorch's tanh GELU into `Gelu`, Hardtanh, LeakyReLU (also
CK's `x * (x > 0 ? 1 : slope)`), Softshrink and ELU/CELU/SELU selects into their `max`/`min`
forms, LLVM's denormal guards of `exp` and `log` into the functions they guard, CUDA's accurate
`expf` into `exp`, and libdevice's `tanhf`, `erff` and `logf`, OCML's `tanhf`, `erff` and
`expm1f` and Abramowitz and Stegun's `erf` polynomials into the functions they approximate,
each recognized by its float32 coefficients, one module per pattern over the matchers of
`patterns.rs` (`polynomial` reads a polynomial through any association of its fmas). `revolta_pipeline` applies it to both sides of
the canonical solver's equivalence check.

## Outputs (`outputs.rs`)

`FullOutputs` is what a producer returns, `SymbolicOutputs` its lowering.
`SymbolicOutputs { arena, outputs }` is the hand-off type: for each output
array, the written elements as `(index, root ExprId)` pairs sorted by index.
`validate()` bounds-checks every id, and `element(array, index)` looks one up.
Both a kernel run and an unfolded spec lower to this type, so a kernel can be
checked against a spec exactly as against a second kernel.

## Text format (`text.rs`, `.vexpr`)

A deterministic exchange format (`write_text` / `to_text` / `read_text`). It
has one node per line, children before parents, sharing preserved, and only
the nodes reachable from an output:

```
revolta-expr 2
n0 = elem "in" 0
n1 = elem "in" 1
n2 = add n0 n1
out "out" 0 n2
```

Reading rebuilds nodes exactly as written (no folding) and validates them.
The writer matches exhaustively over `ExprNode`, so a new node kind cannot be
added without a text form. `revolta analyze --emit-exprs` writes this format and
`revolta compare --exprs` reads it.

Lean challenge generation lives in [`revolta_lean`](../backend/revolta_lean/README.md).

### Folds against infinity and zero

Comparisons fold when one side is an infinite constant and the other provably finite, or one
side is zero and the other provably positive and finite (`exp` of a finite value, a positive
constant, sums, products, `max` and `|x|` of such). Kernels guard softmax denominators this way
(`sum == 0 ? inf : log(sum)`, FlashMLA's combine); `and`/`or`/`not` fold a constant operand, so
such guards disappear. Covered by `revolta_pipeline`'s `float_bit_comparisons` fixture.
