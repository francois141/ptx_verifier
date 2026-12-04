//! PTX's byte permute as the shifts and masks that move each byte, so the bit tracer reads
//! through it and a spec's field extraction matches.

use super::extract_bitfield;
use crate::symbolic_full as full;
use crate::symbolic_simplified as simplified;

/// `prmt` as the or of its four result bytes, each moved into place. A sign-filled byte is
/// its source byte's top bit times `0xff`.
pub(super) fn lower_prmt(
    target: &mut simplified::ExprArena,
    a: simplified::ExprId,
    b: simplified::ExprId,
    selector: full::PrmtSelector,
) -> simplified::ExprId {
    let mut word = target.int(0);
    for (result_byte, from) in (0..).zip(selector.bytes()) {
        let operand = from.operand.of(a, b);
        let byte = match from.take {
            full::ByteTake::Value => extract_bitfield(target, operand, 8 * from.byte, 8),
            full::ByteTake::Sign => {
                let sign = extract_bitfield(target, operand, 8 * from.byte + 7, 1);
                let ones = target.int(0xff);
                target.mul(sign, ones)
            }
        };
        let place = target.int(8 * result_byte);
        let placed = target.shl(byte, place);
        word = target.bit_or(word, placed);
    }
    word
}
