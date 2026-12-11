use std::collections::BTreeMap;

use pyo3::exceptions::PyRuntimeWarning;
use pyo3::prelude::*;

use revolta_expr::SymbolicOutputs;
use revolta_graph_check::GraphConclusion;
use revolta_pipeline::verify_kernel;
use revolta_ptx_analysis::frontend::ascii::{AsAscii, AsciiChar};
use revolta_ptx_analysis::frontend::ast::Module;
use revolta_ptx_analysis::frontend::parse as ptx_parse;
use revolta_ptx_analysis::{AnalysisConfig, Stats};

use crate::config::ConfigPy;
use crate::error::{RevoltaError, analysis_error_to_py, graph_failure_to_py, parse_error_to_py};

pub(crate) fn parse_module(source: &str) -> PyResult<Module> {
    let ascii_src: &[AsciiChar] = source
        .as_bytes()
        .as_ascii_slice()
        .ok_or_else(|| RevoltaError::new_err("source contains non-ASCII characters"))?;
    let mut parser = ptx_parse::Parser::new(ascii_src);
    parser
        .parse_module()
        .map_err(|e| parse_error_to_py(source, &e))
}

/// Parse PTX source and raise `RevoltaError` on a syntax error.
#[pyfunction]
pub fn parse(source: &str) -> PyResult<()> {
    parse_module(source)?;
    Ok(())
}

#[pyclass(name = "Stats", from_py_object)]
#[derive(Clone)]
pub struct StatsPy {
    #[pyo3(get)]
    pub instructions: u64,
    #[pyo3(get)]
    pub block_syncs: u64,
    #[pyo3(get)]
    pub warp_syncs: u64,
}

/// The result of symbolically executing one kernel: per-output-array written
/// elements (pretty-printed; the arena is not exposed) plus statistics.
#[pyclass(name = "AnalyzeResult")]
pub struct AnalyzeResultPy {
    #[pyo3(get)]
    pub stats: StatsPy,
    /// `[(array_name, [(index, pretty_printed_expr), ...]), ...]`
    #[pyo3(get)]
    pub outputs: Vec<(String, Vec<(u64, String)>)>,
    #[pyo3(get)]
    pub op_counts: BTreeMap<String, u64>,
    /// Whether graph verification is complete: the trace completed and the graph checks
    /// (barrier epochs, mbarrier ordering, memory conflicts, proxy and tensor ordering, resource
    /// lifetime, allocation order and permit, mbarrier release order) all passed. A failed check
    /// or a deadlock raises instead.
    #[pyo3(get)]
    pub race_verified: bool,
    /// Why verification is incomplete; empty when `race_verified`.
    #[pyo3(get)]
    pub unresolved: Vec<String>,
}

/// One kernel that ran to completion with no failed graph check.
pub(crate) struct CheckedKernel {
    pub exprs: SymbolicOutputs,
    pub stats: Stats,
    pub op_counts: BTreeMap<&'static str, u64>,
    /// Why graph verification is incomplete; empty when it is verified.
    pub unresolved: Vec<String>,
}

/// Run the analysis stage and the graph branch. A failed graph check or a deadlock raises (see
/// `graph_failure_to_py`), before an execution that produced no outputs raises `RevoltaError`;
/// incomplete verification emits a `RuntimeWarning`, so a returned result never silently
/// stands for a race-freedom proof.
pub(crate) fn check_kernel(
    py: Python<'_>,
    module: &Module,
    kernel: Option<&str>,
    config: AnalysisConfig,
) -> PyResult<CheckedKernel> {
    let verified = verify_kernel(module, kernel, config).map_err(analysis_error_to_py)?;
    let unresolved = match verified.graph.conclusion() {
        GraphConclusion::Rejected { failed, deadlock } => {
            return Err(graph_failure_to_py(&failed, deadlock.as_ref()));
        }
        GraphConclusion::Verified => Vec::new(),
        GraphConclusion::Unknown { reasons } => {
            let message = format!(
                "graph verification is UNKNOWN, race freedom is not established: {}",
                reasons.join("; ")
            );
            let message = std::ffi::CString::new(message.replace('\0', " "))
                .expect("NUL bytes were replaced");
            PyErr::warn(py, &py.get_type::<PyRuntimeWarning>(), &message, 1)?;
            reasons
        }
    };
    let parts = verified.analysis.into_parts();
    let exprs = parts
        .outputs
        .map_err(|why| RevoltaError::new_err(why.to_string()))?
        .lower()
        .map_err(|why| RevoltaError::new_err(why.to_string()))?;
    Ok(CheckedKernel {
        exprs,
        stats: parts.stats,
        op_counts: parts.op_counts,
        unresolved,
    })
}

/// Symbolically execute `kernel` (or the module's unique entry) under
/// `config`. Raises `DataRaceError` / `DeadlockError` for those findings and
/// `RevoltaError` for any other analysis failure.
#[pyfunction]
#[pyo3(signature = (source, config, kernel=None))]
pub fn analyze(
    py: Python<'_>,
    source: &str,
    config: &ConfigPy,
    kernel: Option<&str>,
) -> PyResult<AnalyzeResultPy> {
    let module = parse_module(source)?;
    let output = check_kernel(py, &module, kernel, config.0.clone())?;

    let outputs = output
        .exprs
        .outputs
        .iter()
        .map(|(name, elems)| {
            let elems = elems
                .iter()
                .map(|(index, expr)| (*index, output.exprs.arena.display_expr(*expr)))
                .collect();
            (name.clone(), elems)
        })
        .collect();

    Ok(AnalyzeResultPy {
        stats: StatsPy {
            instructions: output.stats.instructions,
            block_syncs: output.stats.block_syncs,
            warp_syncs: output.stats.warp_syncs,
        },
        outputs,
        op_counts: output
            .op_counts
            .iter()
            .map(|(k, v)| (k.to_string(), *v))
            .collect(),
        race_verified: output.unresolved.is_empty(),
        unresolved: output.unresolved,
    })
}
