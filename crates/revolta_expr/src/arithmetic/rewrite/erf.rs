//! Three approximations of `erf(z)` into the `erf` they approximate, each recognized by its
//! float32 coefficients: libdevice's `erff` (two degree-6 polynomials split at `|z| = 1.003`,
//! the upper one under `1 - 2^p`), OCML's `erff` (split at `|z| = 1`, the upper one under
//! `1 - e^p`) and Abramowitz and Stegun's 7.1.26 (`1 - t P(t) e^{-z^2}`, `t = 1 / (1 + p|z|)`).
//! `z` scaled by `1/sqrt 2` in float32 is read as scaled by its f64.

use rug::Rational;
use revolta_common::commutative::either;

use super::libdevice_tanh::{float, floats};
use super::patterns::{Assume, Matcher};
use crate::{ExprArena, ExprId, ExprNode, Real};

/// libdevice's `erff` coefficients, highest degree first: in `|z|` above `SPLIT`, in `z^2`
/// below.
const UPPER: [(i64, u32); 7] = [
    (2257551, 37),
    (-16081081, 35),
    (11305995, 31),
    (-4604081, 27),
    (5143683, 25),
    (7686591, 23),
    (5270561, 23),
];
const LOWER: [(i64, u32); 7] = [
    (5829813, 36),
    (-440937, 29),
    (5597941, 30),
    (-14425063, 29),
    (15145135, 27),
    (-3155179, 23),
    (8615379, 26),
];
const SPLIT: (i64, u32) = (4206719, 22);

/// OCML's `erff` coefficients, highest degree first: below 1 in `z^2`, above it in `|z|`.
const OCML_LOWER: [(i64, u32); 6] = [
    (-9651681, 34),
    (2638085, 29),
    (-1792311, 26),
    (7569887, 26),
    (-788787, 21),
    (538461, 22),
];
const OCML_UPPER: [(i64, u32); 7] = [
    (9345195, 39),
    (-1626409, 32),
    (16569193, 32),
    (-6491225, 28),
    (3579193, 25),
    (10652413, 24),
    (1079525, 23),
];

/// Abramowitz and Stegun's 7.1.26: `p` and `a5` to `a1`.
const AS_P: f64 = 0.327_591_1;
const AS_COEFFICIENTS: [f64; 5] = [
    1.061_405_429,
    -1.453_152_027,
    1.421_413_741,
    -0.284_496_736,
    0.254_829_592,
];
/// A kernel's float32 rounding of a constant.
const FLOAT32_RELATIVE: f64 = 1e-7;

/// `erf(z)`.
pub(super) struct Erf {
    z: ExprId,
}

impl Erf {
    pub(super) fn build(self, arena: &mut ExprArena) -> ExprId {
        let m = Matcher::new(arena);
        let scaled = match *m.node(self.z) {
            ExprNode::Mul(a, b) => either(a, b, |x, c| {
                let c = m.constant(c)?;
                near(&c, std::f64::consts::FRAC_1_SQRT_2).then_some(x)
            }),
            _ => None,
        };
        let z = match scaled {
            Some(x) => {
                let c = Real::from_f64(std::f64::consts::FRAC_1_SQRT_2).expect("not NaN");
                let c = arena.real(c);
                arena.mul(x, c)
            }
            None => self.z,
        };
        arena.erf(z)
    }
}

fn near(value: &Rational, target: f64) -> bool {
    ((value.to_f64() - target) / target).abs() <= FLOAT32_RELATIVE
}

/// `|z| < SPLIT ? r : copysign(1 - 2^r, z)`, with `r = q(t) * s + s` over the selected
/// coefficients, `t = |z|, s = -|z|` above the split and `t = z^2, s = z` below it.
pub(super) fn libdevice_erf(arena: &ExprArena, id: ExprId) -> Option<Erf> {
    let m = Matcher::new(arena);
    let ExprNode::Select(condition, r, signed) = *m.node(id) else {
        return None;
    };
    let ExprNode::Lt(magnitude, bound) = *m.node(condition) else {
        return None;
    };
    let z = m.abs(magnitude)?;
    if m.constant(bound)? != float(SPLIT) {
        return None;
    }
    let ExprNode::Sub(one, power) = *m.node(m.signed_by(signed, z)?) else {
        return None;
    };
    let ExprNode::Exp(exponent) = *m.node(power) else {
        return None;
    };
    let (scale, same_r) = m.scaled(exponent);
    let ln2 = Rational::from((1 << 23, 12102203));
    if !(m.is(one, 1) && scale == ln2 && m.same(same_r, r)) {
        return None;
    }

    let ExprNode::Add(a, b) = *m.node(r) else {
        return None;
    };
    let (q, s) = either(a, b, |product, s| {
        let ExprNode::Mul(p, q) = *m.node(product) else {
            return None;
        };
        either(p, q, |q, same_s| m.same(same_s, s).then_some((q, s)))
    })?;
    let ExprNode::Select(above, upper_s, lower_s) = *m.node(s) else {
        return None;
    };
    let ExprNode::Ge(same_magnitude, same_bound) = *m.node(above) else {
        return None;
    };
    if !(m.same(same_magnitude, magnitude) && m.constant(same_bound)? == float(SPLIT)) {
        return None;
    }
    let ExprNode::Select(_, upper_t, lower_t) = *m.node(m.negated(upper_s)?) else {
        return None;
    };

    let branch = |holds: bool, t: ExprId, expected: &[(i64, u32)]| {
        let assume = Some(Assume {
            condition: above,
            holds,
        });
        m.horner(q, t, assume) == Some(floats(expected))
    };
    let square = matches!(*m.node(lower_t), ExprNode::Mul(u, v) if m.same(u, z) && m.same(v, z));
    let matches = m.same(upper_t, magnitude)
        && square
        && m.same(lower_s, z)
        && branch(true, upper_t, &UPPER)
        && branch(false, lower_t, &LOWER);
    matches.then_some(Erf { z })
}

/// `copysign(|z| < 1 ? |z| + |z| P(z^2) : 1 - e^{-(|z| + |z| Q(|z|))}, z)`.
pub(super) fn ocml_erf(arena: &ExprArena, id: ExprId) -> Option<Erf> {
    let m = Matcher::new(arena);
    let (z, magnitude) = m.copysign(id)?;
    let split = m.split(magnitude)?;
    if !(split.threshold == 1 && m.abs(split.x).is_some_and(|y| m.same(y, z))) {
        return None;
    }
    let ExprNode::Sub(one, power) = *m.node(split.above) else {
        return None;
    };
    let ExprNode::Exp(exponent) = *m.node(power) else {
        return None;
    };
    let t = split.x;
    let lower = odd_series(&OCML_LOWER, true);
    let upper: Vec<Rational> = odd_series(&OCML_UPPER, false)
        .into_iter()
        .map(|c| -c)
        .collect();
    let matches = m.is(one, 1)
        && m.polynomial(exponent, t, None) == Some(upper)
        && m.polynomial(split.below, t, Some(z)) == Some(lower);
    matches.then_some(Erf { z })
}

/// `t + t P(t^2)` when `squared`, else `t + t P(t)`, lowest degree first.
fn odd_series(coefficients: &[(i64, u32)], squared: bool) -> Vec<Rational> {
    let step = if squared { 2 } else { 1 };
    let mut series = vec![Rational::new(); 2 + step * (coefficients.len() - 1)];
    series[1] += 1;
    for (i, c) in floats(coefficients).into_iter().rev().enumerate() {
        series[1 + step * i] += c;
    }
    series
}

/// `z >= 0 ? m : -m` for `m = 1 - e^{-|z|^2} * t P(t)`, `t = 1 / (1 + p|z|)`.
pub(super) fn abramowitz_stegun_erf(arena: &ExprArena, id: ExprId) -> Option<Erf> {
    let m = Matcher::new(arena);
    let ExprNode::Select(condition, magnitude, negative) = *m.node(id) else {
        return None;
    };
    let ExprNode::Ge(z, zero) = *m.node(condition) else {
        return None;
    };
    if !(m.is(zero, 0) && m.negated(negative).is_some_and(|n| m.same(n, magnitude))) {
        return None;
    }

    let ExprNode::Add(a, b) = *m.node(magnitude) else {
        return None;
    };
    let (gaussian, polynomial) = either(a, b, |product, one| {
        let ExprNode::Mul(p, q) = *m.node(product) else {
            return None;
        };
        m.is(one, 1)
            .then(|| either(p, q, |e, poly| Some((m.negated(e)?, poly))))?
    })?;

    let ExprNode::Exp(exponent) = *m.node(gaussian) else {
        return None;
    };
    let ExprNode::Mul(u, v) = *m.node(exponent) else {
        return None;
    };
    let absolute = either(u, v, |y, negated| {
        let w = m.negated(negated)?;
        (m.same(w, y) && m.abs(y).is_some_and(|x| m.same(x, z))).then_some(y)
    })?;

    let coefficients = (|| {
        let ExprNode::Mul(p, q) = *m.node(polynomial) else {
            return None;
        };
        either(p, q, |t, _| {
            reciprocal_of_affine(m, t, absolute)?;
            m.horner(polynomial, t, None)
        })
    })()?;
    let expected = AS_COEFFICIENTS.iter().map(|&c| Some(c)).chain([None]);
    let matches = coefficients.len() == AS_COEFFICIENTS.len() + 1
        && coefficients.iter().zip(expected).all(|(c, e)| match e {
            Some(e) => near(c, e),
            None => *c == 0,
        });
    matches.then_some(Erf { z })
}

/// `()` when `t` is `1 / (1 + p * y)` for Abramowitz and Stegun's `p`.
fn reciprocal_of_affine(m: Matcher, t: ExprId, y: ExprId) -> Option<()> {
    let ExprNode::Div(one, denominator) = *m.node(t) else {
        return None;
    };
    let ExprNode::Add(a, b) = *m.node(denominator) else {
        return None;
    };
    either(a, b, |product, unit| {
        let ExprNode::Mul(p, q) = *m.node(product) else {
            return None;
        };
        let p = either(p, q, |same_y, c| {
            m.same(same_y, y).then(|| m.constant(c)).flatten()
        })?;
        (m.is(one, 1) && m.is(unit, 1) && near(&p, AS_P)).then_some(())
    })
}
