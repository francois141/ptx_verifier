//! The verification pipeline.
//!
//! ```text
//! frontend (by ISA: PTX, AMD, NKI) -> KernelExecution { outputs, event graph }
//! shared steps (every ISA)          -> KernelRun { symbolic outputs, event graph, report }
//!   ├─ equivalence branch: symbolic outputs only              -> EquivalenceVerdict
//!   │    (a spec's canonical check, or Lean statements, proved when given a prover)
//!   └─ graph branch: the event graph only, ten checks           -> GraphReport (per check)
//!                                       aggregation (decide)  -> ACCEPT / REJECT / UNKNOWN
//! ```
//!
//! The analysis stage runs neither branch and returns no verdict; the two branches share only
//! the stage's artifacts and never call each other. Aggregation alone combines them: ACCEPT
//! needs a complete equivalence proof, and a completed trace with every graph check passing
//! for every kernel.

pub mod aggregate;
pub mod equivalence;
pub mod frontend;
pub mod kernel;
pub mod solve;
mod types;

pub use aggregate::decide;
pub use equivalence::{check_equivalence, confirm_differences};
pub use frontend::Frontend;
pub use kernel::verify_kernel;
pub use solve::{
    DEFAULT_LEAN_NAMESPACE, check_against_spec, claim, domain, prove as prove_challenge,
    state_against_spec,
};
pub use types::{
    AmdFrontend, Decision, Element, EquivalenceVerdict, FrontendError, FrontendTimes, InvalidSpec,
    Isa, KernelEvidence, KernelExecution, KernelRun, KernelVerification, LeanChallenge, LeanProver,
    LeanSolution, NkiFrontend, PtxFrontend, Solution, SolveError, Solver, Solvers, Spec,
    SpecCheckTimes, Verdict,
};
