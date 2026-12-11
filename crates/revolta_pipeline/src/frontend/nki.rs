//! AWS Trainium NKI: `revolta_trainium_analysis` lowers the `@nki.jit` kernel and executes it.
//! It is called with the parameter shapes its own `assert param.shape == (...)`s state, so it
//! takes no launch. The graph branch checks the event graph of its instructions under
//! `OrderingPolicy::BASELINE`: read after write and write after read, by address.

use revolta_graph_check::check_graph;
use revolta_ptx_analysis::AnalysisConfig;
use revolta_trainium_analysis::frontend::error::ParseError;
use revolta_trainium_analysis::frontend::parse::{asserted_shapes, parse_kernel};
use revolta_trainium_analysis::{Execution, OrderingPolicy, evaluate, lower_kernel, record_graph};

use super::{Frontend, FrontendError, GraphEvidence, KernelRun, Solvers, only_kernel};
use crate::stages::{FrontendTimes, timed};

pub struct NkiFrontend;

impl Frontend for NkiFrontend {
    /// The default kernel is the source's only `@nki.jit` function.
    fn analyze(
        &self,
        source: &str,
        kernel: Option<&str>,
        launch: AnalysisConfig,
        solvers: Solvers,
    ) -> Result<KernelRun, FrontendError> {
        if !is_empty(&launch) {
            return Err(FrontendError::Launch(
                "NKI kernels take their shapes from their `assert`s: give no launch dims, \
                 arrays, params or globals"
                    .into(),
            ));
        }

        let name = match kernel {
            Some(name) => name.to_string(),
            None => only_kernel(jit_functions(source))?,
        };
        let parse_error = |e: ParseError| FrontendError::Parse {
            title: "NKI parse error".into(),
            message: Some(e.to_string()),
            span: None,
        };
        let (parsed, parse) = timed(|| {
            let shapes = asserted_shapes(source, &name)?;
            let shapes: Vec<(&str, &[u64])> = shapes
                .iter()
                .map(|(param, extents)| (param.as_str(), extents.as_slice()))
                .collect();
            parse_kernel(source, &name, &shapes)
        });
        let parsed = parsed.map_err(parse_error)?;

        let (executed, execute) = timed(|| -> Result<_, FrontendError> {
            let lowered = lower_kernel(&parsed)
                .map_err(|e| FrontendError::Analysis(format!("lowering failed: {e}")))?;
            let outputs = evaluate(&lowered);
            let graph = record_graph(&lowered, OrderingPolicy::BASELINE, &Execution::of(&outputs));
            Ok((outputs, graph))
        });
        let (outputs, graph) = executed?;
        let (report, graph_time) = timed(|| check_graph(&graph));
        Ok(KernelRun::new(
            outputs.map_err(|e| e.to_string()),
            GraphEvidence::Checked {
                graph: Box::new(graph),
                report: Box::new(report),
            },
            FrontendTimes {
                parse,
                execute,
                graph: graph_time,
                lift: Default::default(),
            },
            solvers,
        ))
    }
}

fn is_empty(launch: &AnalysisConfig) -> bool {
    launch.block_dim == (1, 1, 1)
        && launch.grid_dim == (1, 1, 1)
        && launch.arrays.is_empty()
        && launch.params.is_empty()
        && launch.global_values.is_empty()
        && launch.dynamic_shared_bytes == 0
}

/// The functions `source` decorates `@nki.jit` on the line before their `def`.
fn jit_functions(source: &str) -> Vec<String> {
    let lines: Vec<&str> = source.lines().map(str::trim).collect();

    lines
        .windows(2)
        .filter(|pair| pair[0] == "@nki.jit")
        .filter_map(|pair| {
            let (name, _) = pair[1].strip_prefix("def ")?.split_once('(')?;
            Some(name.trim().to_string())
        })
        .collect()
}
