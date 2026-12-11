//! Bounded grid execution with independent CTA state and one append-only expression arena.

use std::collections::BTreeMap;
use std::fmt;

use revolta_expr::FullOutputs;
use revolta_expr::symbolic_full::{ExprArena, ExprId};
use revolta_graph::EventGraph;

use crate::analysis::{find_kernel, module_vars, provenance};
use crate::eval::{Interpreter, RunArtifacts};
use crate::frontend::ast::Module;
use crate::lower::lower_function;
use crate::{AnalysisConfig, AnalysisError, EvalError, OutputsUnavailable, Stats};

/// Coordinates of one CTA inside a launch grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CtaId(pub (u32, u32, u32));

impl fmt::Display for CtaId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (x, y, z) = self.0;
        write!(f, "CTA ({x}, {y}, {z})")
    }
}

/// Each graph has its own thread and shared-memory namespace.
#[derive(Debug)]
pub struct CtaExecution {
    pub cta: CtaId,
    pub graph: EventGraph,
}

#[derive(Debug)]
pub enum GridOutputsUnavailable {
    Cta {
        cta: CtaId,
        reason: OutputsUnavailable,
    },
    Overlap {
        array: String,
        index: u64,
        first: CtaId,
        second: CtaId,
    },
}

impl fmt::Display for GridOutputsUnavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cta { cta, reason } => write!(f, "{cta}: {reason}"),
            Self::Overlap {
                array,
                index,
                first,
                second,
            } => {
                write!(f, "{first} and {second} both wrote {array}[{index}]")
            }
        }
    }
}

/// Every CTA's execution artifacts, without a race or equivalence verdict.
#[derive(Debug)]
pub struct GridAnalysis {
    symbolic: FullOutputs,
    outputs: Result<(), GridOutputsUnavailable>,
    pub ctas: Vec<CtaExecution>,
    pub stats: Stats,
    pub op_counts: BTreeMap<&'static str, u64>,
}

impl GridAnalysis {
    pub fn symbolic_outputs(&self) -> Result<&FullOutputs, &GridOutputsUnavailable> {
        self.outputs.as_ref().map(|()| &self.symbolic)
    }

    /// The common arena also resolves stored values of aborted CTA graphs.
    pub fn arena(&self) -> &ExprArena {
        &self.symbolic.arena
    }
}

/// Lower once and execute every CTA, x fastest, using fresh memory and synchronization state.
/// `max_ctas` bounds enumeration; `config.max_instructions` is shared by the entire grid.
/// Cross-CTA interactions are artifacts for the pipeline to check, never simulated as ordered.
pub fn analyze_grid(
    module: &Module,
    kernel: Option<&str>,
    config: AnalysisConfig,
    max_ctas: u32,
) -> Result<GridAnalysis, AnalysisError> {
    let invalid = |message: String| AnalysisError::Eval(EvalError::Config { message });
    let (gx, gy, gz) = config.grid_dim;
    let count = u64::from(gx)
        .checked_mul(u64::from(gy))
        .and_then(|n| n.checked_mul(u64::from(gz)))
        .filter(|&n| n > 0 && n <= u64::from(max_ctas));
    if count.is_none() {
        return Err(invalid(format!(
            "grid {:?} must contain between 1 and {max_ctas} CTAs",
            config.grid_dim
        )));
    }
    if config.cta != (0, 0, 0) {
        return Err(invalid(
            "grid analysis requires cta (0, 0, 0); it enumerates the whole grid".into(),
        ));
    }
    let threads = config
        .block_dim
        .0
        .checked_mul(config.block_dim.1)
        .and_then(|n| n.checked_mul(config.block_dim.2));
    if !matches!(threads, Some(1..=1024)) {
        return Err(invalid(
            "grid analysis requires 1 to 1024 threads per CTA".into(),
        ));
    }
    config.validate().map_err(invalid)?;
    let func = find_kernel(module, kernel)?;
    let program = lower_function(func, &module_vars(module))?;
    let mut arena = ExprArena::new();
    let mut outputs = Ok(());
    let mut ctas = Vec::new();
    let mut stats = Stats::default();
    let mut op_counts = BTreeMap::new();
    let mut elements: BTreeMap<String, BTreeMap<u64, (ExprId, CtaId)>> = config
        .arrays
        .iter()
        .filter(|a| a.kind.is_output())
        .map(|a| (a.name.clone(), BTreeMap::new()))
        .collect();

    for z in 0..gz {
        for y in 0..gy {
            for x in 0..gx {
                let cta = CtaId((x, y, z));
                let mut launch = config.clone();
                launch.cta = cta.0;
                launch.max_instructions =
                    config.max_instructions.saturating_sub(stats.instructions);
                let source = provenance(module, func, &launch, &program);
                let mut interp = Interpreter::with_arena(&program, launch, source, arena)?;
                let end = interp.run();
                let run = interp.finish(end);
                let RunArtifacts {
                    arena: next,
                    outputs: written,
                    graph,
                    stats: counts,
                    op_counts: ops,
                } = run;
                arena = next;
                stats.instructions += counts.instructions;
                stats.block_syncs += counts.block_syncs;
                stats.warp_syncs += counts.warp_syncs;
                for (kind, count) in ops {
                    *op_counts.entry(kind).or_default() += count;
                }
                match written {
                    Ok(written) => {
                        for (name, values) in written {
                            let array = elements.get_mut(&name).expect("configured output array");
                            for (index, value) in values {
                                match array.entry(index) {
                                    std::collections::btree_map::Entry::Vacant(entry) => {
                                        entry.insert((value, cta));
                                    }
                                    std::collections::btree_map::Entry::Occupied(entry) => {
                                        if outputs.is_ok() {
                                            outputs = Err(GridOutputsUnavailable::Overlap {
                                                array: name.clone(),
                                                index,
                                                first: entry.get().1,
                                                second: cta,
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Err(reason) if outputs.is_ok() => {
                        outputs = Err(GridOutputsUnavailable::Cta { cta, reason });
                    }
                    Err(_) => {}
                }
                ctas.push(CtaExecution { cta, graph });
            }
        }
    }
    let outputs_by_array = config
        .arrays
        .iter()
        .filter(|a| a.kind.is_output())
        .map(|a| {
            let values = elements.remove(&a.name).expect("configured output array");
            (
                a.name.clone(),
                values
                    .into_iter()
                    .map(|(i, (value, _))| (i, value))
                    .collect(),
            )
        })
        .collect();
    Ok(GridAnalysis {
        symbolic: FullOutputs {
            arena,
            outputs: outputs_by_array,
        },
        outputs,
        ctas,
        stats,
        op_counts,
    })
}
