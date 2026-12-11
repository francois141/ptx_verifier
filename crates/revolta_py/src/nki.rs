//! `revolta.trace_nki`: an NKI kernel traced under CPython for one call, then lowered and run in
//! program order. A run is checked against a spec or another run by the canonical solver, and
//! its event graph under a chosen ordering policy; what fails is returned, not raised, past the
//! trace and lowering stages.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use pyo3::prelude::*;

use revolta_equivalence::EquivCheckOptions;
use revolta_expr::{FullOutputs, SymbolicOutputs};
use revolta_graph::ExecContext;
use revolta_graph_check::{GraphConclusion, check_graph};
use revolta_pipeline::{EquivalenceVerdict, check_equivalence};
use revolta_trainium_analysis::frontend::ast::Kernel;
use revolta_trainium_analysis::frontend::parse::{Constant, KernelCall, TileSizes};
use revolta_trainium_analysis::frontend::trace::Tracer;
use revolta_trainium_analysis::{
    EvalError, Execution, LoweredKernel, OrderingPolicy, PlacedTiles, WriteAfterWrite, evaluate,
    evaluate_sharing_aliases, lower_kernel, record_graph,
};

use crate::error::{RevoltaError, other_error_to_py};

/// A non-tensor argument as Python gives it: `bool` before `int`, since a `bool` is an `int`.
#[derive(FromPyObject)]
pub enum ConstantPy {
    Bool(bool),
    Int(i64),
    Ints(Vec<i64>),
}

/// A kernel traced for one call.
#[pyclass(name = "NkiKernel", frozen)]
pub struct NkiKernelPy {
    kernel: Kernel,
}

#[pymethods]
impl NkiKernelPy {
    /// The number of statements the trace recorded.
    #[getter]
    fn statements(&self) -> usize {
        self.kernel.body.len()
    }

    /// The kernel lowered to Revolta's IR; raises `RevoltaError` if lowering rejects it.
    fn lower(&self) -> PyResult<NkiLoweredPy> {
        let lowered = lower_kernel(&self.kernel).map_err(other_error_to_py)?;
        Ok(NkiLoweredPy {
            lowered: Arc::new(lowered),
        })
    }
}

#[pyclass(name = "NkiLowered", frozen)]
pub struct NkiLoweredPy {
    lowered: Arc<LoweredKernel>,
}

#[pymethods]
impl NkiLoweredPy {
    /// Run the kernel in program order. With `share_aliases`, an element read through a placed
    /// tile over exactly the bytes another tile wrote gives the value written, instead of the
    /// run failing with `ClobberedRead`.
    #[pyo3(signature = (share_aliases=false))]
    fn run(&self, share_aliases: bool) -> NkiRunPy {
        let outputs = if share_aliases {
            evaluate_sharing_aliases(&self.lowered)
        } else {
            evaluate(&self.lowered)
        };
        NkiRunPy {
            lowered: Arc::clone(&self.lowered),
            outputs,
        }
    }
}

/// One program-order run: its outputs, or the error that stopped it.
#[pyclass(name = "NkiRun", frozen)]
pub struct NkiRunPy {
    lowered: Arc<LoweredKernel>,
    outputs: Result<FullOutputs, EvalError>,
}

#[pymethods]
impl NkiRunPy {
    /// The name of the error that stopped the run (`"ClobberedRead"`, `"UninitializedRead"`,
    /// ...), or `None` if it completed.
    #[getter]
    fn error_kind(&self) -> Option<String> {
        self.outputs.as_ref().err().map(|e| {
            let debug = format!("{e:?}");
            let end = debug
                .find(|c: char| !c.is_alphanumeric() && c != '_')
                .unwrap_or(debug.len());
            debug[..end].to_string()
        })
    }

    /// The error that stopped the run, or `None` if it completed.
    #[getter]
    fn error(&self) -> Option<String> {
        self.outputs.as_ref().err().map(ToString::to_string)
    }

    /// The indices of `array` the run wrote, ascending.
    fn written(&self, array: &str) -> PyResult<Vec<u64>> {
        let outputs = self.completed()?;
        Ok(outputs
            .outputs
            .iter()
            .filter(|(name, _)| name == array)
            .flat_map(|(_, elements)| elements.iter().map(|&(index, _)| index))
            .collect())
    }

    /// The run's `array` against spec `spec` at `dims`, with the index arrays `indices`.
    #[pyo3(signature = (spec, dims, array, indices=None))]
    fn check_spec(
        &self,
        spec: &str,
        dims: HashMap<String, u64>,
        array: &str,
        indices: Option<HashMap<String, Vec<i64>>>,
    ) -> PyResult<EquivalencePy> {
        let expected = revolta_spec::extract_expressions_from_spec_with_indices(
            spec,
            &dims,
            &indices.unwrap_or_default(),
        )
        .map_err(other_error_to_py)?;
        self.check_against(&lower(&expected)?, array)
    }

    /// The run's `array` against `reference`'s.
    fn check_run(&self, reference: &NkiRunPy, array: &str) -> PyResult<EquivalencePy> {
        self.check_against(&lower(reference.completed()?)?, array)
    }

    /// The run's event graph under the ordering policy: `OrderingPolicy::BASELINE`, with write
    /// after write ordered if `write_after_write`, and placed tiles' hazards tracked per tensor
    /// instead of by address if `placed_tiles_by_tensor`.
    #[pyo3(signature = (write_after_write=false, placed_tiles_by_tensor=false))]
    fn graph(&self, write_after_write: bool, placed_tiles_by_tensor: bool) -> NkiGraphPy {
        let policy = OrderingPolicy {
            write_after_write: if write_after_write {
                WriteAfterWrite::Ordered
            } else {
                WriteAfterWrite::Unordered
            },
            placed_tiles: if placed_tiles_by_tensor {
                PlacedTiles::ByTensor
            } else {
                PlacedTiles::ByAddress
            },
            ..OrderingPolicy::BASELINE
        };
        let graph = record_graph(&self.lowered, policy, &Execution::of(&self.outputs));
        let report = check_graph(&graph);
        let instruction = |event| match graph.event(event).ctx {
            ExecContext::Thread(thread) => Some(thread.0),
            _ => None,
        };
        let conflicts = report
            .conflicts
            .violations()
            .iter()
            .filter_map(|race| {
                let kind = format!("{:?}", race.kind);
                Some((instruction(race.earlier)?, instruction(race.later)?, kind))
            })
            .collect();
        let (conclusion, failed, deadlock) = match report.conclusion() {
            GraphConclusion::Verified => ("verified", vec![], false),
            GraphConclusion::Rejected { failed, deadlock } => (
                "rejected",
                failed
                    .iter()
                    .map(|s| s.property.name().to_string())
                    .collect(),
                deadlock.is_some(),
            ),
            GraphConclusion::Unknown { .. } => ("unknown", vec![], false),
        };
        NkiGraphPy {
            conclusion: conclusion.to_string(),
            failed,
            deadlock,
            conflicts,
        }
    }
}

impl NkiRunPy {
    fn completed(&self) -> PyResult<&FullOutputs> {
        self.outputs
            .as_ref()
            .map_err(|e| RevoltaError::new_err(format!("the run did not complete: {e}")))
    }

    fn check_against(&self, expected: &SymbolicOutputs, array: &str) -> PyResult<EquivalencePy> {
        let run = lower(self.completed()?)?;
        let options = EquivCheckOptions::default();
        let (verdict, _) = check_equivalence(expected, &run, &[array.to_string()], &options);
        Ok(EquivalencePy::of(verdict))
    }
}

fn lower(outputs: &FullOutputs) -> PyResult<SymbolicOutputs> {
    outputs.lower().map_err(other_error_to_py)
}

/// The verdict of the graph checks on a run's event graph.
#[pyclass(name = "NkiGraph", frozen, get_all)]
pub struct NkiGraphPy {
    /// `"verified"`, `"rejected"` or `"unknown"`.
    conclusion: String,
    /// The names of the checks that failed.
    failed: Vec<String>,
    /// Whether the trace deadlocked.
    deadlock: bool,
    /// Each conflicting pair as `(earlier instruction, later instruction, kind)`, the kind
    /// `"WriteRead"`, `"WriteWrite"` or `"ReadWrite"`.
    conflicts: Vec<(u32, u32, String)>,
}

/// The canonical solver's verdict on one output array.
#[pyclass(name = "Equivalence", frozen, get_all)]
pub struct EquivalencePy {
    /// `"equivalent"`, `"refuted"`, `"unproven"`, `"failed"` or `"index_set_mismatch"`.
    verdict: String,
    /// Elements proved equal and elements compared (`"equivalent"` only).
    checked: u64,
    total: u64,
    /// The refuted or unproven indices, or the expected indices the run never wrote.
    elements: Vec<u64>,
    /// Why the check failed, or the indices written outside the expected set.
    reason: String,
}

impl EquivalencePy {
    fn of(verdict: EquivalenceVerdict) -> Self {
        let indices = |elements: Vec<(String, u64)>| elements.into_iter().map(|(_, i)| i).collect();
        let (name, checked, total, elements, reason) = match verdict {
            EquivalenceVerdict::Equivalent { checked, total } => {
                ("equivalent", checked, total, vec![], String::new())
            }
            EquivalenceVerdict::Refuted { elements } => {
                ("refuted", 0, 0, indices(elements), String::new())
            }
            EquivalenceVerdict::Unproven { elements } => {
                ("unproven", 0, 0, indices(elements), String::new())
            }
            EquivalenceVerdict::Failed { reason } => ("failed", 0, 0, vec![], reason),
            EquivalenceVerdict::IndexSetMismatch {
                unwritten,
                unexpected,
                ..
            } => (
                "index_set_mismatch",
                0,
                0,
                unwritten,
                format!("written outside the expected set: {unexpected:?}"),
            ),
        };
        Self {
            verdict: name.to_string(),
            checked,
            total,
            elements,
            reason,
        }
    }
}

/// Trace kernel `kernel` of `path` under CPython for one call: each tensor parameter's
/// `shapes`, `dtypes` by `nki.language` name, the `constants` of the other parameters (an
/// `int`, a `bool` or a list of `int`s), tensors whose elements the call fixes (`contents`,
/// row-major), `tile_sizes` over the hardware's (`pmax`, `gemm_stationary_fmax`,
/// `gemm_moving_fmax`, `sbuf_fmax_bytes`), and directories `modules` the kernel imports from.
/// `python` (default this interpreter) must import numpy. Raises `RevoltaError` if tracing fails.
#[pyfunction]
#[pyo3(signature = (
    path, kernel="kernel", shapes=None, dtypes=None, constants=None, contents=None,
    tile_sizes=None, modules=None, python=None
))]
#[allow(clippy::too_many_arguments)]
pub fn trace_nki(
    py: Python<'_>,
    path: PathBuf,
    kernel: &str,
    shapes: Option<HashMap<String, Vec<u64>>>,
    dtypes: Option<HashMap<String, String>>,
    constants: Option<HashMap<String, ConstantPy>>,
    contents: Option<HashMap<String, Vec<u64>>>,
    tile_sizes: Option<HashMap<String, u64>>,
    modules: Option<Vec<PathBuf>>,
    python: Option<PathBuf>,
) -> PyResult<NkiKernelPy> {
    let python = match python {
        Some(python) => python,
        None => py.import("sys")?.getattr("executable")?.extract()?,
    };
    let (shapes, dtypes, constants, contents) = (
        shapes.unwrap_or_default(),
        dtypes.unwrap_or_default(),
        constants.unwrap_or_default(),
        contents.unwrap_or_default(),
    );
    let shapes: Vec<(&str, &[u64])> = shapes.iter().map(|(k, v)| (k.as_str(), &v[..])).collect();
    let dtypes: Vec<(&str, &str)> = dtypes
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let contents: Vec<(&str, &[u64])> =
        contents.iter().map(|(k, v)| (k.as_str(), &v[..])).collect();
    let constants: Vec<(&str, Constant)> = constants
        .iter()
        .map(|(name, value)| {
            let value = match value {
                ConstantPy::Bool(b) => Constant::Bool(*b),
                ConstantPy::Int(i) => Constant::Int(*i),
                ConstantPy::Ints(v) => Constant::Ints(v),
            };
            (name.as_str(), value)
        })
        .collect();
    let call = KernelCall {
        dtypes: &dtypes,
        constants: &constants,
        contents: &contents,
        tile_sizes: tile_sizes_of(tile_sizes.unwrap_or_default())?,
        ..KernelCall::new(&shapes)
    };
    let modules = modules.unwrap_or_default();
    let kernel = py
        .detach(|| Tracer::new(python).trace(&path, &modules, kernel, &call))
        .map_err(other_error_to_py)?;
    Ok(NkiKernelPy { kernel })
}

fn tile_sizes_of(given: HashMap<String, u64>) -> PyResult<TileSizes> {
    let mut sizes = TileSizes::HARDWARE;
    for (name, value) in given {
        let field = match name.as_str() {
            "pmax" => &mut sizes.pmax,
            "gemm_stationary_fmax" => &mut sizes.gemm_stationary_fmax,
            "gemm_moving_fmax" => &mut sizes.gemm_moving_fmax,
            "sbuf_fmax_bytes" => &mut sizes.sbuf_fmax_bytes,
            other => return Err(RevoltaError::new_err(format!("unknown tile size `{other}`"))),
        };
        *field = value;
    }
    Ok(sizes)
}
