//! A concrete real converted to an integer type, as every ISA's `cvt` does it: rounded to an
//! integer, then saturated to the type's range (PTX's `cvt.rzi.s32.f32`, AMD's `v_cvt_i32_f32`).

use crate::symbolic_full::{ExprArena, ExprId, ExprNode, IntegerRounding, Real, Signedness, Type};

/// The concrete `value`, a real or an integer-valued node, rounded to an integer by `mode`;
/// `None` for a symbolic value.
pub fn round(arena: &ExprArena, value: ExprId, mode: IntegerRounding) -> Option<Real> {
    let real = match arena.value_node(value) {
        ExprNode::RealConst(real) => real.clone(),
        ExprNode::IntConst(v) => Real::from_i64(*v),
        _ => return None,
    };
    Some(real.round_to_integer(mode))
}

/// `value` converted to the integer type `ty`: rounded by `mode`, then saturated to `ty`'s range,
/// an infinity to its nearest bound. `None` for a symbolic value or a type without a range.
pub fn to_integer(
    arena: &ExprArena,
    value: ExprId,
    mode: IntegerRounding,
    ty: Type,
) -> Option<i128> {
    let (signed, bits) = match ty {
        Type::Int(Signedness::Signed, width) => (true, i32::from(width.0)),
        Type::Int(Signedness::Unsigned, width) | Type::Bits(width) => (false, i32::from(width.0)),
        Type::Float(_) | Type::Pred | Type::Real => return None,
    };
    let bits = bits.min(64);
    let (lo, hi) = if signed {
        (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
    } else {
        (0, (1i128 << bits) - 1)
    };
    let rounded = round(arena, value, mode)?;
    Some(
        rounded
            .clamp_integer(lo, hi)
            .expect("an integer rounding is an integer or an infinity"),
    )
}
