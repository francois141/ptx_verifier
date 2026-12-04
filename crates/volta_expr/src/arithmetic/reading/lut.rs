//! Three-input bit tables over 32-bit words (PTX's `lop3`, AMD's `v_bitop3`): result bit `i` is
//! entry `4 a_i + 2 b_i + c_i` of the table. Concrete words fold; a symbolic word is expanded
//! bit-exactly, except for the one table that injects sign bits into packed f16 constants.

use crate::symbolic_full::{ExprArena, ExprId, Type, Width};

/// The table of `(a & b) ^ c`.
const AND_XOR: u8 = 0x6a;
/// The sign bits of the two f16 halves of a word: their mask, and each one's position.
const F16X2_SIGNS: u32 = 0x8000_8000;
const F16X2_SIGN_BITS: [u32; 2] = [15, 31];
/// The packed f16 pair `(-1.0, -1.0)`.
const F16X2_MINUS_ONES: u32 = 0xbc00_bc00;

const WORD: Type = Type::Bits(Width(32));

/// `table` applied to three concrete words.
pub fn truth_table(table: u8, [a, b, c]: [u32; 3]) -> u32 {
    (0..32).fold(0, |result, i| {
        let index = (((a >> i) & 1) << 2) | (((b >> i) & 1) << 1) | ((c >> i) & 1);
        result | ((u32::from(table >> index) & 1) << i)
    })
}

/// `table` over `sources`, of which the positions `symbolic` hold symbolic words and the rest the
/// concrete `words`: each symbolic `x` is Shannon-expanded as `low ^ (x & (low ^ high))`, exact
/// bitwise, which folds to one masked xor when `x` reaches only one table position.
pub fn expand(
    arena: &mut ExprArena,
    table: u8,
    sources: [ExprId; 3],
    words: [u32; 3],
    symbolic: &[usize],
) -> ExprId {
    const ALL_ONES: i64 = u32::MAX as i64;
    let Some((&position, rest)) = symbolic.split_first() else {
        return arena.int(i64::from(truth_table(table, words)));
    };
    let mut low_words = words;
    low_words[position] = 0;
    let mut high_words = words;
    high_words[position] = u32::MAX;
    let low = expand(arena, table, sources, low_words, rest);
    let high = expand(arena, table, sources, high_words, rest);
    let difference = xor(arena, low, high);
    let selected = match arena.as_int_const(difference) {
        Some(0) => return low,
        Some(ALL_ONES) => sources[position],
        _ => arena.bit_and(WORD, sources[position], difference),
    };
    xor(arena, low, selected)
}

/// `(q & 0x80008000) ^ 0xbc00bc00` (the `(a & b) ^ c` table over `sources` with those two
/// constants): the packed f16 pair of -1.0s whose signs the sign bits of `q` flip, so each half
/// is +1 where its bit of `q` is set and -1 where it is clear, `2 * bit - 1`. `None` for any
/// other table or operands.
pub fn signed_ones(
    arena: &mut ExprArena,
    table: u8,
    sources: [ExprId; 3],
    words: [u32; 3],
    symbolic: &[usize],
) -> Option<[ExprId; 2]> {
    let [q, _, _] = sources;
    let injects_signs =
        table == AND_XOR && symbolic == [0] && words[1..] == [F16X2_SIGNS, F16X2_MINUS_ONES];
    if !injects_signs {
        return None;
    }
    let half = Type::Float(Width(16));
    Some(F16X2_SIGN_BITS.map(|sign| {
        let sign = arena.int(i64::from(sign));
        let shifted = arena.lshr(WORD, q, sign);
        let one = arena.int(1);
        let bit = arena.bit_and(WORD, shifted, one);
        let two = arena.int(2);
        let doubled = arena.mul(half, two, bit);
        let one = arena.int(1);
        arena.sub(half, doubled, one)
    }))
}

/// `a ^ b` over 32-bit words, with `x ^ 0 = x` applied here since the arena folds no widths.
fn xor(arena: &mut ExprArena, a: ExprId, b: ExprId) -> ExprId {
    match (arena.as_int_const(a), arena.as_int_const(b)) {
        (Some(x), Some(y)) => arena.int(x ^ y),
        (Some(0), _) => b,
        (_, Some(0)) => a,
        _ => arena.bit_xor(WORD, a, b),
    }
}
