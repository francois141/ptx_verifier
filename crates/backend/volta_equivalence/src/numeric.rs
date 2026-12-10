//! f64 evaluation of expression DAGs at seeded pseudo-random symbol values in [-1, 1): the
//! decision procedure's oracle (Schwartz-Zippel: agreement implies equality almost surely).
//! A differing seed refutes EQUIV / confirms DIFF; all-agree leaves DIFF unconfirmed.

use std::collections::HashMap;

use volta_expr::{ExprArena, ExprId, ExprNode, SymbolRef};

/// Numeric evaluation failure.
#[derive(Debug, Clone, PartialEq)]
pub enum NumericError {
    /// An `Undefined`/`Discarded` value was reached.
    Undefined,
    /// A bitwise operation reached a value that is no integer: symbols are reals in [-1, 1),
    /// which have no bits, so no value the oracle could give it means anything.
    BitwiseOnReal,
}

impl std::fmt::Display for NumericError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Undefined => write!(f, "numeric evaluation reached an undefined value"),
            Self::BitwiseOnReal => {
                write!(
                    f,
                    "numeric evaluation reached a bitwise operation on a non-integer value"
                )
            }
        }
    }
}

impl std::error::Error for NumericError {}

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
    let mut memo: HashMap<ExprId, f64> = HashMap::new();
    eval_memo(arena, id, seed, &mut memo)
}

fn eval_memo(
    arena: &ExprArena,
    id: ExprId,
    seed: u64,
    memo: &mut HashMap<ExprId, f64>,
) -> Result<f64, NumericError> {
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
    memo: &mut HashMap<ExprId, f64>,
) -> Result<f64, NumericError> {
    let ev = |e: ExprId, memo: &mut HashMap<ExprId, f64>| eval_memo(arena, e, seed, memo);
    let word = |e: ExprId, memo: &mut HashMap<ExprId, f64>| {
        let v = eval_memo(arena, e, seed, memo)?;
        if v.fract() == 0.0 && v.abs() < 2f64.powi(63) {
            Ok(v as i64)
        } else {
            Err(NumericError::BitwiseOnReal)
        }
    };
    let v = match arena.node(id) {
        ExprNode::IntConst(v) => *v as f64,
        // Rounding conversion: the oracle is approximate by nature.
        ExprNode::RealConst(v) => v.to_f64(),
        ExprNode::BoolConst(b) => *b as i64 as f64,
        ExprNode::ParamSymbol(_) | ExprNode::InputElement { .. } | ExprNode::Symbol(_) => {
            let sym = arena
                .node(id)
                .symbol_ref(arena)
                .expect("symbolic atom must have a symbol_ref");
            symbol_value(sym, seed)
        }

        ExprNode::Add(a, b) => ev(*a, memo)? + ev(*b, memo)?,
        ExprNode::Sub(a, b) => ev(*a, memo)? - ev(*b, memo)?,
        ExprNode::Mul(a, b) => ev(*a, memo)? * ev(*b, memo)?,
        ExprNode::Div(a, b) => ev(*a, memo)? / ev(*b, memo)?,
        ExprNode::Rem(a, b) => {
            let (x, y) = (ev(*a, memo)?, ev(*b, memo)?);
            (x as i64).wrapping_rem((y as i64).max(1)) as f64
        }
        ExprNode::Neg(a) => -ev(*a, memo)?,

        ExprNode::Exp(a) => ev(*a, memo)?.exp(),
        ExprNode::Log(a) => ev(*a, memo)?.ln(),
        ExprNode::Sqrt(a) => ev(*a, memo)?.sqrt(),
        ExprNode::Erf(a) => libm::erf(ev(*a, memo)?),
        ExprNode::Gelu(x) => {
            let x = ev(*x, memo)?;
            let sqrt_2_over_pi = (2.0 / std::f64::consts::PI).sqrt();
            0.5 * x * (1.0 + (sqrt_2_over_pi * (x + 0.044715 * x * x * x)).tanh())
        }
        ExprNode::RoundEven(a) => ev(*a, memo)?.round_ties_even(),
        ExprNode::Trunc(a) => ev(*a, memo)?.trunc(),
        ExprNode::Floor(a) => ev(*a, memo)?.floor(),

        ExprNode::Max(a, b) => ev(*a, memo)?.max(ev(*b, memo)?),
        ExprNode::Min(a, b) => ev(*a, memo)?.min(ev(*b, memo)?),
        ExprNode::Abs(a) => ev(*a, memo)?.abs(),
        ExprNode::Sign(a) => {
            let v = ev(*a, memo)?;
            if v == 0.0 { 0.0 } else { v.signum() }
        }

        ExprNode::BitAnd(a, b) => (word(*a, memo)? & word(*b, memo)?) as f64,
        ExprNode::BitOr(a, b) => (word(*a, memo)? | word(*b, memo)?) as f64,
        ExprNode::BitXor(a, b) => (word(*a, memo)? ^ word(*b, memo)?) as f64,
        ExprNode::BitNot(a) => !word(*a, memo)? as f64,
        ExprNode::Popc(a) => word(*a, memo)?.count_ones() as f64,
        ExprNode::Shl(a, b) => (word(*a, memo)?.wrapping_shl(word(*b, memo)? as u32)) as f64,
        ExprNode::Shr(a, b) => (word(*a, memo)?.wrapping_shr(word(*b, memo)? as u32)) as f64,
        ExprNode::LShr(a, b) => {
            ((word(*a, memo)? as u64).wrapping_shr(word(*b, memo)? as u32)) as f64
        }

        ExprNode::Eq(a, b) => (ev(*a, memo)? == ev(*b, memo)?) as i64 as f64,
        ExprNode::Ne(a, b) => (ev(*a, memo)? != ev(*b, memo)?) as i64 as f64,
        ExprNode::Lt(a, b) => (ev(*a, memo)? < ev(*b, memo)?) as i64 as f64,
        ExprNode::Le(a, b) => (ev(*a, memo)? <= ev(*b, memo)?) as i64 as f64,
        ExprNode::Gt(a, b) => (ev(*a, memo)? > ev(*b, memo)?) as i64 as f64,
        ExprNode::Ge(a, b) => (ev(*a, memo)? >= ev(*b, memo)?) as i64 as f64,
        ExprNode::And(a, b) => ((ev(*a, memo)? != 0.0) && (ev(*b, memo)? != 0.0)) as i64 as f64,
        ExprNode::Or(a, b) => ((ev(*a, memo)? != 0.0) || (ev(*b, memo)? != 0.0)) as i64 as f64,
        ExprNode::Not(a) => (ev(*a, memo)? == 0.0) as i64 as f64,

        ExprNode::Select(c, t, f) => {
            if ev(*c, memo)? != 0.0 {
                ev(*t, memo)?
            } else {
                ev(*f, memo)?
            }
        }

        ExprNode::ToFloat(a) => ev(*a, memo)?,

        ExprNode::SymbolicRead { array, index } => {
            // Same identity as the materialized `InputElement`: negative indices wrap
            // into u64 like `symbolic_read`'s eager resolution (no in-bounds collision).
            let i = ev(*index, memo)?;
            symbol_value(
                SymbolRef::Element {
                    array: arena.string(*array),
                    index: i as i64 as u64,
                },
                seed,
            )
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
            Err(NumericError::BitwiseOnReal) if claimed_equal => return Ok(()),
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
        use volta_expr::ExprNode;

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

    /// A real symbol has no bits, so a bitwise operation on one separates nothing: the
    /// sm_89 RoPE kernel's `sin ^ 2^31` against `-sin` is no confirmed difference, and an
    /// equality the decision procedure proved over the same operation stands.
    #[test]
    fn bitwise_operations_on_reals_neither_confirm_nor_refute() {
        let mut ar = ExprArena::new();
        let x = ar.param_symbol("x");
        let sign = ar.int(0x8000_0000);
        let flipped = ar.bit_xor(x, sign);
        let negated = ar.neg(x);
        assert_eq!(eval_f64(&ar, flipped, 1), Err(NumericError::BitwiseOnReal));
        assert!(verify_verdict(&ar, flipped, &ar, negated, false).is_err());
        verify_verdict(&ar, flipped, &ar, flipped, true).unwrap();

        let word = ar.int(6);
        let mask = ar.int(3);
        let masked = ar.bit_and(word, mask);
        assert_eq!(eval_f64(&ar, masked, 1), Ok(2.0));
    }
}
