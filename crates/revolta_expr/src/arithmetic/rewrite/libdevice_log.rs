//! libdevice's `logf` into the `log` it approximates, as the analyses lift its bit fields:
//! `w` (`v`, times `2^23` below `2^-126`), the exponent `k = floor(log2(w / c))`, the mantissa
//! `f = w 2^-k - 1`, then `(k + adj) ln2 + f + f^2 P(f)`, `-inf` at 0 and `+inf` below it.
//! The rewrite recognizes it by its float32 coefficients and constants, exactly.

use rug::Rational;
use revolta_common::commutative::either;

use super::libdevice_tanh::{float, floats};
use super::patterns::Matcher;
use crate::{ExprArena, ExprId, ExprNode, RealRepr};

/// `P`'s coefficients, highest degree first.
const POLYNOMIAL: [(i64, u32); 9] = [
    (-8736807, 26),
    (4726011, 25),
    (-4076403, 25),
    (9382229, 26),
    (-11196601, 26),
    (13430027, 26),
    (-8388497, 25),
    (1398095, 22),
    (-1, 1),
];
const LN2: (i64, u32) = (1453635, 21);
const MANTISSA_SPLIT: (i64, u32) = (11184811, 24);
const SMALLEST_NORMAL: (i64, u32) = (1, 126);

/// `log(v)`.
pub(super) struct Log {
    v: ExprId,
}

impl Log {
    pub(super) fn build(self, arena: &mut ExprArena) -> ExprId {
        arena.log(self.v)
    }
}

pub(super) fn libdevice_log(arena: &ExprArena, id: ExprId) -> Option<Log> {
    let m = Matcher::new(arena);
    let ExprNode::Select(zero, negative_infinity, positive) = *m.node(id) else {
        return None;
    };
    let ExprNode::Eq(w, zero_constant) = *m.node(zero) else {
        return None;
    };
    let ExprNode::Select(non_negative, result, positive_infinity) = *m.node(positive) else {
        return None;
    };
    let ExprNode::Ge(same_w, zero_again) = *m.node(non_negative) else {
        return None;
    };
    let guards = m.is(zero_constant, 0)
        && m.is(zero_again, 0)
        && m.same(same_w, w)
        && infinite(m, negative_infinity, &RealRepr::NegInf)
        && infinite(m, positive_infinity, &RealRepr::PosInf);
    if !guards {
        return None;
    }

    let (v, adjustment) = denormal_scaled(m, w);
    let ExprNode::Add(a, b) = *m.node(result) else {
        return None;
    };
    either(a, b, |product, logm| {
        let ExprNode::Mul(p, q) = *m.node(product) else {
            return None;
        };
        let exponent = either(p, q, |e, c| (m.constant(c)? == float(LN2)).then_some(e))?;
        let k = mantissa_log(m, logm, w)?;
        exponent_of(m, exponent, k, adjustment).then_some(())
    })?;
    Some(Log { v })
}

fn infinite(m: Matcher, id: ExprId, which: &RealRepr) -> bool {
    matches!(m.node(id), ExprNode::RealConst(real) if real.repr() == which)
}

/// `(v, Some(tiny))` of `w = tiny ? v * 2^23 : v` with `tiny = v < 2^-126`; else `(w, None)`.
fn denormal_scaled(m: Matcher, w: ExprId) -> (ExprId, Option<ExprId>) {
    let found = (|| {
        let ExprNode::Select(tiny, scaled, v) = *m.node(w) else {
            return None;
        };
        let ExprNode::Lt(same_v, bound) = *m.node(tiny) else {
            return None;
        };
        let ExprNode::Mul(p, q) = *m.node(scaled) else {
            return None;
        };
        let scaling = either(p, q, |y, c| {
            (m.same(y, v) && m.is(c, 1 << 23)).then_some(())
        });
        (scaling.is_some() && m.same(same_v, v) && m.constant(bound)? == float(SMALLEST_NORMAL))
            .then_some((v, Some(tiny)))
    })();
    found.unwrap_or((w, None))
}

/// `k` of `f + (f * P(f)) * f` with `f = w e^{-k ln 2} - 1` and `k = floor(log(w / c) / ln 2)`.
fn mantissa_log(m: Matcher, id: ExprId, w: ExprId) -> Option<ExprId> {
    let ExprNode::Add(a, b) = *m.node(id) else {
        return None;
    };
    either(a, b, |square_term, f| {
        let ExprNode::Mul(p, q) = *m.node(square_term) else {
            return None;
        };
        let polynomial = either(p, q, |fp, same_f| {
            let ExprNode::Mul(r, s) = *m.node(fp) else {
                return None;
            };
            m.same(same_f, f)
                .then(|| either(r, s, |same, poly| m.same(same, f).then_some(poly)))
                .flatten()
        })?;
        if m.horner(polynomial, f, None)? != floats(&POLYNOMIAL) {
            return None;
        }
        let mantissa = minus_one(m, f)?;
        let ExprNode::Mul(r, s) = *m.node(mantissa) else {
            return None;
        };
        let k = either(r, s, |same_w, power| {
            let ExprNode::Exp(exponent) = *m.node(power) else {
                return None;
            };
            let ExprNode::Mul(u, v) = *m.node(exponent) else {
                return None;
            };
            let k = either(u, v, |negated, ln2| {
                is_ln2(m, ln2).then(|| m.negated(negated)).flatten()
            })?;
            m.same(same_w, w).then_some(k)
        })?;
        is_exponent(m, k, w).then_some(k)
    })
}

/// `x` of `x - 1` or `x + -1`.
fn minus_one(m: Matcher, id: ExprId) -> Option<ExprId> {
    match *m.node(id) {
        ExprNode::Add(a, b) => either(a, b, |x, c| m.is(c, -1).then_some(x)),
        ExprNode::Sub(x, one) if m.is(one, 1) => Some(x),
        _ => None,
    }
}

fn is_ln2(m: Matcher, id: ExprId) -> bool {
    matches!(*m.node(id), ExprNode::Log(two) if m.is(two, 2))
}

/// Whether `k` is `floor(log(w / c) / ln 2)`.
fn is_exponent(m: Matcher, k: ExprId, w: ExprId) -> bool {
    let ExprNode::Floor(quotient) = *m.node(k) else {
        return false;
    };
    let ExprNode::Div(log, ln2) = *m.node(quotient) else {
        return false;
    };
    let ExprNode::Log(ratio) = *m.node(log) else {
        return false;
    };
    let ExprNode::Div(same_w, c) = *m.node(ratio) else {
        return false;
    };
    is_ln2(m, ln2) && m.same(same_w, w) && m.constant(c) == Some(float(MANTISSA_SPLIT))
}

/// Whether `id` is `float(2^23 k) * 2^-23`, plus `tiny ? -23 : 0` when `w` was scaled.
fn exponent_of(m: Matcher, id: ExprId, k: ExprId, adjustment: Option<ExprId>) -> bool {
    let field = |e: ExprId| {
        let ExprNode::Mul(p, q) = *m.node(e) else {
            return false;
        };
        either(p, q, |converted, c| {
            let ExprNode::ToFloat(bits) = *m.node(converted) else {
                return None;
            };
            let ExprNode::Mul(r, s) = *m.node(bits) else {
                return None;
            };
            let scaled = either(r, s, |same_k, two23| {
                (m.same(same_k, k) && m.is(two23, 1 << 23)).then_some(())
            });
            (scaled.is_some() && m.constant(c)? == Rational::from((1, 1 << 23))).then_some(())
        })
        .is_some()
    };
    let Some(tiny) = adjustment else {
        return field(id);
    };
    let ExprNode::Add(a, b) = *m.node(id) else {
        return false;
    };
    either(a, b, |e, adjust| {
        let ExprNode::Select(condition, minus, zero) = *m.node(adjust) else {
            return None;
        };
        (field(e) && m.same(condition, tiny) && m.is(minus, -23) && m.is(zero, 0)).then_some(())
    })
    .is_some()
}
