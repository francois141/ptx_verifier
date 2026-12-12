//! Trainium kernel analysis for Revolta: NKI kernels, parsed (`frontend`),
//! lowered (`lower`, `ir`) and symbolically executed (`eval`).

pub mod frontend;

mod eval;
mod ir;
mod launch;
mod lower;

pub use eval::{
    Access, EvalError, Execution, Location, Mode, NoReorder, OrderingPolicy, OutOfBandDmas,
    PARTITION_STRIDE, PlacedTiles, Reducer, Reductions, WriteAfterWrite, evaluate,
    evaluate_sharing_aliases, footprints, record_graph,
};
pub use ir::{
    ActivationFunc, ArithOp, Descriptors, Index, Initial, InstrId, LoopId, LoopIteration, LoopKind,
    LoweredInstr, LoweredKernel, Memory, Mover, NoReorderId, Origin, Reordering, ScalarOperand,
    ScalarStep, Shape, Tensor, TensorId, TensorRegion,
};
pub use launch::TrainiumAnalysisConfig;
pub use lower::{LowerError, PatternProblem, StatementError, lower_kernel};
