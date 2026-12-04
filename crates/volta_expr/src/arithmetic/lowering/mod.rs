//! The forms lowering writes an operation in: the simplified constructor of its kind, or, for
//! the operations the simplified language lacks or a type-directed idiom, the real form it
//! denotes. Each module holds one family; `lower_operation` dispatches on the node kind.

mod base2;
mod bit_delta_pattern;
mod bitfield_pattern;
mod functions;
mod prmt;
mod sign_mask;
mod word_bits;

use id_collections::IdVec;

use crate::lower::Lowering;
use crate::symbolic_full as full;
use crate::symbolic_simplified as simplified;

pub(crate) use bitfield_pattern::standard_form;

/// An operation rebuilt in `target` with its simplified constructor over `child`'s lowering
/// of each operand; `None` for an atom, whose strings belong to the caller.
pub(crate) fn lower_operation(
    target: &mut simplified::ExprArena,
    node: &full::ExprNode,
    ty: full::Type,
    child: impl Fn(full::ExprId) -> simplified::ExprId,
    strings: &IdVec<full::StringId, String>,
    lowering: Lowering,
) -> Option<simplified::ExprId> {
    use full::ExprNode::*;
    Some(match *node {
        IntConst(_)
        | RealConst(_)
        | BoolConst(_)
        | Symbol(_)
        | ParamSymbol(_)
        | InputElement { .. }
        | Discarded
        | Undefined => return None,

        Add(a, b) => target.add(child(a), child(b)),
        Sub(a, b) => target.sub(child(a), child(b)),
        Mul(a, b) => match lowering {
            Lowering::Folded => base2::lower_mul(target, child(a), child(b)),
            Lowering::Exact => target.mul(child(a), child(b)),
        },
        Div(a, b) => target.div(child(a), child(b)),
        Rem(a, b) => target.rem(child(a), child(b)),
        Neg(a) => target.neg(child(a)),
        Exp(a) => target.exp(child(a)),
        Exp2(a) => match lowering {
            Lowering::Folded => base2::lower_exp2(target, child(a)),
            Lowering::Exact => base2::lower_exp2_exact(target, child(a)),
        },
        Log(a) => target.log(child(a)),
        Log2(a) => match lowering {
            Lowering::Folded => base2::lower_log2(target, child(a)),
            Lowering::Exact => base2::lower_log2_exact(target, child(a)),
        },
        Sqrt(a) => target.sqrt(child(a)),
        Rcp(a) => functions::lower_rcp(target, child(a)),
        Erf(a) => target.erf(child(a)),
        Gelu(a) => target.gelu(child(a)),
        Tanh(a) => functions::lower_tanh(target, child(a)),
        Rsqrt(a) => {
            let root = target.sqrt(child(a));
            functions::lower_rcp(target, root)
        }
        Sigmoid(a) => functions::lower_sigmoid(target, child(a)),
        Median3(a, b, c) => functions::lower_median3(target, child(a), child(b), child(c)),
        Copysign(magnitude, sign) => {
            functions::lower_copysign(target, child(magnitude), child(sign))
        }
        Max(a, b) => target.max(child(a), child(b)),
        Min(a, b) => target.min(child(a), child(b)),
        Abs(a) => target.abs(child(a)),
        Sign(a) => target.sign(child(a)),
        RoundEven(a) => target.round_even(child(a)),
        Trunc(a) => target.trunc(child(a)),
        Floor(a) => target.floor(child(a)),
        BitAnd(a, b) => {
            let (a, b) = (child(a), child(b));
            match sign_mask::float_under_mask(target, ty, a, b, sign_mask::SignMask::Clear) {
                Some(x) => target.abs(x),
                None => target.bit_and(a, b),
            }
        }
        BitOr(a, b) => target.bit_or(child(a), child(b)),
        BitXor(a, b) => {
            let (a, b) = (child(a), child(b));
            match sign_mask::float_under_mask(target, ty, a, b, sign_mask::SignMask::Flip) {
                Some(x) => target.neg(x),
                None => target.bit_xor(a, b),
            }
        }
        BitNot(a) => target.bit_not(child(a)),
        Popc(a) => target.popc(child(a)),
        Shl(a, b) => target.shl(child(a), child(b)),
        Shr(a, b) => target.shr(child(a), child(b)),
        LShr(a, b) => target.lshr(child(a), child(b)),
        Prmt { a, b, selector } => prmt::lower_prmt(target, child(a), child(b), selector),
        Eq(a, b) => target.eq(child(a), child(b)),
        Ne(a, b) => target.ne(child(a), child(b)),
        Lt(a, b) => target.lt(child(a), child(b)),
        Le(a, b) => target.le(child(a), child(b)),
        Gt(a, b) => target.gt(child(a), child(b)),
        Ge(a, b) => target.ge(child(a), child(b)),
        And(a, b) => target.and(child(a), child(b)),
        Or(a, b) => target.or(child(a), child(b)),
        Not(a) => target.not(child(a)),
        Select(c, t, e) => target.select(child(c), child(t), child(e)),
        ToFloat(a) => target.to_float(child(a)),
        Fma(a, b, c) => functions::lower_fma(target, child(a), child(b), child(c)),
        SymbolicRead { array, index } => target.symbolic_read(&strings[array], child(index)),
    })
}

/// Whether `ty` is a 32-bit word: `.b32`, or a 32-bit integer (`shr.u32`, `shr.s32`).
pub(crate) fn is_word32(ty: full::Type) -> bool {
    matches!(
        ty,
        full::Type::Bits(full::Width(32)) | full::Type::Int(_, full::Width(32))
    )
}

/// The `width` bits of `word` from bit `offset` up, `(word >> offset) & (2^width - 1)`.
fn extract_bitfield(
    target: &mut simplified::ExprArena,
    word: simplified::ExprId,
    offset: u32,
    width: u32,
) -> simplified::ExprId {
    let offset = target.int(i64::from(offset));
    let shifted = target.lshr(word, offset);
    let mask = target.int((1 << width) - 1);
    target.bit_and(shifted, mask)
}
