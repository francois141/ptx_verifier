//! LLVM's denormal guard of an approximate `log`, `ln2 * log2(c ? v * 2^32 : v) + (c ? -32 ln2 :
//! 0)`, into `log(v)`: with f32 denormals kept, `v_log_f32` would flush a tiny input, so below
//! the smallest normal clang scales it by `2^32` (also as `v * s` or `e * s + s` for `v = e + 1`,
//! `s = c ? 2^32 : 1`) and subtracts `32 ln 2` back. Whatever `c` is,
//! the two pieces cancel; `ln 2` is a float32 constant, which lowering's `log2(v) ln 2` reads as
//! the exact `log(v)` too.

use rug::Rational;
use revolta_common::commutative::either;

use super::patterns::Matcher;
use crate::{ExprArena, ExprId, ExprNode};

/// How far a float32 constant may sit from `ln 2` (or `32 ln 2`), relatively.
const RELATIVE_TOLERANCE: f64 = 1e-6;
const SCALE_BITS: u32 = 32;

/// `log(v)`, or `log(e + 1)` for the fused `e * s + s`.
pub(super) enum GuardedLog {
    Of(ExprId),
    OfSuccessor(ExprId),
}

impl GuardedLog {
    pub(super) fn build(self, arena: &mut ExprArena) -> ExprId {
        let v = match self {
            GuardedLog::Of(v) => v,
            GuardedLog::OfSuccessor(e) => {
                let one = arena.int(1);
                arena.add(e, one)
            }
        };
        arena.log(v)
    }
}

/// `id` as `ln2 * (log(w) / ln2) + (c ? -32 ln2 : 0)` with `w = c ? v * 2^32 : v`.
pub(super) fn denormal_log(arena: &ExprArena, id: ExprId) -> Option<GuardedLog> {
    let m = Matcher::new(arena);
    let ExprNode::Add(a, b) = *m.node(id) else {
        return None;
    };
    either(a, b, |scaled_log, correction| {
        let ExprNode::Select(condition, shift, zero) = *m.node(correction) else {
            return None;
        };
        let shifted = m.constant(shift)?;
        if !(m.is(zero, 0) && near(&shifted, -f64::from(SCALE_BITS) * std::f64::consts::LN_2)) {
            return None;
        }
        let w = natural_log(m, scaled_log)?;
        unscaled(m, w, condition)
    })
}

/// `w` as `c ? v * 2^32 : v`, `v * s` or `e * s + s`, with `s = c ? 2^32 : 1`.
fn unscaled(m: Matcher, w: ExprId, condition: ExprId) -> Option<GuardedLog> {
    let is_scale = |s: ExprId| match *m.node(s) {
        ExprNode::Select(c, scale, one) => {
            m.same(c, condition) && m.constant(scale) == Some(scale_factor()) && m.is(one, 1)
        }
        _ => false,
    };
    match *m.node(w) {
        ExprNode::Select(same_condition, scaled, v) => {
            let (scale, same_v) = m.scaled(scaled);
            let matches =
                m.same(same_condition, condition) && scale == scale_factor() && m.same(same_v, v);
            matches.then_some(GuardedLog::Of(v))
        }
        ExprNode::Mul(a, b) => either(a, b, |v, s| is_scale(s).then_some(GuardedLog::Of(v))),
        ExprNode::Add(a, b) => either(a, b, |product, s| {
            let ExprNode::Mul(p, q) = *m.node(product) else {
                return None;
            };
            let e = either(p, q, |e, same_s| m.same(same_s, s).then_some(e))?;
            is_scale(s).then_some(GuardedLog::OfSuccessor(e))
        }),
        _ => None,
    }
}

fn scale_factor() -> Rational {
    Rational::from(1) << SCALE_BITS
}

/// `w` of `ln2 * (log(w) / ln2)`, both `ln 2`s float32 constants.
fn natural_log(m: Matcher, id: ExprId) -> Option<ExprId> {
    let ExprNode::Mul(a, b) = *m.node(id) else {
        return None;
    };
    either(a, b, |ln2, quotient| {
        let ExprNode::Div(log, divisor) = *m.node(quotient) else {
            return None;
        };
        let ExprNode::Log(w) = *m.node(log) else {
            return None;
        };
        let ln2s = [m.constant(ln2)?, m.constant(divisor)?];
        ln2s.iter()
            .all(|c| near(c, std::f64::consts::LN_2))
            .then_some(w)
    })
}

fn near(value: &Rational, target: f64) -> bool {
    ((value.to_f64() - target) / target).abs() <= RELATIVE_TOLERANCE
}
