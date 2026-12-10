//! Scalar instructions (memory, moves, ALU operations, comparisons, no-ops and waits) for a
//! wave, as another `impl Interpreter`. The ALU operates on concrete words.

use crate::ir::{
    ExecCopy, ExecOrder, LaneMask, LoweredInstr, ScalarCmp64Op, ScalarCmpOp, ScalarDst64,
    ScalarLoadDst, ScalarOp32, ScalarOp64, ScalarShift64, ScalarSrc, ScalarSrc64, ScalarUnaryOp32,
    Sgpr,
};

use volta_expr::symbolic_full::{ExprArena, ExprId};

use super::simplify;
use super::wave::{LgkmInFlight, WaveId, WaveRegisters};
use super::word::Word;
use super::{EvalError, Interpreter};

/// Read-only kernel argument bytes at a concrete device address.
pub(super) struct KernargBuffer<'a> {
    pub address: u64,
    pub bytes: &'a [u8],
}

impl KernargBuffer<'_> {
    pub(super) fn contains(&self, address: u64) -> bool {
        address
            .checked_sub(self.address)
            .is_some_and(|offset| offset < self.bytes.len() as u64)
    }

    fn load_dwords<const N: usize>(&self, address: u64) -> Result<[u32; N], EvalError> {
        // Require the entire read to lie inside the argument buffer.
        let bytes = address
            .checked_sub(self.address)
            .and_then(|offset| usize::try_from(offset).ok())
            .and_then(|start| start.checked_add(4 * N).map(|end| (start, end)))
            .and_then(|(start, end)| self.bytes.get(start..end))
            .ok_or(EvalError::KernargRead { address })?;
        Ok(std::array::from_fn(|i| {
            let start = i * 4;
            u32::from_le_bytes([
                bytes[start],
                bytes[start + 1],
                bytes[start + 2],
                bytes[start + 3],
            ])
        }))
    }
}

impl Interpreter<'_> {
    /// Execute a scalar instruction once for `wave`, which must be XNACK-disabled.
    /// Instructions must have passed lowering.
    pub(crate) fn execute_scalar(
        &mut self,
        wave: WaveId,
        instruction: &LoweredInstr,
    ) -> Result<(), EvalError> {
        match instruction {
            LoweredInstr::ScalarLoad { dst, base, offset } => match *dst {
                ScalarLoadDst::Dword(reg) => self.scalar_load(wave, [reg], *base, *offset),
                ScalarLoadDst::Dwordx2(regs) => self.scalar_load(wave, regs, *base, *offset),
                ScalarLoadDst::Dwordx4(regs) => self.scalar_load(wave, regs, *base, *offset),
                ScalarLoadDst::Dwordx8(regs) => self.scalar_load(wave, regs, *base, *offset),
                ScalarLoadDst::Dwordx16(regs) => self.scalar_load(wave, regs, *base, *offset),
            },
            LoweredInstr::MovScalar32 { dst, src } => {
                let registers = &mut self.waves[wave].registers;
                let value = match *src {
                    ScalarSrc::Sgpr(reg) => registers.read_sgpr(reg)?,
                    ScalarSrc::Const(bits) => self.arena.int(i64::from(bits)),
                };
                registers.write_sgpr(*dst, value)
            }
            LoweredInstr::MovScalar64 { dst, src } => {
                let value = self.read_scalar64(wave, *src)?;
                self.write_scalar64(wave, *dst, value)
            }
            LoweredInstr::ScalarUnary32 { op, dst, src } => {
                let word = self.read_scalar_word(wave, *src)?;
                let (value, scc) = match op {
                    ScalarUnaryOp32::AbsI32 => ((word as i32).unsigned_abs(), Some(word != 0)),
                    ScalarUnaryOp32::BRevB32 => (word.reverse_bits(), None),
                };
                self.write_scalar_word(wave, *dst, value, scc)
            }
            LoweredInstr::ScalarBitCount64 { dst, src } => {
                let count = self.read_scalar64(wave, *src)?.count_ones();
                self.write_scalar_word(wave, *dst, count, Some(count != 0))
            }
            LoweredInstr::ScalarBitSet32 { dst, bit, value } => {
                let bit = self.read_scalar_word(wave, *bit)? & 31;
                let word = self.read_scalar_word(wave, ScalarSrc::Sgpr(*dst))?;
                let word = if *value {
                    word | 1 << bit
                } else {
                    word & !(1 << bit)
                };
                self.write_scalar_word(wave, *dst, word, None)
            }
            LoweredInstr::ScalarOp32 {
                op,
                dst,
                src0,
                src1,
            } => {
                let a = self.read_scalar_word(wave, *src0)?;
                let b = self.read_scalar_word(wave, *src1)?;
                let (value, scc) = scalar_op32(&self.waves[wave].registers, *op, a, b)?;
                self.write_scalar_word(wave, *dst, value, scc)
            }
            LoweredInstr::ScalarOp64 {
                op,
                dst,
                src0,
                src1,
            } => {
                let (a, b) = match (
                    self.read_scalar64(wave, *src0),
                    self.read_scalar64(wave, *src1),
                ) {
                    (Ok(a), Ok(b)) => (a, b),
                    (
                        Err(
                            EvalError::SymbolicSgpr(_)
                            | EvalError::SymbolicVcc { .. }
                            | EvalError::SymbolicExec,
                        ),
                        _,
                    )
                    | (
                        _,
                        Err(
                            EvalError::SymbolicSgpr(_)
                            | EvalError::SymbolicVcc { .. }
                            | EvalError::SymbolicExec,
                        ),
                    ) if *op != ScalarOp64::CSelectB64 => {
                        return self.lane_mask_op64(wave, *op, *dst, *src0, *src1);
                    }
                    (Err(EvalError::UninitializedSgpr(reg)), Ok(b)) => {
                        let registers = &self.waves[wave].registers;
                        let a = absorbed(registers, *op, Operand64::First, b)
                            .ok_or(EvalError::UninitializedSgpr(reg))?;
                        (a, b)
                    }
                    (Ok(a), Err(EvalError::UninitializedSgpr(reg))) => {
                        let registers = &self.waves[wave].registers;
                        let b = absorbed(registers, *op, Operand64::Second, a)
                            .ok_or(EvalError::UninitializedSgpr(reg))?;
                        (a, b)
                    }
                    (a, b) => (a?, b?),
                };
                let registers = &mut self.waves[wave].registers;
                let value = scalar_op64(registers, *op, a, b)?;
                if *op != ScalarOp64::CSelectB64 {
                    registers.write_scc(value != 0);
                }
                self.write_scalar64(wave, *dst, value)
            }
            LoweredInstr::ExecOp64 {
                op,
                order,
                copy,
                dst,
                src,
            } => {
                if self.waves[wave].conditions.is_some()
                    || matches!(
                        self.read_scalar64(wave, *src),
                        Err(EvalError::SymbolicSgpr(_) | EvalError::SymbolicVcc { .. })
                    )
                {
                    return self.lane_exec_op64(wave, *op, *order, *copy, *dst, *src);
                }
                let saved = self.waves[wave].exec;
                let src = self.read_scalar64(wave, *src)?;
                let (a, b) = match order {
                    ExecOrder::SrcExec => (src, saved),
                    ExecOrder::ExecSrc => (saved, src),
                };
                let registers = &mut self.waves[wave].registers;
                let exec = scalar_op64(registers, *op, a, b)?;
                registers.write_scc(exec != 0);
                let copied = match copy {
                    ExecCopy::Saved => saved,
                    ExecCopy::Written => exec,
                };
                // The destination is written first, so a rejected write leaves EXEC as it was.
                self.write_scalar64(wave, *dst, copied)?;
                self.waves[wave].exec = exec;
                Ok(())
            }
            LoweredInstr::ShiftScalar64 {
                op,
                dst,
                src,
                shift,
            } => {
                let value = self.read_scalar64(wave, *src)?;
                let shift = self.read_scalar_word(wave, *shift)? & 63;
                let value = match op {
                    ScalarShift64::LShlB64 => value << shift,
                    ScalarShift64::LShrB64 => value >> shift,
                    ScalarShift64::AShrI64 => ((value as i64) >> shift) as u64,
                };
                let registers = &mut self.waves[wave].registers;
                registers.write_scc(value != 0);
                registers.write_sgpr_pair(&mut self.arena, *dst, value)
            }
            LoweredInstr::BfeI64Scalar { dst, src, field } => {
                let value = bfe_i64(
                    self.read_scalar64(wave, *src)?,
                    self.read_scalar_word(wave, *field)?,
                );
                let registers = &mut self.waves[wave].registers;
                registers.write_scc(value != 0);
                registers.write_sgpr_pair(&mut self.arena, *dst, value)
            }
            LoweredInstr::ScalarCmp { op, src0, src1 } => {
                let a = self.read_scalar_word(wave, *src0)?;
                let b = self.read_scalar_word(wave, *src1)?;
                let (signed_a, signed_b) = (a as i32, b as i32);
                let scc = match op {
                    ScalarCmpOp::LtI32 => signed_a < signed_b,
                    ScalarCmpOp::EqI32 | ScalarCmpOp::EqU32 => a == b,
                    ScalarCmpOp::LeI32 => signed_a <= signed_b,
                    ScalarCmpOp::GtI32 => signed_a > signed_b,
                    ScalarCmpOp::LgI32 | ScalarCmpOp::LgU32 => a != b,
                    ScalarCmpOp::GeI32 => signed_a >= signed_b,
                    ScalarCmpOp::LtU32 => a < b,
                    ScalarCmpOp::LeU32 => a <= b,
                    ScalarCmpOp::GtU32 => a > b,
                    ScalarCmpOp::GeU32 => a >= b,
                    ScalarCmpOp::BitCmp0B32 => (a >> (b & 31)) & 1 == 0,
                    ScalarCmpOp::BitCmp1B32 => (a >> (b & 31)) & 1 == 1,
                };
                self.waves[wave].registers.write_scc(scc);
                Ok(())
            }
            LoweredInstr::ScalarCmp64 { op, src0, src1 } => {
                let a = self.read_scalar64(wave, *src0)?;
                let b = self.read_scalar64(wave, *src1)?;
                let scc = match op {
                    ScalarCmp64Op::EqU64 => a == b,
                    ScalarCmp64Op::LgU64 => a != b,
                };
                self.waves[wave].registers.write_scc(scc);
                Ok(())
            }
            LoweredInstr::BitCmpScalar64 {
                src,
                index,
                expected,
            } => {
                let value = self.read_scalar64(wave, *src)?;
                let index = self.read_scalar_word(wave, *index)? & 63;
                let bit = (value >> index) & 1 == 1;
                self.waves[wave].registers.write_scc(bit == *expected);
                Ok(())
            }
            LoweredInstr::ReadFirstLane { dst, src } => {
                // The source lane is the lowest active one, or lane 0 when none is active
                // (CDNA4 §12.8).
                let exec = self.waves[wave].exec;
                let lane = if exec == 0 {
                    0
                } else {
                    exec.trailing_zeros() as usize
                };
                let registers = &mut self.waves[wave].registers;
                let value = registers.read_vgpr(&self.arena, lane, *src)?;
                registers.write_sgpr(*dst, value)
            }
            LoweredInstr::ReadLane { dst, src, lane } => {
                let lane = self.read_scalar_word(wave, *lane)? as usize % 64;
                let registers = &mut self.waves[wave].registers;
                let value = registers.read_vgpr(&self.arena, lane, *src)?;
                registers.write_sgpr(*dst, value)
            }
            LoweredInstr::WriteLane { dst, src, lane } => {
                let lane = self.read_scalar_word(wave, *lane)? as usize % 64;
                let value = match *src {
                    ScalarSrc::Sgpr(reg) => self.waves[wave].registers.read_sgpr(reg)?,
                    ScalarSrc::Const(bits) => self.arena.int(i64::from(bits)),
                };
                self.waves[wave].registers.write_vgpr(lane, *dst, value)
            }
            LoweredInstr::Nop => Ok(()),
            LoweredInstr::WaitCnt { vmcnt, lgkmcnt } => {
                let scalar_load_in_flight = self.waves[wave]
                    .lgkm_in_flight
                    .iter()
                    .any(|instruction| matches!(instruction, LgkmInFlight::Scalar { .. }));
                // Scalar loads return out of order, so only lgkmcnt(0) says which are ready; a
                // partial wait with one in flight is not modeled (issue #19).
                if lgkmcnt.is_some_and(|n| n != 0) && scalar_load_in_flight {
                    return Err(EvalError::UnsupportedInstruction);
                }
                if let Some(outstanding) = vmcnt {
                    let registers = &mut self.waves[wave].registers;
                    let lds_loads = registers.finish_vm_loads(usize::from(*outstanding));
                    let pc = self.waves[wave].pc;
                    self.record_vm_wait(wave, pc, usize::from(*outstanding), &lds_loads);
                }
                if let Some(outstanding) = lgkmcnt {
                    let pc = self.waves[wave].pc;
                    self.wait_lgkm(wave, pc, usize::from(*outstanding));
                }
                Ok(())
            }
            _ => Err(EvalError::UnsupportedInstruction),
        }
    }

    /// Load `N` words from kernel arguments or global inputs into `dst`, pending until a wait.
    fn scalar_load<const N: usize>(
        &mut self,
        wave: WaveId,
        dst: [Sgpr; N],
        base: [Sgpr; 2],
        offset: u32,
    ) -> Result<(), EvalError> {
        let registers = &mut self.waves[wave].registers;
        // Read both address words before marking any overlapping destinations pending.
        let base_address = registers.read_concrete_address(&self.arena, base)?;
        // Scalar loads ignore the low two bits of each address component (CDNA4 §8.2.1.1).
        let address = (base_address & !3)
            .checked_add(u64::from(offset & !3))
            .ok_or(EvalError::AddressOverflow)?;
        address
            .checked_add(4 * N as u64 - 1)
            .ok_or(EvalError::AddressOverflow)?;

        // Argument words are concrete; global inputs keep their symbolic array identities.
        let values = if self.kernarg.contains(address) {
            self.kernarg
                .load_dwords::<N>(address)?
                .map(|word| self.arena.int(i64::from(word)))
        } else {
            // Scalar registers hold single values, so a bf16 input is not loaded into one.
            let mut load = |address: u64| match self.global.load_dword(address, &mut self.arena)? {
                Word::Value(value) => Ok(value),
                Word::Bf16 { .. } => Err(EvalError::GlobalRead { address }),
            };
            let first = load(address)?;
            let mut values = [first; N];
            for (i, value) in values.iter_mut().enumerate().skip(1) {
                *value = load(address + 4 * i as u64)?;
            }
            values
        };
        registers.start_scalar_load(dst, values)?;
        let dst = dst.to_vec();
        let scalar_load = LgkmInFlight::Scalar { dst, op: None };
        self.waves[wave].lgkm_in_flight.push_back(scalar_load);
        Ok(())
    }
}

impl Interpreter<'_> {
    fn read_scalar_word(&self, wave: WaveId, src: ScalarSrc) -> Result<u32, EvalError> {
        match src {
            ScalarSrc::Sgpr(reg) => self.waves[wave].registers.read_sgpr_word(&self.arena, reg),
            ScalarSrc::Const(bits) => Ok(bits),
        }
    }

    /// Write `value` to `dst`, and `scc` to SCC unless the operation leaves it unchanged.
    fn write_scalar_word(
        &mut self,
        wave: WaveId,
        dst: Sgpr,
        value: u32,
        scc: Option<bool>,
    ) -> Result<(), EvalError> {
        let value = self.arena.int(i64::from(value));
        let registers = &mut self.waves[wave].registers;
        registers.write_sgpr(dst, value)?;
        if let Some(scc) = scc {
            registers.write_scc(scc);
        }
        Ok(())
    }

    /// A 64-bit source's concrete value. A mask that holds a symbolic comparison, EXEC's
    /// included, is rejected, so the caller computes lane by lane instead.
    fn read_scalar64(&self, wave: WaveId, src: ScalarSrc64) -> Result<u64, EvalError> {
        let registers = &self.waves[wave].registers;
        match src {
            ScalarSrc64::Sgprs(pair) => registers.read_sgpr_pair(&self.arena, pair),
            ScalarSrc64::Vcc => registers.read_vcc_mask(&self.arena),
            ScalarSrc64::Exec => match self.waves[wave].conditions {
                Some(_) => Err(EvalError::SymbolicExec),
                None => Ok(self.waves[wave].exec),
            },
            ScalarSrc64::Const(value) => Ok(value),
            ScalarSrc64::SharedBase => Ok(crate::ir::SHARED_APERTURE_BASE),
        }
    }

    /// A bitwise `op` of two lane masks, at least one holding a symbolic comparison, lane by
    /// lane over predicates; SCC is unknown unless the result is concrete.
    fn lane_mask_op64(
        &mut self,
        wave: WaveId,
        op: ScalarOp64,
        dst: ScalarDst64,
        src0: ScalarSrc64,
        src1: ScalarSrc64,
    ) -> Result<(), EvalError> {
        let a = self.read_lane_predicates(wave, src0)?;
        let b = self.read_lane_predicates(wave, src1)?;
        let arena = &mut self.arena;
        let conditions: Vec<ExprId> = a
            .into_iter()
            .zip(b)
            .map(|(a, b)| lane_op64(arena, op, a, b))
            .collect();
        let concrete = conditions
            .iter()
            .enumerate()
            .try_fold(0u64, |mask, (lane, &bit)| {
                arena.as_bool(bit).map(|bit| mask | u64::from(bit) << lane)
            });
        if let Some(value) = concrete {
            self.waves[wave].registers.write_scc(value != 0);
            return self.write_scalar64(wave, dst, value);
        }
        self.write_lane_predicates(wave, dst, conditions)?;
        self.waves[wave].registers.write_unknown_scc();
        Ok(())
    }

    /// An EXEC operation (`s_and_saveexec_b64` and its family) lane by lane over predicates,
    /// once EXEC or its source holds a symbolic comparison.
    fn lane_exec_op64(
        &mut self,
        wave: WaveId,
        op: ScalarOp64,
        order: ExecOrder,
        copy: ExecCopy,
        dst: ScalarDst64,
        src: ScalarSrc64,
    ) -> Result<(), EvalError> {
        let saved = self.exec_predicates(wave);
        let src = self.read_lane_predicates(wave, src)?;
        let arena = &mut self.arena;
        let exec: Vec<ExprId> = saved
            .iter()
            .zip(&src)
            .map(|(&saved, &src)| match order {
                ExecOrder::SrcExec => lane_op64(arena, op, src, saved),
                ExecOrder::ExecSrc => lane_op64(arena, op, saved, src),
            })
            .collect();
        let copied = match copy {
            ExecCopy::Saved => saved,
            ExecCopy::Written => exec.clone(),
        };

        // The destination is written first, so a rejected write leaves EXEC as it was.
        self.write_lane_predicates(wave, dst, copied)?;
        let concrete = exec.iter().all(|&bit| self.arena.as_bool(bit).is_some());
        let any = exec
            .iter()
            .any(|&bit| self.arena.as_bool(bit) == Some(true));
        self.set_exec_predicates(wave, exec)?;
        let registers = &mut self.waves[wave].registers;
        if concrete {
            registers.write_scc(any);
        } else {
            registers.write_unknown_scc();
        }
        Ok(())
    }

    /// Write one predicate per lane to a 64-bit destination: packed into a word when every one
    /// is known, else kept per lane; in EXEC, the wave's new active lanes.
    fn write_lane_predicates(
        &mut self,
        wave: WaveId,
        dst: ScalarDst64,
        predicates: Vec<ExprId>,
    ) -> Result<(), EvalError> {
        let concrete = predicates
            .iter()
            .enumerate()
            .try_fold(0u64, |mask, (lane, &bit)| {
                self.arena
                    .as_bool(bit)
                    .map(|bit| mask | u64::from(bit) << lane)
            });
        let mask = match (dst, concrete) {
            (ScalarDst64::Exec, _) => return self.set_exec_predicates(wave, predicates),
            (_, Some(value)) => return self.write_scalar64(wave, dst, value),
            (ScalarDst64::Sgprs(pair), None) => LaneMask::Sgprs(pair),
            (ScalarDst64::Vcc, None) => LaneMask::Vcc,
        };
        let registers = &mut self.waves[wave].registers;
        registers.write_lane_mask(&mut self.arena, mask, &predicates)
    }

    /// Each lane's bit of a 64-bit source as a predicate, symbolic where a mask holds a
    /// comparison.
    fn read_lane_predicates(
        &mut self,
        wave: WaveId,
        src: ScalarSrc64,
    ) -> Result<Vec<ExprId>, EvalError> {
        let registers = &self.waves[wave].registers;
        let concrete = match src {
            ScalarSrc64::Sgprs(pair) => {
                let mask = LaneMask::Sgprs(pair);
                return (0..64)
                    .map(|lane| registers.read_lane_condition(&mut self.arena, lane, mask))
                    .collect();
            }
            ScalarSrc64::Vcc => return (0..64).map(|lane| registers.read_vcc(lane)).collect(),
            ScalarSrc64::Exec => return Ok(self.exec_predicates(wave)),
            ScalarSrc64::Const(value) => value,
            ScalarSrc64::SharedBase => crate::ir::SHARED_APERTURE_BASE,
        };
        Ok((0..64)
            .map(|lane| self.arena.bool_val(concrete >> lane & 1 != 0))
            .collect())
    }

    /// Write `value` to a 64-bit destination; in EXEC, it is the wave's new set of active lanes.
    fn write_scalar64(
        &mut self,
        wave: WaveId,
        dst: ScalarDst64,
        value: u64,
    ) -> Result<(), EvalError> {
        let registers = &mut self.waves[wave].registers;
        match dst {
            ScalarDst64::Sgprs(pair) => registers.write_sgpr_pair(&mut self.arena, pair, value),
            ScalarDst64::Vcc => registers.write_vcc_mask(&mut self.arena, value),
            ScalarDst64::Exec => {
                self.waves[wave].exec = value;
                self.waves[wave].conditions = None;
                Ok(())
            }
        }
    }
}

/// Which source of a 64-bit operation is uninitialized.
#[derive(Clone, Copy)]
enum Operand64 {
    First,
    Second,
}

/// A value to read for the uninitialized source of `op`, when the other source (`known`) alone
/// fixes the result, as in LLVM's `implicit-def` lane mask merged as `s_andn2_b64 s, undef,
/// exec` under a full EXEC; `None` when the result depends on the uninitialized source.
fn absorbed(
    registers: &WaveRegisters,
    op: ScalarOp64,
    uninitialized: Operand64,
    known: u64,
) -> Option<u64> {
    let result = |value| match uninitialized {
        Operand64::First => scalar_op64(registers, op, value, known),
        Operand64::Second => scalar_op64(registers, op, known, value),
    };
    // Each result bit depends only on the matching bit of each source, so all zeros and all
    // ones cover every value the uninitialized source could hold.
    (result(0).ok()? == result(u64::MAX).ok()?).then_some(0)
}

/// `a op b` over 64-bit words; a select reads SCC.
fn scalar_op64(
    registers: &WaveRegisters,
    op: ScalarOp64,
    a: u64,
    b: u64,
) -> Result<u64, EvalError> {
    Ok(match op {
        ScalarOp64::AndB64 => a & b,
        ScalarOp64::OrB64 => a | b,
        ScalarOp64::XorB64 => a ^ b,
        ScalarOp64::AndN2B64 => a & !b,
        ScalarOp64::OrN2B64 => a | !b,
        ScalarOp64::NandB64 => !(a & b),
        ScalarOp64::NorB64 => !(a | b),
        ScalarOp64::XnorB64 => !(a ^ b),
        ScalarOp64::CSelectB64 => {
            if registers.read_scc()? {
                a
            } else {
                b
            }
        }
    })
}

/// One lane's bit of a bitwise `op` over predicates.
fn lane_op64(arena: &mut ExprArena, op: ScalarOp64, a: ExprId, b: ExprId) -> ExprId {
    match op {
        ScalarOp64::AndB64 => simplify::and(arena, a, b),
        ScalarOp64::OrB64 => simplify::or(arena, a, b),
        ScalarOp64::XorB64 => simplify::xor(arena, a, b),
        ScalarOp64::AndN2B64 => {
            let b = simplify::not(arena, b);
            simplify::and(arena, a, b)
        }
        ScalarOp64::OrN2B64 => {
            let b = simplify::not(arena, b);
            simplify::or(arena, a, b)
        }
        ScalarOp64::NandB64 => {
            let both = simplify::and(arena, a, b);
            simplify::not(arena, both)
        }
        ScalarOp64::NorB64 => {
            let either = simplify::or(arena, a, b);
            simplify::not(arena, either)
        }
        ScalarOp64::XnorB64 => {
            let differ = simplify::xor(arena, a, b);
            simplify::not(arena, differ)
        }
        ScalarOp64::CSelectB64 => unreachable!("a select reads SCC, not lane predicates"),
    }
}

/// `a op b` and the SCC it writes, `None` when the operation leaves SCC unchanged.
fn scalar_op32(
    registers: &WaveRegisters,
    op: ScalarOp32,
    a: u32,
    b: u32,
) -> Result<(u32, Option<bool>), EvalError> {
    let scc_if_nonzero = |value: u32| (value, Some(value != 0));
    Ok(match op {
        ScalarOp32::AddU32 => {
            let (sum, carry) = a.overflowing_add(b);
            (sum, Some(carry))
        }
        ScalarOp32::LShlAddU32(shift) => {
            let sum = (u64::from(a) << shift) + u64::from(b);
            (sum as u32, Some(sum >> 32 != 0))
        }
        ScalarOp32::AddcU32 => {
            let sum = u64::from(a) + u64::from(b) + u64::from(registers.read_scc()?);
            (sum as u32, Some(sum >> 32 != 0))
        }
        ScalarOp32::AddI32 => {
            let (sum, overflow) = (a as i32).overflowing_add(b as i32);
            (sum as u32, Some(overflow))
        }
        ScalarOp32::SubI32 => {
            let (difference, overflow) = (a as i32).overflowing_sub(b as i32);
            (difference as u32, Some(overflow))
        }
        ScalarOp32::SubU32 => (a.wrapping_sub(b), Some(b > a)),
        ScalarOp32::SubbU32 => {
            let borrow = u32::from(registers.read_scc()?);
            let scc = u64::from(b) + u64::from(borrow) > u64::from(a);
            (a.wrapping_sub(b).wrapping_sub(borrow), Some(scc))
        }
        ScalarOp32::MulI32 => (a.wrapping_mul(b), None),
        ScalarOp32::MulHiU32 => (((u64::from(a) * u64::from(b)) >> 32) as u32, None),
        ScalarOp32::MulHiI32 => {
            let product = i64::from(a as i32) * i64::from(b as i32);
            ((product >> 32) as u32, None)
        }
        ScalarOp32::MinI32 => {
            let (a, b) = (a as i32, b as i32);
            (a.min(b) as u32, Some(a < b))
        }
        ScalarOp32::MinU32 => (a.min(b), Some(a < b)),
        ScalarOp32::MaxI32 => {
            let (a, b) = (a as i32, b as i32);
            (a.max(b) as u32, Some(a >= b))
        }
        ScalarOp32::MaxU32 => (a.max(b), Some(a >= b)),
        ScalarOp32::AndB32 => scc_if_nonzero(a & b),
        ScalarOp32::OrB32 => scc_if_nonzero(a | b),
        ScalarOp32::XorB32 => scc_if_nonzero(a ^ b),
        ScalarOp32::AndN2B32 => scc_if_nonzero(a & !b),
        ScalarOp32::OrN2B32 => scc_if_nonzero(a | !b),
        ScalarOp32::NandB32 => scc_if_nonzero(!(a & b)),
        ScalarOp32::NorB32 => scc_if_nonzero(!(a | b)),
        ScalarOp32::XnorB32 => scc_if_nonzero(!(a ^ b)),
        ScalarOp32::LShlB32 => scc_if_nonzero(a << (b & 31)),
        ScalarOp32::LShrB32 => scc_if_nonzero(a >> (b & 31)),
        ScalarOp32::AShrI32 => scc_if_nonzero(((a as i32) >> (b & 31)) as u32),
        ScalarOp32::BfeU32 => {
            let width = ((b >> 16) & 0x7f).min(32);
            let mask = ((1_u64 << width) - 1) as u32;
            scc_if_nonzero((a >> (b & 31)) & mask)
        }
        ScalarOp32::BfeI32 => scc_if_nonzero(bfe_i32(a, b)),
        ScalarOp32::CSelectB32 => (if registers.read_scc()? { a } else { b }, None),
    })
}

/// The field of `value` at offset `field[4:0]` of width `field[22:16]`, sign-extended from its
/// top bit (CDNA4 §12.1 `S_BFE_I32`): a field past bit 31 is the arithmetic shift.
fn bfe_i32(value: u32, field: u32) -> u32 {
    let (offset, width) = (field & 31, (field >> 16) & 0x7f);
    let shifted = (value as i32) >> offset;
    match width {
        0 => 0,
        1..32 => ((shifted << (32 - width)) >> (32 - width)) as u32,
        _ => shifted as u32,
    }
}

/// The field of `value` at offset `field[5:0]` of width `field[22:16]`, sign-extended from its
/// top bit (CDNA4 §12.1 `S_BFE_I64`): a field past bit 63 is the arithmetic shift.
fn bfe_i64(value: u64, field: u32) -> u64 {
    let (offset, width) = (field & 63, (field >> 16) & 0x7f);
    let shifted = (value as i64) >> offset;
    match width {
        0 => 0,
        // Moving the field to the top of the i64 and arithmetic-shifting it back copies its
        // top bit, the field's sign, into every bit above the field.
        1..64 => ((shifted << (64 - width)) >> (64 - width)) as u64,
        _ => shifted as u64,
    }
}
