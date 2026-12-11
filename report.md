# Arithmetic lifting moved into one shared folder

Date: 2026-12-04. Branch `master`, on top of `6294f2f6`.

## The ask

`arithmetic.txt` catalogued every integer-on-float trick Revolta reads (sign masks, bf16 shifts,
exponent-field arithmetic, guarded exponentials, clamp selects) and found the code scattered:
some tricks in `revolta_expr`'s lowering, some in its post-lowering rewrites, and a good part in
the frontends, where the same mathematical fact was implemented once for AMD and once for PTX
(or only for one of them). The request: one folder, `crates/revolta_expr/src/arithmetic/`, holding
all of these tricks, shared across the ISAs.

## What exists now

```
crates/revolta_expr/src/arithmetic/
├── mod.rs                 the model (reals, bit patterns, exact floats) and the three stages
├── reading/               stage 1: during execution, over the full arena, called by frontends
│   ├── mod.rs             is_float_value, same_value and the shared helpers
│   ├── encoding.rs        FloatFormat (f16, bf16, f32, f64, e4m3, e5m2): exact decode/encode of
│   │                      a word's bits, read (a concrete integer at a float type), decode_pair
│   ├── select.rs          equal_arms, extremum (clamp -> max/min), ordered_arms, exp_range_guard,
│   │                      scaled_root
│   ├── exponent.rs        frexp, ldexp scaling, exponent arithmetic, LLVM's accurate expf and
│   │                      denormal-safe exp2 shift
│   ├── float_fields.rs    libdevice's logf exponent field and mantissa, expf's exponent scale
│   ├── compare.rs         bit equality of float words, unsigned compare of a float's bits
│   ├── sign.rs            sign transfer (x & sign) | y, the magnitude mask on a float operation
│   ├── lut.rs             three-input bit tables (lop3, v_bitop3): fold, Shannon-expand, and the
│   │                      f16 sign injection (q & 0x80008000) ^ 0xbc00bc00
│   ├── clamp.rs           .relu and .sat as max/min, and the matcher of a saturated value
│   └── convert.rs         a concrete real to an integer type: round, then saturate
├── lowering/              stage 2: while lowering full -> simplified, on node kind, Type, constants
│   ├── mod.rs             lower_operation (the dispatch), is_word32, extract_bitfield
│   ├── sign_mask.rs       float-typed x ^ sign -> -x, x & !sign -> |x|
│   ├── base2.rs           exp2/log2 through exp/log, the float32 log2(e) folds, Exact mode
│   ├── functions.rs       fma, rcp, tanh, sigmoid, median3 (clamp), copysign
│   ├── prmt.rs            byte permute as moved bytes
│   ├── bitfield_pattern.rs, bit_delta_pattern.rs, word_bits.rs   (moved from lower/)
└── rewrite/               stage 3: on the simplified graph, both sides of an equivalence check
    └── (moved unchanged from symbolic_simplified/rewrite/: gelu, hardtanh, leaky_relu,
         softshrink, elu, denormal_exp, accurate_exp, erf, libdevice_tanh, libdevice_log,
         patterns, node)
```

`lower.rs` keeps only the traversal: reachability, atoms, the `Lowering` mode, the width guard
and `LowerError`. It calls `arithmetic::lowering::lower_operation` for every operation.

## What moved, from where

The first sweep took the catalogue's entries. A second sweep of what was left in the PTX
`eval/arithm.rs`, with its twins in the AMD evaluator and in `revolta_common`, moved five more
families: the float encodings themselves (three copies of the decoders, one of them duplicated
byte for byte between PTX and `revolta_common`), the comparisons of a float's bits, the `lop3` /
`v_bitop3` truth tables, the `.relu`/`.sat` clamp forms, and float-to-integer conversion. The
rows below the first group are that second sweep.

| Trick (catalogue entry)                                   | Was in                                            | Now in                                  | Called by           |
|-----------------------------------------------------------|---------------------------------------------------|-----------------------------------------|---------------------|
| Select of equal arms (E10)                                | AMD `eval/arithm.rs` `select_equal`               | `reading/select.rs` `equal_arms`        | AMD `v_cndmask`, PTX `selp` |
| Clamp select as max/min (E11)                             | AMD `select_extremum`                             | `reading/select.rs` `extremum`          | AMD `v_cndmask`, PTX `selp.f*` |
| LLVM expf range guard (E12)                               | AMD `select_exp_range_guard`                      | `reading/select.rs` `exp_range_guard`   | AMD, PTX `selp.f*`  |
| OCML denormal-safe roots (E13)                            | AMD `select_scaled_root`                          | `reading/select.rs` `scaled_root`       | AMD, PTX `selp.f*`  |
| frexp exponent and mantissa (E14, E15)                    | AMD `frexp`, `frexp_exponent`                     | `reading/exponent.rs`                   | AMD `v_frexp_*`     |
| Exponent integer arithmetic (E16)                         | AMD `exponent_op`                                 | `reading/exponent.rs` `sum`/`difference`| AMD `v_add/sub_u32` |
| ldexp scaling, exact and symbolic (E17, E18)              | AMD `scale_by_power_of_two`, `scale_by_exponent`  | `reading/exponent.rs`                   | AMD `v_ldexp_f32`   |
| Exponent-vs-word select                                   | AMD `select_exponent`                             | `reading/exponent.rs` `select`          | AMD `v_cndmask`     |
| LLVM accurate expf (E19)                                  | AMD `undo_exp_range_reduction`                    | `reading/exponent.rs` `accurate_exp`    | AMD `v_ldexp_f32`   |
| LLVM denormal-safe exp2 shift (E20)                       | AMD `eval/exp2_range.rs` (whole file)             | `reading/exponent.rs` `denormal_exp2_shift` | AMD `v_ldexp_f32` |
| logf exponent field, mantissa (D33, D34)                  | PTX `eval/float_fields.rs`                        | `reading/float_fields.rs`               | PTX `and`, `sub`    |
| expf exponent scale (D35)                                 | PTX `eval/float_fields.rs`                        | `reading/float_fields.rs` `exponent_scale` | PTX `shl`        |
| Unsigned compare of a float's bits (D31)                  | PTX `eval/float_fields.rs` `below_bits`           | `reading/compare.rs` `below_bits`       | PTX `setp.lt.u32`   |
| Sign transfer `(x & sign) \| y` (D32)                     | PTX `eval/arithm.rs` `sign_transfer`              | `reading/sign.rs` `sign_transfer`       | PTX `or`            |
| Magnitude mask on a float op (D29)                        | PTX `eval/arithm.rs` `float_abs_mask`             | `reading/sign.rs` `abs_mask`            | PTX `and`           |
| `is_float_value`                                          | PTX `Interpreter::is_float_value`                 | `reading/mod.rs`                        | the readings        |
| Sign masks, base-2 folds, fma/rcp/tanh/sigmoid/median3/copysign, prmt (A1-A11) | `revolta_expr/src/lower.rs` | `lowering/{sign_mask,base2,functions,prmt}.rs` | `lower.rs` |
| BitDelta bit pattern (A12)                                | `revolta_expr/src/lower/*.rs`                       | `lowering/{bitfield_pattern,bit_delta_pattern,word_bits}.rs` | `lower.rs` |
| Activation and approximation rewrites (C1-C7 and the libdevice ones) | `symbolic_simplified/rewrite/`         | `rewrite/`                              | `revolta_pipeline`    |
| Concrete bits read at a float type (f16, bf16, f32, f64, e4m3, e5m2, packed pairs) | PTX `eval/float_bits.rs` (four decoders), `revolta_common::float_bits` (fp8), AMD `f32_from_bits`, `bf16_from_bits` | `reading/encoding.rs` `FloatFormat::decode`, `read`, `constant`, `decode_pair` | PTX `decode_float_bits` (now a type map), AMD `as_f32`, `Word::bf16_halves` |
| A real's bits at a format (an f32 word, an fp8 code)      | AMD `word_bits`, `f8_code`                        | `reading/encoding.rs` `FloatFormat::encode` | AMD `v_cvt_pk_{fp8,bf8}_f32` |
| Bit equality of float words                               | PTX `float_bits_equality`, AMD `compare_real_words` | `reading/compare.rs` `bits_equality`  | PTX `setp.{eq,ne}.b*`, AMD `v_cmp_{eq,ne}_u32` |
| Three-input bit table over words                          | PTX `lop3_truth_table`, AMD `bitop3`              | `reading/lut.rs` `truth_table`          | PTX `lop3`, AMD `v_bitop3` |
| Shannon expansion of a symbolic `lop3`                    | PTX `lop3_expand`, `b32_xor`                      | `reading/lut.rs` `expand`               | PTX `lop3`          |
| f16 sign injection `(q & 0x80008000) ^ 0xbc00bc00`        | PTX `lop3_signed_ones`                            | `reading/lut.rs` `signed_ones`          | PTX `lop3`          |
| `.relu` / `.sat` forms and their matcher                  | PTX `apply_clamp`; `is_saturated` in `float_fields` | `reading/clamp.rs`                    | PTX clamps, `exponent_scale` |
| Real to integer: round, then saturate                     | PTX `eval_cvt_round_int`, AMD `truncate_to_{i,u}32` | `reading/convert.rs` `round`, `to_integer` | PTX `cvt.r*i`, AMD `v_cvt_{i,u}32_f32`, f64 `cvt` |
| Ordered select as max/min of any two arms                 | AMD `bf16.rs` `select_half`                       | `reading/select.rs` `ordered_arms`      | AMD bf16 `v_cndmask` |
| `same_value` (atoms, commutative operations, depth 4)     | AMD `wave.rs`                                     | `reading/mod.rs` `same_value`           | `extremum`, `ordered_arms`, AMD's state comparisons |

Deleted: `crates/frontend/revolta_amd_analysis/src/eval/exp2_range.rs`,
`crates/frontend/revolta_ptx_analysis/src/eval/float_fields.rs`, `crates/revolta_expr/src/lower/`,
`crates/revolta_common/src/float_bits.rs`. PTX's `eval/float_bits.rs` shrank to the map from
PTX's scalar types to `FloatFormat` plus the error wrapping (`decode_float_bits`,
`decode_pair_bits`). Over both sweeps the AMD `eval/arithm.rs` went from 1,581 lines to 1,131
and the PTX one from 1,420 to 1,214, besides the four deleted files.

## How sharing works

Every reading takes `&mut symbolic_full::ExprArena`, the float `Type` of the value, and its
operands in the standard `condition ? then : otherwise` order. The frontend keeps what is
genuinely its own: which opcode it is looking at, which register holds a word and which a
float, how lanes are packed, and how a concrete word decodes at a float type. AMD maps
`v_cndmask`'s `VCC ? src1 : src0` to `(condition, b, a)`; PTX passes `selp`'s arms as they are.
Neither reading knows an opcode, so a new ISA gets all of them as soon as its frontend types
its nodes, which is the same hand-off `lowering/` already relied on through `Type`.

One shared judgement, `reading::is_float_value`, replaces the PTX interpreter's method: a value
is a float's when it is a `Float`- or `Real`-typed operation or an input element. The full
`Type` gained a `width()` accessor so the readings can check "32-bit" without knowing an ISA's
scalar type.

## Behavior

Every existing snapshot and verdict is unchanged: the moves are faithful ports. The first
sweep's one new behavior is that PTX now reaches the select readings. A `selp.f32` whose predicate orders its
two arms against a constant (`setp.gt.f32 p, x, 0; selp.f32 r, x, 0, p`) now builds `max(x, 0)`
instead of an opaque `Select`, so a spec's `max` matches it; `x == y ? y : x` folds to `x`; and
LLVM's `expf` guard and OCML's root rescaling are read on PTX too, should a compiler spell them
that way. No checked-in PTX fixture hit these shapes, so no `.out` changed; the shared readings
are covered by the new `crates/revolta_expr/tests/reading_tests.rs`.

The second sweep changes behavior in four small, deliberate ways:

- `v_cvt_pk_bf8_f32` of an infinite real now encodes E5M2's infinity (`0x7c`/`0xfc`) where
  the old code-search stopped at the largest finite code and reported `UnmodeledFp8`. E4M3 has
  no infinity, so it is still rejected. Every finite code still round-trips: `encoding.rs`'s
  unit test encodes every decodable code of the four narrow formats back to itself.
- Encoding a real whose magnitude is at most half the least subnormal gives zero in every
  format, the rule the fp8 encoder already had; AMD's f32 `word_bits` used to require an exact
  f32 there. Nothing in the fixtures reaches that.
- The clamp reading (`extremum`) now matches arms with AMD's deep `same_value` (equal atoms, or
  one commutative operation of the same values in either order) on both ISAs, where the first
  sweep used a shallow one; the bf16 select already used the deep one. Strictly more selects
  read as `max`/`min`, all soundly.
- A `lop3` whose expansion xors a sign-bit mask into a symbolic word no longer logs the PTX
  `xor.b32` warning, since the expansion builds the xor directly; the plain `xor` still warns.

The NaN error messages are worded once, by `encoding::NanBits` (`F32 bit pattern 0x7fc00000
encodes NaN, ...`); the tests that assert on them check for `NaN` only.

Tests run:

| Suite                                             | Result            |
|---------------------------------------------------|-------------------|
| `cargo test -p revolta_expr` (lower, symbolic, text, reading) | 37 passed |
| `cargo test --release -p revolta_pipeline --test amd_tests`   | 101 passed |
| `cargo test --release -p revolta_pipeline --test ptx_tests`   | 389 passed |
| `cargo test --release -p revolta_pipeline --test trainium_tests` | 150 passed, 4 ignored, 4 failed (pre-existing, see below) |
| `cargo test --release --workspace --exclude revolta_pipeline --exclude revolta_py` | all passed (revolta_ptx_analysis 409, revolta_equivalence 48 + 56, revolta_spec 27 + 5, revolta_common 8, revolta_amd_analysis 7) |

After the second sweep:

| Suite                                             | Result            |
|---------------------------------------------------|-------------------|
| `cargo test -p revolta_expr -p revolta_common -p revolta_ptx_analysis -p revolta_amd_analysis` (unit tests, the encoding round-trips among them) | all passed (revolta_ptx_analysis 397 + 26, revolta_expr 7 + 5 + 7 + 5 + 1) |
| `cargo test --release -p revolta_pipeline --test ptx_tests`   | 389 passed, no `.out` changed |
| `cargo test --release -p revolta_pipeline --test amd_tests`   | 101 passed, no `.out` changed |
| `cargo check --workspace --tests`, `cargo fmt --check`      | clean |
| `cargo clippy --workspace --tests`                          | no warning in a touched file; the pre-existing ones remain |

The Trainium suite was not rerun: the second sweep touches no Trainium code, and `revolta_common`
lost only the fp8 decoders, which the Trainium frontend never used.

The four Trainium failures (`nkilib_conv3d_bwd_dx_*`, `nkilib_conv3d_bwd_gradients_*`,
`nkilib_fused_adam_*`) die in the Python *tracing* stage, before any Rust code runs:
`TypeError: unsupported operand type(s) for |: 'Member' and 'NoneType'` at nkilib's
`nl.NkiTensor | None` parameter annotations (`conv3d_bwd_helpers.py:831`, `fused_adam.py:33`),
which Python 3.13 evaluates at definition time and the tracer's stand-in `nki` package
(`tracer/nki/_trace.py`'s `Member`) does not support. This change touches neither the
Trainium frontend nor the tracer (`git diff --cached --stat -- crates/frontend/revolta_trainium_analysis`
is empty), and the nkilib checkout is at the pinned commit, so these fail on `master` too.
A `Member.__or__` returning a union placeholder would fix them; that is outside this change.

`cargo clippy --workspace` reports only warnings that predate this change (in `accurate_exp.rs`,
moved verbatim, and in frontend files not touched here); `cargo fmt --check` is clean.

## What stayed in the frontends, and why

- AMD's `sign_bit_op`: it only *types* `v_xor_b32 x, 0x80000000` / `v_and_b32 x, 0x7fffffff` as
  `Float(32)` (an AMD rule: any symbolic word is an f32); the lift itself is the shared
  `lowering/sign_mask.rs`. PTX deliberately does not lift `xor.b32` sign flips (it warns), so
  this typing step is an ISA policy, not a trick.
- AMD's `copysign_bfi`: it decodes two f32 sources through AMD's register readers and builds
  `sign < 0 ? -|m| : |m|`, one select; the decoding is now the shared `encoding`, the select
  one constructor call. (`compare_real_words` and `float_bits_equality` are now thin wrappers
  over `compare::bits_equality`, each keeping only its ISA's operand typing: PTX decides that a
  16-bit comparison constant is an f16, AMD distributes over its word selects first.)
- The packed-lane family (D10-D27 for PTX pairs and quads, E22-E37 for AMD's bf16 halves): these
  move lanes rather than compute, and each frontend has its own packed value (`Value::Pair` /
  `Value::Quad`, `Word::Bf16`), so `zero_extend_to_pair`, the half extractions by shift and
  mask, `pair_bitwise_binop`, `shf`'s lane cases and `pack_b64_lanes` stay where their value
  type is.
- The integer width model and the concrete-only instruction semantics: PTX's `canon_int`,
  `mask_to`, `concrete_int_binop` and the store/load canonicalization, `shf`, `bmsk`, `brev`,
  `bfind` and `prmt`'s byte logic; AMD's `perm32`, `bfe_i32`, the 24-bit multiplies and
  `low_five_bits`. These are one ISA's rules on bit patterns, not readings of float arithmetic.
- PTX's `eval_xor` warning on an untyped sign-bit flip: a PTX policy (a `.b32` xor stays
  bitwise), the opposite of AMD's `sign_bit_op` typing. Both frontends' policies stay local; the
  lift itself is the shared `lowering/sign_mask.rs`.

## Follow-ups worth considering

1. Unify spellings that still differ between ISAs: AMD's `frexp_exponent` writes `floor(log2 |x|)`
   as `trunc` plus a correction select, where PTX's `exponent_below` uses `Floor`; PTX's exponent
   tricks scale through `exp(k * log(2))` with the real `log 2` (the accurate-`expf` rewrite reads
   that form), where AMD's go through `exp2`. Both pairs denote the same reals, but a change
   would alter `.out` snapshots and needs its own review.
2. `accurate_exp` and `denormal_exp2_shift` (E19, E20) could become `rewrite/` passes beside
   `accurate_exp.rs` and `denormal_exp.rs`, which handle libdevice's spellings of the same two
   ideas; they would then apply to any producer's output rather than at `v_ldexp_f32` only.
3. `copysign_bfi` could build the full `Copysign` node that lowering already spells out.
4. A shared packed-halves value (what `Value::Pair` and `Word::Bf16` both are) would let the
   lane-moving idioms share code too: zero-extension as `(value, 0)`, a half widened by a shift,
   pair selects half by half.
5. The NKI tracer's `Member.__or__` (the pre-existing Trainium failures below).

## Files

- New: `crates/revolta_expr/src/arithmetic/{mod.rs, reading/*, lowering/{mod,sign_mask,base2,functions,prmt}.rs}`,
  `crates/revolta_expr/tests/reading_tests.rs`, this report. Second sweep:
  `reading/{encoding,compare,lut,clamp,convert}.rs`.
- Moved: `symbolic_simplified/rewrite/**` -> `arithmetic/rewrite/**`; `lower/*.rs` -> `arithmetic/lowering/`.
- Rewritten: `crates/revolta_expr/src/lower.rs` (traversal only), `lib.rs`, `symbolic_simplified/mod.rs`,
  `symbolic_full/value.rs` (import), `symbolic_full/node.rs` (`Type::width`).
- Frontends: `revolta_amd_analysis/src/eval/{arithm.rs, mod.rs}` (`exp2_range.rs` deleted),
  `revolta_ptx_analysis/src/eval/{arithm.rs, interp.rs, mod.rs}` (`float_fields.rs` deleted).
  Second sweep: `revolta_ptx_analysis/src/eval/float_bits.rs` (rewritten as the type map),
  `revolta_ptx_analysis/src/ir/types.rs` (`ScalarTypeExt::float_format`),
  `revolta_amd_analysis/src/eval/{arithm,wave,word,bf16}.rs`, `revolta_amd_analysis/src/{ir,lower}/mod.rs`
  (`F8Format` now `revolta_expr::arithmetic::reading::encoding::F8Format`, variants `E4m3`/`E5m2`),
  `revolta_common/src/lib.rs` (`float_bits.rs` deleted).
- Import path `revolta_expr::rewrite` -> `revolta_expr::arithmetic::rewrite` in `revolta_equivalence`,
  `revolta_pipeline`, `revolta_cli`, `revolta_py`.
- Docs: `CLAUDE.md` (revolta_expr, PTX and AMD sections), `crates/revolta_expr/README.md`,
  `crates/frontend/revolta_{ptx,amd}_analysis/README.md`, `external/activation/README.md`.
