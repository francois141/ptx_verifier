//! Every type of the pipeline, in one place. Their behavior lives with the stage that owns it:
//! frontends in `frontend`, solvers in `solve`, the equivalence branch in `equivalence`,
//! aggregation in `aggregate`.

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use revolta_common::span::Span;
use revolta_equivalence::check::{EquivCheckOptions, EquivCheckReport};
use revolta_expr::{FullOutputs, SymbolicOutputs};
use revolta_graph::{Deadlock, EventGraph, GraphReport, PropertySummary};
use revolta_lean::{Claim, ClaudeCode, Domain, LeanProof, ToolServer};
use revolta_ptx_analysis::AnalysisResult;
use revolta_spec::{InstantiateErrorKind, OutputSpec, SpecEnv};

// =========================================================================
// Stage timings
// =========================================================================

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

// =========================================================================
// Frontends
// =========================================================================

/// An instruction set Revolta interprets, named by its kernel files' extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Isa {
    Ptx,
    Amd,
    Trainium,
}

impl fmt::Display for Isa {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Isa::Ptx => "NVIDIA PTX",
            Isa::Amd => "AMD gfx950",
            Isa::Trainium => "AWS Trainium NKI",
        };

        write!(f, "{name}")
    }
}

/// One kernel's execution by its ISA's interpreter, before any check.
pub struct KernelExecution {
    /// The outputs as the interpreter built them, or why the run has none.
    pub(crate) outputs: Result<FullOutputs, String>,

    /// Partial when the run aborted.
    pub(crate) graph: EventGraph,

    pub(crate) parse: Duration,
    pub(crate) execute: Duration,
}

/// The solvers a run's outputs are kept for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Solvers {
    Canonical,
    CanonicalAndLean,
}

/// One kernel's execution after the shared steps: its lowered outputs, its event graph and the
/// graph branch's report on it.
pub struct KernelRun {
    /// The written output elements, or why the run has none.
    pub outputs: Result<SymbolicOutputs, String>,

    /// The outputs as the interpreter built them, which the Lean solver lowers exactly; kept
    /// only under `Solvers::CanonicalAndLean`.
    pub(crate) full: Option<FullOutputs>,

    /// Partial when the run aborted.
    pub graph: EventGraph,

    /// The graph branch's report on `graph`.
    pub report: GraphReport,

    pub times: FrontendTimes,
}

/// Why a frontend could not run a kernel at all.
#[derive(Debug)]
pub enum FrontendError {
    Parse {
        title: String,
        message: Option<String>,
        span: Option<Span>,
    },
    NoDefaultKernel {
        found: Vec<String>,
    },
    Launch(String),
    Analysis(String),
}

#[derive(Debug)]
pub enum SolveError {
    Frontend(FrontendError),
    Spec(revolta_spec::SpecError),
    Rejected {
        failed: Vec<PropertySummary>,
        deadlock: Option<Deadlock>,
    },
    Incomplete(Vec<String>),
    Prover(revolta_lean::Error),
    ExactOutputsDropped,
}

pub struct PtxFrontend;

pub struct AmdFrontend;

pub struct NkiFrontend;

// =========================================================================
// One PTX kernel through the graph branch
// =========================================================================

/// A kernel's analysis artifacts and its graph branch's report.
pub struct KernelVerification {
    pub analysis: AnalysisResult,
    pub graph: GraphReport,

    /// Lowering and symbolic execution, and the graph checks, as `FrontendTimes` counts them.
    pub execute_time: Duration,
    pub graph_time: Duration,
}

// =========================================================================
// Solvers against a spec
// =========================================================================

/// How a kernel's outputs are checked against a spec.
#[derive(Debug, Clone)]
pub enum Solver {
    Canonical(EquivCheckOptions),
    Lean {
        claim: Claim,
        domain: Domain,
        namespace: String,
        prover: Option<LeanProver>,
    },
}

/// A Claude Code agent proving the statements, with Revolta's final check as the verdict.
#[derive(Debug, Clone)]
pub struct LeanProver {
    /// Where `challenge.lean`, `proof.lean` and the agent's transcript go.
    pub directory: PathBuf,

    /// A Lake project with Mathlib built; `None` reads `$REVOLTA_LEAN_PROJECT`.
    pub project: Option<PathBuf>,

    pub agent: ClaudeCode,

    /// The command serving the proving tools to the agent.
    pub server: ToolServer,
}

/// A spec at concrete dims: for each array it defines, the value of every element.
#[derive(Debug)]
pub struct Spec {
    pub(crate) env: SpecEnv,
    pub(crate) outputs: Vec<OutputSpec>,
    pub(crate) arrays: Vec<String>,
}

#[derive(Debug)]
pub enum InvalidSpec {
    Instantiate(InstantiateErrorKind),
    NoOutputs,
}

impl fmt::Display for InvalidSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Instantiate(e) => write!(f, "{e}"),
            Self::NoOutputs => write!(f, "spec declares no output equations to check"),
        }
    }
}

impl std::error::Error for InvalidSpec {}

/// What a solver made of a kernel's outputs against a spec.
#[derive(Debug)]
pub enum Solution {
    Canonical {
        verdict: EquivalenceVerdict,
        report: Option<EquivCheckReport>,
        times: SpecCheckTimes,
    },
    Lean(LeanSolution),
}

#[derive(Debug)]
pub enum LeanSolution {
    Stated(LeanChallenge),
    Attempted {
        challenge: LeanChallenge,
        proof: Box<LeanProof>,
    },
    Stopped(EquivalenceVerdict),
}

/// A Lean 4 module of one `Prop` per distinct output-element statement.
#[derive(Debug)]
pub struct LeanChallenge {
    pub module: String,
    pub statements: usize,
}

// =========================================================================
// The equivalence branch
// =========================================================================

/// An output element: its array and index.
pub type Element = (String, u64);

/// What the equivalence branch established.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EquivalenceVerdict {
    Equivalent {
        checked: u64,
        total: u64,
    },
    Refuted {
        elements: Vec<Element>,
    },
    Unproven {
        elements: Vec<Element>,
    },
    Failed {
        reason: String,
    },
    IndexSetMismatch {
        array: String,
        unwritten: Vec<u64>,
        unexpected: Vec<u64>,
    },
}

impl fmt::Display for EquivalenceVerdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Equivalent { checked, total } if checked == total => {
                write!(f, "all {total} compared elements proved equivalent")
            }
            Self::Equivalent { checked, total } => write!(
                f,
                "{checked} of {total} elements compared (sampled), each proved equivalent"
            ),
            Self::Refuted { elements } => write!(
                f,
                "{} element(s) refuted by a numeric counterexample{}",
                elements.len(),
                first(elements)
            ),
            Self::Unproven { elements } => write!(
                f,
                "{} element(s) not proved equivalent and not refuted{}",
                elements.len(),
                first(elements)
            ),
            Self::Failed { reason } => write!(f, "not decided: {reason}"),
            Self::IndexSetMismatch {
                array,
                unwritten,
                unexpected,
            } => write!(
                f,
                "{array} does not have the same set of indices ({} never written{}, \
                 {} written outside it{})",
                unwritten.len(),
                first_index(array, unwritten),
                unexpected.len(),
                first_index(array, unexpected)
            ),
        }
    }
}

fn first(elements: &[Element]) -> String {
    elements.first().map_or(String::new(), |(array, index)| {
        format!(", first {array}[{index}]")
    })
}

fn first_index(array: &str, indices: &[u64]) -> String {
    indices
        .first()
        .map_or(String::new(), |index| format!(", first {array}[{index}]"))
}

// =========================================================================
// Aggregation
// =========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Accept,
    Reject,
    Unknown,
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Verdict::Accept => "ACCEPT",
            Verdict::Reject => "REJECT",
            Verdict::Unknown => "UNKNOWN",
        };

        write!(f, "{name}")
    }
}

/// One kernel's graph branch.
pub struct KernelEvidence<'a> {
    pub label: &'a str,
    pub report: &'a GraphReport,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub verdict: Verdict,

    /// `Accept`: what was established; `Reject`: the witnesses; `Unknown`: what is missing.
    pub evidence: Vec<String>,
}
