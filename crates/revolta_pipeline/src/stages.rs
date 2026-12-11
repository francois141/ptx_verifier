//! Wall time of each pipeline stage of one run, for `revolta solve`'s `stages:` line and the
//! solving-speed benchmark. Every frontend times the same four stages, so ISAs compare.

use std::time::{Duration, Instant};

/// A frontend's stages. `execute` includes lowering to the frontend's IR: PTX's `analyze`
/// lowers and runs in one call, so the other frontends count their lowering there too.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FrontendTimes {
    /// Source text to the frontend's AST.
    pub parse: Duration,
    /// IR lowering and symbolic execution, recording the event graph.
    pub execute: Duration,
    /// The graph branch's checks.
    pub graph: Duration,
    /// Lifting the written outputs to the simplified expressions the solvers decide.
    pub lift: Duration,
}

/// The canonical solver's stages before its decision procedure; pairing and the procedure
/// itself are `EquivCheckReport`'s `pair_time` and `check_time()`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpecCheckTimes {
    /// Unfolding the spec into the reference outputs, lowered.
    pub unfold: Duration,
    /// Rewriting activations on both sides.
    pub rewrite: Duration,
}

/// `f`'s value and how long it took.
pub(crate) fn timed<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let start = Instant::now();
    let value = f();
    (value, start.elapsed())
}
