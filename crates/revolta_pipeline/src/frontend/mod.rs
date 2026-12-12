//! The interpreters behind one interface. Each instruction set's `Frontend` only executes a
//! kernel's source under its own analysis config into a `KernelExecution`: its outputs and its
//! unchecked event graph. The steps every ISA shares (`Analyze`) then check that graph, lower
//! the outputs into a `KernelRun`, and check them against a spec by the caller's `Solver`.

use std::fmt;
use std::path::Path;
use std::time::Duration;

use revolta_common::logging::info;
use revolta_common::timing::timed;
use revolta_expr::lower::Lowering;
use revolta_graph::{EventGraph, GraphConclusion, GraphReport, check_graph};
use serde_json::{Map, Value};

use crate::aggregate::decide;
use crate::solve::solve;
use crate::types::{
    AmdFrontend, Decision, FrontendError, FrontendTimes, Isa, KernelEvidence, KernelExecution,
    KernelRun, NkiFrontend, PtxFrontend, Solution, SolveError, Solver, Solvers, Spec,
};

mod amd;
mod nki;
mod ptx;

impl Isa {
    pub const ALL: [Isa; 3] = [Isa::Ptx, Isa::Amd, Isa::Trainium];

    /// The ISA whose kernel files carry `path`'s extension.
    pub fn of_path(path: &Path) -> Option<Isa> {
        let extension = path.extension()?.to_str()?;

        Isa::ALL
            .into_iter()
            .find(|isa| isa.extension() == extension)
    }

    pub fn extension(self) -> &'static str {
        match self {
            Isa::Ptx => "ptx",
            Isa::Amd => "s",
            Isa::Trainium => "py",
        }
    }

    /// `Analyze::analyze` by the ISA's frontend under its config of `launch`, a launch file's
    /// keys after the shared ones (`revolta_common::launch::LaunchFile::config`), which the
    /// ISA's config's `from_launch` reads, rejecting every key its ISA lacks.
    pub fn analyze(
        self,
        source: &str,
        kernel: Option<&str>,
        launch: &Map<String, Value>,
        solvers: Solvers,
    ) -> Result<KernelRun, FrontendError> {
        match self {
            Isa::Ptx => {
                let config =
                    launched(revolta_ptx_analysis::PtxAnalysisConfig::from_launch(launch))?;
                PtxFrontend.analyze(source, kernel, config, solvers)
            }
            Isa::Amd => {
                let config =
                    launched(revolta_amd_analysis::AmdAnalysisConfig::from_launch(launch))?;
                AmdFrontend.analyze(source, kernel, config, solvers)
            }
            Isa::Trainium => {
                let config = launched(
                    revolta_trainium_analysis::TrainiumAnalysisConfig::from_launch(launch),
                )?;
                NkiFrontend.analyze(source, kernel, config, solvers)
            }
        }
    }
}

fn launched<C>(config: Result<C, String>) -> Result<C, FrontendError> {
    config.map_err(FrontendError::Launch)
}

/// One ISA's interpreter, run under its own analysis config.
pub trait Frontend {
    type Config;

    /// Run kernel `kernel` of `source`, or the source's default kernel, under `config`. Checks
    /// nothing: the graph it returns is checked by the shared `Analyze::analyze`.
    fn execute(
        &self,
        source: &str,
        kernel: Option<&str>,
        config: Self::Config,
    ) -> Result<KernelExecution, FrontendError>;
}

/// The steps after execution, the same for every ISA: the blanket implementation is the only
/// one, so no frontend can skip or alter them.
pub trait Analyze: Frontend {
    /// `execute`, then the graph branch's checks over the run's graph and the lowering of its
    /// outputs for the solvers.
    fn analyze(
        &self,
        source: &str,
        kernel: Option<&str>,
        config: Self::Config,
        solvers: Solvers,
    ) -> Result<KernelRun, FrontendError>;

    /// `analyze`, then the run's outputs against `spec` by `solver`.
    fn solve(
        &self,
        source: &str,
        kernel: Option<&str>,
        config: Self::Config,
        spec: &Spec,
        solver: &Solver,
    ) -> Result<(KernelRun, Solution), SolveError>;
}

impl<F: Frontend> Analyze for F {
    fn analyze(
        &self,
        source: &str,
        kernel: Option<&str>,
        config: Self::Config,
        solvers: Solvers,
    ) -> Result<KernelRun, FrontendError> {
        let execution = self.execute(source, kernel, config)?;

        Ok(KernelRun::check(execution, solvers))
    }

    fn solve(
        &self,
        source: &str,
        kernel: Option<&str>,
        config: Self::Config,
        spec: &Spec,
        solver: &Solver,
    ) -> Result<(KernelRun, Solution), SolveError> {
        let mut run = self
            .analyze(source, kernel, config, Solvers::of(solver))
            .map_err(SolveError::Frontend)?;

        let solution = run.solve(spec, solver)?;

        Ok((run, solution))
    }
}

impl Solvers {
    /// What a run solved by `solver` alone keeps.
    pub fn of(solver: &Solver) -> Solvers {
        match solver {
            Solver::Canonical(_) => Solvers::Canonical,
            Solver::Lean { .. } => Solvers::CanonicalAndLean,
        }
    }
}

impl KernelRun {
    /// The graph branch's checks over `execution`'s graph, and lowering its outputs for the
    /// canonical solver (the `lift` stage).
    fn check(execution: KernelExecution, solvers: Solvers) -> KernelRun {
        let KernelExecution {
            outputs,
            graph,
            parse,
            execute,
        } = execution;

        let (report, graph_time) = check_extracted(&graph, execute);

        let (lowered, lift) = timed(|| match &outputs {
            Ok(full) => full.lower().map_err(|why| why.to_string()),
            Err(why) => Err(why.clone()),
        });

        let full = outputs
            .ok()
            .filter(|_| solvers == Solvers::CanonicalAndLean);

        let times = FrontendTimes {
            parse,
            execute,
            graph: graph_time,
            lift,
        };

        KernelRun {
            outputs: lowered,
            full,
            graph,
            report,
            times,
        }
    }

    /// The run's outputs against `spec` by `solver`. The outputs are left as the run wrote them.
    /// The Lean solver states nothing of a run whose graph is not `Verified`, so no prover works
    /// on a rejected kernel.
    pub fn solve(&mut self, spec: &Spec, solver: &Solver) -> Result<Solution, SolveError> {
        if let Solver::Lean { .. } = solver {
            match self.report.conclusion() {
                GraphConclusion::Verified => {}
                GraphConclusion::Rejected { failed, deadlock } => {
                    return Err(SolveError::Rejected { failed, deadlock });
                }
                GraphConclusion::Unknown { reasons } => {
                    return Err(SolveError::Incomplete(reasons));
                }
            }
        }

        // A Lean claim is about the kernel's own arithmetic: no constant is read as another.
        if let (Solver::Lean { .. }, Ok(_)) = (solver, &self.outputs) {
            let full = self.full.as_ref().ok_or(SolveError::ExactOutputsDropped)?;

            let mut exact = full
                .lower_as(Lowering::Exact)
                .map_err(|why| SolveError::Frontend(FrontendError::Analysis(why.to_string())))?;

            return solve(Ok(&mut exact), spec, solver);
        }

        let outputs = self.outputs.as_mut().map_err(|why| why.as_str());

        solve(outputs, spec, solver)
    }

    /// `decide` over `solution` and the run's graph report.
    pub fn decide(&self, solution: &Solution) -> Decision {
        let kernels = [KernelEvidence {
            label: "kernel",
            report: &self.report,
        }];

        decide(&solution.verdict(), &kernels)
    }
}

impl fmt::Display for FrontendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse {
                title,
                message: Some(message),
                ..
            } => write!(f, "{title}: {message}"),
            Self::Parse { title, .. } => write!(f, "{title}"),
            Self::NoDefaultKernel { found } if found.is_empty() => {
                write!(f, "the source defines no kernel to default to; name one")
            }
            Self::NoDefaultKernel { found } => write!(
                f,
                "the source defines {} kernels ({}); name one",
                found.len(),
                found.join(", ")
            ),
            Self::Launch(message) => write!(f, "unsupported launch: {message}"),
            Self::Analysis(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for FrontendError {}

impl fmt::Display for SolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frontend(e) => write!(f, "{e}"),
            Self::Spec(e) => write!(f, "building spec: {e}"),
            Self::Rejected { failed, deadlock } => {
                let reasons = deadlock
                    .iter()
                    .map(ToString::to_string)
                    .chain(failed.iter().map(ToString::to_string))
                    .collect::<Vec<_>>();

                write!(f, "graph verification REJECTED: {}", reasons.join("; "))
            }
            Self::Incomplete(reasons) => {
                write!(f, "graph verification is UNKNOWN: {}", reasons.join("; "))
            }
            Self::Prover(e) => write!(f, "Lean prover: {e}"),
            Self::ExactOutputsDropped => write!(
                f,
                "the run kept no exact outputs for the Lean solver: analyze it for \
                 Solvers::CanonicalAndLean"
            ),
        }
    }
}

impl std::error::Error for SolveError {}

/// The graph branch's checks over an extracted event graph, and their wall time.
fn check_extracted(graph: &EventGraph, execute_time: Duration) -> (GraphReport, Duration) {
    info!(
        "[analysis] event graph extracted in {:.3}s: {} events, trace {}",
        execute_time.as_secs_f64(),
        graph.events().len(),
        graph.terminal()
    );

    info!("[graph] running the graph checks");
    let (report, graph_time) = timed(|| check_graph(graph));
    info!("[graph] checks done in {:.3}s", graph_time.as_secs_f64());

    (report, graph_time)
}

/// `kernel`, else the one kernel of those `defined` lists, the kernels a source defines.
fn kernel_name(
    kernel: Option<&str>,
    defined: impl FnOnce() -> Vec<String>,
) -> Result<String, FrontendError> {
    if let Some(kernel) = kernel {
        return Ok(kernel.to_string());
    }

    match <[String; 1]>::try_from(defined()) {
        Ok([kernel]) => Ok(kernel),
        Err(found) => Err(FrontendError::NoDefaultKernel { found }),
    }
}
