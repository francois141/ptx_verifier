//! OCML's `tanhf` (ROCm device libraries, `tanhF.cl`) into the `tanh` it approximates: below
//! `|x| = 0.625` the odd polynomial `|x| + |x|^3 P(x^2)`, above it `1 - 2 / (e^{2|x|} + 1)`, with
//! `x`'s sign. The rewrite recognizes it by its float32 coefficients and threshold, exactly.

use rug::Rational;

use super::libdevice_tanh::{Tanh, complement_ratio, float, floats};
use super::patterns::Matcher;
use crate::{ExprArena, ExprId};

/// `P`'s coefficients, highest degree first.
const SMALL: [(i64, u32); 5] = [
    (-12240701, 31),
    (11077833, 29),
    (-7212583, 27),
    (4473281, 25),
    (-11184793, 25),
];
const SMALL_BELOW: (i64, u32) = (5, 3);

/// `copysign(|x| < 0.625 ? |x| + |x|^3 P(x^2) : 1 - 2 / (e^{2|x|} + 1), x)`.
pub(super) fn ocml_tanh(arena: &ExprArena, id: ExprId) -> Option<Tanh> {
    let m = Matcher::new(arena);
    let (x, magnitude) = m.copysign(id)?;
    let split = m.split(magnitude)?;
    let is_magnitude = m.abs(split.x).is_some_and(|y| m.same(y, x));
    let matches = is_magnitude
        && split.threshold == float(SMALL_BELOW)
        && complement_ratio(m, split.above, x)
        && m.polynomial(split.below, split.x, Some(x)) == Some(odd_series());
    matches.then_some(Tanh { x })
}

/// `t + t^3 P(t^2)`, lowest degree first.
fn odd_series() -> Vec<Rational> {
    let mut series = vec![Rational::new(), Rational::from(1)];
    for c in floats(&SMALL).into_iter().rev() {
        series.extend([Rational::new(), c]);
    }
    series
}
