//! PTX analysis: parsing to a typed AST (`frontend`), lowering to a linear IR (`lower`, `ir`)
//! and one candidate symbolic execution (`eval`), producing `revolta_expr` expressions (which
//! `revolta_equivalence` checks) and a `revolta_graph` event graph (which the graph checks consume).

pub mod frontend;

mod analysis;
mod config;
mod eval;
mod grid;
mod ir;
mod launch_file;
mod lower;

pub use analysis::{
    AnalysisError, AnalysisParts, AnalysisResult, analyze, lower_entries, write_op_counts,
};
pub use config::{
    AnalysisConfig, ArrayDef, ArrayKind, FieldValue, IntWidth, ParamValue, StructField,
    TensorMapMode, TensorMapValue,
};
pub use eval::{
    ClcMisuse, ClusterBarrierMisuse, EvalError, OutputsUnavailable, Stats, ThreadId, TmaMisuse,
};
pub use grid::{CtaExecution, CtaId, GridAnalysis, GridOutputsUnavailable, analyze_grid};
pub use ir::tensor_map::{
    Im2colBox, TensorElemType, TensorFillMode, TensorInterleaveLayout, TensorSwizzleAtomicity,
    TensorSwizzleMode,
};
pub use launch_file::{LaunchFile, SpecFile};
pub use lower::LowerError;
