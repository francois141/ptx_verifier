//! Typed expression identities for duplicate lanes of one global store.

use std::collections::HashMap;
use std::mem::{Discriminant, discriminant};

use volta_expr::symbolic_full::{ExprArena, ExprId, ExprNode, Real, StringId, SymbolId, Type};
use volta_graph::StoredValue;

#[derive(PartialEq, Eq, Hash)]
enum Payload {
    None,
    Integer(i64),
    Real(Real),
    Boolean(bool),
    Symbol(SymbolId),
    Parameter(String),
    Input(StringId, u64),
    Array(StringId),
    Selector(u16),
    Unknown(ExprId),
}

#[derive(PartialEq, Eq, Hash)]
struct Key {
    kind: Discriminant<ExprNode>,
    ty: Option<Type>,
    payload: Payload,
    children: Vec<usize>,
}

/// Shared only by the lanes and words of one issued store in one workgroup.
#[derive(Default)]
pub(super) struct StoreValues {
    classes: HashMap<ExprId, usize>,
    keys: HashMap<Key, usize>,
}

impl StoreValues {
    pub(super) fn same(&mut self, arena: &ExprArena, a: StoredValue, b: StoredValue) -> bool {
        match (a, b) {
            (StoredValue::Scalar(a), StoredValue::Scalar(b)) => {
                self.class(arena, a) == self.class(arena, b)
            }
            (StoredValue::Pair(a, b), StoredValue::Pair(c, d)) => {
                self.class(arena, a) == self.class(arena, c)
                    && self.class(arena, b) == self.class(arena, d)
            }
            _ => false,
        }
    }

    fn class(&mut self, arena: &ExprArena, root: ExprId) -> usize {
        if let Some(&class) = self.classes.get(&root) {
            return class;
        }
        let mut stack = vec![(root, false)];
        while let Some((id, children_ready)) = stack.pop() {
            if self.classes.contains_key(&id) {
                continue;
            }
            let value = arena.value(id);
            if value != id {
                if let Some(&class) = self.classes.get(&value) {
                    self.classes.insert(id, class);
                } else {
                    stack.push((id, false));
                    stack.push((value, false));
                }
                continue;
            }
            let node = arena.node(id);
            if !children_ready {
                stack.push((id, true));
                node.for_each_child(|child| {
                    if !self.classes.contains_key(&child) {
                        stack.push((child, false));
                    }
                });
                continue;
            }
            let mut children = Vec::new();
            node.for_each_child(|child| children.push(self.classes[&child]));
            if matches!(
                node,
                ExprNode::Add(..) | ExprNode::Mul(..) | ExprNode::Max(..) | ExprNode::Min(..)
            ) {
                children.sort_unstable();
            }
            let key = Key {
                kind: discriminant(node),
                ty: arena.ty(id),
                payload: payload(arena, id),
                children,
            };
            let next = self.keys.len();
            let class = *self.keys.entry(key).or_insert(next);
            self.classes.insert(id, class);
        }
        self.classes[&root]
    }
}

fn payload(arena: &ExprArena, id: ExprId) -> Payload {
    use ExprNode::*;
    match arena.node(id) {
        IntConst(value) => Payload::Integer(*value),
        RealConst(value) => Payload::Real(value.clone()),
        BoolConst(value) => Payload::Boolean(*value),
        Symbol(symbol) => Payload::Symbol(*symbol),
        ParamSymbol(name) => Payload::Parameter(arena.string(*name).to_owned()),
        InputElement { array, index } => Payload::Input(*array, *index),
        SymbolicRead { array, index: _ } => Payload::Array(*array),
        Prmt {
            a: _,
            b: _,
            selector,
        } => Payload::Selector(selector.0),
        Undefined | Discarded => Payload::Unknown(id),
        Add(_, _)
        | Sub(_, _)
        | Mul(_, _)
        | Div(_, _)
        | Rem(_, _)
        | Neg(_)
        | Exp(_)
        | Exp2(_)
        | Log(_)
        | Log2(_)
        | Sqrt(_)
        | Rcp(_)
        | Erf(_)
        | Gelu(_)
        | Tanh(_)
        | Rsqrt(_)
        | Sigmoid(_)
        | Max(_, _)
        | Min(_, _)
        | Median3(_, _, _)
        | Abs(_)
        | Sign(_)
        | RoundEven(_)
        | Trunc(_)
        | Floor(_)
        | BitAnd(_, _)
        | BitOr(_, _)
        | BitXor(_, _)
        | BitNot(_)
        | Popc(_)
        | Shl(_, _)
        | Shr(_, _)
        | LShr(_, _)
        | Eq(_, _)
        | Ne(_, _)
        | Lt(_, _)
        | Le(_, _)
        | Gt(_, _)
        | Ge(_, _)
        | And(_, _)
        | Or(_, _)
        | Not(_)
        | Select(_, _, _)
        | Copysign(_, _)
        | ToFloat(_)
        | Fma(_, _, _) => Payload::None,
    }
}
