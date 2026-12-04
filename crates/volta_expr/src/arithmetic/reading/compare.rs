//! Comparisons of a float's bits as comparisons of its value: with no NaN and one zero, two
//! words hold the same bits exactly when they hold the same real, and the unsigned order of
//! the words below a positive float's bits is the order of the non-negative reals below it.

use crate::symbolic_full::{ExprArena, ExprId, Type, Width};

use super::encoding::{FloatFormat, NanBits, read};
use super::is_float_value;

const POSITIVE_INFINITY: u32 = 0x7f80_0000;

/// `a == b` (`equal`), else `a != b`, of two words holding floats of `format`, as the equality
/// of the floats, a concrete word read at `format` (nvcc's `x == -INFINITY` as `bits ==
/// 0xFF800000`). `Ok(None)` for two concrete words, which compare bitwise.
pub fn bits_equality(
    arena: &mut ExprArena,
    format: FloatFormat,
    equal: bool,
    a: ExprId,
    b: ExprId,
) -> Result<Option<ExprId>, NanBits> {
    if arena.as_int_const(a).is_some() && arena.as_int_const(b).is_some() {
        return Ok(None);
    }
    if a == b {
        return Ok(Some(arena.bool_val(equal)));
    }
    let a = read(arena, format, a)?;
    let b = read(arena, format, b)?;
    let ty = Type::Float(format.width());
    Ok(Some(if equal {
        arena.eq(ty, a, b)
    } else {
        arena.ne(ty, a, b)
    }))
}

/// `a <u b` of 32-bit words, `a` a float's value and `b` the bits of a positive float or
/// infinity `f`: a float's bits are below `f`'s exactly when it is non-negative and below `f`.
/// The caller has checked that the comparison is an unsigned `<`.
pub fn below_bits(arena: &mut ExprArena, ty: Type, a: ExprId, b: ExprId) -> Option<ExprId> {
    if ty.width() != Some(Width(32)) || !is_float_value(arena, a) {
        return None;
    }
    let bound = arena.as_int_const(b)? as u32;
    if bound == 0 || bound > POSITIVE_INFINITY {
        return None;
    }

    let zero = arena.int(0);
    let non_negative = arena.ge(Type::Pred, a, zero);
    if bound == POSITIVE_INFINITY {
        return Some(non_negative);
    }

    let limit = arena.float_from_f64(f32::from_bits(bound) as f64).ok()?;
    let below = arena.lt(Type::Pred, a, limit);
    Some(arena.and(Type::Pred, non_negative, below))
}
