//! The float formats a word's bits are read at: a concrete integer is a bit pattern until an
//! instruction reads it at a type, and then it is the exact real those bits encode (IEEE 754's
//! binary16/32/64, bfloat16, and OCP's E4M3 and E5M2). NaN encodes no real, so a reading of one
//! is an error; every finite value of these formats is dyadic, so f64 decoding is exact.

use std::fmt;

use crate::symbolic_full::{ExprArena, ExprId, Real, Width};

use super::exponent::frexp;

/// A float format of at most 64 bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FloatFormat {
    F16,
    Bf16,
    F32,
    F64,
    E4m3,
    E5m2,
}

/// The two OCP 8-bit formats: E4M3 (no infinity; AMD's `fp8`) and E5M2 (AMD's `bf8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum F8Format {
    E4m3,
    E5m2,
}

impl From<F8Format> for FloatFormat {
    fn from(format: F8Format) -> FloatFormat {
        match format {
            F8Format::E4m3 => FloatFormat::E4m3,
            F8Format::E5m2 => FloatFormat::E5m2,
        }
    }
}

/// Bits that encode no real: a NaN of `format`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NanBits {
    pub format: FloatFormat,
    pub bits: u64,
}

impl fmt::Display for NanBits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:?} bit pattern {:#x} encodes NaN, which Revolta's real-valued model cannot represent",
            self.format, self.bits
        )
    }
}

impl std::error::Error for NanBits {}

/// A format's fields: the bias is `2^(exponent_bits - 1) - 1`, and the top exponent code holds
/// the infinities and NaNs unless the format has no infinity (E4M3, whose only NaN is the
/// all-ones mantissa at that code).
#[derive(Clone, Copy)]
struct Layout {
    exponent_bits: u32,
    mantissa_bits: u32,
    infinite: bool,
}

impl Layout {
    fn bias(self) -> i32 {
        (1 << (self.exponent_bits - 1)) - 1
    }

    fn exponent_max(self) -> u64 {
        (1 << self.exponent_bits) - 1
    }

    fn mantissa_mask(self) -> u64 {
        (1 << self.mantissa_bits) - 1
    }

    fn sign_bit(self) -> u64 {
        1 << (self.exponent_bits + self.mantissa_bits)
    }
}

impl FloatFormat {
    pub fn width(self) -> Width {
        match self {
            FloatFormat::F16 | FloatFormat::Bf16 => Width(16),
            FloatFormat::F32 => Width(32),
            FloatFormat::F64 => Width(64),
            FloatFormat::E4m3 | FloatFormat::E5m2 => Width(8),
        }
    }

    fn layout(self) -> Layout {
        let (exponent_bits, mantissa_bits, infinite) = match self {
            FloatFormat::F16 => (5, 10, true),
            FloatFormat::Bf16 => (8, 7, true),
            FloatFormat::F32 => (8, 23, true),
            FloatFormat::F64 => (11, 52, true),
            FloatFormat::E4m3 => (4, 3, false),
            FloatFormat::E5m2 => (5, 2, true),
        };
        Layout {
            exponent_bits,
            mantissa_bits,
            infinite,
        }
    }

    /// The value the low `width` bits of `bits` encode; `None` for a NaN.
    pub fn decode(self, bits: u64) -> Option<f64> {
        let layout = self.layout();
        match self {
            FloatFormat::F32 => return finite(f64::from(f32::from_bits(bits as u32))),
            FloatFormat::F64 => return finite(f64::from_bits(bits)),
            _ => {}
        }
        let sign = if bits & layout.sign_bit() != 0 {
            -1.0
        } else {
            1.0
        };
        let exponent = (bits >> layout.mantissa_bits) & layout.exponent_max();
        let mantissa = bits & layout.mantissa_mask();
        let magnitude = if exponent == layout.exponent_max() && layout.infinite {
            if mantissa != 0 {
                return None;
            }
            f64::INFINITY
        } else if exponent == layout.exponent_max() && mantissa == layout.mantissa_mask() {
            return None;
        } else if exponent == 0 {
            mantissa as f64 * 2f64.powi(1 - layout.bias() - layout.mantissa_bits as i32)
        } else {
            let fraction = mantissa as f64 / (layout.mantissa_mask() + 1) as f64;
            (1.0 + fraction) * 2f64.powi(exponent as i32 - layout.bias())
        };
        Some(sign * magnitude)
    }

    /// The bits that encode `value` exactly; a magnitude of at most half the least subnormal,
    /// which rounds to zero in every rounding mode, encodes as zero. `None` for any other value
    /// the format cannot hold exactly, and for an infinity in a format without one.
    pub fn encode(self, value: &Real) -> Option<u64> {
        let layout = self.layout();
        let sign = if *value < Real::zero() {
            layout.sign_bit()
        } else {
            0
        };
        let magnitude = value.abs();
        if magnitude <= self.half_least_subnormal() {
            return Some(sign);
        }
        let magnitude = magnitude.to_f64();
        let bits = match self {
            FloatFormat::F32 => u64::from((magnitude as f32).to_bits()),
            FloatFormat::F64 => magnitude.to_bits(),
            _ => encode_layout(magnitude, layout)?,
        };
        let bits = sign | bits;
        let decoded = Real::from_f64(self.decode(bits)?).ok()?;
        (decoded == *value).then_some(bits)
    }

    /// Half the format's least subnormal, `2^-(bias + mantissa_bits)`, exact.
    fn half_least_subnormal(self) -> Real {
        let layout = self.layout();
        let shift = layout.bias() as u32 + layout.mantissa_bits;
        let denominator = rug::Integer::from(1) << shift;
        Real::from_rational(rug::Rational::from((rug::Integer::from(1), denominator)))
    }
}

/// `value` unless it is a NaN.
fn finite(value: f64) -> Option<f64> {
    (!value.is_nan()).then_some(value)
}

/// The unsigned bits of a positive `magnitude` in `layout`, before the check that they decode
/// back to it; a wrong guess for a value the format cannot hold fails that check.
fn encode_layout(magnitude: f64, layout: Layout) -> Option<u64> {
    if magnitude.is_infinite() {
        return layout
            .infinite
            .then(|| layout.exponent_max() << layout.mantissa_bits);
    }
    let (fraction, exponent) = frexp(magnitude);
    let biased = exponent - 1 + layout.bias();
    let unit = (layout.mantissa_mask() + 1) as f64;
    let (biased, mantissa) = if biased >= 1 {
        (biased as u64, (fraction * 2.0 - 1.0) * unit)
    } else {
        let shift = layout.bias() - 1 + layout.mantissa_bits as i32;
        (0, magnitude * 2f64.powi(shift))
    };
    if mantissa.fract() != 0.0 || mantissa >= unit {
        return None;
    }
    Some((biased << layout.mantissa_bits) | mantissa as u64)
}

/// The real `bits` encode at `format`, as a constant; `None` for a NaN.
pub fn constant(arena: &mut ExprArena, format: FloatFormat, bits: u64) -> Option<ExprId> {
    let value = format.decode(bits)?;
    Some(
        arena
            .float_from_f64(value)
            .expect("a decoded float is not a NaN"),
    )
}

/// `e` read at `format`: a concrete integer is the float its bits encode, and anything else (a
/// symbolic value, a float constant, an undefined value) is already the value it holds.
pub fn read(arena: &mut ExprArena, format: FloatFormat, e: ExprId) -> Result<ExprId, NanBits> {
    let Some(bits) = arena.as_int_const(e) else {
        return Ok(e);
    };
    let bits = bits as u64;
    constant(arena, format, bits).ok_or(NanBits { format, bits })
}

/// The two values of `lane` packed in `bits`, the low lane first; `None` if either is a NaN,
/// or for 64-bit lanes, which no word holds two of.
pub fn decode_pair(bits: u64, lane: FloatFormat) -> Option<(f64, f64)> {
    let width = u32::from(lane.width().0);
    if width >= 64 {
        return None;
    }
    let mask = (1u64 << width) - 1;
    Some((
        lane.decode(bits & mask)?,
        lane.decode((bits >> width) & mask)?,
    ))
}

#[cfg(test)]
// Binary literals are grouped by (sign, exponent, mantissa) fields.
#[allow(clippy::unusual_byte_groupings)]
mod tests {
    use super::*;

    #[test]
    fn one_at_each_format() {
        assert_eq!(FloatFormat::F16.decode(0x3C00), Some(1.0));
        assert_eq!(FloatFormat::Bf16.decode(0x3F80), Some(1.0));
        assert_eq!(FloatFormat::F32.decode(0x3F80_0000), Some(1.0));
        assert_eq!(FloatFormat::F64.decode(0x3FF0_0000_0000_0000), Some(1.0));
        assert_eq!(FloatFormat::E4m3.decode(0b0_0111_000), Some(1.0));
        assert_eq!(FloatFormat::E5m2.decode(0b0_01111_00), Some(1.0));
    }

    #[test]
    fn f16_and_bf16_extremes() {
        assert_eq!(FloatFormat::F16.decode(0xC000), Some(-2.0));
        assert_eq!(FloatFormat::F16.decode(0x7BFF), Some(65504.0));
        assert_eq!(FloatFormat::F16.decode(0x0001), Some(2f64.powi(-24)));
        assert_eq!(FloatFormat::F16.decode(0x7C00), Some(f64::INFINITY));
        assert_eq!(FloatFormat::F16.decode(0x7C01), None);
        assert_eq!(FloatFormat::F16.decode(0x7E00), None);
        assert_eq!(FloatFormat::Bf16.decode(0xC0A0), Some(-5.0));
        assert_eq!(FloatFormat::Bf16.decode(0x7F80), Some(f64::INFINITY));
        assert_eq!(FloatFormat::Bf16.decode(0x7FC0), None);
        assert_eq!(FloatFormat::F32.decode(0xC0A0_0000), Some(-5.0));
        assert_eq!(FloatFormat::F32.decode(0x7FC0_0000), None);
        assert_eq!(FloatFormat::F64.decode(0x7FF8_0000_0000_0000), None);
    }

    #[test]
    fn e4m3_has_no_infinity_and_one_nan_per_sign() {
        let e4m3 = FloatFormat::E4m3;
        assert_eq!(e4m3.decode(0x00), Some(0.0));
        assert!(e4m3.decode(0x80).unwrap().is_sign_negative());
        assert_eq!(e4m3.decode(0b1_0111_000), Some(-1.0));
        assert_eq!(e4m3.decode(0b0_1111_110), Some(448.0));
        assert_eq!(e4m3.decode(0b1_1111_110), Some(-448.0));
        assert_eq!(e4m3.decode(0b0_0000_001), Some(2f64.powi(-9)));
        assert_eq!(e4m3.decode(0b0_0001_000), Some(2f64.powi(-6)));
        assert!(e4m3.decode(0b0_1111_000).is_some());
        assert!(e4m3.decode(0b0_1111_101).is_some());
        assert_eq!(e4m3.decode(0x7f), None);
        assert_eq!(e4m3.decode(0xff), None);
    }

    #[test]
    fn e5m2_is_f16_upper_byte() {
        let e5m2 = FloatFormat::E5m2;
        assert_eq!(e5m2.decode(0b0_10000_11), Some(3.5));
        assert_eq!(e5m2.decode(0b0_11110_11), Some(57344.0));
        assert_eq!(e5m2.decode(0b0_00000_01), Some(2f64.powi(-16)));
        assert_eq!(e5m2.decode(0b0_00001_00), Some(2f64.powi(-14)));
        assert_eq!(e5m2.decode(0b1_11111_00), Some(f64::NEG_INFINITY));
        for byte in [0x7d, 0x7e, 0x7f, 0xfd, 0xfe, 0xff] {
            assert_eq!(e5m2.decode(byte), None, "byte {byte:#04x}");
        }
        for byte in 0..=u8::MAX {
            let as_f16 = FloatFormat::F16.decode(u64::from(byte) << 8);
            assert_eq!(e5m2.decode(u64::from(byte)), as_f16, "byte {byte:#04x}");
        }
    }

    #[test]
    fn pairs_read_the_low_lane_first() {
        assert_eq!(decode_pair(0x4000_3C00, FloatFormat::F16), Some((1.0, 2.0)));
        assert_eq!(
            decode_pair(0x4000_3F80, FloatFormat::Bf16),
            Some((1.0, 2.0))
        );
        assert_eq!(
            decode_pair(0x4000_0000_3F80_0000, FloatFormat::F32),
            Some((1.0, 2.0))
        );
        assert_eq!(decode_pair(0x4038, FloatFormat::E4m3), Some((1.0, 2.0)));
        assert_eq!(decode_pair(0x7E00_3C00, FloatFormat::F16), None);
        assert_eq!(decode_pair(0x3F80_0000_7FC0_0000, FloatFormat::F32), None);
        assert_eq!(decode_pair(0, FloatFormat::F64), None);
    }

    /// Every code of the narrow formats that encodes a real encodes back to itself, and a
    /// value a format cannot hold exactly has no code, except a tiny one, which is zero.
    #[test]
    fn encoding_inverts_decoding() {
        for format in [
            FloatFormat::F16,
            FloatFormat::Bf16,
            FloatFormat::E4m3,
            FloatFormat::E5m2,
        ] {
            let codes = 1u64 << u32::from(format.width().0);
            for bits in 0..codes {
                let Some(value) = format.decode(bits) else {
                    continue;
                };
                let real = Real::from_f64(value).unwrap();
                let expected = if value == 0.0 { 0 } else { bits };
                assert_eq!(format.encode(&real), Some(expected), "{format:?} {bits:#x}");
            }
        }
        assert_eq!(
            FloatFormat::F32.encode(&Real::from_f64(-1.5).unwrap()),
            Some(0xBFC0_0000)
        );
        assert_eq!(
            FloatFormat::F64.encode(&Real::from_f64(0.1).unwrap()),
            Some(0.1f64.to_bits())
        );
        assert_eq!(FloatFormat::F32.encode(&Real::from_f64(0.1).unwrap()), None);
        assert_eq!(
            FloatFormat::E4m3.encode(&Real::from_f64(3.0).unwrap()),
            Some(0x44)
        );
        assert_eq!(
            FloatFormat::E4m3.encode(&Real::from_f64(3.1).unwrap()),
            None
        );
        assert_eq!(
            FloatFormat::E4m3.encode(&Real::from_f64(2f64.powi(-10)).unwrap()),
            Some(0)
        );
        assert_eq!(
            FloatFormat::E4m3.encode(&Real::from_f64(-2f64.powi(-10)).unwrap()),
            Some(0x80)
        );
        assert_eq!(
            FloatFormat::E4m3.encode(&Real::from_f64(f64::INFINITY).unwrap()),
            None
        );
        assert_eq!(
            FloatFormat::E5m2.encode(&Real::from_f64(f64::INFINITY).unwrap()),
            Some(0x7c)
        );
    }

    #[test]
    fn reading_decodes_only_concrete_integers() {
        let mut arena = ExprArena::new();
        let bits = arena.int(0x3F80_0000);
        let one = read(&mut arena, FloatFormat::F32, bits).unwrap();
        assert_eq!(arena.display_expr(one), "1");
        let real = arena.float_from_f64(1.5).unwrap();
        let symbol = arena.symbol();
        let undefined = arena.undefined();
        for e in [real, symbol, undefined] {
            assert_eq!(read(&mut arena, FloatFormat::F32, e), Ok(e));
        }
        let nan = arena.int(0x7FC0_0000);
        assert_eq!(
            read(&mut arena, FloatFormat::F32, nan),
            Err(NanBits {
                format: FloatFormat::F32,
                bits: 0x7FC0_0000
            })
        );
    }
}
