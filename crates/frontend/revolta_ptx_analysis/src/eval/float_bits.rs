//! Concrete bit patterns read at PTX's float types: each type names a format of
//! `revolta_expr::arithmetic::reading::encoding`, which decodes the bits; a NaN encoding is a
//! loud error here, with the instruction it reached.

use crate::frontend::ast::ScalarType;

use crate::eval::error::{EvalError, EvalResult};
use crate::ir::InstrId;
use crate::ir::types::ScalarTypeExt;
use revolta_expr::arithmetic::reading::encoding;
use revolta_expr::symbolic_full::{ExprArena, ExprId};

/// Read `e` at float/fp8 type `ty`: a concrete `IntConst` decodes at `ty`'s
/// width (`0x3F800000` is 1.0). NaN is a loud error (not representable);
/// symbolic values, float constants and pairs pass through.
pub fn decode_float_bits(
    arena: &mut ExprArena,
    pc: InstrId,
    ty: ScalarType,
    e: ExprId,
) -> EvalResult<ExprId> {
    let Some(format) = ty.float_format() else {
        return Ok(e);
    };
    encoding::read(arena, format, e).map_err(|nan| EvalError::Unsupported {
        pc,
        what: format!("{ty:?} operand {nan}"),
    })
}

/// The two lanes of `lane_ty` a packed pattern `bits` holds, the low lane first (`Value::Pair`
/// order): `F16`/`Bf16` lanes of a 32-bit pattern, `F32` of a 64-bit one, `E4m3` of a 16-bit
/// one. A NaN lane is a loud error.
pub fn decode_pair_bits(
    arena: &mut ExprArena,
    pc: InstrId,
    bits: u64,
    lane_ty: ScalarType,
) -> EvalResult<(ExprId, ExprId)> {
    let format = lane_ty
        .float_format()
        .unwrap_or_else(|| panic!("decode_pair_bits at non-float lane type {lane_ty:?}"));
    let (lo, hi) = encoding::decode_pair(bits, format).ok_or_else(|| EvalError::Unsupported {
        pc,
        what: format!(
            "{lane_ty:?} pair bit pattern {bits:#x} has a NaN lane, which Revolta's real-valued \
             model cannot represent"
        ),
    })?;
    let constant = |arena: &mut ExprArena, value: f64| {
        arena
            .float_from_f64(value)
            .expect("a decoded lane is not a NaN")
    };
    Ok((constant(arena, lo), constant(arena, hi)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc() -> InstrId {
        use id_collections::Id;
        InstrId::from_index(0)
    }

    /// Decode the concrete integer `bits` at `ty` and render the result.
    fn decode(ty: ScalarType, bits: i64) -> EvalResult<String> {
        let mut arena = ExprArena::new();
        let e = arena.int(bits);
        let r = decode_float_bits(&mut arena, pc(), ty, e)?;
        Ok(arena.display_expr(r))
    }

    fn expect_nan_error(ty: ScalarType, bits: i64) {
        match decode(ty, bits) {
            Err(EvalError::Unsupported { what, .. }) => assert!(what.contains("NaN"), "{what}"),
            other => panic!("expected a NaN rejection for {ty:?} {bits:#x}, got {other:?}"),
        }
    }

    #[test]
    fn test_decode_float_bits_reads_each_type_at_its_own_width() {
        assert_eq!(decode(ScalarType::F32, 0x3F80_0000).unwrap(), "1");
        assert_eq!(decode(ScalarType::Tf32, 0x3F80_0000).unwrap(), "1");
        assert_eq!(decode(ScalarType::F64, 0x3FF0_0000_0000_0000).unwrap(), "1");
        assert_eq!(decode(ScalarType::F16, 0x3C00).unwrap(), "1");
        assert_eq!(decode(ScalarType::Bf16, 0x3F80).unwrap(), "1");
        assert_eq!(decode(ScalarType::E4m3, 0x38).unwrap(), "1");
        assert_eq!(decode(ScalarType::E5m2, 0x3C).unwrap(), "1");
        assert_eq!(decode(ScalarType::F32, 0xC0A0_0000).unwrap(), "-5");
        assert_eq!(decode(ScalarType::F16, 0xFC00).unwrap(), "-inf");
    }

    #[test]
    fn test_decode_float_bits_rejects_nan_encodings() {
        expect_nan_error(ScalarType::F32, 0x7FC0_0000);
        expect_nan_error(ScalarType::F64, 0x7FF8_0000_0000_0000);
        expect_nan_error(ScalarType::F16, 0x7E00);
        expect_nan_error(ScalarType::Bf16, 0x7FC0);
        expect_nan_error(ScalarType::E4m3, 0x7F);
        expect_nan_error(ScalarType::E5m2, 0x7E);
    }

    /// Only a concrete `IntConst` at a scalar float type is decoded: integer
    /// and packed-pair types, genuine float constants, and non-constant
    /// values come back as the same `ExprId`.
    #[test]
    fn test_decode_float_bits_passes_everything_else_through() {
        let mut arena = ExprArena::new();
        let bits = arena.int(0x3F80_0000);
        for ty in [ScalarType::U32, ScalarType::B32, ScalarType::F16x2] {
            assert_eq!(decode_float_bits(&mut arena, pc(), ty, bits).unwrap(), bits);
        }
        let real = arena.float_from_f64(1.5).unwrap();
        let symbol = arena.symbol();
        let undefined = arena.undefined();
        for e in [real, symbol, undefined] {
            assert_eq!(
                decode_float_bits(&mut arena, pc(), ScalarType::F32, e).unwrap(),
                e
            );
        }
    }

    #[test]
    fn test_decode_pair_bits_low_lane_first() {
        let mut arena = ExprArena::new();
        let (lo, hi) = decode_pair_bits(&mut arena, pc(), 0x4000_3C00, ScalarType::F16).unwrap();
        assert_eq!(arena.display_expr(lo), "1");
        assert_eq!(arena.display_expr(hi), "2");
        let (lo, hi) = decode_pair_bits(&mut arena, pc(), 0x4038, ScalarType::E4m3).unwrap();
        assert_eq!(arena.display_expr(lo), "1");
        assert_eq!(arena.display_expr(hi), "2");
        match decode_pair_bits(&mut arena, pc(), 0x7E00_3C00, ScalarType::F16) {
            Err(EvalError::Unsupported { what, .. }) => assert!(what.contains("NaN"), "{what}"),
            other => panic!("expected a NaN rejection, got {other:?}"),
        }
    }
}
