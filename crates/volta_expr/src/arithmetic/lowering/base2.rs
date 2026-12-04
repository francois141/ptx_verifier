//! The base-2 operations kernels use for `exp` and `log`, over the reals: `2^a` as
//! `exp(a * ln 2)` and `log2(a)` as `log(a) / ln 2`, with the compilers' `exp(v)` idiom
//! `2^(v * log2(e))` and `log(v)` idiom `log2(v) * ln 2`, spelled with float32 constants, folded
//! to the exact `exp(v)` and `log(v)` they approximate.

use crate::symbolic_simplified as simplified;

/// `2^a` over the reals: `exp(a * ln 2)`, or `exp(v)` for the compilers' `exp(v)` idiom
/// `2^(v * log2(e))`, which kernels spell with a float32 `log2(e)` (an `exp(v * 0.99999...)`
/// over the reals) and is folded to the exact `exp(v)` it approximates.
pub(super) fn lower_exp2(
    target: &mut simplified::ExprArena,
    a: simplified::ExprId,
) -> simplified::ExprId {
    if let Some(argument) = factor_log2e(target, a) {
        return target.exp(argument);
    }
    let ln2 = ln2_f32(target);
    let scaled = target.mul(a, ln2);
    target.exp(scaled)
}

/// `2^a` as `exp(a * log 2)` with the real `log 2`, for a Lean claim.
pub(super) fn lower_exp2_exact(
    target: &mut simplified::ExprArena,
    a: simplified::ExprId,
) -> simplified::ExprId {
    let ln2 = ln2_exact(target);
    let scaled = target.mul(a, ln2);
    target.exp(scaled)
}

/// `a * b`, or `log(v)` for the compilers' `log(v)` idiom `log2(v) * ln 2`, which kernels spell
/// with a float32 `ln 2` (a `log(v) * 0.99999...` over the reals) and is folded to the exact
/// `log(v)` it approximates: the mirror of [`lower_exp2`]'s fold over [`lower_log2`]'s quotient.
pub(super) fn lower_mul(
    target: &mut simplified::ExprArena,
    a: simplified::ExprId,
    b: simplified::ExprId,
) -> simplified::ExprId {
    for (log2, constant) in [(a, b), (b, a)] {
        if is_near(target, constant, std::f64::consts::LN_2)
            && let simplified::ExprNode::Div(log, ln2) = *target.node(log2)
            && is_near(target, ln2, std::f64::consts::LN_2)
            && matches!(target.node(log), simplified::ExprNode::Log(_))
        {
            return log;
        }
    }
    target.mul(a, b)
}

/// Whether `id` is a real constant within float32 rounding (1e-6, relative) of `value`.
fn is_near(target: &simplified::ExprArena, id: simplified::ExprId, value: f64) -> bool {
    matches!(target.node(id), simplified::ExprNode::RealConst(real)
        if (real.to_f64() - value).abs() <= value * 1e-6)
}

/// `log2(a)` over the reals, as `log(a) / ln 2`, the mirror of [`lower_exp2`].
pub(super) fn lower_log2(
    target: &mut simplified::ExprArena,
    a: simplified::ExprId,
) -> simplified::ExprId {
    let log = target.log(a);
    let ln2 = ln2_f32(target);
    target.div(log, ln2)
}

/// `log2(a)` as `log(a) / log 2` with the real `log 2`, for a Lean claim.
pub(super) fn lower_log2_exact(
    target: &mut simplified::ExprArena,
    a: simplified::ExprId,
) -> simplified::ExprId {
    let log = target.log(a);
    let ln2 = ln2_exact(target);
    target.div(log, ln2)
}

/// `ln 2` as the exact reciprocal of float32's `log2(e)`: scaled exponentials then
/// canonicalize exactly to a spec's `exp` form and `exp2(log2(x))` cancels, where an f64
/// `ln 2` would leave ~1e-8 error.
fn ln2_f32(target: &mut simplified::ExprArena) -> simplified::ExprId {
    let log2e = simplified::Real::from_f64(f64::from(std::f64::consts::LOG2_E as f32))
        .expect("log2(e) is not NaN");
    target.real(log2e.try_recip().expect("log2(e) is nonzero"))
}

/// The real `ln 2`, as `log(2)`.
fn ln2_exact(target: &mut simplified::ExprArena) -> simplified::ExprId {
    let two = target.int(2);
    target.log(two)
}

/// Pulls a `log2(e)`-ish constant (within float32 rounding) out of a `Mul`/`Add` chain,
/// folding in each term's sign, so that `a == log2e * factor_log2e(a)`; `None` when no such
/// factor exists.
fn factor_log2e(
    target: &mut simplified::ExprArena,
    a: simplified::ExprId,
) -> Option<simplified::ExprId> {
    let log2e = std::f64::consts::LOG2_E;
    let is_log2e_like = |value: f64| (value.abs() - log2e).abs() <= log2e * 1e-6;
    match target.node(a).clone() {
        simplified::ExprNode::Mul(l, r) => {
            for (constant, other) in [(l, r), (r, l)] {
                let simplified::ExprNode::RealConst(real) = target.node(constant) else {
                    continue;
                };
                let value = real.to_f64();
                if is_log2e_like(value) {
                    return Some(if value < 0.0 {
                        target.neg(other)
                    } else {
                        other
                    });
                }
            }
            None
        }
        simplified::ExprNode::Add(l, r) => {
            let l_factored = factor_log2e(target, l)?;
            let r_factored = factor_log2e(target, r)?;
            Some(target.add(l_factored, r_factored))
        }
        _ => None,
    }
}
