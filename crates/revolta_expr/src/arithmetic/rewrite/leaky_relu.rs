//! PyTorch's LeakyReLU (`torch.nn.LeakyReLU`), `max(x, 0) + negative_slope * min(x, 0)`, from
//! the select `x > 0 ? x : x * negative_slope` its kernel writes, or the multiplier `x * (x > 0 ?
//! 1 : negative_slope)` clang selects instead (CK's `LeakyRelu`). Both pieces are 0 at 0, so the
//! two forms agree for every slope.

use rug::Rational;
use revolta_common::commutative::either;

use super::node::scaled_node;
use super::patterns::Matcher;
use crate::{ExprArena, ExprId, ExprNode};

/// `max(x, 0) + slope * min(x, 0)`.
pub(super) struct LeakyRelu {
    x: ExprId,
    slope: Rational,
}

/// `id` as LeakyReLU's select: `x` above 0, a constant multiple of `x` below.
pub(super) fn leaky_relu(arena: &ExprArena, id: ExprId) -> Option<LeakyRelu> {
    let m = Matcher::new(arena);
    selected(m, id).or_else(|| selected_multiplier(m, id))
}

fn selected(m: Matcher, id: ExprId) -> Option<LeakyRelu> {
    let split = m.split(id)?;
    if split.threshold != 0 || !m.same(split.above, split.x) {
        return None;
    }

    let below = m.monomial(split.below, split.x)?;
    (below.degree == 1).then_some(LeakyRelu {
        x: split.x,
        slope: below.coefficient,
    })
}

/// `id` as `x * (x > 0 ? 1 : slope)`.
fn selected_multiplier(m: Matcher, id: ExprId) -> Option<LeakyRelu> {
    let ExprNode::Mul(a, b) = *m.node(id) else {
        return None;
    };
    either(a, b, |x, multiplier| {
        let split = m.split(multiplier)?;
        let slope = m.constant(split.below)?;
        let matches = split.threshold == 0 && m.is(split.above, 1) && m.same(split.x, x);
        matches.then_some(LeakyRelu { x, slope })
    })
}

impl LeakyRelu {
    pub(super) fn build(self, arena: &mut ExprArena) -> ExprId {
        let zero = arena.int(0);
        let positive = arena.max(self.x, zero);
        let negative = arena.min(self.x, zero);
        let negative = scaled_node(arena, &self.slope, negative);
        arena.add(positive, negative)
    }
}
