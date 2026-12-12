//! AMD kernel analysis for Revolta.

pub mod frontend;

mod analysis;
mod error;
mod eval;
mod ir;
mod launch;
mod lower;

pub use analysis::{
    AmdAnalysisConfig, AnalysisError, AnalysisResult, GridAnalysis, StoreConflict, analyze,
    analyze_grid,
};
pub use eval::{
    ArrayDef, ArrayKind, Element, EvalError, LdsLaneAccess, LdsRace, OutputType, Terminal, WaveId,
    WorkgroupLaunch,
};
pub use ir::{
    Agpr, BinOp, BranchCondition, BufferAddress, BufferImmOffset, CmpOp, CmpPredicate,
    CvtFromF64Op, CvtToF64Op, ExecCopy, ExecOrder, F64Op, F64Src, GlobalAddress, InstrId, LaneMask,
    LaneReg, LaneRegs, LdsAccesses, LoweredInstr, LoweredKernel, MfmaSrcC, ModifiedSrc,
    PackedF32Op, ScalarCmp64Op, ScalarCmpOp, ScalarDst64, ScalarOp32, ScalarOp64, ScalarShift64,
    ScalarSrc, ScalarSrc64, Sgpr, Signedness, Src0, TernaryOp, UnaryOp, Vgpr, Vop3BinOp, Vop3Src,
};
pub use lower::{LowerError, lower_kernel};
