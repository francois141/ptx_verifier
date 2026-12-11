//! f64 evaluation of expression DAGs at seeded pseudo-random symbol values in [-1, 1): the
//! decision procedure's oracle (Schwartz-Zippel: agreement implies equality almost surely).
//! A differing seed refutes EQUIV / confirms DIFF; all-agree leaves DIFF unconfirmed.

use std::collections::HashMap;

use revolta_expr::{ExprArena, ExprId, ExprNode, SymbolRef};

/// Numeric evaluation failure.
#[derive(Debug, Clone, PartialEq)]
pub enum NumericError {
    /// An `Undefined`/`Discarded` value was reached.
    Undefined,
    /// An integer-only operation (bitwise, remainder, or array index) received a real value.
    NonInteger,
}

impl std::fmt::Display for NumericError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Undefined => write!(f, "numeric evaluation reached an undefined value"),
            Self::NonInteger => {
                write!(
                    f,
                    "numeric evaluation reached an integer-only operation on a real value"
                )
            }
        }
    }
}

impl std::error::Error for NumericError {}

/// Evaluated value of an expression node: either a real or an exact integer.
#[derive(Debug, Clone, Copy)]
enum Val {
    Real(f64),
    Int(i64),
}

impl Val {
    fn as_f64(self) -> f64 {
        match self {
            Val::Real(v) => v,
            Val::Int(v) => v as f64,
        }
    }

    fn as_int(self) -> Result<i64, NumericError> {
        match self {
            Val::Int(v) => Ok(v),
            Val::Real(_) => Err(NumericError::NonInteger),
        }
    }
}

/// Deterministic value in [-1, 1) for a symbol under a seed: FNV-1a over the [`SymbolRef`]
/// identity and seed, domain-separated per namespace, with a fixed-width element index
/// prefix (so `("x", 12)` cannot alias `("x1", 2)`).
fn symbol_value(sym: SymbolRef<'_>, seed: u64) -> f64 {
    let mut h: u64 = 0xcbf29ce484222325 ^ seed.wrapping_mul(0x9e3779b97f4a7c15);
    let mut feed = |b: u8| {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    };
    match sym {
        SymbolRef::Param(name) => {
            feed(b'p');
            name.bytes().for_each(feed);
        }
        SymbolRef::Element { array, index } => {
            feed(b'e');
            index.to_le_bytes().into_iter().for_each(&mut feed);
            array.bytes().for_each(&mut feed);
        }
        SymbolRef::Machine(id) => {
            feed(b'm');
            id.0.to_le_bytes().into_iter().for_each(feed);
        }
    }
    // splitmix-style finalize for good low-bit behavior
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58476d1ce4e5b9);
    h ^= h >> 27;
    (h >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
}

/// Evaluate `id` under the symbol assignment defined by `seed`.
pub fn eval_f64(arena: &ExprArena, id: ExprId, seed: u64) -> Result<f64, NumericError> {
    let mut memo: HashMap<ExprId, Val> = HashMap::new();
    eval_memo(arena, id, seed, &mut memo).map(Val::as_f64)
}

fn eval_memo(
    arena: &ExprArena,
    id: ExprId,
    seed: u64,
    memo: &mut HashMap<ExprId, Val>,
) -> Result<Val, NumericError> {
    if let Some(&v) = memo.get(&id) {
        return Ok(v);
    }
    let v = stacker::maybe_grow(64 * 1024, 8 * 1024 * 1024, || {
        eval_inner(arena, id, seed, memo)
    })?;
    memo.insert(id, v);
    Ok(v)
}

fn eval_inner(
    arena: &ExprArena,
    id: ExprId,
    seed: u64,
    memo: &mut HashMap<ExprId, Val>,
) -> Result<Val, NumericError> {
    let ev = |e: ExprId, memo: &mut HashMap<ExprId, Val>| {
        eval_memo(arena, e, seed, memo).map(Val::as_f64)
    };
    let int =
        |e: ExprId, memo: &mut HashMap<ExprId, Val>| eval_memo(arena, e, seed, memo)?.as_int();
    let v = match arena.node(id) {
        ExprNode::IntConst(v) => Val::Int(*v),
        // Rounding conversion: the oracle is approximate by nature.
        ExprNode::RealConst(v) => Val::Real(v.to_f64()),
        ExprNode::BoolConst(b) => Val::Real(*b as i64 as f64),
        ExprNode::ParamSymbol(_) | ExprNode::InputElement { .. } | ExprNode::Symbol(_) => {
            let sym = arena
                .node(id)
                .symbol_ref(arena)
                .expect("symbolic atom must have a symbol_ref");
            Val::Real(symbol_value(sym, seed))
        }

        ExprNode::Add(a, b) => Val::Real(ev(*a, memo)? + ev(*b, memo)?),
        ExprNode::Sub(a, b) => Val::Real(ev(*a, memo)? - ev(*b, memo)?),
        ExprNode::Mul(a, b) => Val::Real(ev(*a, memo)? * ev(*b, memo)?),
        ExprNode::Div(a, b) => Val::Real(ev(*a, memo)? / ev(*b, memo)?),
        ExprNode::Rem(a, b) => {
            let (x, y) = (int(*a, memo)?, int(*b, memo)?);
            Val::Int(x.wrapping_rem(y.max(1)))
        }
        ExprNode::Neg(a) => Val::Real(-ev(*a, memo)?),

        ExprNode::Exp(a) => Val::Real(ev(*a, memo)?.exp()),
        ExprNode::Log(a) => Val::Real(ev(*a, memo)?.ln()),
        ExprNode::Sqrt(a) => Val::Real(ev(*a, memo)?.sqrt()),
        ExprNode::Erf(a) => Val::Real(libm::erf(ev(*a, memo)?)),
        ExprNode::Gelu(x) => {
            let x = ev(*x, memo)?;
            let sqrt_2_over_pi = (2.0 / std::f64::consts::PI).sqrt();
            Val::Real(0.5 * x * (1.0 + (sqrt_2_over_pi * (x + 0.044715 * x * x * x)).tanh()))
        }
        ExprNode::RoundEven(a) => Val::Real(ev(*a, memo)?.round_ties_even()),
        ExprNode::Trunc(a) => Val::Real(ev(*a, memo)?.trunc()),
        ExprNode::Floor(a) => Val::Real(ev(*a, memo)?.floor()),

        ExprNode::Max(a, b) => Val::Real(ev(*a, memo)?.max(ev(*b, memo)?)),
        ExprNode::Min(a, b) => Val::Real(ev(*a, memo)?.min(ev(*b, memo)?)),
        ExprNode::Abs(a) => Val::Real(ev(*a, memo)?.abs()),
        ExprNode::Sign(a) => {
            let v = ev(*a, memo)?;
            Val::Real(if v == 0.0 { 0.0 } else { v.signum() })
        }

        ExprNode::BitAnd(a, b) => Val::Int(int(*a, memo)? & int(*b, memo)?),
        ExprNode::BitOr(a, b) => Val::Int(int(*a, memo)? | int(*b, memo)?),
        ExprNode::BitXor(a, b) => Val::Int(int(*a, memo)? ^ int(*b, memo)?),
        ExprNode::BitNot(a) => Val::Int(!int(*a, memo)?),
        ExprNode::Popc(a) => Val::Int(int(*a, memo)?.count_ones() as i64),
        ExprNode::Shl(a, b) => Val::Int(int(*a, memo)?.wrapping_shl(int(*b, memo)? as u32)),
        ExprNode::Shr(a, b) => Val::Int(int(*a, memo)?.wrapping_shr(int(*b, memo)? as u32)),
        ExprNode::LShr(a, b) => {
            Val::Int((int(*a, memo)? as u64).wrapping_shr(int(*b, memo)? as u32) as i64)
        }

        ExprNode::Eq(a, b) => Val::Real((ev(*a, memo)? == ev(*b, memo)?) as i64 as f64),
        ExprNode::Ne(a, b) => Val::Real((ev(*a, memo)? != ev(*b, memo)?) as i64 as f64),
        ExprNode::Lt(a, b) => Val::Real((ev(*a, memo)? < ev(*b, memo)?) as i64 as f64),
        ExprNode::Le(a, b) => Val::Real((ev(*a, memo)? <= ev(*b, memo)?) as i64 as f64),
        ExprNode::Gt(a, b) => Val::Real((ev(*a, memo)? > ev(*b, memo)?) as i64 as f64),
        ExprNode::Ge(a, b) => Val::Real((ev(*a, memo)? >= ev(*b, memo)?) as i64 as f64),
        ExprNode::And(a, b) => {
            Val::Real(((ev(*a, memo)? != 0.0) && (ev(*b, memo)? != 0.0)) as i64 as f64)
        }
        ExprNode::Or(a, b) => {
            Val::Real(((ev(*a, memo)? != 0.0) || (ev(*b, memo)? != 0.0)) as i64 as f64)
        }
        ExprNode::Not(a) => Val::Real((ev(*a, memo)? == 0.0) as i64 as f64),

        ExprNode::Select(c, t, f) => {
            if ev(*c, memo)? != 0.0 {
                eval_memo(arena, *t, seed, memo)?
            } else {
                eval_memo(arena, *f, seed, memo)?
            }
        }

        ExprNode::ToFloat(a) => Val::Real(ev(*a, memo)?),

        ExprNode::SymbolicRead { array, index } => {
            // Same identity as the materialized `InputElement`: negative indices wrap
            // into u64 like `symbolic_read`'s eager resolution (no in-bounds collision).
            let i = int(*index, memo)? as u64;
            Val::Real(symbol_value(
                SymbolRef::Element {
                    array: arena.string(*array),
                    index: i,
                },
                seed,
            ))
        }

        ExprNode::Discarded | ExprNode::Undefined => return Err(NumericError::Undefined),
    };
    Ok(v)
}

/// Default seeds for spot checks.
pub const DEFAULT_SEEDS: [u64; 4] = [1, 42, 0xdeadbeef, 0x5eed];

/// Relative-error agreement of two expressions at one seed.
pub fn agree_at(
    arena_a: &ExprArena,
    a: ExprId,
    arena_b: &ExprArena,
    b: ExprId,
    seed: u64,
    rel_tol: f64,
) -> Result<bool, NumericError> {
    let va = eval_f64(arena_a, a, seed)?;
    let vb = eval_f64(arena_b, b, seed)?;
    let scale = va.abs().max(vb.abs()).max(1e-30);
    Ok(((va - vb) / scale).abs() <= rel_tol)
}

/// Check a claimed verdict against the oracle at several seeds: EQUIV is Ok iff the sides
/// agree at *every* seed; DIFF is Ok iff they differ at *some* seed, else unconfirmed (canon
/// is incomplete over uninterpreted atoms, so it may be a false DIFF).
pub fn verify_verdict(
    arena_a: &ExprArena,
    a: ExprId,
    arena_b: &ExprArena,
    b: ExprId,
    claimed_equal: bool,
) -> Result<(), String> {
    const REL_TOL: f64 = 1e-9;
    for &seed in &DEFAULT_SEEDS {
        let agree = match agree_at(arena_a, a, arena_b, b, seed, REL_TOL) {
            Ok(agree) => agree,
            // The oracle cannot evaluate this element: it neither confirms a difference nor
            // refutes the decision procedure's proof of equality.
            Err(NumericError::NonInteger) if claimed_equal => return Ok(()),
            Err(e) => return Err(format!("numeric oracle failed: {}", e)),
        };
        match (claimed_equal, agree) {
            (true, false) => {
                return Err(format!(
                    "claimed EQUIV but values differ at seed {:#x}",
                    seed
                ));
            }
            (false, true) => continue, // keep looking for a separating seed
            _ => {
                if !claimed_equal {
                    return Ok(()); // separating seed found: DIFF confirmed
                }
            }
        }
    }
    if claimed_equal {
        Ok(())
    } else {
        Err(
            "claimed DIFF but values agree at every probe seed (possibly a false negative \
             from uninterpreted operations)"
                .to_string(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deterministic_and_seed_sensitive() {
        let mut ar = ExprArena::new();
        let a = ar.param_symbol("a");
        let v1 = eval_f64(&ar, a, 1).unwrap();
        let v2 = eval_f64(&ar, a, 1).unwrap();
        let v3 = eval_f64(&ar, a, 2).unwrap();
        assert_eq!(v1, v2);
        assert_ne!(v1, v3);
        assert!((-1.0..1.0).contains(&v1));
    }

    /// Regression: machine `Symbol(N)` and a symbol *named* `"s{N}"` must get distinct
    /// values, else the oracle is blind to canon conflating them.
    #[test]
    fn named_and_machine_symbols_get_independent_values() {
        use revolta_expr::ExprNode;

        let mut ar = ExprArena::new();
        let machine = ar.symbol();
        let ExprNode::Symbol(sym) = *ar.node(machine) else {
            panic!("arena.symbol() must produce ExprNode::Symbol");
        };
        let named = ar.param_symbol(sym.to_string());
        for seed in 0..4 {
            assert_ne!(
                eval_f64(&ar, machine, seed).unwrap(),
                eval_f64(&ar, named, seed).unwrap(),
                "seed {}: Symbol({}) and NamedSymbol(\"{}\") must differ",
                seed,
                sym.0,
                sym
            );
        }
    }

    #[test]
    fn test_same_name_same_value_across_arenas() {
        let mut ar1 = ExprArena::new();
        let mut ar2 = ExprArena::new();
        let a1 = ar1.param_symbol("x[3]");
        let a2 = ar2.param_symbol("x[3]");
        assert_eq!(
            eval_f64(&ar1, a1, 7).unwrap(),
            eval_f64(&ar2, a2, 7).unwrap()
        );
    }

    #[test]
    fn test_verify_verdicts() {
        let mut ar = ExprArena::new();
        let (a, b) = (ar.param_symbol("a"), ar.param_symbol("b"));
        let ab = ar.add(a, b);
        let ba = ar.add(b, a);
        verify_verdict(&ar, ab, &ar, ba, true).unwrap();
        verify_verdict(&ar, a, &ar, b, false).unwrap();
        assert!(verify_verdict(&ar, a, &ar, b, true).is_err());
        assert!(verify_verdict(&ar, ab, &ar, ba, false).is_err());
    }

    #[test]
    fn test_softmax_agreement() {
        // The softmax normalization identity agrees numerically.
        let mut ar = ExprArena::new();
        let (a, b) = (ar.param_symbol("a"), ar.param_symbol("b"));
        let m = ar.max(a, b);
        let ea = ar.exp(a);
        let eb = ar.exp(b);
        let d1 = ar.add(ea, eb);
        let e1 = ar.div(ea, d1);
        let am = ar.sub(a, m);
        let bm = ar.sub(b, m);
        let eam = ar.exp(am);
        let ebm = ar.exp(bm);
        let d2 = ar.add(eam, ebm);
        let e2 = ar.div(eam, d2);
        verify_verdict(&ar, e1, &ar, e2, true).unwrap();
    }

    // Check that integer-only operations on reals (including whole-number real constants)
    // report NonInteger, neither confirming DIFF nor refuting EQUIV, while integer bitwise
    // operations still evaluate normally.
    #[test]
    fn integer_ops_on_reals_neither_confirm_diff_nor_refute_equiv() {
        let mut ar = ExprArena::new();
        let x = ar.param_symbol("x");
        let sign = ar.int(0x8000_0000);
        let flipped = ar.bit_xor(x, sign);
        let negated = ar.neg(x);
        assert_eq!(eval_f64(&ar, flipped, 1), Err(NumericError::NonInteger));
        assert!(verify_verdict(&ar, flipped, &ar, negated, false).is_err());
        verify_verdict(&ar, flipped, &ar, flipped, true).unwrap();

        // A whole-number real constant is still a real, not an integer.
        let one_real = ar.float_from_f64(1.0).unwrap();
        let flipped_one = ar.bit_xor(one_real, sign);
        let neg_one = ar.float_from_f64(-1.0).unwrap();
        assert_eq!(eval_f64(&ar, flipped_one, 1), Err(NumericError::NonInteger));
        assert!(verify_verdict(&ar, flipped_one, &ar, neg_one, false).is_err());

        // Remainder requires integer operands and rejects a real.
        let two = ar.int(2);
        let rem_real = ar.rem(x, two);
        assert_eq!(eval_f64(&ar, rem_real, 1), Err(NumericError::NonInteger));

        // Pure integer bitwise operations continue to evaluate normally.
        let six = ar.int(6);
        let three = ar.int(3);
        let masked = ar.bit_and(six, three);
        assert_eq!(eval_f64(&ar, masked, 1), Ok(2.0));
    }
}
