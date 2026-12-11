//! The arithmetic idioms of compiled kernels, read as the real operations they compute during
//! execution, over the full arena, by every frontend once it has decoded its typed operands: a
//! symbolic value is a real with no bits, a concrete integer is a bit pattern until an
//! instruction reads it at a type, and floats are exact reals, so each idiom is a fact about
//! IEEE 754 or a compiler's lowering, never about one instruction set. Each takes a select, a
//! bit operation or an exponent in the standard order (`condition ? then : otherwise`) and the
//! float type of the value, and builds the real operation or returns `None`: no reading knows
//! an opcode. The type-directed forms of lowering are [`crate::lowering`], the rewrites of the
//! simplified graph [`crate::symbolic_simplified::rewrite`].

pub mod clamp;
pub mod compare;
pub mod convert;
pub mod encoding;
pub mod exponent;
pub mod float_fields;
pub mod lut;
pub mod select;
pub mod sign;

use crate::symbolic_full::{ExprArena, ExprId, ExprNode, Real, RealRepr, Type};

/// Whether `e` is a float's value rather than a word: a float operation's result or an input.
pub fn is_float_value(arena: &ExprArena, e: ExprId) -> bool {
    matches!(arena.ty(e), Some(Type::Float(_) | Type::Real))
        || matches!(arena.node(e), ExprNode::InputElement { .. })
}

/// Whether two expressions are the same value: one node, or equal constants, input elements
/// or parameters, which separate executions create as separate nodes, or one commutative
/// operation of the same values in either order (two lanes combining a swapped pair).
pub fn same_value(arena: &ExprArena, a: ExprId, b: ExprId) -> bool {
    same_value_within(arena, a, b, COMMUTED_DEPTH)
}

/// How many commutative operations deep `same_value` looks for swapped operands.
const COMMUTED_DEPTH: u32 = 4;

fn same_value_within(arena: &ExprArena, a: ExprId, b: ExprId, depth: u32) -> bool {
    let (a, b) = (arena.value(a), arena.value(b));
    if a == b {
        return true;
    }
    let (a_ty, b_ty) = (arena.ty(a), arena.ty(b));
    let (a, b) = (arena.node(a), arena.node(b));
    let atom = matches!(
        a,
        ExprNode::IntConst(_)
            | ExprNode::RealConst(_)
            | ExprNode::BoolConst(_)
            | ExprNode::InputElement { .. }
            | ExprNode::ParamSymbol(_)
    );
    if atom {
        return a == b;
    }
    let operands = match (a, b) {
        (ExprNode::Add(x, y), ExprNode::Add(u, v))
        | (ExprNode::Mul(x, y), ExprNode::Mul(u, v))
        | (ExprNode::Max(x, y), ExprNode::Max(u, v))
        | (ExprNode::Min(x, y), ExprNode::Min(u, v)) => [*x, *y, *u, *v],
        _ => return false,
    };
    let [x, y, u, v] = operands;
    let same = |p, q| same_value_within(arena, p, q, depth - 1);
    depth > 0 && a_ty == b_ty && ((same(x, u) && same(y, v)) || (same(x, v) && same(y, u)))
}

/// A concrete value as the 32-bit word it is; `None` for a symbolic or wider value.
fn concrete_word(arena: &ExprArena, value: ExprId) -> Option<u32> {
    arena
        .as_int_const(value)
        .and_then(|value| u32::try_from(value).ok())
}

/// The finite real constant `id` holds.
fn real_constant(arena: &ExprArena, id: ExprId) -> Option<Real> {
    match arena.value_node(id) {
        ExprNode::RealConst(real) if matches!(real.repr(), RealRepr::Rational(_)) => {
            Some(real.clone())
        }
        _ => None,
    }
}

/// Whether two operands are one value: the same expression, or the same input modifier of one,
/// as each read of `|v|` builds its own node.
fn same_operand(arena: &ExprArena, a: ExprId, b: ExprId) -> bool {
    a == b
        || match (arena.value_node(a), arena.value_node(b)) {
            (ExprNode::Abs(x), ExprNode::Abs(y)) | (ExprNode::Neg(x), ExprNode::Neg(y)) => x == y,
            _ => false,
        }
}
