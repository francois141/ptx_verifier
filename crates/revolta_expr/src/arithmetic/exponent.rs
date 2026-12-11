//! A float's binary exponent as an integer, and scaling by a power of two: `frexp` and `ldexp`
//! (AMD's instructions, libdevice's bit tricks), the exponent arithmetic between them, and
//! the two `expf` lowerings LLVM builds from them, its accurate `expf` and its denormal-safe
//! `exp2`. A symbolic exponent is an `Int(Signed, 32)` node, as `frexp_exponent` types it.

use crate::symbolic_full::{ExprArena, ExprId, ExprNode, Real, RealRepr, Signedness, Type, Width};

use super::{concrete_word, real_constant};

const I32: Type = Type::Int(Signedness::Signed, Width(32));

/// The hardware's `(m, e)` with `value = m * 2^e` and `|m|` in [1/2, 1); 0, infinities and
/// NaN give `(value, 0)`. Every f32 is a normal f64, so the f64 exponent field gives `e`.
pub fn frexp(value: f64) -> (f64, i32) {
    if value == 0.0 || !value.is_finite() {
        return (value, 0);
    }
    let exponent = ((value.to_bits() >> 52) & 0x7ff) as i32 - 1022;
    (value / 2f64.powi(exponent), exponent)
}

/// frexp's exponent of a symbolic real `x` of type `ty`, `floor(log2 |x|) + 1`, typed i32. The
/// solver takes its truncation and select as uninterpreted.
pub fn frexp_exponent(arena: &mut ExprArena, ty: Type, x: ExprId) -> ExprId {
    let magnitude = arena.abs(ty, x);
    let log = arena.log2(ty, magnitude);
    let truncated = arena.trunc(ty, log);
    let below = arena.lt(ty, log, truncated);
    let (one, zero) = (arena.int(1), arena.int(0));
    let correction = arena.select(I32, below, one, zero);
    let floor = arena.sub(I32, truncated, correction);
    arena.add(I32, floor, one)
}

/// A symbolic exponent, as [`frexp_exponent`] types it.
pub fn is_symbolic_exponent(arena: &ExprArena, value: ExprId) -> bool {
    arena.ty(value) == Some(I32) && concrete_word(arena, value).is_none()
}

/// `a + b` of exponents, kept exact: see [`difference`].
pub fn sum(arena: &mut ExprArena, a: ExprId, b: ExprId) -> Option<ExprId> {
    let (a, b) = signed_operands(arena, a, b)?;
    Some(arena.add(I32, a, b))
}

/// `a - b` of a symbolic exponent and another, or a concrete word read as a signed integer,
/// kept exact: exponents are within a few hundred of zero, where 32-bit arithmetic does not
/// wrap. `None` unless an operand is a symbolic exponent and the other one is too or is concrete.
pub fn difference(arena: &mut ExprArena, a: ExprId, b: ExprId) -> Option<ExprId> {
    let (a, b) = signed_operands(arena, a, b)?;
    Some(arena.sub(I32, a, b))
}

fn signed_operands(arena: &mut ExprArena, a: ExprId, b: ExprId) -> Option<(ExprId, ExprId)> {
    if !is_symbolic_exponent(arena, a) && !is_symbolic_exponent(arena, b) {
        return None;
    }
    let mut signed = |value: ExprId| -> Option<ExprId> {
        if is_symbolic_exponent(arena, value) {
            return Some(value);
        }
        let word = concrete_word(arena, value)?;
        Some(arena.int(i64::from(word as i32)))
    };
    Some((signed(a)?, signed(b)?))
}

/// `condition ? then : otherwise` between a symbolic exponent and a concrete word, which is then
/// an integer too (OCML's `expm1` clamps its exponent so), not the f32 its bits encode.
pub fn select(
    arena: &mut ExprArena,
    condition: ExprId,
    then: ExprId,
    otherwise: ExprId,
) -> Option<ExprId> {
    let exponent_and_word =
        |e: ExprId, w: ExprId| is_symbolic_exponent(arena, e) && concrete_word(arena, w).is_some();
    (exponent_and_word(then, otherwise) || exponent_and_word(otherwise, then))
        .then(|| arena.select(I32, condition, then, otherwise))
}

/// `value * 2^exponent` for a concrete exponent: every power of two in f64's range is exact,
/// and beyond it an f32 result is 0 or infinite.
pub fn scale_by_power_of_two(
    arena: &mut ExprArena,
    ty: Type,
    value: ExprId,
    exponent: i32,
) -> ExprId {
    let power = Real::from_f64(2f64.powi(exponent)).expect("a power of two is not a NaN");
    let scale = arena.real(power);
    arena.mul(ty, value, scale)
}

/// `value * 2^exponent` for a symbolic i32 `exponent`: its integer terms scale exactly, so only
/// its symbolic terms pass through `exp2`, which lowers through an f32 `ln 2`.
pub fn scale_by_exponent(
    arena: &mut ExprArena,
    ty: Type,
    value: ExprId,
    exponent: ExprId,
) -> ExprId {
    let (symbolic, constant) = split_exponent(arena, exponent);
    let scaled = scale_by_power_of_two(arena, ty, value, constant as i32);
    match symbolic {
        Some(symbolic) => {
            let scale = arena.exp2(ty, symbolic);
            arena.mul(ty, scaled, scale)
        }
        None => scaled,
    }
}

/// A symbolic exponent as its symbolic terms (`None` if there are none) plus an integer.
fn split_exponent(arena: &mut ExprArena, exponent: ExprId) -> (Option<ExprId>, i64) {
    if let Some(word) = concrete_word(arena, exponent) {
        return (None, i64::from(word as i32));
    }
    if arena.ty(exponent) != Some(I32) {
        return (Some(exponent), 0);
    }
    let combine = |arena: &mut ExprArena,
                   a: (Option<ExprId>, i64),
                   b: (Option<ExprId>, i64),
                   negate_b: bool| {
        let constant = if negate_b { a.1 - b.1 } else { a.1 + b.1 };
        let symbolic = match (a.0, b.0) {
            (a, None) => a,
            (None, Some(b)) if negate_b => Some(arena.neg(I32, b)),
            (None, Some(b)) => Some(b),
            (Some(a), Some(b)) if negate_b => Some(arena.sub(I32, a, b)),
            (Some(a), Some(b)) => Some(arena.add(I32, a, b)),
        };
        (symbolic, constant)
    };
    match *arena.node(exponent) {
        ExprNode::Add(a, b) => {
            let (a, b) = (split_exponent(arena, a), split_exponent(arena, b));
            combine(arena, a, b, false)
        }
        ExprNode::Sub(a, b) => {
            let (a, b) = (split_exponent(arena, a), split_exponent(arena, b));
            combine(arena, a, b, true)
        }
        ExprNode::Neg(a) => {
            let a = split_exponent(arena, a);
            combine(arena, (None, 0), a, true)
        }
        _ => (Some(exponent), 0),
    }
}

/// LLVM's accurate `expf(x)`, `value * 2^exponent` with `value = exp2((h - r) + l)`, `exponent =
/// r = rndne(h)`, `h = x * c_hi` and `l = fma(x, c_lo, fma(x, c_hi, -h))`, as the
/// `exp2(x * (c_hi + c_lo))` it is over the reals. `None` unless the two have exactly that form.
pub fn accurate_exp(
    arena: &mut ExprArena,
    ty: Type,
    value: ExprId,
    exponent: ExprId,
) -> Option<ExprId> {
    let ExprNode::RoundEven(high) = *arena.value_node(exponent) else {
        return None;
    };
    let ExprNode::Exp2(argument) = *arena.value_node(value) else {
        return None;
    };
    let ExprNode::Add(p, q) = *arena.value_node(argument) else {
        return None;
    };
    let low = [(p, q), (q, p)].into_iter().find_map(|(reduced, low)| {
        let ExprNode::Sub(h, rounded) = *arena.value_node(reduced) else {
            return None;
        };
        let ExprNode::RoundEven(h_rounded) = *arena.value_node(rounded) else {
            return None;
        };
        (h == high && h_rounded == high).then_some(low)
    })?;
    let ExprNode::Mul(a, b) = *arena.value_node(high) else {
        return None;
    };
    let (x, c_hi) = [(a, b), (b, a)]
        .into_iter()
        .find_map(|(x, c)| Some((x, real_constant(arena, c)?)))?;
    let ExprNode::Fma(a, b, inner) = *arena.value_node(low) else {
        return None;
    };
    let c_lo = factor_of(arena, a, b, x)?;
    let ExprNode::Fma(a, b, negated) = *arena.value_node(inner) else {
        return None;
    };
    let ExprNode::Neg(h) = *arena.value_node(negated) else {
        return None;
    };
    if h != high || factor_of(arena, a, b, x)? != c_hi {
        return None;
    }
    let (RealRepr::Rational(hi), RealRepr::Rational(lo)) = (c_hi.repr(), c_lo.repr()) else {
        return None;
    };
    let factor = arena.real(Real::from_rational(hi.clone() + lo));
    let product = arena.mul(ty, x, factor);
    Some(arena.exp2(ty, product))
}

/// The constant `c` of the product `a * b` when it is `x * c` in either order.
fn factor_of(arena: &ExprArena, a: ExprId, b: ExprId, x: ExprId) -> Option<Real> {
    match (a == x, b == x) {
        (true, _) => real_constant(arena, b),
        (_, true) => real_constant(arena, a),
        _ => None,
    }
}

/// LLVM's denormal-safe `exp2(x)`: an input below -126 is shifted up by `s` before the
/// exponential, and the result scaled back by `2^k`, `s` and `k` both chosen by one condition.
/// `exp2(rest + (c ? s1 : s0)) * 2^(c ? k1 : k0)` is `exp2(rest + s1 + k1)` when `s1 + k1 = s0 +
/// k0`, whichever way `c` goes. `None` unless `value` is such an `exp2` whose shift selects on
/// `condition`; `exponents` are `[k1, k0]`.
pub fn denormal_exp2_shift(
    arena: &mut ExprArena,
    ty: Type,
    value: ExprId,
    condition: ExprId,
    exponents: [i32; 2],
) -> Option<ExprId> {
    let ExprNode::Exp2(argument) = *arena.value_node(value) else {
        return None;
    };
    let (rest, shift) = split_shift(arena, ty, argument, condition)?;
    let [then_exponent, otherwise_exponent] = exponents.map(i64::from);
    let total = shift.then.checked_add(then_exponent)?;
    if shift.otherwise.checked_add(otherwise_exponent)? != total {
        return None;
    }
    let argument = if total == 0 {
        rest
    } else {
        let total = arena.real(Real::from_i64(total));
        arena.add(ty, rest, total)
    };
    Some(arena.exp2(ty, argument))
}

/// The two integers a select chooses between.
struct Choice {
    then: i64,
    otherwise: i64,
}

/// `argument` as `rest + shift`: an add with a shift operand, or an fma whose addend is one.
fn split_shift(
    arena: &mut ExprArena,
    ty: Type,
    argument: ExprId,
    condition: ExprId,
) -> Option<(ExprId, Choice)> {
    match *arena.value_node(argument) {
        ExprNode::Add(a, b) => {
            if let Some(shift) = integer_choice(arena, a, condition) {
                Some((b, shift))
            } else {
                Some((a, integer_choice(arena, b, condition)?))
            }
        }
        ExprNode::Fma(a, b, addend) => {
            let shift = integer_choice(arena, addend, condition)?;
            Some((arena.mul(ty, a, b), shift))
        }
        _ => None,
    }
}

/// `id` as a select on `condition` between two integer constants, which keep the comparison of
/// the shifts with the exponents exact.
fn integer_choice(arena: &ExprArena, id: ExprId, condition: ExprId) -> Option<Choice> {
    let ExprNode::Select(selected, then, otherwise) = *arena.value_node(id) else {
        return None;
    };
    if selected != condition {
        return None;
    }
    Some(Choice {
        then: integer(arena, then)?,
        otherwise: integer(arena, otherwise)?,
    })
}

fn integer(arena: &ExprArena, id: ExprId) -> Option<i64> {
    let ExprNode::RealConst(real) = arena.value_node(id) else {
        return None;
    };
    let RealRepr::Rational(q) = real.repr() else {
        return None;
    };
    if *q.denom() != 1 {
        return None;
    }
    q.numer().to_i64()
}
