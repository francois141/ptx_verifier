//! `revolta.prove_lean` and `revolta.check_lean_proof`: `extract_lean`'s obligations proved in Lean
//! by a Claude Code agent, the pipeline's Lean solver given a prover, and the check that
//! accepts a proof (`revolta_lean`).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use pyo3::prelude::*;
use revolta_common::logging::info;
use revolta_lean::{ClaudeCode, LeanCheck, ToolServer, Usage};
use revolta_pipeline::{LeanProver, LeanSolution};

use crate::config::ConfigPy;
use crate::error::{RevoltaError, other_error_to_py};
use crate::extract::LeanRun;
use crate::logging::StderrEcho;
use crate::solve::race_verified;

/// The Python that serves the proving tools to Claude Code, given a workspace file.
const SERVE_TOOLS: &str = "import sys, revolta; revolta._serve_lean_tools(sys.argv[1])";

/// Revolta's verdict on a `proof.lean`; `report` is the text the proving agent reads.
#[pyclass(name = "LeanCheck")]
pub struct LeanCheckPy {
    #[pyo3(get)]
    pub proved: bool,
    #[pyo3(get)]
    pub statements: usize,
    #[pyo3(get)]
    pub proved_statements: usize,
    #[pyo3(get)]
    pub report: String,
}

impl From<LeanCheck> for LeanCheckPy {
    fn from(check: LeanCheck) -> LeanCheckPy {
        LeanCheckPy {
            proved: check.proved,
            statements: check.statements,
            proved_statements: check.proved_statements,
            report: check.report,
        }
    }
}

/// What `prove_lean` produced; `proved` only when the final check accepted `proof`.
/// `cost_usd` is Claude Code's own estimate of the run at API prices (on a subscription nothing
/// is billed per token).
#[pyclass(name = "LeanProof")]
pub struct LeanProofPy {
    #[pyo3(get)]
    pub proved: bool,
    #[pyo3(get)]
    pub statements: usize,
    #[pyo3(get)]
    pub proved_statements: usize,
    #[pyo3(get)]
    pub challenge: PathBuf,
    #[pyo3(get)]
    pub proof: PathBuf,
    #[pyo3(get)]
    pub report: String,
    #[pyo3(get)]
    pub summary: String,
    #[pyo3(get)]
    pub turns: u64,
    #[pyo3(get)]
    pub duration_seconds: f64,
    /// Running the kernel, stating the claim and compiling `challenge.lean`, before the agent.
    #[pyo3(get)]
    pub preparation_seconds: f64,
    /// Each of the agent's `check_proof` calls, start to result.
    #[pyo3(get)]
    pub check_seconds: Vec<f64>,
    /// The time some `check_proof` call was running (overlapping calls count once).
    #[pyo3(get)]
    pub checking_seconds: f64,
    /// The final check after the session, which reruns the agent's last `check_proof`.
    #[pyo3(get)]
    pub final_check_seconds: f64,
    #[pyo3(get)]
    pub cost_usd: Option<f64>,
    /// Tokens: `input_tokens`, `output_tokens`, `cache_creation_input_tokens`,
    /// `cache_read_input_tokens`.
    #[pyo3(get)]
    pub usage: BTreeMap<String, u64>,
    #[pyo3(get)]
    pub transcript: PathBuf,
    #[pyo3(get)]
    pub isa: String,
    #[pyo3(get)]
    pub race_verified: Option<bool>,
    #[pyo3(get)]
    pub equivalence: Option<String>,
    #[pyo3(get)]
    pub equivalence_evidence: Vec<String>,
}

/// `42s`, `5m07s` or `1h02m07s`.
fn spoken(duration: Duration) -> String {
    let seconds = duration.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match (hours, minutes) {
        (0, 0) => format!("{seconds}s"),
        (0, _) => format!("{minutes}m{seconds:02}s"),
        _ => format!("{hours}h{minutes:02}m{seconds:02}s"),
    }
}

fn summary(proof: &revolta_lean::LeanProof, total: Duration) -> [String; 2] {
    let check = &proof.check;
    let agent = &proof.agent;
    let outcome = if check.proved { "proved" } else { "NOT proved" };
    let cost = agent.cost_usd.map_or("unknown".to_string(), |usd| {
        format!("${usd:.2} (Claude Code's estimate at API prices)")
    });
    let usage = agent.usage;
    [
        format!(
            "[revolta] {outcome}: {} of {} statements in {}; the agent took {} turns and {}; cost \
             {cost}",
            check.proved_statements,
            check.statements,
            spoken(total),
            agent.turns,
            spoken(proof.duration),
        ),
        format!(
            "[revolta] tokens: {} input, {} output, {} cache read, {} cache written",
            usage.input_tokens,
            usage.output_tokens,
            usage.cache_read_input_tokens,
            usage.cache_creation_input_tokens,
        ),
    ]
}

fn usage_dict(usage: Usage) -> BTreeMap<String, u64> {
    [
        ("input_tokens", usage.input_tokens),
        ("output_tokens", usage.output_tokens),
        (
            "cache_creation_input_tokens",
            usage.cache_creation_input_tokens,
        ),
        ("cache_read_input_tokens", usage.cache_read_input_tokens),
    ]
    .into_iter()
    .map(|(key, tokens)| (key.to_string(), tokens))
    .collect()
}

/// Extract a kernel's Lean obligations and have a Claude Code agent prove them.
///
/// Writes `challenge.lean` (as `extract_lean` returns it, after the same graph checks),
/// `proof.lean` and the agent's `transcript.jsonl` to `output_dir`. With `equivalence`, the
/// canonical solver first checks the outputs' exact equality with the spec on the same run
/// (its verdict is `LeanProof.equivalence`; the Lean claim may be weaker, a `tolerance`).
/// An existing `proof.lean` is the agent's starting point, else one `sorry` per statement.
/// `lean_project` (default: `$REVOLTA_LEAN_PROJECT`) is a Lake project with Mathlib built, whose
/// toolchain compiles both files. The agent is Claude Code's `claude -p` (`claude=`, else
/// `$REVOLTA_CLAUDE`, `PATH`, then `$CLAUDE_CODE_EXECPATH`) on its own login, with no tools but
/// Revolta's, which write `proof.lean` only; the result's `proved` is the final check's verdict,
/// never the agent's.
/// `verbose` prints Revolta's log of the call to `sys.stderr` as it happens (each graph check, each
/// step of the proof), with the time, and a summary of the time, turns, cost and tokens at the end.
#[pyfunction]
#[pyo3(signature = (
    path, config=None, *, spec, output_dir, lean_project=None, kernel=None, dims=None,
    tolerance=None, input_bound=None, equivalence=true, model=revolta_lean::DEFAULT_MODEL, effort="high",
    max_turns=60, claude=None, verbose=false
))]
#[allow(clippy::too_many_arguments)]
pub fn prove_lean(
    py: Python<'_>,
    path: PathBuf,
    config: Option<&ConfigPy>,
    spec: &str,
    output_dir: PathBuf,
    lean_project: Option<PathBuf>,
    kernel: Option<&str>,
    dims: Option<HashMap<String, u64>>,
    tolerance: Option<&str>,
    input_bound: Option<&str>,
    equivalence: bool,
    model: &str,
    effort: &str,
    max_turns: u32,
    claude: Option<PathBuf>,
    verbose: bool,
) -> PyResult<LeanProofPy> {
    let started = Instant::now();
    let _echo = verbose.then(|| StderrEcho::since(started));
    let executable = revolta_lean::find_claude(claude.as_deref()).map_err(other_error_to_py)?;
    let lean_project =
        revolta_lean::lean_project(lean_project.as_deref()).map_err(other_error_to_py)?;
    info!(
        "[revolta] {}: analysis, graph checks, equivalence check, Lean proof",
        path.display()
    );
    let mut lean = LeanRun::new(path, config, spec, kernel, dims, equivalence)?;
    let race_verified = race_verified(&lean.run);
    info!("[analysis] {} kernel analyzed", lean.isa.name());
    if race_verified == Some(true) {
        info!("[graph] verified: every graph check passed");
    }
    if let Some(verdict) = &lean.verdict {
        info!("[equivalence] {verdict} against the spec (exact equality)");
        for line in &lean.evidence {
            info!("[equivalence]   {line}");
        }
    }

    let prover = LeanProver {
        directory: output_dir,
        project: Some(lean_project),
        agent: ClaudeCode {
            executable,
            model: model.to_string(),
            effort: effort.to_string(),
            max_turns,
        },
        server: ToolServer {
            program: py.import("sys")?.getattr("executable")?.extract()?,
            args: vec!["-c".to_string(), SERVE_TOOLS.to_string()],
        },
    };
    let LeanSolution::Stated(challenge) = lean.solve(py, tolerance, input_bound, None)? else {
        unreachable!("the Lean solver proves nothing without a prover")
    };
    // The run, a GEMM's millions of nodes, is not needed while the agent works.
    let (isa, verdict, evidence) = (
        lean.isa,
        lean.verdict.take(),
        std::mem::take(&mut lean.evidence),
    );
    drop(lean);
    let claim = revolta_pipeline::claim(tolerance).map_err(RevoltaError::new_err)?;
    let LeanSolution::Attempted { proof, .. } = py
        .detach(|| revolta_pipeline::prove_challenge(challenge, &claim, &prover))
        .map_err(|e| other_error_to_py(format!("Lean proof failed: {e}")))?
    else {
        unreachable!("a prover attempts what it is given")
    };
    let elapsed = started.elapsed();
    let preparation = elapsed.saturating_sub(proof.duration + proof.final_check);
    let checking = proof.agent.checking();
    for line in summary(&proof, elapsed) {
        info!("{line}");
    }
    Ok(LeanProofPy {
        proved: proof.check.proved,
        statements: proof.check.statements,
        proved_statements: proof.check.proved_statements,
        challenge: proof.challenge,
        proof: proof.proof,
        report: proof.check.report,
        summary: proof.agent.summary,
        turns: proof.agent.turns,
        duration_seconds: proof.duration.as_secs_f64(),
        preparation_seconds: preparation.as_secs_f64(),
        check_seconds: proof
            .agent
            .checks
            .iter()
            .map(|span| (span.end - span.start).as_secs_f64())
            .collect(),
        checking_seconds: checking.as_secs_f64(),
        final_check_seconds: proof.final_check.as_secs_f64(),
        cost_usd: proof.agent.cost_usd,
        usage: usage_dict(proof.agent.usage),
        transcript: proof.transcript,
        isa: isa.name().to_string(),
        race_verified,
        equivalence: verdict,
        equivalence_evidence: evidence,
    })
}

/// Check `directory`'s `proof.lean` against its `challenge.lean`, as `prove_lean` does.
#[pyfunction]
#[pyo3(signature = (directory, lean_project=None))]
pub fn check_lean_proof(
    py: Python<'_>,
    directory: PathBuf,
    lean_project: Option<PathBuf>,
) -> PyResult<LeanCheckPy> {
    py.detach(|| revolta_lean::check_lean_proof(&directory, lean_project.as_deref()))
        .map(LeanCheckPy::from)
        .map_err(other_error_to_py)
}

/// Serve the proving tools on standard input and output for `prove_lean`'s Claude Code agent.
#[pyfunction(name = "_serve_lean_tools")]
pub fn serve_lean_tools(py: Python<'_>, config: PathBuf) -> PyResult<()> {
    py.detach(|| revolta_lean::serve_stdio(&config))
        .map_err(other_error_to_py)
}
