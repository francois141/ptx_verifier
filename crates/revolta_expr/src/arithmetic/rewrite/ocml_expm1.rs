//! OCML's `expm1f` (ROCm device libraries, `expm1F.cl`) into the `exp(x) - 1` it approximates:
//! `n = rint(x log2 e)`, `t = x - n ln2_hi + n ln2_lo`, `z = 2^n (t + t^2 P(t)) + (2^n - 1)`, its
//! `n` clamped to 127 and `z` doubled at 128, and -1 below -17. The rewrite recognizes it by its
//! float32 coefficients and constants, exactly.

use rug::Rational;
use revolta_common::commutative::either;

use super::libdevice_tanh::{float, floats};
use super::patterns::Matcher;
use crate::{ExprArena, ExprId, ExprNode};

/// `P`'s coefficients, highest degree first.
const POLYNOMIAL: [(i64, u32); 6] = [
    (13710257, 36),
    (46743, 25),
    (8947705, 30),
    (11184769, 28),
    (11184811, 26),
    (1, 1),
];
const LOG2E: (i64, u32) = (12102203, 23);
const LN2_HI: (i64, u32) = (1453635, 21);
const LN2_LO: (i64, u32) = (1072225, 49);
const SATURATES_BELOW: i64 = -17;
const CLAMPED_EXPONENT: i64 = 128;

/// `exp(x) - 1`.
pub(super) struct Expm1 {
    x: ExprId,
}

impl Expm1 {
    pub(super) fn build(self, arena: &mut ExprArena) -> ExprId {
        let exp = arena.exp(self.x);
        let one = arena.int(1);
        arena.sub(exp, one)
    }
}

/// `x < -17 ? -1 : (n == 128 ? 2z : z)`.
pub(super) fn ocml_expm1(arena: &ExprArena, id: ExprId) -> Option<Expm1> {
    let m = Matcher::new(arena);
    let split = m.split(id)?;
    if split.threshold != SATURATES_BELOW || !m.is(split.below, -1) {
        return None;
    }
    let x = split.x;
    let z = undoubled(m, split.above);
    let (power, series) = scaled_series(m, z)?;
    let n = power_exponent(m, power)?;
    let ExprNode::RoundEven(product) = *m.node(n) else {
        return None;
    };
    let (scale, same_x) = m.scaled(product);
    if !(scale == float(LOG2E) && m.same(same_x, x)) {
        return None;
    }
    let t = reduced_argument(m, series, x, n)?;
    (m.polynomial(series, t, None) == Some(expected_series())).then_some(Expm1 { x })
}

/// `z` of `n == 128 ? 2z : z`, else `id` itself.
fn undoubled(m: Matcher, id: ExprId) -> ExprId {
    let ExprNode::Select(condition, doubled, z) = *m.node(id) else {
        return id;
    };
    let clamped = match *m.node(condition) {
        ExprNode::Eq(a, b) => m.is(a, CLAMPED_EXPONENT) || m.is(b, CLAMPED_EXPONENT),
        _ => false,
    };
    let (scale, rest) = m.scaled(doubled);
    if clamped && scale == 2 && m.same(rest, z) {
        z
    } else {
        id
    }
}

/// `(s, p)` of `s * p + (s - 1)` for an exponential `s`.
fn scaled_series(m: Matcher, id: ExprId) -> Option<(ExprId, ExprId)> {
    let ExprNode::Add(a, b) = *m.node(id) else {
        return None;
    };
    either(a, b, |product, offset| {
        let ExprNode::Mul(u, v) = *m.node(product) else {
            return None;
        };
        let (s, p) = either(u, v, |s, p| {
            matches!(m.node(s), ExprNode::Exp(_)).then_some((s, p))
        })?;
        (m.offset(offset, s)? == -1).then_some((s, p))
    })
}

/// `n` of `2^e`, lowering's `exp(e / f32(log2 e))`, with `e` the clamped `n == 128 ? 127 : n` or
/// `n` itself.
fn power_exponent(m: Matcher, power: ExprId) -> Option<ExprId> {
    let ExprNode::Exp(argument) = *m.node(power) else {
        return None;
    };
    let (scale, e) = m.scaled(argument);
    if scale != Rational::from(1) / float(LOG2E) {
        return None;
    }
    let ExprNode::Select(condition, clamped, n) = *m.node(e) else {
        return Some(e);
    };
    let ExprNode::Eq(a, b) = *m.node(condition) else {
        return None;
    };
    let compared = either(a, b, |n, c| m.is(c, CLAMPED_EXPONENT).then_some(n))?;
    (m.is(clamped, CLAMPED_EXPONENT - 1) && m.same(compared, n)).then_some(n)
}

/// The term `t = x - n (ln2_hi - ln2_lo)` of `series`, `t + t^2 P(t)`.
fn reduced_argument(m: Matcher, series: ExprId, x: ExprId, n: ExprId) -> Option<ExprId> {
    let ExprNode::Add(a, b) = *m.node(series) else {
        return None;
    };
    let expected = vec![Rational::from(1), float(LN2_LO) - float(LN2_HI)];
    either(a, b, |_, t| {
        let (coefficients, constant) = m.linear(t, &[x, n])?;
        (coefficients == expected && constant == 0).then_some(t)
    })
}

/// `t + t^2 P(t)`, lowest degree first.
fn expected_series() -> Vec<Rational> {
    let mut series = vec![Rational::new(), Rational::from(1)];
    series.extend(floats(&POLYNOMIAL).into_iter().rev());
    series
}
