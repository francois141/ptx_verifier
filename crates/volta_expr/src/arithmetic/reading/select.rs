//! A select as the value it computes: the arm an equality makes redundant, the `max` or `min`
//! a clamp's comparison orders, LLVM's `expf` range guard around the exponential it guards,
//! and OCML's denormal-safe roots around the root they rescale.

use crate::symbolic_full::{ExprArena, ExprId, ExprNode, Real, RealRepr, Type};

use super::{real_constant, same_operand, same_value};

/// `condition ? then : otherwise` when `condition` is `x == y` and the arms are `x` and `y`:
/// whichever way the condition goes, the result equals `otherwise`.
pub fn equal_arms(
    arena: &ExprArena,
    condition: ExprId,
    then: ExprId,
    otherwise: ExprId,
) -> Option<ExprId> {
    match *arena.node(condition) {
        ExprNode::Eq(x, y) if (x, y) == (then, otherwise) || (x, y) == (otherwise, then) => {
            Some(otherwise)
        }
        _ => None,
    }
}

/// The first reading of a select on real arms of type `ty` that applies: the range guard, the
/// scaled root, then the extremum.
pub fn real_arms(
    arena: &mut ExprArena,
    ty: Type,
    condition: ExprId,
    then: ExprId,
    otherwise: ExprId,
) -> Option<ExprId> {
    exp_range_guard(arena, condition, then, otherwise)
        .or_else(|| scaled_root(arena, ty, condition, then, otherwise))
        .or_else(|| extremum(arena, ty, condition, then, otherwise))
}

/// `condition ? then : otherwise` as the `max` or `min` it is when `condition` orders the two
/// arms and one is a constant, a clamp such as `0 <= v ? v : 0`; over the reals, ties pick
/// equal values.
pub fn extremum(
    arena: &mut ExprArena,
    ty: Type,
    condition: ExprId,
    then: ExprId,
    otherwise: ExprId,
) -> Option<ExprId> {
    let constant = |id| {
        matches!(
            arena.value_node(id),
            ExprNode::RealConst(_) | ExprNode::IntConst(_)
        )
    };
    if !constant(then) && !constant(otherwise) {
        return None;
    }
    ordered_arms(arena, ty, condition, then, otherwise)
}

/// `condition ? then : otherwise` as the `max` or `min` it is when `condition` orders the two
/// arms, whatever they are (a compiled `__hmax`); over the reals, ties pick equal values.
pub fn ordered_arms(
    arena: &mut ExprArena,
    ty: Type,
    condition: ExprId,
    then: ExprId,
    otherwise: ExprId,
) -> Option<ExprId> {
    // `(x, y)` with `condition` meaning `x <= y` (or `x < y`).
    let (x, y) = match *arena.node(condition) {
        ExprNode::Le(x, y) | ExprNode::Lt(x, y) => (x, y),
        ExprNode::Ge(x, y) | ExprNode::Gt(x, y) => (y, x),
        _ => return None,
    };
    if same_value(arena, then, y) && same_value(arena, otherwise, x) {
        Some(arena.max(ty, otherwise, then))
    } else if same_value(arena, then, x) && same_value(arena, otherwise, y) {
        Some(arena.min(ty, otherwise, then))
    } else {
        None
    }
}

/// `condition ? then : otherwise` as the `e^u = exp2(x * ±log2(e))` it guards: LLVM's `expf`
/// gives 0 only for `u` below a bound under `ln(2^-149)` and +inf above one over `ln(f32::MAX)`,
/// f32 rounding, which the reals ignore. `None` unless the select has exactly that form.
pub fn exp_range_guard(
    arena: &ExprArena,
    condition: ExprId,
    then: ExprId,
    otherwise: ExprId,
) -> Option<ExprId> {
    // `(x, s)` for the exponential `e^(s x)`.
    let argument_of = |id: ExprId| {
        let ExprNode::Exp2(argument) = *arena.value_node(id) else {
            return None;
        };
        let ExprNode::Mul(p, q) = *arena.value_node(argument) else {
            return None;
        };
        [(p, q), (q, p)].into_iter().find_map(|(x, k)| {
            let k = arena.as_f64(k)?;
            let log2e = std::f64::consts::LOG2_E;
            ((k.abs() - log2e).abs() <= log2e * 1e-6).then_some((x, k.signum()))
        })
    };
    // The exponential arm, the constant arm, and the condition value taking the constant.
    let (exponential, constant, constant_when) = match (argument_of(then), argument_of(otherwise)) {
        (Some(_), None) => (then, otherwise, false),
        (None, Some(_)) => (otherwise, then, true),
        _ => return None,
    };
    let (x, sign) = argument_of(exponential)?;
    // `u = sign_of(operand) * operand` for a comparison operand that is `x` or its negation;
    // LLVM folds `exp(-y)`'s negation into the guard on `y`.
    let sign_of = |operand: ExprId| {
        if same_operand(arena, operand, x) {
            return Some(sign);
        }
        match (arena.value_node(operand), arena.value_node(x)) {
            (&ExprNode::Neg(inner), _) if same_operand(arena, inner, x) => Some(-sign),
            (_, &ExprNode::Neg(inner)) if same_operand(arena, inner, operand) => Some(-sign),
            _ => None,
        }
    };
    let (left, right, at_most) = match *arena.node(condition) {
        ExprNode::Lt(l, r) | ExprNode::Le(l, r) => (l, r, true),
        ExprNode::Gt(l, r) | ExprNode::Ge(l, r) => (l, r, false),
        _ => return None,
    };
    // Whether the operand is at most (else at least) `bound` whenever the constant is taken.
    let (operand_sign, bound, below) = match (sign_of(left), sign_of(right)) {
        (Some(s), None) => (s, arena.as_f64(right)?, at_most == constant_when),
        (None, Some(s)) => (s, arena.as_f64(left)?, at_most != constant_when),
        _ => return None,
    };
    let (bound, below) = if operand_sign > 0.0 {
        (bound, below)
    } else {
        (-bound, !below)
    };
    let underflow = -149.0 * std::f64::consts::LN_2;
    let overflow = f64::from(f32::MAX).ln();
    let guards = match arena.value_node(constant) {
        ExprNode::RealConst(real) => match real.repr() {
            RealRepr::Rational(_) => *real == Real::zero() && below && bound <= underflow,
            RealRepr::PosInf => !below && bound >= overflow,
            RealRepr::NegInf => false,
        },
        _ => false,
    };
    guards.then_some(exponential)
}

/// `condition ? then : otherwise` as `r(v)` for OCML's denormal-safe roots, `c ? k * r(c ? v * s
/// : v) : r(c ? v * s : v)`, which is `r(v)` over the reals when `k^2 = s` (`r = rsqrt`) or
/// `k^2 s = 1` (`r = sqrt`). `None` unless the arms have exactly that form.
pub fn scaled_root(
    arena: &mut ExprArena,
    ty: Type,
    condition: ExprId,
    then: ExprId,
    otherwise: ExprId,
) -> Option<ExprId> {
    // A root node's operand on the side `when` of a select on `condition`, and whether it is
    // `rsqrt` (else `sqrt`).
    let root_input = |arena: &ExprArena, id: ExprId, when: bool| {
        let (operand, reciprocal) = match *arena.value_node(id) {
            ExprNode::Rsqrt(operand) => (operand, true),
            ExprNode::Sqrt(operand) => (operand, false),
            _ => return None,
        };
        match *arena.value_node(operand) {
            ExprNode::Select(selected, then, otherwise) if selected == condition => {
                Some((if when { then } else { otherwise }, reciprocal))
            }
            _ => None,
        }
    };
    for (scaled, scaled_when, plain, plain_when) in [
        (then, true, otherwise, false),
        (otherwise, false, then, true),
    ] {
        let Some((v, reciprocal)) = root_input(arena, plain, plain_when) else {
            continue;
        };
        let ExprNode::Mul(p, q) = *arena.value_node(scaled) else {
            continue;
        };
        let Some((root, k)) = [(p, q), (q, p)]
            .into_iter()
            .find_map(|(root, k)| Some((root, real_constant(arena, k)?)))
        else {
            continue;
        };
        let Some((input, scaled_reciprocal)) = root_input(arena, root, scaled_when) else {
            continue;
        };
        let ExprNode::Mul(p, q) = *arena.value_node(input) else {
            continue;
        };
        let Some(s) = [(p, q), (q, p)].into_iter().find_map(|(x, s)| {
            same_operand(arena, x, v)
                .then(|| real_constant(arena, s))
                .flatten()
        }) else {
            continue;
        };
        let (RealRepr::Rational(k), RealRepr::Rational(s)) = (k.repr(), s.repr()) else {
            continue;
        };
        let square = k.clone() * k;
        let exact = if reciprocal {
            square == *s
        } else {
            square * s == 1
        };
        if scaled_reciprocal == reciprocal && exact {
            return Some(if reciprocal {
                arena.rsqrt(ty, v)
            } else {
                arena.sqrt(ty, v)
            });
        }
    }
    None
}
