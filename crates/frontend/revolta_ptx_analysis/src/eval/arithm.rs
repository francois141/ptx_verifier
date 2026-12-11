//! Arithmetic evaluation: binary and unary ops, comparisons, `cvt`, and
//! the canonicalization of integer operands and of values crossing a
//! register or memory width.

use crate::frontend::ast::{ClampWrapMode, ScalarType, ShiftDir};

use crate::eval::ThreadId;
use crate::eval::error::{EvalError, EvalResult};
use crate::eval::float_bits;
use crate::eval::interp::{Interpreter, reg_bits};
use crate::eval::value::Value;
use crate::ir::symbols::RegId;
use crate::ir::types::ScalarTypeExt;
use crate::ir::{BinOp, Clamp, CmpOp, InstrId, IntegerRounding, Operand, UnaryOp};
use revolta_common::logging::warn;
use revolta_expr::arithmetic::reading::encoding::FloatFormat;
use revolta_expr::arithmetic::reading::{clamp, compare, convert, float_fields, sign};
use revolta_expr::symbolic_full::{ExprArena, ExprId, ExprNode, Signedness, Type, Width};

/// Which 16-bit half of a `.b32` funnel-shift operand to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LaneHalf {
    Low,
    High,
}

impl<'p> Interpreter<'p> {
    /// Evaluate a binary op: exact width/signedness semantics on concrete
    /// integers, real-valued nodes for symbolic values.
    pub(in crate::eval) fn eval_binop(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        op: BinOp,
        ty: ScalarType,
        a: ExprId,
        b: ExprId,
    ) -> EvalResult<ExprId> {
        if ty.is_predicate() {
            return self.eval_pred_binop(pc, op, a, b);
        }

        if !ty.is_float()
            && let (Some(ca), Some(cb)) = (self.arena.as_i64(a), self.arena.as_i64(b))
        {
            let r = self.concrete_int_binop(t, pc, op, ty, ca, cb)?;
            return Ok(self.arena.int(r));
        }

        // Reinterpret a concrete side at `ty`, except for integer add/sub/mul,
        // which only see it mod 2^N: `add.u32 %r, %sym, -1` keeps its `-1`.
        let (a, b) = if ty.is_integer() && matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) {
            (a, b)
        } else {
            (
                self.canon_operand(pc, ty, a)?,
                self.canon_operand(pc, ty, b)?,
            )
        };

        // Symbolic integer div is unsupported: PTX truncates and wraps, but `Div` is exact rational
        // division, so `(x / 2) * 2` would be proved equal to `x` (concrete operands folded above).
        if op == BinOp::Div && !ty.is_float() {
            return Err(EvalError::Unsupported {
                pc,
                what: format!(
                    "div.{} on a symbolic operand: integer division truncates and wraps, \
                     which the rational Div node cannot model",
                    format!("{ty:?}").to_lowercase()
                ),
            });
        }

        let arena = &mut self.arena;
        let field = match op {
            BinOp::And => float_fields::exponent_field(arena, expr_type(ty), a, b)
                .or_else(|| sign::abs_mask(arena, expr_type(ty), a, b)),
            BinOp::Sub if ty.is_integer() => float_fields::mantissa(arena, expr_type(ty), a, b),
            BinOp::Shl => float_fields::exponent_scale(arena, expr_type(ty), a, b),
            _ => None,
        };
        if let Some(field) = field {
            return Ok(field);
        }

        Ok(match op {
            BinOp::Add => self.arena.add(expr_type(ty), a, b),
            BinOp::Sub => self.arena.sub(expr_type(ty), a, b),
            BinOp::Mul => self.arena.mul(expr_type(ty), a, b),
            BinOp::Div => self.arena.div(expr_type(ty), a, b),
            BinOp::Rem => self.arena.rem(expr_type(ty), a, b),
            BinOp::And => self.arena.bit_and(expr_type(ty), a, b),
            BinOp::Or => self.eval_or(ty, a, b),
            BinOp::Xor => self.eval_xor(ty, a, b),
            BinOp::Shl => self.arena.shl(expr_type(ty), a, b),
            BinOp::Shr => {
                if ty.is_signed_int() {
                    self.arena.shr(expr_type(ty), a, b)
                } else {
                    self.arena.lshr(expr_type(ty), a, b)
                }
            }
            BinOp::Min => self.arena.min(expr_type(ty), a, b),
            BinOp::Max => self.arena.max(expr_type(ty), a, b),
        })
    }

    /// A symbolic `or` in the instruction's type, reading libdevice's sign transfer `(x & sign) |
    /// y` of two floats as the value it gives.
    fn eval_or(&mut self, ty: ScalarType, a: ExprId, b: ExprId) -> ExprId {
        let transferred = sign::sign_transfer(&mut self.arena, expr_type(ty), a, b)
            .or_else(|| sign::sign_transfer(&mut self.arena, expr_type(ty), b, a));

        transferred.unwrap_or_else(|| self.arena.bit_or(expr_type(ty), a, b))
    }

    /// A symbolic `xor` in the instruction's type. Lowering negates a float's sign-bit flip,
    /// but `.b*` data is untyped bits, so that flip stays bitwise and warns to use `neg`.
    fn eval_xor(&mut self, ty: ScalarType, a: ExprId, b: ExprId) -> ExprId {
        let sign_bit: Option<i64> = match ty.bits() {
            16 => Some(0x8000),
            32 => Some(0x8000_0000),
            64 => Some(0x8000_0000_0000_0000u64 as i64),
            _ => None,
        };
        let mask = self.arena.as_int_const(a).or(self.arena.as_int_const(b));
        if let Some(bits) = sign_bit
            && mask == Some(bits)
        {
            warn!(
                "xor.b{} with the sign-bit mask {:#x} is kept as an opaque bitwise op, \
                 not a negation; to negate a float, use a neg.f{} instruction instead",
                ty.bits(),
                bits as u64,
                ty.bits()
            );
        }
        self.arena.bit_xor(expr_type(ty), a, b)
    }

    /// Exact concrete integer semantics for `ty`.
    fn concrete_int_binop(
        &self,
        t: ThreadId,
        pc: InstrId,
        op: BinOp,
        ty: ScalarType,
        a: i64,
        b: i64,
    ) -> EvalResult<i64> {
        let bits = ty.bits().min(64);
        let signed = ty.is_signed_int();
        let ua = mask_to(a, bits);
        let ub = mask_to(b, bits);
        let sa = canon_int(a, bits, true);
        let sb = canon_int(b, bits, true);

        let raw: u64 = match op {
            BinOp::Add => ua.wrapping_add(ub),
            BinOp::Sub => ua.wrapping_sub(ub),
            BinOp::Mul => ua.wrapping_mul(ub),
            BinOp::Div => {
                if ub == 0 {
                    return Err(EvalError::Unsupported {
                        pc,
                        what: format!("division by zero (thread {})", t),
                    });
                }
                if signed {
                    sa.wrapping_div(sb) as u64
                } else {
                    ua / ub
                }
            }
            BinOp::Rem => {
                if ub == 0 {
                    return Err(EvalError::Unsupported {
                        pc,
                        what: format!("remainder by zero (thread {})", t),
                    });
                }
                if signed {
                    sa.wrapping_rem(sb) as u64
                } else {
                    ua % ub
                }
            }
            BinOp::And => ua & ub,
            BinOp::Or => ua | ub,
            BinOp::Xor => ua ^ ub,
            // PTX shifts clamp: shifting by >= width produces 0 (or the sign
            // fill for arithmetic right shift).
            BinOp::Shl => {
                let amount = mask_to(b, 32);
                if amount >= bits as u64 {
                    0
                } else {
                    ua << amount
                }
            }
            BinOp::Shr => {
                let amount = mask_to(b, 32);
                if signed {
                    let sh = amount.min(bits as u64 - 1);
                    (sa >> sh) as u64
                } else if amount >= bits as u64 {
                    0
                } else {
                    ua >> amount
                }
            }
            BinOp::Min => {
                if signed {
                    sa.min(sb) as u64
                } else {
                    ua.min(ub)
                }
            }
            BinOp::Max => {
                if signed {
                    sa.max(sb) as u64
                } else {
                    ua.max(ub)
                }
            }
        };
        Ok(canon_int(raw as i64, bits, signed))
    }

    /// Boolean (predicate) binary ops.
    fn eval_pred_binop(
        &mut self,
        pc: InstrId,
        op: BinOp,
        a: ExprId,
        b: ExprId,
    ) -> EvalResult<ExprId> {
        if let (Some(ca), Some(cb)) = (self.arena.as_bool(a), self.arena.as_bool(b)) {
            let r = match op {
                BinOp::And => ca && cb,
                BinOp::Or => ca || cb,
                BinOp::Xor => ca != cb,
                _ => {
                    return Err(EvalError::Unsupported {
                        pc,
                        what: format!("{} on predicates", op.as_str()),
                    });
                }
            };
            return Ok(self.arena.bool_val(r));
        }
        Ok(match op {
            BinOp::And => self.arena.and(Type::Pred, a, b),
            BinOp::Or => self.arena.or(Type::Pred, a, b),
            // Boolean xor is inequality.
            BinOp::Xor => self.arena.ne(Type::Pred, a, b),
            _ => {
                return Err(EvalError::Unsupported {
                    pc,
                    what: format!("{} on predicates", op.as_str()),
                });
            }
        })
    }

    pub(in crate::eval) fn eval_unop(
        &mut self,
        pc: InstrId,
        op: UnaryOp,
        ty: ScalarType,
        a: ExprId,
    ) -> EvalResult<ExprId> {
        // Re-read the operand as `ty` (signed width, float bits decoded) -
        // except for `not`, a pure bit operation.
        let a = if matches!(
            op,
            UnaryOp::Not | UnaryOp::Popc | UnaryOp::Brev | UnaryOp::Bfind | UnaryOp::BfindShiftAmt
        ) {
            a
        } else {
            self.canon_operand(pc, ty, a)?
        };
        Ok(match op {
            // Wrap the result back to `ty`: `neg.s32`/`abs.s32` of i32::MIN
            // is i32::MIN.
            UnaryOp::Neg => {
                let r = self.arena.neg(expr_type(ty), a);
                self.canon_operand(pc, ty, r)?
            }
            UnaryOp::Abs => {
                let r = self.arena.abs(expr_type(ty), a);
                self.canon_operand(pc, ty, r)?
            }
            UnaryOp::Not => {
                if ty.is_predicate() {
                    if let Some(c) = self.arena.as_bool(a) {
                        self.arena.bool_val(!c)
                    } else {
                        self.arena.not(expr_type(ty), a)
                    }
                } else {
                    // Bitwise not; folds when concrete (via canonical i64).
                    let bits = ty.bits().min(64);
                    if let Some(c) = self.arena.as_i64(a) {
                        let r = canon_int(!c, bits, ty.is_signed_int());
                        self.arena.int(r)
                    } else {
                        self.arena.bit_not(expr_type(ty), a)
                    }
                }
            }
            UnaryOp::Popc => self.arena.popc(expr_type(ty), a),
            UnaryOp::Brev => {
                let bits = ty.bits().min(64);
                let Some(c) = self.arena.as_i64(a) else {
                    return Err(EvalError::Unsupported {
                        pc,
                        what: "brev of a symbolic value (no bit-reversal expression)".to_string(),
                    });
                };
                let reversed = (c as u64).reverse_bits() >> (64 - bits);
                self.arena.int(canon_int(reversed as i64, bits, false))
            }
            UnaryOp::Bfind | UnaryOp::BfindShiftAmt => {
                let bits = ty.bits().min(64);
                let Some(c) = self.arena.as_i64(a) else {
                    return Err(EvalError::Unsupported {
                        pc,
                        what: "bfind of a symbolic value".to_string(),
                    });
                };
                let word = mask_to(c, bits);
                // PTX ISA 9.7.1.15: a signed operand's search is for the first bit unlike its sign.
                let sign = ty.is_signed_int() && (word >> (bits - 1)) & 1 == 1;
                let searched = if sign {
                    !word & mask_to(-1, bits)
                } else {
                    word
                };
                let r = if searched == 0 {
                    0xffff_ffff
                } else {
                    let position = 63 - u64::from(searched.leading_zeros());
                    if op == UnaryOp::BfindShiftAmt {
                        u64::from(bits) - 1 - position
                    } else {
                        position
                    }
                };
                self.arena.int(r as i64)
            }
            UnaryOp::Rcp => self.arena.rcp(expr_type(ty), a),
            UnaryOp::Sqrt => self.arena.sqrt(expr_type(ty), a),
            UnaryOp::Rsqrt => self.arena.rsqrt(expr_type(ty), a),
            UnaryOp::Exp => self.arena.exp(expr_type(ty), a),
            // 2^x = e^(x*ln2) keeps this in the exp fragment.
            UnaryOp::Ex2 => self.arena.exp2(expr_type(ty), a),
            UnaryOp::Tanh => self.arena.tanh(expr_type(ty), a),
            // PTX has no natural log: `lg2.approx` is how one is spelled,
            // so it is read as an exact log(a) / ln2 rather than an opaque
            // atom - the mirror of `Ex2` above.
            UnaryOp::Lg2 => self.arena.log2(expr_type(ty), a),
        })
    }

    /// Reinterpret a concrete integer operand as canonical for `ty`, since values
    /// are canonicalized by their producer (`mul.wide.u16 %r, %rs, -17873` means
    /// 47663); a float `ty` decodes its bits. Symbolic values and `Real`s pass through.
    pub(in crate::eval) fn canon_operand(
        &mut self,
        pc: InstrId,
        ty: ScalarType,
        e: ExprId,
    ) -> EvalResult<ExprId> {
        if ty.is_float() {
            return float_bits::decode_float_bits(&mut self.arena, pc, ty, e);
        }
        Ok(self.canon_int_operand(ty, e))
    }

    /// [`Self::canon_operand`] for an integer, bits or predicate `ty`.
    fn canon_int_operand(&mut self, ty: ScalarType, e: ExprId) -> ExprId {
        if ty.is_predicate() {
            return e;
        }
        if let Some(c) = self.arena.as_int_const(e) {
            let canon = canon_int(c, ty.bits().min(64), ty.is_signed_int());
            if canon != c {
                return self.arena.int(canon);
            }
        }
        e
    }

    /// Canonicalize a value crossing a store: concrete integers keep the store
    /// type's unsigned low bits (`st.u8` of 300 stores 44). A symbolic value or pair
    /// stored below its source register's width is a loud error (no truncation node).
    pub(in crate::eval) fn canon_stored(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        ty: ScalarType,
        src_reg_bits: Option<u32>,
        v: Value,
    ) -> EvalResult<Value> {
        // PTX ISA 9.4.1: "When a source operand has a size that exceeds the instruction-type
        // size, the source data is truncated (chopped) to the appropriate number of bits
        // specified by the instruction type-size": a half-width store keeps a pair's low lane.
        if let Value::Pair(lo, _) = v
            && src_reg_bits == Some(2 * ty.bits())
        {
            return Ok(Value::Scalar(lo));
        }
        if matches!(v, Value::Pair(..)) && src_reg_bits.is_none_or(|reg_bits| ty.bits() < reg_bits)
        {
            return Err(EvalError::Unsupported {
                pc,
                what: format!(
                    "packed pair stored at sub-register width \
                     ({}-bit store, thread {})",
                    ty.bits(),
                    t
                ),
            });
        }
        if matches!(v, Value::Mbarrier(_)) {
            return Err(EvalError::ValueKindMismatch {
                thread: t,
                pc,
                what: "mbarrier handle stored as ordinary program data",
            });
        }
        if ty.is_float() || ty.is_predicate() {
            return Ok(v);
        }
        let Value::Scalar(e) = v else {
            return Ok(v); // packed f16 pairs at full width
        };
        if let Some(c) = self.arena.as_int_const(e) {
            let canon = canon_int(c, ty.bits().min(64), false);
            return Ok(if canon == c {
                v
            } else {
                Value::Scalar(self.arena.int(canon))
            });
        }
        if let Some(reg_bits) = src_reg_bits
            && ty.bits() < reg_bits
            && !self.arena.is_undefined(e)
            && !self.arena.is_concrete(e)
        {
            return Err(EvalError::Unsupported {
                pc,
                what: format!(
                    "symbolic value stored at sub-register width \
                     ({}-bit store of a {}-bit register, thread {})",
                    ty.bits(),
                    reg_bits,
                    t
                ),
            });
        }
        Ok(v)
    }

    /// Zero-extending a symbolic value into twice its width is exactly the pair (value, 0):
    /// how nvcc/Triton feed an f32 into an `f32x2` lane (load or `cvt.u64.u32`), or a bf16 half
    /// into a packed word (`cvt.u32.u16`). `None` when the shape doesn't match.
    pub(in crate::eval) fn zero_extend_to_pair(
        &mut self,
        src_bits: u32,
        src_signed: bool,
        dst_bits: u32,
        e: ExprId,
    ) -> Option<Value> {
        if ((src_bits == 32 && dst_bits == 64) || (src_bits == 16 && dst_bits == 32))
            && !src_signed
            && !self.arena.is_undefined(e)
            && !self.arena.is_concrete(e)
        {
            let zero = self.arena.int(0);
            Some(Value::Pair(e, zero))
        } else {
            None
        }
    }

    /// Canonicalize a value crossing a load: extend per the load type's ISA rule
    /// (`ld.s8` of 0xFF is -1, `ld.u8` 255). A symbolic narrow *signed* load is a
    /// loud error (no sign-extension node); zero-extension is exact and passes through.
    pub(in crate::eval) fn canon_loaded(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        ty: ScalarType,
        dst: RegId,
        v: Value,
    ) -> EvalResult<Value> {
        if matches!(v, Value::Mbarrier(_)) {
            return Err(EvalError::ValueKindMismatch {
                thread: t,
                pc,
                what: "mbarrier handle loaded as ordinary program data",
            });
        }
        if ty.is_float() || ty.is_predicate() {
            return Ok(v);
        }
        // A 64-bit load's quad is the 4x16 one `Memory::read` builds from two f16x2 words.
        if let Value::Quad(l0, l1, l2, l3) = v
            && ty.bits() == 64
        {
            return Ok(self.pack_b64_lanes([l0, l1, l2, l3]));
        }
        let Value::Scalar(e) = v else {
            return Ok(v); // packed f16 pairs
        };
        if let Some(c) = self.arena.as_int_const(e) {
            let canon = canon_int(c, ty.bits().min(64), ty.is_signed_int());
            return Ok(if canon == c {
                v
            } else {
                Value::Scalar(self.arena.int(canon))
            });
        }
        let dst_bits = reg_bits(dst);
        if let Some(pair) = self.zero_extend_to_pair(ty.bits(), ty.is_signed_int(), dst_bits, e) {
            return Ok(pair);
        }
        if ty.bits() < dst_bits
            && ty.is_signed_int()
            && !self.arena.is_undefined(e)
            && !self.arena.is_concrete(e)
        {
            return Err(EvalError::Unsupported {
                pc,
                what: format!(
                    "symbolic value loaded at sub-register width \
                     ({}-bit load into a {}-bit register, thread {})",
                    ty.bits(),
                    dst_bits,
                    t
                ),
            });
        }
        Ok(v)
    }

    /// Widening product: operands are reinterpreted at the source type, and
    /// the product is exact in the 2x-wide destination type.
    pub(in crate::eval) fn mul_wide(&mut self, src_ty: ScalarType, a: ExprId, b: ExprId) -> ExprId {
        let a = self.canon_int_operand(src_ty, a);
        let b = self.canon_int_operand(src_ty, b);
        self.arena.mul(wide_type(src_ty), a, b)
    }

    /// High half of the widening product (nvcc's divide-by-constant idiom).
    /// Composed from existing nodes so it works symbolically and folds when
    /// concrete: `(a * b) >> bits`.
    pub(in crate::eval) fn mul_hi(&mut self, ty: ScalarType, a: ExprId, b: ExprId) -> ExprId {
        let a = self.canon_int_operand(ty, a);
        let b = self.canon_int_operand(ty, b);
        let bits = self.arena.int(ty.bits().min(64) as i64);
        let product = self.arena.mul(wide_type(ty), a, b);
        if ty.is_signed_int() {
            self.arena.shr(wide_type(ty), product, bits)
        } else {
            self.arena.lshr(wide_type(ty), product, bits)
        }
    }

    /// The high half of a 64-bit product: exact on concrete operands (in 128
    /// bits), `None` on a symbolic one, whose high half no expression represents.
    pub(in crate::eval) fn mul_hi_64(
        &mut self,
        ty: ScalarType,
        a: ExprId,
        b: ExprId,
    ) -> Option<ExprId> {
        let (a, b) = (self.arena.as_i64(a)?, self.arena.as_i64(b)?);
        let hi = if ty.is_signed_int() {
            ((a as i128 * b as i128) >> 64) as i64
        } else {
            ((a as u64 as u128 * b as u64 as u128) >> 64) as u64 as i64
        };
        Some(self.arena.int(hi))
    }

    /// `setp.{eq,ne}.b32 x, imm` of a float operation `x` against a constant (nvcc's `sum ==
    /// -INFINITY` as `x == 0xFF800000`): the shared bit equality of floats, the constant read
    /// as a float of the comparison's width, a 16-bit one as an f16.
    fn float_bits_equality(
        &mut self,
        pc: InstrId,
        cmp: CmpOp,
        ty: ScalarType,
        a: ExprId,
        b: ExprId,
    ) -> EvalResult<Option<ExprId>> {
        if ty.is_float() || !matches!(cmp, CmpOp::Eq | CmpOp::Ne) {
            return Ok(None);
        }
        let format = match ty.bits() {
            16 => FloatFormat::F16,
            32 => FloatFormat::F32,
            64 => FloatFormat::F64,
            _ => return Ok(None),
        };
        let is_float =
            |arena: &ExprArena, e: ExprId| arena.ty(e) == Some(Type::Float(format.width()));
        let applies = match (self.arena.as_int_const(a), self.arena.as_int_const(b)) {
            (None, Some(_)) => is_float(&self.arena, a),
            (Some(_), None) => is_float(&self.arena, b),
            _ => false,
        };
        if !applies {
            return Ok(None);
        }
        let equal = matches!(cmp, CmpOp::Eq);
        compare::bits_equality(&mut self.arena, format, equal, a, b).map_err(|nan| {
            EvalError::Unsupported {
                pc,
                what: nan.to_string(),
            }
        })
    }

    pub(in crate::eval) fn eval_cmp(
        &mut self,
        pc: InstrId,
        cmp: CmpOp,
        ty: ScalarType,
        a: ExprId,
        b: ExprId,
    ) -> EvalResult<ExprId> {
        // Concrete integer comparisons need width/signedness care
        // (`setp.lt.u32` on canonical values would misorder negatives).
        if !ty.is_float()
            && let (Some(ca), Some(cb)) = (self.arena.as_i64(a), self.arena.as_i64(b))
        {
            let bits = ty.bits().min(64);
            let unsigned_cmp = matches!(cmp, CmpOp::Lo | CmpOp::Ls | CmpOp::Hi | CmpOp::Hs)
                || ty.is_unsigned_int()
                || ty.is_bits_type();
            let r = if unsigned_cmp {
                let (ua, ub) = (mask_to(ca, bits), mask_to(cb, bits));
                match cmp {
                    CmpOp::Eq | CmpOp::Equ => ua == ub,
                    CmpOp::Ne | CmpOp::Neu => ua != ub,
                    CmpOp::Lt | CmpOp::Lo | CmpOp::Ltu => ua < ub,
                    CmpOp::Le | CmpOp::Ls | CmpOp::Leu => ua <= ub,
                    CmpOp::Gt | CmpOp::Hi | CmpOp::Gtu => ua > ub,
                    CmpOp::Ge | CmpOp::Hs | CmpOp::Geu => ua >= ub,
                    CmpOp::Num => true,
                    CmpOp::Nan => false,
                }
            } else {
                let (sa, sb) = (canon_int(ca, bits, true), canon_int(cb, bits, true));
                match cmp {
                    CmpOp::Eq | CmpOp::Equ => sa == sb,
                    CmpOp::Ne | CmpOp::Neu => sa != sb,
                    CmpOp::Lt | CmpOp::Ltu => sa < sb,
                    CmpOp::Le | CmpOp::Leu => sa <= sb,
                    CmpOp::Gt | CmpOp::Gtu => sa > sb,
                    CmpOp::Ge | CmpOp::Geu => sa >= sb,
                    CmpOp::Lo | CmpOp::Ls | CmpOp::Hi | CmpOp::Hs => {
                        unreachable!("unsigned comparisons handled above")
                    }
                    CmpOp::Num => true,
                    CmpOp::Nan => false,
                }
            };
            return Ok(self.arena.bool_val(r));
        }

        if let Some(r) = self.float_bits_equality(pc, cmp, ty, a, b)? {
            return Ok(r);
        }

        let unsigned_below = matches!(cmp, CmpOp::Lo)
            || (matches!(cmp, CmpOp::Lt) && (ty.is_unsigned_int() || ty.is_bits_type()));
        if unsigned_below
            && let Some(below) = compare::below_bits(&mut self.arena, expr_type(ty), a, b)
        {
            return Ok(below);
        }

        // Symbolic: reinterpret a concrete side at the instruction type (like
        // eval_binop) so equal values build identical nodes; with no NaNs over
        // the reals, unordered comparisons equal their ordered counterparts.
        let a = self.canon_operand(pc, ty, a)?;
        let b = self.canon_operand(pc, ty, b)?;
        Ok(match cmp {
            CmpOp::Eq | CmpOp::Equ => self.arena.eq(expr_type(ty), a, b),
            CmpOp::Ne | CmpOp::Neu => self.arena.ne(expr_type(ty), a, b),
            CmpOp::Lt | CmpOp::Lo | CmpOp::Ltu => self.arena.lt(expr_type(ty), a, b),
            CmpOp::Le | CmpOp::Ls | CmpOp::Leu => self.arena.le(expr_type(ty), a, b),
            CmpOp::Gt | CmpOp::Hi | CmpOp::Gtu => self.arena.gt(expr_type(ty), a, b),
            CmpOp::Ge | CmpOp::Hs | CmpOp::Geu => self.arena.ge(expr_type(ty), a, b),
            CmpOp::Num => self.arena.bool_val(true),
            CmpOp::Nan => self.arena.bool_val(false),
        })
    }

    /// An instruction's `.relu` or `.sat` on its result `r`, the shared clamp forms.
    pub(in crate::eval) fn apply_clamp(
        &mut self,
        mode: Option<Clamp>,
        ty: ScalarType,
        r: ExprId,
    ) -> ExprId {
        match mode {
            None => r,
            Some(Clamp::Relu) => clamp::relu(&mut self.arena, expr_type(ty), r),
            Some(Clamp::Sat) => clamp::saturate(&mut self.arena, expr_type(ty), r),
        }
    }

    pub(in crate::eval) fn eval_cvt(
        &mut self,
        pc: InstrId,
        dst_ty: ScalarType,
        src_ty: ScalarType,
        a: ExprId,
    ) -> EvalResult<ExprId> {
        // Float-to-float conversions are the identity over the reals (rounding
        // deliberately not modeled, per the paper), but the source is still read
        // at its own format: `cvt.f32.f16` of `mov.b16 %h, 0x3C00` is 1.0.
        if dst_ty.is_float() && src_ty.is_float() {
            return float_bits::decode_float_bits(&mut self.arena, pc, src_ty, a);
        }
        if src_ty.is_float() {
            return Err(EvalError::Unsupported {
                pc,
                what: format!("cvt float->int ({:?} -> {:?})", src_ty, dst_ty),
            });
        }
        // Integer source: read at the *source* format first (ISA Table 15), so
        // `and.b32`'s 4294967288 is -8 under `cvt.s64.s32`. Symbolic integers
        // pass through (data, not addresses, in a structured-CTA).
        let a = self.canon_int_operand(src_ty, a);
        if dst_ty.is_float() {
            return Ok(self.arena.to_float(expr_type(dst_ty), a));
        }
        // ... then the result is renormalized at the destination width.
        if let Some(c) = self.arena.as_int_const(a) {
            let bits = dst_ty.bits().min(64);
            let r = canon_int(c, bits, dst_ty.is_signed_int());
            return Ok(self.arena.int(r));
        }
        Ok(a)
    }

    /// `cvt` with integer rounding, exact on a concrete value. A symbolic one is rounded
    /// only when it is an integer converted to a float, which rounds to that integer.
    pub(in crate::eval) fn eval_cvt_round_int(
        &mut self,
        pc: InstrId,
        dst_ty: ScalarType,
        src_ty: ScalarType,
        rounding: IntegerRounding,
        a: ExprId,
    ) -> EvalResult<ExprId> {
        let value = float_bits::decode_float_bits(&mut self.arena, pc, src_ty, a)?;
        if let ExprNode::ToFloat(int) = *self.arena.value_node(value) {
            return Ok(if dst_ty.is_float() { value } else { int });
        }
        let symbolic = || EvalError::Unsupported {
            pc,
            what: format!("cvt rounding a symbolic .{src_ty:?} to an integer (no expression form)"),
        };
        if dst_ty.is_float() {
            let rounded = convert::round(&self.arena, value, rounding).ok_or_else(symbolic)?;
            return Ok(self.arena.real(rounded));
        }
        let n = convert::to_integer(&self.arena, value, rounding, expr_type(dst_ty))
            .ok_or_else(symbolic)?;
        let bits = dst_ty.bits().min(64);
        Ok(self
            .arena
            .int(canon_int(n as i64, bits, dst_ty.is_signed_int())))
    }

    /// `bmsk.{clamp,wrap}.b32` over concrete operands (PTX ISA 9.7.1.22, Semantics).
    pub(in crate::eval) fn eval_bmsk(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        start: &Operand,
        width: &Operand,
        mode: ClampWrapMode,
    ) -> EvalResult<ExprId> {
        let a = self.concrete_operand(t, pc, start, "bmsk start")? as u32;
        let b = self.concrete_operand(t, pc, width, "bmsk width")? as u32;
        let (a1, b1) = (a & 0x1f, b & 0x1f);
        let sum = a1 + b1;
        let mut mask0 = u32::MAX << a1;
        let clamp = mode == ClampWrapMode::Clamp;
        if clamp && a >= 32 {
            mask0 = 0;
        }
        let mask1 = if sum >= 32 || (clamp && (a >= 32 || b >= 32)) {
            0
        } else if b1 == 0 {
            u32::MAX
        } else {
            u32::MAX << sum
        };
        Ok(self.arena.int(i64::from(mask0 & !mask1)))
    }

    /// 64- and 32-bit bitwise ops with a packed-pair operand, evaluated lane-wise with
    /// exact bit semantics (the nvcc/Triton `f32x2` idiom; an `f16x2` pair's `and 0xffff`
    /// lane extraction), and shifts by one half (Triton's split of a 4-byte load).
    /// `None` if no operand is a pair; errors on inexact patterns.
    pub(in crate::eval) fn pair_bitwise_binop(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        op: BinOp,
        ty: ScalarType,
        src_a: &Operand,
        src_b: &Operand,
    ) -> EvalResult<Option<Value>> {
        let shift = matches!(op, BinOp::Shl | BinOp::Shr);
        let supported = match ty.bits() {
            64 | 32 => shift || matches!(op, BinOp::And | BinOp::Or),
            _ => false,
        };
        if !supported {
            return Ok(None);
        }
        let a = self.operand_value(t, pc, src_a)?;
        let b = self.operand_value(t, pc, src_b)?;
        if !matches!(a, Value::Pair(_, _)) && !matches!(b, Value::Pair(_, _)) {
            return Ok(None);
        }
        let unsupported = |what: String| EvalError::Unsupported { pc, what };
        let lane_bits = ty.bits() / 2;
        let lane_mask = (1i64 << lane_bits) - 1;
        // A concrete scalar splits into two concrete lanes (16-bit ones of a 32-bit pair: FA2's
        // and.b32 0xffff0000, cub's and.b32 0xffff); anything else beside a pair has no lanes.
        let lanes = |this: &mut Self, v: Value| -> EvalResult<(ExprId, ExprId)> {
            match v {
                Value::Pair(lo, hi) => Ok((lo, hi)),
                Value::Scalar(e) => match this.arena.as_int_const(e) {
                    Some(c) => {
                        let lo = this.arena.int(c & lane_mask);
                        let hi = this.arena.int((c >> lane_bits) & lane_mask);
                        Ok((lo, hi))
                    }
                    None => Err(unsupported(format!(
                        "symbolic {}-bit scalar combined bitwise with a packed pair",
                        ty.bits()
                    ))),
                },
                Value::Quad(..) => Err(unsupported(
                    "packed byte-quad combined bitwise with a packed pair".to_string(),
                )),
                Value::Mbarrier(_) => Err(unsupported(
                    "mbarrier handle combined bitwise with a packed pair".to_string(),
                )),
            }
        };
        let is_zero = |this: &Self, e: ExprId| this.arena.as_int_const(e) == Some(0);
        let is_all_ones = |this: &Self, e: ExprId| this.arena.as_int_const(e) == Some(lane_mask);
        match op {
            BinOp::Shl | BinOp::Shr => {
                let Value::Pair(lo, hi) = a else {
                    return Err(unsupported(
                        "shift amount given as a packed pair".to_string(),
                    ));
                };
                let Value::Scalar(amount) = b else {
                    return Err(unsupported(
                        "packed pair shifted by a packed pair".to_string(),
                    ));
                };
                let half_bits = i64::from(ty.bits() / 2);
                if self.arena.as_int_const(amount) != Some(half_bits) || ty.is_signed_int() {
                    return Err(unsupported(format!(
                        "packed pair shifted by other than a logical {half_bits} ({:?} on {:?})",
                        op, ty
                    )));
                }
                let zero = self.arena.int(0);
                Ok(Some(if op == BinOp::Shl {
                    Value::Pair(zero, lo)
                } else {
                    Value::Pair(hi, zero)
                }))
            }
            BinOp::Or => {
                let (a_lo, a_hi) = lanes(self, a)?;
                let (b_lo, b_hi) = lanes(self, b)?;
                let mut merge = |x: ExprId, y: ExprId| -> EvalResult<ExprId> {
                    if is_zero(self, y) {
                        Ok(x)
                    } else if is_zero(self, x) {
                        Ok(y)
                    } else {
                        match (self.arena.as_int_const(x), self.arena.as_int_const(y)) {
                            (Some(_), Some(_)) => {
                                self.eval_binop(t, pc, BinOp::Or, ScalarType::U32, x, y)
                            }
                            _ => Err(unsupported(format!(
                                "or.b{} of two packed pairs with overlapping symbolic lanes",
                                ty.bits()
                            ))),
                        }
                    }
                };
                let lo = merge(a_lo, b_lo)?;
                let hi = merge(a_hi, b_hi)?;
                Ok(Some(Value::Pair(lo, hi)))
            }
            BinOp::And => {
                let (a_lo, a_hi) = lanes(self, a)?;
                let (b_lo, b_hi) = lanes(self, b)?;
                let mut keep = |x: ExprId, y: ExprId| -> EvalResult<ExprId> {
                    if is_all_ones(self, y) {
                        Ok(x)
                    } else if is_all_ones(self, x) {
                        Ok(y)
                    } else if is_zero(self, x) || is_zero(self, y) {
                        Ok(self.arena.int(0))
                    } else {
                        match (self.arena.as_int_const(x), self.arena.as_int_const(y)) {
                            (Some(_), Some(_)) => {
                                self.eval_binop(t, pc, BinOp::And, ScalarType::U32, x, y)
                            }
                            _ => Err(unsupported(format!(
                                "and.b{} masking inside a packed pair's lane",
                                ty.bits()
                            ))),
                        }
                    }
                };
                let lo = keep(a_lo, b_lo)?;
                let hi = keep(a_hi, b_hi)?;
                Ok(Some(Value::Pair(lo, hi)))
            }
            _ => Ok(None),
        }
    }

    /// `shf.{l,r}.{clamp,wrap}.b32 dst, lo, hi, shift` (PTX ISA 9.7.9.7):
    /// shift the 64-bit concatenation of `hi`:`lo` and keep one 32-bit end
    /// of it. See `LoweredInstr::Shf` for the bit-level definition.
    #[allow(clippy::too_many_arguments)] // internal helper; the args are the instruction's operands
    pub(in crate::eval) fn eval_shf(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        lo: &Operand,
        hi: &Operand,
        shift: &Operand,
        dir: ShiftDir,
        mode: ClampWrapMode,
    ) -> EvalResult<Value> {
        const WIDTH: i64 = 32;
        const HALF_WIDTH: i64 = WIDTH / 2;
        // Shift the 64-bit value formed by concatenating operands a and b left or right by the amount specified by the unsigned 32-bit value in c
        // https://docs.nvidia.com/cuda/parallel-thread-execution/index.html?utm_source=chatgpt.com#logic-and-shift-instructions-shf
        let raw = i64::from(self.concrete_operand(t, pc, shift, "shf shift amount")? as u32);
        let n = match mode {
            ClampWrapMode::Clamp => raw.clamp(0, WIDTH),
            ClampWrapMode::Wrap => raw & 0x1f,
        };
        let lo_v = self.operand_value(t, pc, lo)?;
        let hi_v = self.operand_value(t, pc, hi)?;

        // Packed f16 lanes have no bit pattern: shifting by 0 or 32 selects
        // one operand, by 16 the middle lanes `Pair(lo.high, hi.low)`.
        if matches!(lo_v, Value::Pair(..)) || matches!(hi_v, Value::Pair(..)) {
            match (dir, n) {
                (ShiftDir::Right, 0) | (ShiftDir::Left, WIDTH) => return Ok(lo_v),
                (ShiftDir::Left, 0) | (ShiftDir::Right, WIDTH) => return Ok(hi_v),
                (_, HALF_WIDTH) => {
                    let result_lo = self.shf_lane(t, pc, lo_v, LaneHalf::High)?;
                    let result_hi = self.shf_lane(t, pc, hi_v, LaneHalf::Low)?;
                    return Ok(Value::Pair(result_lo, result_hi));
                }
                _ => {}
            }
        }

        // Ordinary bit-vector path. The ISA's `(x << (32 - n))` is a
        // 64-bit-concatenation shift, so a 32-bit displacement contributes
        // nothing rather than being an over-wide shift.
        let a = self.scalar_operand(t, pc, lo)?;
        let b = self.scalar_operand(t, pc, hi)?;
        let (hi_shift, lo_shift) = match dir {
            ShiftDir::Left => (n, WIDTH - n),
            ShiftDir::Right => (WIDTH - n, n),
        };

        let zero = self.arena.int(0);
        let hi_part = if hi_shift >= WIDTH {
            zero
        } else {
            let amount = self.arena.int(hi_shift);
            self.eval_binop(t, pc, BinOp::Shl, ScalarType::U32, b, amount)?
        };

        let lo_part = if lo_shift >= WIDTH {
            zero
        } else {
            let amount = self.arena.int(lo_shift);
            self.eval_binop(t, pc, BinOp::Shr, ScalarType::U32, a, amount)?
        };

        let d = self.eval_binop(t, pc, BinOp::Or, ScalarType::U32, hi_part, lo_part)?;

        Ok(Value::Scalar(d))
    }

    /// One 16-bit lane of a `.b32` funnel-shift operand for [`Self::eval_shf`].
    /// A symbolic scalar is accepted for its low lane only (the zero-extended
    /// narrow-load idiom); its high lane is a loud error.
    fn shf_lane(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        v: Value,
        half: LaneHalf,
    ) -> EvalResult<ExprId> {
        const LANE_BITS: u32 = 16;
        const LANE_MASK: i64 = 0xFFFF;
        let e = match v {
            Value::Pair(lo, hi) => {
                return Ok(match half {
                    LaneHalf::Low => lo,
                    LaneHalf::High => hi,
                });
            }
            Value::Scalar(e) => e,
            Value::Quad(..) => {
                return Err(EvalError::ValueKindMismatch {
                    thread: t,
                    pc,
                    what: "shf operand holds a packed byte quad",
                });
            }
            Value::Mbarrier(_) => {
                return Err(EvalError::ValueKindMismatch {
                    thread: t,
                    pc,
                    what: "mbarrier handle used as a shf operand",
                });
            }
        };
        match (self.arena.as_int_const(e), half) {
            (Some(c), LaneHalf::Low) => Ok(self.arena.int(c & LANE_MASK)),
            (Some(c), LaneHalf::High) => Ok(self.arena.int((c >> LANE_BITS) & LANE_MASK)),
            (None, LaneHalf::Low) => Ok(e),
            (None, LaneHalf::High) => Err(EvalError::Unsupported {
                pc,
                what: "shf reading the high 16-bit lane of a symbolic 32-bit operand".to_string(),
            }),
        }
    }

    /// Apply a byte-wise FP8 sign-bit XOR to a packed byte quad. This is the
    /// `xor.b32 value, value, 0x80808080` idiom used before RoPE's FP8
    /// conversion; each quad lane already represents its decoded real value.
    pub(in crate::eval) fn quad_bitwise_binop(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        op: BinOp,
        ty: ScalarType,
        src_a: &Operand,
        src_b: &Operand,
    ) -> EvalResult<Option<Value>> {
        if ty.bits() != 32 || op != BinOp::Xor {
            return Ok(None);
        }
        let a = self.operand_value(t, pc, src_a)?;
        let b = self.operand_value(t, pc, src_b)?;
        let (lanes, mask) = match (a, b) {
            (Value::Quad(b0, b1, b2, b3), Value::Scalar(mask))
            | (Value::Scalar(mask), Value::Quad(b0, b1, b2, b3)) => ((b0, b1, b2, b3), mask),
            (Value::Quad(..), Value::Quad(..)) => {
                return Err(EvalError::Unsupported {
                    pc,
                    what: "xor.b32 of two packed byte quads".to_string(),
                });
            }
            _ => return Ok(None),
        };
        let mask = self
            .arena
            .as_int_const(mask)
            .ok_or(EvalError::NotConcrete {
                thread: t,
                pc,
                what: "packed byte-quad xor mask",
            })? as u32;
        let apply = |this: &mut Self, lane: ExprId, byte_mask: u32| match byte_mask {
            0 => Ok(lane),
            0x80 => {
                let sign = this.arena.int(0x80);
                Ok(this.arena.bit_xor(Type::Float(Width(8)), lane, sign))
            }
            _ => Err(EvalError::Unsupported {
                pc,
                what: format!(
                    "packed byte-quad xor mask {mask:#010x} changes more than an FP8 sign bit"
                ),
            }),
        };
        let b0 = apply(self, lanes.0, mask & 0xff)?;
        let b1 = apply(self, lanes.1, (mask >> 8) & 0xff)?;
        let b2 = apply(self, lanes.2, (mask >> 16) & 0xff)?;
        let b3 = apply(self, lanes.3, (mask >> 24) & 0xff)?;
        Ok(Some(Value::Quad(b0, b1, b2, b3)))
    }

    /// A logical `shr.b64`/`shl.b64` of a 4x16 quad by whole lanes moves the
    /// lanes, zero-filling the vacated ones (TileLang's `shr.u64 %rd, %rd, 16`
    /// before `cvt.u16.u64`). `None` unless the shifted operand is a quad.
    pub(in crate::eval) fn quad_shift_binop(
        &mut self,
        t: ThreadId,
        pc: InstrId,
        op: BinOp,
        ty: ScalarType,
        src_a: &Operand,
        src_b: &Operand,
    ) -> EvalResult<Option<Value>> {
        if ty.bits() != 64 || !matches!(op, BinOp::Shl | BinOp::Shr) {
            return Ok(None);
        }
        let Value::Quad(l0, l1, l2, l3) = self.operand_value(t, pc, src_a)? else {
            return Ok(None);
        };

        let amount = self.concrete_operand(t, pc, src_b, "packed quad shift amount")?;
        let unsupported = || EvalError::Unsupported {
            pc,
            what: format!(
                "packed quad shifted by other than a logical 16, 32 or 48 ({op:?} by {amount} on {ty:?})"
            ),
        };
        if ty.is_signed_int() {
            return Err(unsupported());
        }

        // Lane 0 is the lowest: a right shift moves the lanes down, a left shift up.
        let zero = self.arena.int(0);
        let shifted = match (op, amount) {
            (BinOp::Shr, 16) => Value::Quad(l1, l2, l3, zero),
            (BinOp::Shr, 32) => Value::Quad(l2, l3, zero, zero),
            (BinOp::Shr, 48) => Value::Quad(l3, zero, zero, zero),
            (BinOp::Shl, 16) => Value::Quad(zero, l0, l1, l2),
            (BinOp::Shl, 32) => Value::Quad(zero, zero, l0, l1),
            (BinOp::Shl, 48) => Value::Quad(zero, zero, zero, l0),
            _ => return Err(unsupported()),
        };
        Ok(Some(shifted))
    }
}

/// Zero-extend the low `bits` of `v` into a u64.
fn mask_to(v: i64, bits: u32) -> u64 {
    if bits >= 64 {
        v as u64
    } else {
        (v as u64) & ((1u64 << bits) - 1)
    }
}

/// Canonicalize the low `bits` of `v`: sign-extended if `signed`, else
/// zero-extended.
fn canon_int(v: i64, bits: u32, signed: bool) -> i64 {
    if bits >= 64 {
        return v;
    }
    let masked = mask_to(v, bits);
    if signed {
        let shift = 64 - bits;
        ((masked << shift) as i64) >> shift
    } else {
        masked as i64
    }
}

/// The expression type of a PTX value of type `ty`; a packed type's is its element's.
pub(in crate::eval) fn expr_type(ty: ScalarType) -> Type {
    use ScalarType::*;
    let width = Width(ty.bits() as u16);
    match ty {
        S8 | S16 | S32 | S64 => Type::Int(Signedness::Signed, width),
        U8 | U16 | U32 | U64 => Type::Int(Signedness::Unsigned, width),
        S16x2 => Type::Int(Signedness::Signed, Width(16)),
        U16x2 => Type::Int(Signedness::Unsigned, Width(16)),
        F16 | Bf16 | F32 | F64 | Tf32 | E4m3 | E5m2 => Type::Float(width),
        F16x2 | Bf16x2 | E4m3x2 => Type::Float(Width(ty.bits() as u16 / 2)),
        F32x2 => Type::Float(Width(32)),
        B8 | B16 | B32 | B64 | B128 | B1024 => Type::Bits(width),
        Pred => Type::Pred,
    }
}

/// The type of a widening product of operands of type `ty`: twice its width, its signedness.
pub(in crate::eval) fn wide_type(ty: ScalarType) -> Type {
    let signedness = if ty.is_signed_int() {
        Signedness::Signed
    } else {
        Signedness::Unsigned
    };
    Type::Int(signedness, Width(2 * ty.bits().min(64) as u16))
}
