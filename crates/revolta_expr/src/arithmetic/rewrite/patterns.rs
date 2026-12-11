//! Matchers of general expression shapes a rewrite recognizes: constants, structural
//! equality, halving and constant scaling, monomials and cubics, the `tanh` form the analyses
//! build, and the selects piecewise activations compile to.

use std::collections::{HashMap, HashSet};

use rug::Rational;
use revolta_common::commutative::either;
use revolta_common::monomial::Monomial;

use crate::{ExprArena, ExprId, ExprNode, RealRepr};

/// A select on `x` against a constant `threshold`: `above` where `x` is above it, `below` where
/// it is below. The comparison's strictness is dropped, so a rewrite of one must check that its
/// two pieces agree at `threshold`.
pub(super) struct Split {
    pub(super) x: ExprId,
    pub(super) threshold: Rational,
    pub(super) above: ExprId,
    pub(super) below: ExprId,
}

/// A select condition a matcher takes to hold, or not.
#[derive(Clone, Copy)]
pub(super) struct Assume {
    pub(super) condition: ExprId,
    pub(super) holds: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Matcher<'a> {
    arena: &'a ExprArena,
}

impl<'a> Matcher<'a> {
    pub(super) fn new(arena: &'a ExprArena) -> Self {
        Self { arena }
    }

    pub(super) fn node(self, id: ExprId) -> &'a ExprNode {
        self.arena.node(id)
    }

    /// The exponent `2w` of `tanh(w) = (e^{2w} - 1) / (e^{2w} + 1)`.
    pub(super) fn tanh(self, id: ExprId) -> Option<ExprId> {
        let ExprNode::Div(num, den) = *self.node(id) else {
            return None;
        };

        let (&ExprNode::Sub(e, one), &ExprNode::Add(a, b)) = (self.node(num), self.node(den))
        else {
            return None;
        };

        let ExprNode::Exp(exponent) = *self.node(e) else {
            return None;
        };

        let e_plus_one = |f: ExprId, one: ExprId| self.same(f, e) && self.is(one, 1);
        (self.is(one, 1) && (e_plus_one(a, b) || e_plus_one(b, a))).then_some(exponent)
    }

    /// `x` of `x * 0.5`.
    pub(super) fn halved(self, id: ExprId) -> Option<ExprId> {
        let ExprNode::Mul(a, b) = *self.node(id) else {
            return None;
        };

        either(a, b, |x, half| self.is(half, (1, 2)).then_some(x))
    }

    /// `id` as `s * rest`, `s` the product of the constant factors atop its `mul` chain, a
    /// doubling `y + y` (how LLVM writes `2 * y`) counting 2.
    pub(super) fn scaled(self, mut id: ExprId) -> (Rational, ExprId) {
        let mut scale = Rational::from(1);

        loop {
            match *self.node(id) {
                ExprNode::Mul(a, b) => {
                    let Some((c, rest)) = either(a, b, |c, rest| Some((self.constant(c)?, rest)))
                    else {
                        break;
                    };
                    scale *= c;
                    id = rest;
                }
                ExprNode::Add(a, b) if self.same(a, b) => {
                    scale *= 2;
                    id = a;
                }
                _ => break,
            }
        }

        (scale, id)
    }

    /// `(c, k)` of `c * (x + k*x^3)`: an `add` of `x` and `k*x^3` (`c` is 1), or the product
    /// `x * (c + c*k*x^2)` CUTLASS and CK write.
    pub(super) fn cubic(self, id: ExprId, x: ExprId) -> Option<(Rational, Rational)> {
        match *self.node(id) {
            ExprNode::Add(a, b) => {
                let cube = either(a, b, |linear, cube| {
                    self.monomial(cube, x).filter(|_| self.same(linear, x))
                })?;
                (cube.degree == 3).then(|| (Rational::from(1), cube.coefficient))
            }
            ExprNode::Mul(a, b) => {
                let quadratic = either(a, b, |same_x, poly| self.same(same_x, x).then_some(poly))?;
                let ExprNode::Add(p, q) = *self.node(quadratic) else {
                    return None;
                };
                let (c, square) = either(p, q, |c, square| {
                    Some((self.constant(c)?, self.monomial(square, x)?))
                })?;
                (square.degree == 2 && c != 0).then(|| (c.clone(), square.coefficient / c))
            }
            _ => None,
        }
    }

    /// `id` as a product of constants and copies of `x`, in any association.
    pub(super) fn monomial(self, id: ExprId, x: ExprId) -> Option<Monomial<Rational>> {
        if self.same(id, x) {
            return Some(Monomial {
                coefficient: Rational::from(1),
                degree: 1,
            });
        }

        match *self.node(id) {
            ExprNode::Mul(a, b) => Some(self.monomial(a, x)? * self.monomial(b, x)?),
            _ => Some(Monomial {
                coefficient: self.constant(id)?,
                degree: 0,
            }),
        }
    }

    /// Whether `a` and `b` are one expression, shared or built twice: a spec's unfolding shares
    /// no node, so its `tanh` holds two equal exponentials and each `x` is a node of its own.
    /// Iterative, and each pair compared once, so deep or shared operands cost their size.
    pub(super) fn same(self, a: ExprId, b: ExprId) -> bool {
        let mut pending = vec![(a, b)];
        let mut compared = HashSet::new();

        while let Some((a, b)) = pending.pop() {
            if a == b || !compared.insert((a, b)) {
                continue;
            }

            let (na, nb) = (self.node(a), self.node(b));
            let shape = |node: &ExprNode| node.map_children(|_| a);
            if shape(na) != shape(nb) {
                return false;
            }

            pending.extend(children(na).into_iter().zip(children(nb)));
        }

        true
    }

    /// `id` as a select on one expression against a constant.
    pub(super) fn split(self, id: ExprId) -> Option<Split> {
        let ExprNode::Select(condition, then, otherwise) = *self.node(id) else {
            return None;
        };

        let (less, a, b) = match *self.node(condition) {
            ExprNode::Lt(a, b) | ExprNode::Le(a, b) => (true, a, b),
            ExprNode::Gt(a, b) | ExprNode::Ge(a, b) => (false, a, b),
            _ => return None,
        };

        let (x, threshold, holds_above) = match (self.constant(a), self.constant(b)) {
            (None, Some(c)) => (a, c, !less),
            (Some(c), None) => (b, c, less),
            _ => return None,
        };

        let (above, below) = if holds_above {
            (then, otherwise)
        } else {
            (otherwise, then)
        };

        Some(Split {
            x,
            threshold,
            above,
            below,
        })
    }

    /// `(x, c)` of `max(x, c)`, a `max` node or the select `x > c ? x : c`.
    pub(super) fn lower_bound(self, id: ExprId) -> Option<(ExprId, Rational)> {
        if let ExprNode::Max(a, b) = *self.node(id) {
            return either(a, b, |x, c| Some((x, self.constant(c)?)));
        }

        let split = self.split(id)?;
        let below = self.constant(split.below)?;
        (self.same(split.above, split.x) && below == split.threshold).then_some((split.x, below))
    }

    /// `(x, c)` of `min(x, c)`, a `min` node or the select `x < c ? x : c`.
    pub(super) fn upper_bound(self, id: ExprId) -> Option<(ExprId, Rational)> {
        if let ExprNode::Min(a, b) = *self.node(id) {
            return either(a, b, |x, c| Some((x, self.constant(c)?)));
        }

        let split = self.split(id)?;
        let above = self.constant(split.above)?;
        (self.same(split.below, split.x) && above == split.threshold).then_some((split.x, above))
    }

    /// `k` of `x + k`: `x` itself, or an `add` or `sub` of `x` and a constant.
    pub(super) fn offset(self, id: ExprId, x: ExprId) -> Option<Rational> {
        if self.same(id, x) {
            return Some(Rational::new());
        }

        match *self.node(id) {
            ExprNode::Add(a, b) => {
                either(a, b, |y, k| self.constant(k).filter(|_| self.same(y, x)))
            }
            ExprNode::Sub(y, k) if self.same(y, x) => Some(-self.constant(k)?),
            _ => None,
        }
    }

    /// `id` with every select on `assume`'s condition at its head resolved to the side taken.
    pub(super) fn resolve(self, mut id: ExprId, assume: Option<Assume>) -> ExprId {
        let Some(assume) = assume else {
            return id;
        };
        while let ExprNode::Select(condition, then, otherwise) = *self.node(id) {
            if !self.same(condition, assume.condition) {
                break;
            }
            id = if assume.holds { then } else { otherwise };
        }
        id
    }

    /// The coefficients, highest degree first, of `id` as a polynomial in `t` written by
    /// Horner's rule, `(c_n * t + c_(n-1)) * t + ... + c_0` (a missing `+ c_0` is a zero), with
    /// every select on `assume`'s condition resolved.
    pub(super) fn horner(
        self,
        id: ExprId,
        t: ExprId,
        assume: Option<Assume>,
    ) -> Option<Vec<Rational>> {
        let id = self.resolve(id, assume);
        if let Some(c) = self.constant(id) {
            return Some(vec![c]);
        }
        let (product, c0) = match *self.node(id) {
            ExprNode::Add(a, b) => either(a, b, |product, c| {
                Some((product, self.constant(self.resolve(c, assume))?))
            })?,
            ExprNode::Mul(..) => (id, Rational::new()),
            _ => return None,
        };
        let ExprNode::Mul(p, q) = *self.node(self.resolve(product, assume)) else {
            return None;
        };
        let t = self.resolve(t, assume);
        let mut coefficients = either(p, q, |higher, factor| {
            self.same(self.resolve(factor, assume), t)
                .then(|| self.horner(higher, t, assume))
                .flatten()
        })?;
        coefficients.push(c0);
        Some(coefficients)
    }

    /// The coefficients, lowest degree first and without trailing zeros, of `id` as a
    /// polynomial in `t` with constant coefficients, in any association of `add`, `sub`, `mul`
    /// and `neg`; with `root`, the product `root * root` (`x * x` for `t = |x|`) is `t^2`.
    pub(super) fn polynomial(
        self,
        id: ExprId,
        t: ExprId,
        root: Option<ExprId>,
    ) -> Option<Vec<Rational>> {
        let mut read = HashMap::new();
        let mut coefficients = self.read_polynomial(id, t, root, &mut read)?;
        while coefficients.last().is_some_and(|c| *c == 0) {
            coefficients.pop();
        }
        Some(coefficients)
    }

    fn read_polynomial(
        self,
        id: ExprId,
        t: ExprId,
        root: Option<ExprId>,
        read: &mut HashMap<ExprId, Option<Vec<Rational>>>,
    ) -> Option<Vec<Rational>> {
        if let Some(found) = read.get(&id) {
            return found.clone();
        }
        let found = self.polynomial_node(id, t, root, read);
        read.insert(id, found.clone());
        found
    }

    fn polynomial_node(
        self,
        id: ExprId,
        t: ExprId,
        root: Option<ExprId>,
        read: &mut HashMap<ExprId, Option<Vec<Rational>>>,
    ) -> Option<Vec<Rational>> {
        if self.same(id, t) {
            return Some(vec![Rational::new(), Rational::from(1)]);
        }
        if let Some(c) = self.constant(id) {
            return Some(vec![c]);
        }
        let is_root = |e: ExprId| root.is_some_and(|r| self.same(e, r));
        let mut sub = |e: ExprId| self.read_polynomial(e, t, root, read);
        match *self.node(id) {
            ExprNode::Add(a, b) => Some(sum(sub(a)?, sub(b)?)),
            ExprNode::Sub(a, b) => Some(sum(sub(a)?, negated(sub(b)?))),
            ExprNode::Neg(a) => Some(negated(sub(a)?)),
            ExprNode::Mul(a, b) if is_root(a) && is_root(b) => {
                Some(vec![Rational::new(), Rational::new(), Rational::from(1)])
            }
            ExprNode::Mul(a, b) => {
                let product = product(&sub(a)?, &sub(b)?);
                (product.len() <= MAX_POLYNOMIAL_DEGREE + 1).then_some(product)
            }
            _ => None,
        }
    }

    /// The coefficients of `id` as `sum c_i leaves_i + k`, each leaf matched structurally, then
    /// `k`: constants added, subtracted, negated or multiplied atop the leaves.
    pub(super) fn linear(self, id: ExprId, leaves: &[ExprId]) -> Option<(Vec<Rational>, Rational)> {
        let mut coefficients = vec![Rational::new(); leaves.len()];
        let mut constant = Rational::new();
        let mut pending = vec![(id, Rational::from(1))];
        while let Some((id, scale)) = pending.pop() {
            if let Some(i) = leaves.iter().position(|&leaf| self.same(id, leaf)) {
                coefficients[i] += scale;
                continue;
            }
            if let Some(k) = self.constant(id) {
                constant += scale * k;
                continue;
            }
            match *self.node(id) {
                ExprNode::Add(a, b) => pending.extend([(a, scale.clone()), (b, scale)]),
                ExprNode::Sub(a, b) => pending.extend([(a, scale.clone()), (b, -scale)]),
                ExprNode::Neg(a) => pending.push((a, -scale)),
                ExprNode::Mul(a, b) => {
                    let (k, rest) = either(a, b, |k, rest| Some((self.constant(k)?, rest)))?;
                    pending.push((rest, scale * k));
                }
                _ => return None,
            }
        }
        Some((coefficients, constant))
    }

    /// `(x, m)` of the sign transfer `x < 0 ? -|m| : |m|`, `copysign(m, x)`.
    pub(super) fn copysign(self, id: ExprId) -> Option<(ExprId, ExprId)> {
        let ExprNode::Select(condition, negative, positive) = *self.node(id) else {
            return None;
        };
        let ExprNode::Lt(x, zero) = *self.node(condition) else {
            return None;
        };
        let magnitude = self.abs(positive)?;
        let negated = self.abs(self.negated(negative)?)?;
        (self.is(zero, 0) && self.same(magnitude, negated)).then_some((x, magnitude))
    }

    /// `x` of `-x` or `0 - x`.
    pub(super) fn negated(self, id: ExprId) -> Option<ExprId> {
        match *self.node(id) {
            ExprNode::Neg(x) => Some(x),
            ExprNode::Sub(zero, x) if self.is(zero, 0) => Some(x),
            _ => None,
        }
    }

    /// `x` of `|x|`.
    pub(super) fn abs(self, id: ExprId) -> Option<ExprId> {
        match *self.node(id) {
            ExprNode::Abs(x) => Some(x),
            _ => None,
        }
    }

    /// `y` of the sign transfer `x < 0 ? -|y| : y` that copies `x`'s sign onto a non-negative
    /// `y`.
    pub(super) fn signed_by(self, id: ExprId, x: ExprId) -> Option<ExprId> {
        let ExprNode::Select(condition, negative, y) = *self.node(id) else {
            return None;
        };
        let ExprNode::Lt(a, zero) = *self.node(condition) else {
            return None;
        };
        let magnitude = self.abs(self.negated(negative)?)?;
        (self.same(a, x) && self.is(zero, 0) && self.same(magnitude, y)).then_some(y)
    }

    pub(super) fn is<T>(self, id: ExprId, value: T) -> bool
    where
        Rational: From<T>,
    {
        self.constant(id)
            .is_some_and(|c| c == Rational::from(value))
    }

    pub(super) fn constant(self, id: ExprId) -> Option<Rational> {
        match self.node(id) {
            ExprNode::IntConst(v) => Some(Rational::from(*v)),
            ExprNode::RealConst(v) => match v.repr() {
                RealRepr::Rational(q) => Some(q.clone()),
                RealRepr::NegInf | RealRepr::PosInf => None,
            },
            _ => None,
        }
    }
}

/// The highest degree [`Matcher::polynomial`] reads, past every library approximation's.
const MAX_POLYNOMIAL_DEGREE: usize = 24;

fn sum(mut a: Vec<Rational>, b: Vec<Rational>) -> Vec<Rational> {
    if a.len() < b.len() {
        a.resize(b.len(), Rational::new());
    }
    for (x, y) in a.iter_mut().zip(b) {
        *x += y;
    }
    a
}

fn negated(a: Vec<Rational>) -> Vec<Rational> {
    a.into_iter().map(|c| -c).collect()
}

fn product(a: &[Rational], b: &[Rational]) -> Vec<Rational> {
    let mut product = vec![Rational::new(); a.len() + b.len() - 1];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            product[i + j] += Rational::from(x * y);
        }
    }
    product
}

fn children(node: &ExprNode) -> Vec<ExprId> {
    let mut children = Vec::new();
    node.for_each_child(|c| children.push(c));
    children
}
