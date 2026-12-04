//! An instruction's output clamp, exact over the reals: `.relu` is `max(x, 0)` and `.sat` is
//! `min(max(x, 0), 1)` (the ISAs' NaN flushing is out of the model). One form, so a reading
//! of a saturated value (libdevice's `expf`) matches what every frontend builds.

use crate::symbolic_full::{ExprArena, ExprId, ExprNode, Real, Type};

/// `max(x, 0)`.
pub fn relu(arena: &mut ExprArena, ty: Type, x: ExprId) -> ExprId {
    let zero = arena.real(Real::zero());
    arena.max(ty, x, zero)
}

/// `min(max(x, 0), 1)`.
pub fn saturate(arena: &mut ExprArena, ty: Type, x: ExprId) -> ExprId {
    let floored = relu(arena, ty, x);
    let one = arena.real(Real::one());
    arena.min(ty, floored, one)
}

/// Whether `e` is `min(max(x, 0), 1)`, a saturated value.
pub fn is_saturated(arena: &ExprArena, e: ExprId) -> bool {
    let is = |e: ExprId, c: f64| arena.as_f64(e) == Some(c);
    let ExprNode::Min(p, q) = *arena.node(e) else {
        return false;
    };
    let low = match (is(p, 1.0), is(q, 1.0)) {
        (true, _) => q,
        (_, true) => p,
        _ => return false,
    };
    matches!(*arena.node(low), ExprNode::Max(a, b) if is(a, 0.0) || is(b, 0.0))
}
