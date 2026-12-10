//! Global-memory effects collected before an instruction can overwrite its address registers.

use std::collections::BTreeMap;

use volta_graph::{
    AsyncOpId, AsyncOpKind, Effect, Footprint, OperandRole, OrdinaryAccess, ProgramPoint, Proxy,
    Space, StoredValue, ThreadIx, Value,
};

use crate::ir::{BufferLoadDst, BufferStoreSrc, InstrId, LaneReg, LoweredInstr, ScalarLoadDst};

use super::buffer::BufferRange;
use super::declarations::VM_COUNTER;
use super::global::GlobalRace;
use super::global_value::StoreValues;
use super::interp::high_half;
use super::wave::{WaveId, active_lanes};
use super::{EvalError, Interpreter};

fn access(address: u64, width: u32, effect: Effect) -> OrdinaryAccess {
    OrdinaryAccess {
        space: Space::Global,
        footprint: Footprint::Bytes {
            addr: address,
            width,
        },
        proxy: Proxy::Generic,
        role: OperandRole::Plain,
        effect,
    }
}

fn scalar_words(dst: ScalarLoadDst) -> u32 {
    match dst {
        ScalarLoadDst::Dword(_) => 1,
        ScalarLoadDst::Dwordx2(_) => 2,
        ScalarLoadDst::Dwordx4(_) => 4,
        ScalarLoadDst::Dwordx8(_) => 8,
        ScalarLoadDst::Dwordx16(_) => 16,
    }
}

impl Interpreter<'_> {
    pub(super) fn record_global_issue(
        &mut self,
        wave: WaveId,
        pc: InstrId,
        instruction: &LoweredInstr,
    ) -> Result<Option<AsyncOpId>, EvalError> {
        if matches!(instruction, LoweredInstr::BufferLoadLds { .. }) {
            return Ok(None);
        }
        let effects = self.global_effects(wave, pc, instruction)?;
        if effects.is_empty() {
            return Ok(None);
        }
        let kind = if matches!(instruction, LoweredInstr::ScalarLoad { .. }) {
            AsyncOpKind::ScalarMemory
        } else {
            AsyncOpKind::VectorMemory
        };
        let op = self
            .graph
            .async_issue(ThreadIx(wave.0), ProgramPoint(pc.0), kind);
        for effect in effects {
            if kind == AsyncOpKind::VectorMemory {
                self.record_vm_effect(op, wave, effect);
            } else {
                self.graph
                    .ordinary_async_effect(op, ThreadIx(wave.0), effect);
            }
        }
        Ok(Some(op))
    }

    pub(super) fn record_vm_effect(&mut self, op: AsyncOpId, wave: WaveId, effect: OrdinaryAccess) {
        let event = self
            .graph
            .ordinary_async_effect(op, ThreadIx(wave.0), effect);
        self.graph.annotate(event, VM_COUNTER, Value::text("vmcnt"));
    }

    /// Each workgroup's global footprints share the common wave control flow and waits.
    pub(super) fn global_effects(
        &mut self,
        wave: WaveId,
        pc: InstrId,
        instruction: &LoweredInstr,
    ) -> Result<Vec<OrdinaryAccess>, EvalError> {
        let (width, sources) = match instruction {
            LoweredInstr::ScalarLoad { dst, .. } => (4 * scalar_words(*dst), Vec::new()),
            LoweredInstr::GlobalLoad { dst, .. } => (4 * dst.regs().len() as u32, Vec::new()),
            LoweredInstr::GlobalLoadUshort { .. } => (2, Vec::new()),
            LoweredInstr::GlobalStore { src, .. } => (4, src.regs()),
            LoweredInstr::GlobalStoreShort { src, .. }
            | LoweredInstr::GlobalStoreHigh16 { src, .. } => (2, vec![*src]),
            LoweredInstr::BufferLoad { dst, .. } => (
                if matches!(dst, BufferLoadDst::Ushort(_)) {
                    2
                } else {
                    4 * dst.regs().len() as u32
                },
                Vec::new(),
            ),
            LoweredInstr::BufferStore { src, .. } => (
                if matches!(src, BufferStoreSrc::Short(_)) {
                    2
                } else {
                    4
                },
                src.regs(),
            ),
            LoweredInstr::BufferLoadLds { width, .. } => (4 * width.words(), Vec::new()),
            _ => return Ok(Vec::new()),
        };
        if !matches!(instruction, LoweredInstr::ScalarLoad { .. }) {
            self.reject_under_predicate(wave, instruction)?;
        }
        let mut effects = Vec::new();
        for workgroup in 0..self.workgroups {
            self.waves[wave].registers.set_view(Some(workgroup));
            let result =
                self.global_workgroup_effects(wave, pc, instruction, width, &sources, workgroup);
            self.waves[wave].registers.set_view(None);
            effects.extend(result?);
        }
        Ok(effects)
    }

    fn global_workgroup_effects(
        &mut self,
        wave: WaveId,
        pc: InstrId,
        instruction: &LoweredInstr,
        width: u32,
        sources: &[LaneReg],
        workgroup: usize,
    ) -> Result<Vec<OrdinaryAccess>, EvalError> {
        let scalar = matches!(instruction, LoweredInstr::ScalarLoad { .. });
        let lanes: Vec<_> = if scalar {
            vec![0]
        } else {
            active_lanes(self.waves[wave].exec).collect()
        };
        let mut effects = Vec::new();
        let mut writers = BTreeMap::new();
        let mut values = StoreValues::default();
        for lane in lanes {
            let start = match instruction {
                LoweredInstr::ScalarLoad { base, offset, .. } => {
                    let base = self.waves[wave]
                        .registers
                        .read_concrete_address(&self.arena, *base)?;
                    let address = (base & !3)
                        .checked_add(u64::from(offset & !3))
                        .ok_or(EvalError::AddressOverflow)?;
                    if self.kernarg.contains(address) {
                        continue;
                    }
                    address
                }
                LoweredInstr::GlobalLoad { address, .. }
                | LoweredInstr::GlobalLoadUshort { address, .. }
                | LoweredInstr::GlobalStore { address, .. }
                | LoweredInstr::GlobalStoreShort { address, .. }
                | LoweredInstr::GlobalStoreHigh16 { address, .. } => self.waves[wave]
                    .registers
                    .global_address(&self.arena, lane, *address)?,
                LoweredInstr::BufferLoad { address, .. }
                | LoweredInstr::BufferStore { address, .. }
                | LoweredInstr::BufferLoadLds { address, .. } => {
                    let bytes = u64::from(width) * sources.len().max(1) as u64;
                    match self.buffer_byte_range(wave, lane, *address, bytes)? {
                        BufferRange::Inside(start) => start,
                        BufferRange::Outside => continue,
                    }
                }
                _ => unreachable!("only global-memory instructions have global effects"),
            };
            // Graph consumers and launch regions require a representable exclusive byte end.
            start
                .checked_add(u64::from(width) * sources.len().max(1) as u64)
                .ok_or(EvalError::AddressOverflow)?;
            if sources.is_empty() {
                let mut read = access(start, width, Effect::Read);
                if matches!(instruction, LoweredInstr::BufferLoadLds { .. }) {
                    read.role = OperandRole::Source;
                }
                effects.push(read);
            } else {
                for (index, &source) in sources.iter().enumerate() {
                    let address = start
                        .checked_add(u64::from(width) * index as u64)
                        .ok_or(EvalError::AddressOverflow)?;
                    let word = self.waves[wave].registers.read_lane_word(lane, source)?;
                    let stored = if width == 2 {
                        let half = if matches!(instruction, LoweredInstr::GlobalStoreHigh16 { .. })
                        {
                            high_half(&mut self.arena, word)
                        } else {
                            word.bf16_halves(&mut self.arena).map(|[low, _]| low)
                        }
                        .ok_or(EvalError::InvalidBf16Output { address })?;
                        StoredValue::Scalar(half)
                    } else {
                        word.stored()
                    };
                    for offset in 0..width {
                        let byte = address + u64::from(offset);
                        if let Some(&(earlier, earlier_address, earlier_stored)) =
                            writers.get(&byte)
                            && earlier != lane
                            && (earlier_address != address
                                || !values.same(&self.arena, earlier_stored, stored))
                        {
                            return Err(EvalError::GlobalRace(GlobalRace {
                                address: byte,
                                wave,
                                pc,
                                lanes: [earlier, lane],
                                workgroup,
                            }));
                        }
                        writers.insert(byte, (lane, address, stored));
                    }
                    effects.push(access(address, width, Effect::Write(stored)));
                }
            }
        }
        Ok(effects)
    }
}
