//! A float's sign bit under an untyped bit operation: libdevice's sign transfer `(x & sign) |
//! y` and nvcc's `and` with the magnitude mask on a value a float operation produced. (A
//! float-typed sign mask needs no reading: lowering writes it as `-x` or `|x|`.)

use crate::symbolic_full::{ExprArena, ExprId, ExprNode, Type, Width};

use super::is_float_value;

/// `(x & sign) | y` in a bit operation of type `ty`, for floats `x` and `y`: or-ing in `x`'s sign
/// bit leaves `y` where `x` is non-negative and makes it `-|y|` where `x` is negative,
/// `x < 0 ? -|y| : y`.
pub fn sign_transfer(arena: &mut ExprArena, ty: Type, masked: ExprId, y: ExprId) -> Option<ExprId> {
    let Width(bits) = ty.width()?;
    if !(16..=64).contains(&bits) {
        return None;
    }
    let sign = 1u64 << (bits - 1);
    let is_sign = |e: ExprId| {
        arena
            .as_int_const(e)
            .is_some_and(|c| low_bits(c, bits) == sign)
    };

    let ExprNode::BitAnd(p, q) = *arena.node(masked) else {
        return None;
    };
    let x = if is_sign(q) {
        p
    } else if is_sign(p) {
        q
    } else {
        return None;
    };

    if !is_float_value(arena, x) || !is_float_value(arena, y) {
        return None;
    }

    let float = Type::Float(Width(bits));
    let zero = arena.int(0);
    let negative = arena.lt(Type::Pred, x, zero);
    let magnitude = arena.abs(float, y);
    let negated = arena.neg(float, magnitude);
    Some(arena.select(float, negative, negated, y))
}

/// `x & !sign` in a non-float `and` of type `ty`, for a float operation `x` of the same width
/// (nvcc's `fabsf(x) == 0` test on the bits): `|x|`, as lowering reads the same mask on a
/// float-typed `and`.
pub fn abs_mask(arena: &mut ExprArena, ty: Type, a: ExprId, b: ExprId) -> Option<ExprId> {
    if matches!(ty, Type::Float(_)) {
        return None;
    }
    let width = ty.width()?;
    if !matches!(width, Width(16 | 32 | 64)) {
        return None;
    }
    let magnitude = (1u64 << (width.0 - 1)) - 1;
    let is_mask = |e: ExprId| {
        arena
            .as_int_const(e)
            .is_some_and(|m| low_bits(m, width.0) == magnitude)
    };
    let is_float = |e: ExprId| arena.ty(e) == Some(Type::Float(width));
    let x = match (is_mask(a), is_mask(b)) {
        (false, true) if is_float(a) => a,
        (true, false) if is_float(b) => b,
        _ => return None,
    };
    Some(arena.abs(Type::Float(width), x))
}

/// The low `bits` bits of `v`.
fn low_bits(v: i64, bits: u16) -> u64 {
    v as u64 & (u64::MAX >> (64 - bits))
}
