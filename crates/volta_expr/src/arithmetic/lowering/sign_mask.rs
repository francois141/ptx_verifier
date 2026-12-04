//! The two masks that touch only a float's sign bit: `x ^ sign` flips it (`-x`) and `x & !sign`
//! clears it (`|x|`), for a float-typed operation of any width; the same masks on integers or
//! untyped bits stay bitwise.

use crate::symbolic_full as full;
use crate::symbolic_simplified as simplified;

#[derive(Clone, Copy)]
pub(super) enum SignMask {
    Flip,
    Clear,
}

impl SignMask {
    /// The mask for a float of `bits` bits: its sign bit alone, or every bit but it.
    fn word(self, bits: u16) -> u64 {
        let sign = 1u64 << (bits - 1);
        match self {
            SignMask::Flip => sign,
            SignMask::Clear => sign - 1,
        }
    }
}

/// The `x` of `x ^ sign` or `x & !sign` when `ty` is a float type and the other operand is
/// that mask for its width.
pub(super) fn float_under_mask(
    target: &simplified::ExprArena,
    ty: full::Type,
    a: simplified::ExprId,
    b: simplified::ExprId,
    mask: SignMask,
) -> Option<simplified::ExprId> {
    let full::Type::Float(full::Width(bits @ 1..=64)) = ty else {
        return None;
    };
    let is_mask = |id| low_bits(target, id, bits) == Some(mask.word(bits));

    if is_mask(b) && is_float_value(target, a) {
        Some(a)
    } else if is_mask(a) && is_float_value(target, b) {
        Some(b)
    } else {
        None
    }
}

/// The low `bits` bits of `id` when it is an integer constant.
fn low_bits(target: &simplified::ExprArena, id: simplified::ExprId, bits: u16) -> Option<u64> {
    let simplified::ExprNode::IntConst(c) = *target.node(id) else {
        return None;
    };
    Some(c as u64 & (u64::MAX >> (64 - bits)))
}

/// Whether `id` can be a float's value: not a concrete word, whose bits are not a real's, nor
/// a predicate or an undefined value.
fn is_float_value(target: &simplified::ExprArena, id: simplified::ExprId) -> bool {
    !matches!(
        target.node(id),
        simplified::ExprNode::IntConst(_)
            | simplified::ExprNode::BoolConst(_)
            | simplified::ExprNode::Undefined
    )
}
