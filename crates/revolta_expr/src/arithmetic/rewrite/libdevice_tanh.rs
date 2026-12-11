//! libdevice's `tanhf` into the `tanh` it approximates: below `|x| = 0.6` the odd polynomial
//! `x + x^3 P(x^2)`, above it `1 - 2 / (e^{2|x|} + 1)` with `x`'s sign, and 1 past `|x| = 9.01`.
//! The rewrite recognizes it by its float32 coefficients and thresholds, exactly.

use rug::Rational;
use revolta_common::commutative::either;

use super::patterns::Matcher;
use crate::{ExprArena, ExprId, ExprNode};

/// `P`'s coefficients, highest degree first, as float32 values `(numerator, log2 denominator)`.
const SMALL: [(i64, u32); 4] = [
    (4225089, 28),
    (-7020119, 27),
    (8935745, 26),
    (-11184621, 25),
];
const SMALL_BELOW: (i64, u32) = (5033165, 23);
const SATURATES_FROM: (i64, u32) = (2362157, 18);

pub(super) fn float(value: (i64, u32)) -> Rational {
    Rational::from((value.0, 1)) >> value.1
}

pub(super) fn floats(values: &[(i64, u32)]) -> Vec<Rational> {
    values.iter().copied().map(float).collect()
}

/// `tanh(x)`, as the `(e^{2x} - 1) / (e^{2x} + 1)` lowering writes.
pub(super) struct Tanh {
    pub(super) x: ExprId,
}

impl Tanh {
    pub(super) fn build(self, arena: &mut ExprArena) -> ExprId {
        let two = arena.int(2);
        let one = arena.int(1);
        let two_x = arena.mul(self.x, two);
        let e2x = arena.exp(two_x);
        let numerator = arena.sub(e2x, one);
        let denominator = arena.add(e2x, one);
        arena.div(numerator, denominator)
    }
}

/// `|x| < 0.6 ? x + x^3 P(x^2) : copysign(|x| >= 9.01 ? 1 : 1 - 2 / (e^{2|x|} + 1), x)`.
pub(super) fn libdevice_tanh(arena: &ExprArena, id: ExprId) -> Option<Tanh> {
    let m = Matcher::new(arena);
    let ExprNode::Select(condition, small, large) = *m.node(id) else {
        return None;
    };
    let ExprNode::Lt(magnitude, bound) = *m.node(condition) else {
        return None;
    };
    let x = m.abs(magnitude)?;
    let matches = m.constant(bound)? == float(SMALL_BELOW)
        && odd_polynomial(m, small, x)
        && saturated(m, m.signed_by(large, x)?, x);
    matches.then_some(Tanh { x })
}

/// Whether `id` is `x + x * (P(x^2) * x^2)`.
fn odd_polynomial(m: Matcher, id: ExprId, x: ExprId) -> bool {
    let ExprNode::Add(a, b) = *m.node(id) else {
        return false;
    };
    either(a, b, |product, same_x| {
        let ExprNode::Mul(p, q) = *m.node(product) else {
            return None;
        };
        let cubic = either(p, q, |cubic, same| m.same(same, x).then_some(cubic))?;
        let ExprNode::Mul(r, s) = *m.node(cubic) else {
            return None;
        };
        let square = either(r, s, |square, _| {
            let ExprNode::Mul(u, v) = *m.node(square) else {
                return None;
            };
            (m.same(u, x) && m.same(v, x)).then_some(square)
        })?;
        let coefficients = m.horner(cubic, square, None)?;
        let mut expected = floats(&SMALL);
        expected.push(Rational::new());
        (m.same(same_x, x) && coefficients == expected).then_some(())
    })
    .is_some()
}

/// Whether `id` is `|x| >= 9.01 ? 1 : 1 - 2 / (e^{2|x|} + 1)`, the latter as `(1 / (e + 1)) *
/// -2 + 1`.
fn saturated(m: Matcher, id: ExprId, x: ExprId) -> bool {
    let ExprNode::Select(condition, one, below) = *m.node(id) else {
        return false;
    };
    let ExprNode::Ge(magnitude, bound) = *m.node(condition) else {
        return false;
    };
    let is_magnitude = |e: ExprId| m.abs(e).is_some_and(|y| m.same(y, x));
    if !(is_magnitude(magnitude)
        && m.constant(bound) == Some(float(SATURATES_FROM))
        && m.is(one, 1))
    {
        return false;
    }
    complement_ratio(m, below, x)
}

/// Whether `id` is `1 - 2 / (e^{2|x|} + 1)`, as `(1 / (e + 1)) * -2 + 1`.
pub(super) fn complement_ratio(m: Matcher, id: ExprId, x: ExprId) -> bool {
    let is_magnitude = |e: ExprId| m.abs(e).is_some_and(|y| m.same(y, x));
    let found = (|| {
        let ExprNode::Add(a, b) = *m.node(id) else {
            return None;
        };
        either(a, b, |scaled, one| {
            let ExprNode::Mul(p, q) = *m.node(scaled) else {
                return None;
            };
            let reciprocal = either(p, q, |r, c| m.is(c, -2).then_some(r))?;
            let ExprNode::Div(numerator, denominator) = *m.node(reciprocal) else {
                return None;
            };
            let ExprNode::Add(d, f) = *m.node(denominator) else {
                return None;
            };
            let exponent = either(d, f, |e, unit| match *m.node(e) {
                ExprNode::Exp(exponent) if m.is(unit, 1) => Some(exponent),
                _ => None,
            })?;
            let (scale, rest) = m.scaled(exponent);
            let shape = m.is(one, 1) && m.is(numerator, 1);
            (shape && scale == 2 && is_magnitude(rest)).then_some(())
        })
    })();
    found.is_some()
}
