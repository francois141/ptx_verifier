//! The verification pipeline.
//!
//! ```text
//! frontend (by ISA: PTX, AMD, NKI) -> KernelRun { symbolic outputs, graph evidence }
//!   ├─ equivalence branch: symbolic outputs only              -> EquivalenceVerdict
//!   │    (a spec's canonical check, or Lean statements, proved when given a prover)
//!   └─ graph branch: the event graph only, ten checks           -> GraphReport (per check)
//!                                       aggregation (decide)  -> ACCEPT / REJECT / UNKNOWN
//! ```
//!
//! The analysis stage runs neither branch and returns no verdict; the two branches share only
//! the stage's artifacts and never call each other. Aggregation alone combines them: ACCEPT
//! needs a complete equivalence proof, and a completed trace with every graph check passing
//! for every kernel whose ISA records one.

pub mod aggregate;
pub mod equivalence;
pub mod frontend;
mod grid;
pub mod kernel;
pub mod solve;
pub mod stages;

pub use aggregate::{Decision, GraphBranch, KernelEvidence, Verdict, decide};
pub use equivalence::{Element, EquivalenceVerdict, check_equivalence, confirm_differences};
pub use frontend::{Frontend, FrontendError, GraphEvidence, Isa, KernelRun, SolveError, Solvers};
pub use grid::{GridAccess, GridConflict, GridSolution, GridVerification, verify_grid};
pub use kernel::{KernelVerification, verify_kernel};
pub use solve::{
    DEFAULT_LEAN_NAMESPACE, InvalidSpec, LeanChallenge, LeanProver, LeanSolution, Solution, Solver,
    Spec, check_against_spec, claim, domain, prove as prove_challenge, state_against_spec,
};
pub use stages::{FrontendTimes, SpecCheckTimes};
