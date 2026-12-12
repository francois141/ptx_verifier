//! `revolta.solve` (`revolta solve`): a kernel file through the interpreter its extension names
//! (`.ptx`, `.s`, `.py`) and, given a spec, its outputs checked by the canonical solver.
//! Verdicts are returned, not raised. Lean extraction uses `revolta.extract_lean`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use pyo3::prelude::*;

use revolta_common::launch::LaunchFile;
use revolta_equivalence::EquivCheckOptions;
use revolta_expr::SymbolicOutputs;
use revolta_expr::symbolic_simplified::rewrite::Rewrites;
use revolta_graph::GraphConclusion;
use revolta_pipeline::{Isa, KernelRun, Solver, Solvers, Spec};

use crate::config::{launch, spec_source};
use crate::error::{RevoltaError, frontend_error_to_py, other_error_to_py, spec_parse_error_to_py};

#[pyclass(name = "SolveResult")]
pub struct SolveResultPy {
    /// The interpreter the file's extension chose: `"NVIDIA PTX"`, `"AMD gfx950"` or
    /// `"AWS Trainium NKI"`.
    #[pyo3(get)]
    pub isa: String,
    /// The run's written outputs, rendered only when `outputs` is read: printing a large
    /// kernel's expression trees can take far longer than solving them.
    written: Option<SymbolicOutputs>,
    /// Whether every graph check passed on a completed trace.
    #[pyo3(get)]
    pub race_verified: bool,
    /// `"ACCEPT"`, `"REJECT"` or `"UNKNOWN"` against the spec; `None` without a spec.
    #[pyo3(get)]
    pub verdict: Option<String>,
    /// What the verdict rests on (ACCEPT), its witnesses (REJECT) or what is missing (UNKNOWN).
    #[pyo3(get)]
    pub evidence: Vec<String>,
}

#[pymethods]
impl SolveResultPy {
    /// `[(array_name, [(index, pretty_printed_expr), ...]), ...]`; empty when the run wrote none.
    #[getter]
    fn outputs(&self) -> Vec<(String, Vec<(u64, String)>)> {
        self.written
            .iter()
            .flat_map(|exprs| {
                exprs.outputs.iter().map(|(name, elems)| {
                    let elems = elems
                        .iter()
                        .map(|(index, expr)| (*index, exprs.arena.display_expr(*expr)))
                        .collect();
                    (name.clone(), elems)
                })
            })
            .collect()
    }

    /// `[(array_name, [index, ...]), ...]`: the written elements without their expressions.
    #[getter]
    fn output_indices(&self) -> Vec<(String, Vec<u64>)> {
        self.written
            .iter()
            .flat_map(|exprs| {
                exprs.outputs.iter().map(|(name, elems)| {
                    (
                        name.clone(),
                        elems.iter().map(|(index, _)| *index).collect(),
                    )
                })
            })
            .collect()
    }
}

/// Run the kernel in `path` (its ISA chosen by extension) under `config`, a launch file's path
/// or a `dict` of its keys (none for an NKI kernel stating its shapes), and, with a `spec` (else
/// the launch file's), check its outputs with the canonical solver. Use `extract_lean` to
/// generate Lean proof obligations. Raises `RevoltaError` when the kernel cannot run at all.
#[pyfunction]
#[pyo3(signature = (
    path, config=None, kernel=None, spec=None, dims=None, sample=0,
    verify_numeric=false, rewrites=true
))]
#[allow(clippy::too_many_arguments)]
pub fn solve(
    py: Python<'_>,
    path: PathBuf,
    config: Option<&Bound<'_, PyAny>>,
    kernel: Option<&str>,
    spec: Option<&str>,
    dims: Option<HashMap<String, u64>>,
    sample: u64,
    verify_numeric: bool,
    rewrites: bool,
) -> PyResult<SolveResultPy> {
    let solver = Solver::Canonical(EquivCheckOptions {
        sample,
        verify_numeric,
        rewrites: if rewrites {
            Rewrites::Activations
        } else {
            Rewrites::Disabled
        },
        ..EquivCheckOptions::default()
    });
    let launch = launch(py, config)?;
    let spec = spec_source(spec, dims, &launch)?
        .map(|(text, dims)| parse_spec(&text, Some(dims)))
        .transpose()?;
    let (isa, mut run) = load_kernel(&path, &launch, kernel, Solvers::Canonical)?;

    if let (Err(why), None) = (&run.outputs, &spec) {
        return Err(RevoltaError::new_err(why.clone()));
    }
    let race_verified = race_verified(&run);

    let (verdict, evidence) = match &spec {
        None => (None, Vec::new()),
        Some(spec) => {
            let solution = run.solve(spec, &solver).map_err(other_error_to_py)?;
            let decision = run.decide(&solution);
            (Some(decision.verdict.to_string()), decision.evidence)
        }
    };

    Ok(SolveResultPy {
        isa: isa.to_string(),
        written: run.outputs.ok(),
        race_verified,
        verdict,
        evidence,
    })
}

pub(crate) fn parse_spec(text: &str, dims: Option<HashMap<String, u64>>) -> PyResult<Spec> {
    let parsed = revolta_spec::parse_spec(text).map_err(|e| spec_parse_error_to_py(text, &e))?;
    Spec::new(&parsed, &dims.unwrap_or_default()).map_err(other_error_to_py)
}

/// The kernel `kernel` of `path`, else the launch file's, run under the launch's ISA config.
pub(crate) fn load_kernel(
    path: &Path,
    launch: &LaunchFile,
    kernel: Option<&str>,
    solvers: Solvers,
) -> PyResult<(Isa, KernelRun)> {
    let isa = Isa::of_path(path).ok_or_else(|| {
        RevoltaError::new_err(format!(
            "{} is not a kernel file Revolta reads (.ptx, .s or .py)",
            path.display()
        ))
    })?;
    let source = std::fs::read_to_string(path)
        .map_err(|e| RevoltaError::new_err(format!("read {}: {e}", path.display())))?;
    let kernel = kernel.or(launch.kernel.as_deref());
    let run = isa
        .analyze(&source, kernel, &launch.config, solvers)
        .map_err(|e| frontend_error_to_py(&source, &e))?;
    Ok((isa, run))
}

pub(crate) fn race_verified(run: &KernelRun) -> bool {
    run.report.conclusion() == GraphConclusion::Verified
}
