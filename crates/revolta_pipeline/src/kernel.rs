//! One kernel through the analysis stage and the graph branch.

use std::time::Duration;

use revolta_common::logging::info;
use revolta_common::timing::timed;
use revolta_graph::{EventGraph, GraphReport, check_graph};
use revolta_ptx_analysis::frontend::ast::Module;
use revolta_ptx_analysis::{AnalysisConfig, AnalysisError, AnalysisResult, analyze};

use crate::types::KernelVerification;

pub fn verify_kernel(
    module: &Module,
    kernel: Option<&str>,
    config: AnalysisConfig,
) -> Result<KernelVerification, AnalysisError> {
    let (analysis, execute_time) = analyze_timed(module, kernel, config)?;
    let (graph, graph_time) = check_extracted(&analysis.graph, execute_time);

    Ok(KernelVerification {
        analysis,
        graph,
        execute_time,
        graph_time,
    })
}

/// The analysis stage and its wall time, `FrontendTimes::execute`.
pub(crate) fn analyze_timed(
    module: &Module,
    kernel: Option<&str>,
    config: AnalysisConfig,
) -> Result<(AnalysisResult, Duration), AnalysisError> {
    info!(
        "[analysis] kernel '{}': computing the candidate execution and extracting its event graph",
        kernel.unwrap_or("(first entry)")
    );

    let (analysis, execute_time) = timed(|| analyze(module, kernel, config));

    Ok((analysis?, execute_time))
}

pub(crate) fn check_extracted(
    graph: &EventGraph,
    execute_time: Duration,
) -> (GraphReport, Duration) {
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
