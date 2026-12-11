//! Lowering evaluator expressions into canonical rationals: one memoized
//! bottom-up pass shared by both kernels. Only multi-parent nodes, roots, and
//! exp/atom arguments are interned, else chains would retain O(K^2) prefixes.

use revolta_expr::{ExprArena, ExprId, ExprNode};

use super::arena::{Atom, Factor, FactorId, PolyId, Rat, Term, TermId, UninterpOp};
use super::coeff::Coeff;
use super::ops::{PV, RatV};
use super::{CanonError, Session, Side};

/// What [`Session::rat_sign`] could prove about a value's sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sign {
    /// Strictly greater than zero everywhere.
    Positive,
    /// Greater than or equal to zero everywhere.
    NonNegative,
    /// Nothing provable.
    Unknown,
}

impl Session {
    /// Canonicalize `e` (from the `side` kernel's arena) into an interned
    /// rational. Roots are always interned and memoized.
    pub fn canonicalize(
        &mut self,
        side: Side,
        arena: &ExprArena,
        e: ExprId,
    ) -> Result<Rat, CanonError> {
        self.ensure_ref_counts(side, arena);
        if let Some(&r) = self.expr_memo.get(&(side, e)) {
            return Ok(r);
        }
        let rv = self.canon_value(side, arena, e)?;
        let rat = self.ratv_intern(rv);
        self.expr_memo.insert((side, e), rat);
        Ok(rat)
    }

    /// Count each node's parents over the whole arena (a conservative
    /// overapproximation of sharing among the nodes we will visit).
    fn ensure_ref_counts(&mut self, side: Side, arena: &ExprArena) {
        let n = arena.node_count();
        let counts = self.ref_counts.entry(side).or_default();
        if counts.len() >= n {
            return;
        }
        let mut fresh = vec![0u32; n];
        for i in 0..n {
            arena.node(ExprId(i as u32)).for_each_child(|child| {
                fresh[child.0 as usize] = fresh[child.0 as usize].saturating_add(1);
            });
        }
        *counts = fresh;
    }

    fn is_shared(&self, side: Side, e: ExprId) -> bool {
        self.ref_counts
            .get(&side)
            .and_then(|c| c.get(e.0 as usize))
            .is_some_and(|&n| n >= 2)
    }

    /// Canonicalize to a possibly-transient rational value.
    fn canon_value(
        &mut self,
        side: Side,
        arena: &ExprArena,
        e: ExprId,
    ) -> Result<RatV, CanonError> {
        if let Some(&r) = self.expr_memo.get(&(side, e)) {
            return Ok(RatV::from_rat(r));
        }
        let rv = stacker::maybe_grow(64 * 1024, 8 * 1024 * 1024, || {
            self.canon_value_inner(side, arena, e)
        })?;
        // Shared nodes are interned + memoized so each is computed once;
        // single-use nodes pass their transient value straight to the parent.
        if self.is_shared(side, e) {
            let rat = self.ratv_intern(rv);
            self.expr_memo.insert((side, e), rat);
            return Ok(RatV::from_rat(rat));
        }
        Ok(rv)
    }

    fn canon_value_inner(
        &mut self,
        side: Side,
        arena: &ExprArena,
        e: ExprId,
    ) -> Result<RatV, CanonError> {
        let node = arena.node(e);
        match node {
            // Atoms
            ExprNode::IntConst(v) => {
                let p = self.arena.const_poly(Coeff::from_int(*v));
                Ok(RatV::from_rat(self.arena.rat_poly(p)))
            }
            ExprNode::RealConst(v) => {
                let p = self.arena.const_poly(Coeff::from_real(v)?);
                Ok(RatV::from_rat(self.arena.rat_poly(p)))
            }
            ExprNode::BoolConst(b) => {
                let p = self.arena.const_poly(Coeff::from_int(*b as i64));
                Ok(RatV::from_rat(self.arena.rat_poly(p)))
            }
            ExprNode::ParamSymbol(_) | ExprNode::InputElement { .. } | ExprNode::Symbol(_) => {
                let sym = node
                    .symbol_ref(arena)
                    .expect("symbolic atom must have a symbol_ref");
                let p = self.arena.symbol_poly(sym);
                Ok(RatV::from_rat(self.arena.rat_poly(p)))
            }

            // Arithmetic
            ExprNode::Add(a, b) => {
                let ra = self.canon_value(side, arena, *a)?;
                let rb = self.canon_value(side, arena, *b)?;
                self.rat_add_v(ra, rb)
            }
            ExprNode::Sub(a, b) => {
                let ra = self.canon_value(side, arena, *a)?;
                let rb = self.canon_value(side, arena, *b)?;
                self.rat_sub_v(ra, rb)
            }
            ExprNode::Mul(a, b) => {
                let ra = self.canon_value(side, arena, *a)?;
                let rb = self.canon_value(side, arena, *b)?;
                self.rat_mul_v(ra, rb)
            }
            ExprNode::Div(a, b) => {
                let ra = self.canon_value(side, arena, *a)?;
                let rb = self.canon_value(side, arena, *b)?;
                self.rat_div_v(ra, rb)
            }
            ExprNode::Neg(a) => {
                let ra = self.canon_value(side, arena, *a)?;
                self.rat_neg_v(ra)
            }

            // Exponential: a polynomial argument becomes a fused exp factor
            // (the argument itself must be interned - it is part of term
            // identity); a genuinely rational argument stays an opaque atom.
            ExprNode::Exp(a) => {
                let ra = self.canon_value(side, arena, *a)?;
                if self.pv_is_one(&ra.denom) {
                    let arg = self.pv_intern(ra.numer);
                    self.exp_poly(arg)
                } else {
                    let arg = self.ratv_intern(ra);
                    let p = self.arena.atom_poly(Atom::Uninterp {
                        op: UninterpOp::Exp,
                        args: vec![arg],
                    });
                    Ok(RatV::from_rat(self.arena.rat_poly(p)))
                }
            }

            // Max/Min: flattened, sorted, deduplicated opaque atoms.
            ExprNode::Max(a, b) => self.canonicalize_maxmin(side, arena, true, *a, *b),
            ExprNode::Min(a, b) => self.canonicalize_maxmin(side, arena, false, *a, *b),

            // Uninterpreted operations: sound, incomplete (equal only when
            // syntactically identical) - matching the paper's implementation.
            ExprNode::Rem(a, b) => self.uninterp2(side, arena, UninterpOp::Rem, *a, *b),
            ExprNode::Log(a) => self.uninterp1(side, arena, UninterpOp::Log, *a),
            ExprNode::Sqrt(a) => self.uninterp1(side, arena, UninterpOp::Sqrt, *a),
            ExprNode::Abs(a) => self.uninterp1(side, arena, UninterpOp::Abs, *a),
            ExprNode::Sign(a) => self.uninterp1(side, arena, UninterpOp::Sign, *a),
            ExprNode::Erf(a) => self.uninterp1(side, arena, UninterpOp::Erf, *a),
            ExprNode::Gelu(a) => self.uninterp1(side, arena, UninterpOp::Gelu, *a),
            ExprNode::RoundEven(a) => self.uninterp1(side, arena, UninterpOp::RoundEven, *a),
            ExprNode::Trunc(a) => self.uninterp1(side, arena, UninterpOp::Trunc, *a),
            ExprNode::Floor(a) => self.uninterp1(side, arena, UninterpOp::Floor, *a),
            ExprNode::BitAnd(a, b) => self.uninterp2(side, arena, UninterpOp::BitAnd, *a, *b),
            ExprNode::BitOr(a, b) => self.uninterp2(side, arena, UninterpOp::BitOr, *a, *b),
            ExprNode::BitXor(a, b) => self.uninterp2(side, arena, UninterpOp::BitXor, *a, *b),
            ExprNode::BitNot(a) => self.uninterp1(side, arena, UninterpOp::BitNot, *a),
            ExprNode::Popc(a) => self.uninterp1(side, arena, UninterpOp::Popc, *a),
            ExprNode::Shl(a, b) => self.uninterp2(side, arena, UninterpOp::Shl, *a, *b),
            ExprNode::Shr(a, b) => self.uninterp2(side, arena, UninterpOp::Shr, *a, *b),
            ExprNode::LShr(a, b) => self.uninterp2(side, arena, UninterpOp::LShr, *a, *b),
            ExprNode::Eq(a, b) => self.uninterp2(side, arena, UninterpOp::Eq, *a, *b),
            ExprNode::Ne(a, b) => self.uninterp2(side, arena, UninterpOp::Ne, *a, *b),
            // `a < b` is `b > a`, so a comparison and its mirror are one atom.
            ExprNode::Lt(a, b) => self.uninterp2(side, arena, UninterpOp::Gt, *b, *a),
            ExprNode::Le(a, b) => self.uninterp2(side, arena, UninterpOp::Ge, *b, *a),
            ExprNode::Gt(a, b) => self.uninterp2(side, arena, UninterpOp::Gt, *a, *b),
            ExprNode::Ge(a, b) => self.uninterp2(side, arena, UninterpOp::Ge, *a, *b),
            ExprNode::And(a, b) => self.uninterp2(side, arena, UninterpOp::And, *a, *b),
            ExprNode::Or(a, b) => self.uninterp2(side, arena, UninterpOp::Or, *a, *b),
            ExprNode::Not(a) => self.uninterp1(side, arena, UninterpOp::Not, *a),
            ExprNode::Select(c, t, f) => {
                if let Some((greater, lesser)) = claimed_order(arena, *c) {
                    if self.is_always_greater(side, arena, greater, lesser)? {
                        return self.canon_value(side, arena, *t);
                    }
                    if self.is_always_greater(side, arena, lesser, greater)? {
                        return self.canon_value(side, arena, *f);
                    }
                }
                let rc = self.canon_value(side, arena, *c)?;
                let rc = self.ratv_intern(rc);
                let rt = self.canon_value(side, arena, *t)?;
                let rt = self.ratv_intern(rt);
                let rf = self.canon_value(side, arena, *f)?;
                let rf = self.ratv_intern(rf);
                let p = self.arena.atom_poly(Atom::Uninterp {
                    op: UninterpOp::Select,
                    args: vec![rc, rt, rf],
                });
                Ok(RatV::from_rat(self.arena.rat_poly(p)))
            }
            ExprNode::SymbolicRead { array, index } => {
                let ri = self.canon_value(side, arena, *index)?;
                let ri = self.ratv_intern(ri);
                let p = self.arena.atom_poly(Atom::Uninterp {
                    op: UninterpOp::ArrayRead(arena.string(*array).to_string()),
                    args: vec![ri],
                });
                Ok(RatV::from_rat(self.arena.rat_poly(p)))
            }

            // Conversions: identity over the reals.
            ExprNode::ToFloat(a) => self.canon_value(side, arena, *a),

            ExprNode::Discarded | ExprNode::Undefined => Err(CanonError::Undefined),
        }
    }

    /// `e^{p}` as a rational, undoing logs first: `e^{q + c*log(u)}` is
    /// `u^c * e^{q}` for integer `c`, keeping log-space running sums in the
    /// fragment. Applies only when [`Self::rat_sign`] proves `u > 0`.
    fn exp_poly(&mut self, p: PolyId) -> Result<RatV, CanonError> {
        let terms = self.arena.polys.get(p).clone();
        let mut rest = Vec::with_capacity(terms.len());
        let mut logs = Vec::new();
        for (term, coeff) in terms {
            let cancellable = self
                .log_argument(term)
                .filter(|&argument| self.rat_sign(argument) == Sign::Positive)
                .zip(coeff.as_integer());
            match cancellable {
                Some((argument, power)) => logs.push((argument, power)),
                None => rest.push((term, coeff)),
            }
        }
        if logs.is_empty() {
            return Ok(self.fused_exp(p));
        }
        let mut result = RatV::from_rat(self.arena.rat_poly(self.arena.one));
        for (argument, power) in logs {
            self.tick(power.unsigned_abs() as u64)?;
            for _ in 0..power.unsigned_abs() {
                let factor = RatV::from_rat(argument);
                result = if power > 0 {
                    self.rat_mul_v(result, factor)?
                } else {
                    self.rat_div_v(result, factor)?
                };
            }
        }
        let rest = self.arena.intern_poly(rest);
        let rest = self.fused_exp(rest);
        self.rat_mul_v(result, rest)
    }

    /// A single fused exponential `e^{p}` as a rational.
    fn fused_exp(&mut self, p: PolyId) -> RatV {
        if p == self.arena.zero {
            return RatV::from_rat(self.arena.rat_poly(self.arena.one)); // e^0 = 1
        }
        let term = self.arena.terms.intern(Term {
            factors: Vec::new(),
            exp: Some(p),
        });
        RatV {
            numer: PV::Owned(vec![(term, Coeff::ONE)]),
            denom: PV::Id(self.arena.one),
        }
    }

    /// The argument of `term`, when it is exactly one bare `log` atom -
    /// the shape [`Self::exp_poly`] cancels against.
    fn log_argument(&self, term: TermId) -> Option<Rat> {
        let term = self.arena.terms.get(term);
        if term.exp.is_some() {
            return None;
        }
        let [(factor, 1)] = term.factors.as_slice() else {
            return None;
        };
        let Factor::Atom(atom) = self.arena.factors.get(*factor) else {
            return None;
        };
        match self.arena.atoms.get(*atom) {
            Atom::Uninterp {
                op: UninterpOp::Log,
                args,
            } => match args.as_slice() {
                [argument] => Some(*argument),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether `a > b` for every value of the inputs: [`Self::rat_sign`] proves `a - b`
    /// positive, as for a softmax denominator, a sum of exponentials, against `0`.
    fn is_always_greater(
        &mut self,
        side: Side,
        arena: &ExprArena,
        a: ExprId,
        b: ExprId,
    ) -> Result<bool, CanonError> {
        let a = self.canon_value(side, arena, a)?;
        let a = self.ratv_intern(a);
        let b = self.canon_value(side, arena, b)?;
        let b = self.ratv_intern(b);
        let difference = self.rat_sub_v(RatV::from_rat(a), RatV::from_rat(b))?;
        let difference = self.ratv_intern(difference);
        Ok(self.rat_sign(difference) == Sign::Positive)
    }

    /// A conservative sign for a canonical rational: `Positive` only when
    /// both numerator and denominator provably are.
    fn rat_sign(&self, r: Rat) -> Sign {
        match (self.poly_sign(r.numer), self.poly_sign(r.denom)) {
            (Sign::Positive, Sign::Positive) => Sign::Positive,
            _ => Sign::Unknown,
        }
    }

    /// `Positive` when every coefficient is positive, every term is
    /// nonnegative, and some term is strictly positive; `NonNegative` when only
    /// the last fails. The zero poly is not positive.
    fn poly_sign(&self, p: PolyId) -> Sign {
        let terms = self.arena.polys.get(p);
        if terms.is_empty() {
            return Sign::Unknown;
        }
        let mut sign = Sign::NonNegative;
        for (term, coeff) in terms {
            if !coeff.is_positive() {
                return Sign::Unknown;
            }
            match self.term_sign(*term) {
                Sign::Positive => sign = Sign::Positive,
                Sign::NonNegative => {}
                Sign::Unknown => return Sign::Unknown,
            }
        }
        sign
    }

    /// A monomial's sign: the fused exponential is always positive, an
    /// even power is nonnegative, and an odd power takes its factor's
    /// sign.
    fn term_sign(&self, t: TermId) -> Sign {
        let term = self.arena.terms.get(t);
        let mut sign = Sign::Positive;
        for &(factor, power) in &term.factors {
            let factor_sign = match self.factor_sign(factor) {
                Sign::Positive => Sign::Positive,
                _ if power % 2 == 0 => Sign::NonNegative,
                other => other,
            };
            match factor_sign {
                Sign::Positive => {}
                Sign::NonNegative => sign = Sign::NonNegative,
                Sign::Unknown => return Sign::Unknown,
            }
        }
        sign
    }

    /// Signs implied by the operator alone: opaque exponentials are positive,
    /// `abs` is nonnegative, everything else is unknown (no recursion into
    /// arguments, so this stays linear in the term's size).
    fn factor_sign(&self, f: FactorId) -> Sign {
        match self.arena.factors.get(f) {
            Factor::Symbol(_) => Sign::Unknown,
            Factor::Atom(atom) => match self.arena.atoms.get(*atom) {
                Atom::Uninterp {
                    op: UninterpOp::Exp,
                    ..
                } => Sign::Positive,
                Atom::Uninterp {
                    op: UninterpOp::Abs,
                    ..
                } => Sign::NonNegative,
                _ => Sign::Unknown,
            },
        }
    }

    /// Canonicalize max/min: splice nested atoms of the same kind
    /// (`max(max(a,b),c) = max(a,b,c)`), sort, dedup (`max(x,x) = x`).
    fn canonicalize_maxmin(
        &mut self,
        side: Side,
        arena: &ExprArena,
        is_max: bool,
        a: ExprId,
        b: ExprId,
    ) -> Result<RatV, CanonError> {
        let ra = self.canon_value(side, arena, a)?;
        let ra = self.ratv_intern(ra);
        let rb = self.canon_value(side, arena, b)?;
        let rb = self.ratv_intern(rb);

        let mut args = Vec::new();
        for r in [ra, rb] {
            match self.as_bare_maxmin(r, is_max) {
                Some(inner) => args.extend(inner),
                None => args.push(r),
            }
        }
        args.sort_by_key(|r| (r.numer.0, r.denom.0));
        args.dedup();

        if args.len() == 1 {
            return Ok(RatV::from_rat(args[0]));
        }
        let p = self.arena.atom_poly(Atom::MaxMin { is_max, args });
        Ok(RatV::from_rat(self.arena.rat_poly(p)))
    }

    /// If `r` is exactly one bare max/min atom of the given kind, return its
    /// argument list (for flattening).
    fn as_bare_maxmin(&self, r: Rat, want_max: bool) -> Option<Vec<Rat>> {
        if r.denom != self.arena.one {
            return None;
        }
        let poly = self.arena.polys.get(r.numer);
        let [(term_id, coeff)] = poly.as_slice() else {
            return None;
        };
        if !coeff.is_one() {
            return None;
        }
        let term = self.arena.terms.get(*term_id);
        if term.exp.is_some() {
            return None;
        }
        let [(factor_id, 1)] = term.factors.as_slice() else {
            return None;
        };
        let super::arena::Factor::Atom(atom_id) = self.arena.factors.get(*factor_id) else {
            return None;
        };
        match self.arena.atoms.get(*atom_id) {
            Atom::MaxMin { is_max, args } if *is_max == want_max => Some(args.clone()),
            _ => None,
        }
    }

    fn uninterp1(
        &mut self,
        side: Side,
        arena: &ExprArena,
        op: UninterpOp,
        a: ExprId,
    ) -> Result<RatV, CanonError> {
        let ra = self.canon_value(side, arena, a)?;
        let ra = self.ratv_intern(ra);
        let p = self.arena.atom_poly(Atom::Uninterp { op, args: vec![ra] });
        Ok(RatV::from_rat(self.arena.rat_poly(p)))
    }

    fn uninterp2(
        &mut self,
        side: Side,
        arena: &ExprArena,
        op: UninterpOp,
        a: ExprId,
        b: ExprId,
    ) -> Result<RatV, CanonError> {
        let ra = self.canon_value(side, arena, a)?;
        let ra = self.ratv_intern(ra);
        let rb = self.canon_value(side, arena, b)?;
        let rb = self.ratv_intern(rb);
        let mut args = vec![ra, rb];
        if matches!(
            op,
            UninterpOp::BitAnd | UninterpOp::BitOr | UninterpOp::BitXor
        ) {
            args.sort_by_key(|r| (r.numer.0, r.denom.0));
        }
        let p = self.arena.atom_poly(Atom::Uninterp { op, args });
        Ok(RatV::from_rat(self.arena.rat_poly(p)))
    }
}

/// The sides of an ordering comparison, the one it claims greater first: a strict order
/// between them decides `>`/`>=` (and `<`/`<=`) alike. `None` for any other condition.
fn claimed_order(arena: &ExprArena, condition: ExprId) -> Option<(ExprId, ExprId)> {
    match *arena.node(condition) {
        ExprNode::Gt(a, b) | ExprNode::Ge(a, b) => Some((a, b)),
        ExprNode::Lt(a, b) | ExprNode::Le(a, b) => Some((b, a)),
        _ => None,
    }
}
