//! Lowering from the full language to `symbolic_simplified`: every node rebuilt with the
//! simplified constructors, which fold constants exactly, in the forms
//! [`crate::arithmetic::lowering`] writes each operation in.

use std::collections::HashMap;
use std::fmt;

use id_collections::{Count, IdVec};

use crate::arithmetic::lowering::{is_word32, lower_operation, standard_form};
use crate::outputs::{FullOutputs, SymbolicOutputs};
use crate::symbolic_full as full;
use crate::symbolic_simplified as simplified;

/// Why outputs cannot be lowered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LowerError {
    /// A bitwise operation that stays bitwise, and so opaque to the decision procedure, of a
    /// type other than a 32-bit word: one opaque atom denotes one function only at one width.
    BitwiseWidth {
        operation: &'static str,
        ty: full::Type,
    },
}

impl fmt::Display for LowerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LowerError::BitwiseWidth { operation, ty } => write!(
                f,
                "the bitwise operation {operation} has type {ty:?}, but only 32-bit words are \
                 supported"
            ),
        }
    }
}

impl std::error::Error for LowerError {}

/// How lowering reads the base-2 operations kernels use for `exp` and `log`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Lowering {
    /// `2^(v * log2(e))` and `log2(v) * ln 2`, with float32 constants, as the exact `exp(v)` and
    /// `log(v)` they approximate, and `ln 2` as the reciprocal of float32's `log2(e)`: what the
    /// decision procedure needs to see a compiler's `exp` as a spec's.
    #[default]
    Folded,
    /// `2^a` as `exp(a * log 2)` and `log2(a)` as `log(a) / log 2` with the real `log 2`, and no
    /// constant read as another: the kernel's arithmetic over the reals, for a Lean claim.
    Exact,
}

/// `outputs` in the simplified language: the nodes reachable from an output, lowered
/// children first, each node the full arena already evaluated taking its value's lowering.
/// Each machine symbol becomes a fresh simplified one and each input array keeps one string.
pub fn lower(outputs: &FullOutputs) -> Result<SymbolicOutputs, LowerError> {
    lower_as(outputs, Lowering::Folded)
}

/// [`lower`] under `lowering`.
pub fn lower_as(outputs: &FullOutputs, lowering: Lowering) -> Result<SymbolicOutputs, LowerError> {
    let source = &outputs.arena;
    let reachable = reachable(outputs);
    let mut target = simplified::ExprArena::new();
    let mut atoms = Atoms::default();
    let mut lowered: IdVec<full::ExprId, Option<simplified::ExprId>> =
        IdVec::from_count_with(reachable.count(), |_| None);

    for id in reachable.count() {
        if !reachable[id] {
            continue;
        }
        let value = source.value(id);
        if value != id {
            lowered[id] = lowered[value];
            continue;
        }
        let node = source.node(id);
        let lowered_id = match atoms.lower(&mut target, id, source) {
            Some(atom) => atom,
            None => {
                let child = |c: full::ExprId| lowered[c].expect("children precede their parents");
                let ty = source.ty(id).expect("an operation has a type");
                let lowered = standard_form(source, id, &mut target, child).unwrap_or_else(|| {
                    lower_operation(&mut target, node, ty, child, &source.strings, lowering)
                        .expect("a node is an atom or an operation")
                });
                if let Some(operation) = bitwise_operation(target.node(lowered))
                    && !is_word32(ty)
                {
                    return Err(LowerError::BitwiseWidth { operation, ty });
                }
                lowered
            }
        };
        lowered[id] = Some(lowered_id);
    }

    let lowered_root = |root: full::ExprId| lowered[root].expect("every root is reachable");
    let mut lowered_outputs = Vec::with_capacity(outputs.outputs.len());
    for (array, elements) in &outputs.outputs {
        let roots = elements
            .iter()
            .map(|&(index, root)| (index, lowered_root(root)))
            .collect();
        lowered_outputs.push((array.clone(), roots));
    }

    Ok(SymbolicOutputs {
        arena: target,
        outputs: lowered_outputs,
    })
}

/// The name of `node`'s operation when the decision procedure keeps it opaque as a word
/// operation.
fn bitwise_operation(node: &simplified::ExprNode) -> Option<&'static str> {
    use simplified::ExprNode::*;
    Some(match node {
        BitAnd(..) => "and",
        BitOr(..) => "or",
        BitXor(..) => "xor",
        BitNot(_) => "not",
        Shl(..) => "shl",
        Shr(..) => "shr",
        LShr(..) => "lshr",
        Popc(_) => "popc",
        _ => return None,
    })
}

/// Which nodes an output reaches through values, in one descending sweep: a node's children
/// and its value precede it.
fn reachable(outputs: &FullOutputs) -> IdVec<full::ExprId, bool> {
    let count = u32::try_from(outputs.arena.node_count()).expect("an arena's ids are u32");
    let mut reachable = IdVec::from_count_with(Count::from_value(count), |_| false);
    for &(_, root) in outputs.outputs.iter().flat_map(|(_, elements)| elements) {
        reachable[root] = true;
    }
    for id in reachable.count().into_iter().rev() {
        if !reachable[id] {
            continue;
        }
        let value = outputs.arena.value(id);
        if value == id {
            outputs
                .arena
                .node(id)
                .for_each_child(|c| reachable[c] = true);
        } else {
            reachable[value] = true;
        }
    }
    reachable
}

/// The simplified counterparts of the strings and machine symbols lowered so far.
#[derive(Default)]
struct Atoms {
    strings: HashMap<full::StringId, simplified::StringId>,
    symbols: HashMap<full::SymbolId, simplified::SymbolId>,
}

impl Atoms {
    /// An atom's simplified node; `None` for an operation.
    fn lower(
        &mut self,
        target: &mut simplified::ExprArena,
        id: full::ExprId,
        source: &full::ExprArena,
    ) -> Option<simplified::ExprId> {
        let mut string = |target: &mut simplified::ExprArena, sid: full::StringId| {
            *self
                .strings
                .entry(sid)
                .or_insert_with(|| target.intern_string(source.string(sid)))
        };
        Some(match source.node(id) {
            full::ExprNode::IntConst(v) => target.int(*v),
            full::ExprNode::RealConst(_) => {
                let real = source
                    .lowered_real(id)
                    .expect("a real constant has its counterpart");
                target.real(real.clone())
            }
            full::ExprNode::BoolConst(v) => target.bool_val(*v),
            full::ExprNode::Symbol(sym) => {
                let sym = *self
                    .symbols
                    .entry(*sym)
                    .or_insert_with(simplified::SymbolId::fresh);
                target.push(simplified::ExprNode::Symbol(sym))
            }
            full::ExprNode::ParamSymbol(sid) => {
                let sid = string(target, *sid);
                target.push(simplified::ExprNode::ParamSymbol(sid))
            }
            full::ExprNode::InputElement { array, index } => {
                let array = string(target, *array);
                target.input_element(array, *index)
            }
            full::ExprNode::Discarded => target.discarded(),
            full::ExprNode::Undefined => target.undefined(),
            _ => return None,
        })
    }
}

/// A full constant as a simplified one.
pub(crate) fn lower_real(real: &full::Real) -> simplified::Real {
    match real.repr() {
        full::RealRepr::NegInf => simplified::Real::from_f64(f64::NEG_INFINITY),
        full::RealRepr::PosInf => simplified::Real::from_f64(f64::INFINITY),
        full::RealRepr::Rational(q) => Ok(simplified::Real::from_rational(q.clone())),
    }
    .expect("an infinity is not a NaN")
}

/// A simplified constant, the result of a fold, as a full one.
pub(crate) fn raise_real(real: &simplified::Real) -> full::Real {
    match real.repr() {
        simplified::RealRepr::NegInf => full::Real::from_f64(f64::NEG_INFINITY),
        simplified::RealRepr::PosInf => full::Real::from_f64(f64::INFINITY),
        simplified::RealRepr::Rational(q) => Ok(full::Real::from_rational(q.clone())),
    }
    .expect("an infinity is not a NaN")
}
