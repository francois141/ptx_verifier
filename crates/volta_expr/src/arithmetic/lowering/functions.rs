//! The named functions the simplified language lacks, written out in the operations it has:
//! `fma`, `rcp`, `tanh`, `sigmoid`, the median of three and `copysign`, so the decision
//! procedure reasons about each where it would see an opaque atom.

use crate::symbolic_simplified as simplified;

/// `1 / a`, folding exactly as `div` does.
pub(super) fn lower_rcp(
    target: &mut simplified::ExprArena,
    a: simplified::ExprId,
) -> simplified::ExprId {
    let one = target.real(simplified::Real::one());
    target.div(one, a)
}

/// `a * b + c`, folding exactly as the product then the sum do.
pub(super) fn lower_fma(
    target: &mut simplified::ExprArena,
    a: simplified::ExprId,
    b: simplified::ExprId,
    c: simplified::ExprId,
) -> simplified::ExprId {
    let product = target.mul(a, b);
    target.add(product, c)
}

/// `tanh(a)` as `(e^{2a} - 1) / (e^{2a} + 1)`.
pub(super) fn lower_tanh(
    target: &mut simplified::ExprArena,
    a: simplified::ExprId,
) -> simplified::ExprId {
    let two = target.int(2);
    let one = target.int(1);
    let two_a = target.mul(a, two);
    let e2a = target.exp(two_a);
    let numerator = target.sub(e2a, one);
    let denominator = target.add(e2a, one);
    target.div(numerator, denominator)
}

/// `sigmoid(a)` as `1 / (1 + e^-a)`.
pub(super) fn lower_sigmoid(
    target: &mut simplified::ExprArena,
    a: simplified::ExprId,
) -> simplified::ExprId {
    let one = target.real(simplified::Real::one());
    let negated = target.neg(a);
    let exp = target.exp(negated);
    let denominator = target.add(one, exp);
    lower_rcp(target, denominator)
}

/// The median of three as `max(min(a, b), min(max(a, b), c))`, or, between two constants, the
/// clamp `min(max(x, low), high)` a spec states (the `v_med3_f32` a clamp compiles to).
pub(super) fn lower_median3(
    target: &mut simplified::ExprArena,
    a: simplified::ExprId,
    b: simplified::ExprId,
    c: simplified::ExprId,
) -> simplified::ExprId {
    let is_constant = |target: &simplified::ExprArena, id| {
        matches!(
            target.node(id),
            simplified::ExprNode::RealConst(_) | simplified::ExprNode::IntConst(_)
        )
    };
    let operands = [a, b, c];
    let constants: Vec<usize> = (0..3)
        .filter(|&i| is_constant(target, operands[i]))
        .collect();
    if let [p, q] = constants[..] {
        let x = operands[3 - p - q];
        let low = target.min(operands[p], operands[q]);
        let high = target.max(operands[p], operands[q]);
        let floored = target.max(x, low);
        return target.min(floored, high);
    }
    let low = target.min(a, b);
    let high = target.max(a, b);
    let capped = target.min(high, c);
    target.max(low, capped)
}

/// `copysign(magnitude, sign)` as `sign >= 0 ? |magnitude| : -|magnitude|`.
pub(super) fn lower_copysign(
    target: &mut simplified::ExprArena,
    magnitude: simplified::ExprId,
    sign: simplified::ExprId,
) -> simplified::ExprId {
    let zero = target.real(simplified::Real::zero());
    let non_negative = target.ge(sign, zero);
    let absolute = target.abs(magnitude);
    let negated = target.neg(absolute);
    target.select(non_negative, absolute, negated)
}
