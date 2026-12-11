//! Every CTA's graph, cross-CTA global conflicts, and the whole grid's symbolic outputs.

use std::time::Duration;

use revolta_equivalence::check::EquivCheckOptions;
use revolta_graph::{
    AccessMode, EventId, EventKind, Footprint, GraphReport, MemAccess, Space, check_graph,
};
use revolta_ptx_analysis::frontend::ast::Module;
use revolta_ptx_analysis::{AnalysisConfig, AnalysisError, CtaId, GridAnalysis, analyze_grid};

use crate::stages::timed;
use crate::{
    Decision, GraphBranch, KernelEvidence, Solution, SolveError, Solver, Spec, Verdict, decide,
};

/// An event id is local to its CTA's graph; the CTA identity is part of the witness.
#[derive(Debug, Clone, Copy)]
pub struct GridAccess {
    pub cta: CtaId,
    pub event: EventId,
    pub memory: MemAccess,
}

/// The first unordered cross-CTA global conflict, including the intersecting bytes.
#[derive(Debug, Clone, Copy)]
pub struct GridConflict {
    pub first: GridAccess,
    pub second: GridAccess,
    pub overlap: Footprint,
}

pub struct GridVerification {
    analysis: GridAnalysis,
    reports: Vec<GraphReport>,
    conflict: Option<GridConflict>,
    pub execute_time: Duration,
    pub graph_time: Duration,
}

/// The canonical solver's result and the aggregation over all CTA and grid checks.
#[derive(Debug)]
pub struct GridSolution {
    pub solution: Solution,
    pub decision: Decision,
}

impl GridVerification {
    pub fn analysis(&self) -> &GridAnalysis {
        &self.analysis
    }

    /// Reports in the same order as `analysis().ctas`.
    pub fn graph_reports(&self) -> &[GraphReport] {
        &self.reports
    }

    pub fn conflict(&self) -> Option<&GridConflict> {
        self.conflict.as_ref()
    }

    /// Check the union of written indices against the full spec, then weigh every CTA's graph.
    /// Sampling retains its ordinary meaning and never changes which CTAs or graphs are checked.
    pub fn solve(
        &self,
        spec: &Spec,
        options: &EquivCheckOptions,
    ) -> Result<GridSolution, SolveError> {
        let mut outputs = self
            .analysis
            .symbolic_outputs()
            .map_err(|why| why.to_string())
            .and_then(|full| full.lower().map_err(|why| why.to_string()));
        let solution = crate::solve::solve(
            outputs.as_mut().map_err(|why| why.as_str()),
            spec,
            &Solver::Canonical(options.clone()),
        )?;
        let labels: Vec<_> = self
            .analysis
            .ctas
            .iter()
            .map(|cta| cta.cta.to_string())
            .collect();
        let kernels: Vec<_> = labels
            .iter()
            .zip(&self.reports)
            .map(|(label, report)| KernelEvidence {
                label,
                graph: GraphBranch::Checked(report),
            })
            .collect();
        let mut decision = decide(&solution.verdict(), &kernels);
        if let Some(conflict) = &self.conflict {
            if decision.verdict != Verdict::Reject {
                decision.evidence.clear();
            }
            decision.verdict = Verdict::Reject;
            decision.evidence.push(format!(
                "cross-CTA global conflict: {} {:?} {:?} and {} {:?} {:?}, at {:?}",
                conflict.first.cta,
                conflict.first.memory.attributed,
                conflict.first.memory.mode,
                conflict.second.cta,
                conflict.second.memory.attributed,
                conflict.second.memory.mode,
                conflict.overlap,
            ));
        } else if decision.verdict == Verdict::Accept {
            decision.evidence.push(format!(
                "all {} CTAs checked; no cross-CTA global read/write or write/write overlap",
                self.analysis.ctas.len(),
            ));
        }
        Ok(GridSolution { solution, decision })
    }
}

/// The opt-in, bounded PTX grid path. The single-CTA `verify_kernel` API is unchanged.
/// Each CTA starts from the launch's original global inputs; overlapping global effects with
/// a writer are rejected, regardless of stored-value equality or enumeration order.
pub fn verify_grid(
    module: &Module,
    kernel: Option<&str>,
    config: AnalysisConfig,
    max_ctas: u32,
) -> Result<GridVerification, AnalysisError> {
    let (analysis, execute_time) = timed(|| analyze_grid(module, kernel, config, max_ctas));
    let analysis = analysis?;
    let ((reports, conflict), graph_time) = timed(|| {
        let reports = analysis
            .ctas
            .iter()
            .map(|cta| check_graph(&cta.graph))
            .collect();
        (reports, first_conflict(&analysis))
    });
    Ok(GridVerification {
        analysis,
        reports,
        conflict,
        execute_time,
        graph_time,
    })
}

fn first_conflict(analysis: &GridAnalysis) -> Option<GridConflict> {
    let mut accesses: Vec<_> = analysis
        .ctas
        .iter()
        .flat_map(|cta| {
            cta.graph
                .events()
                .iter()
                .filter_map(move |(event, record)| {
                    let EventKind::Access(id) = record.kind else {
                        return None;
                    };
                    let memory = *cta.graph.access(id);
                    (memory.space == Space::Global).then_some(GridAccess {
                        cta: cta.cta,
                        event,
                        memory,
                    })
                })
        })
        .collect();
    accesses.sort_by_key(|a| match a.memory.footprint {
        Footprint::Bytes { addr, .. } => addr,
        Footprint::Tensor { .. } => unreachable!("global effects are byte-addressed"),
    });
    for (i, first) in accesses.iter().enumerate() {
        let Footprint::Bytes { addr: a, width: aw } = first.memory.footprint else {
            unreachable!()
        };
        let end = u128::from(a) + u128::from(aw);
        for second in &accesses[i + 1..] {
            let Footprint::Bytes { addr: b, width: bw } = second.memory.footprint else {
                unreachable!()
            };
            if u128::from(b) >= end {
                break;
            }
            if first.cta == second.cta
                || (first.memory.mode == AccessMode::Read && second.memory.mode == AccessMode::Read)
            {
                continue;
            }
            let width = (end.min(u128::from(b) + u128::from(bw)) - u128::from(b)) as u32;
            return Some(GridConflict {
                first: *first,
                second: *second,
                overlap: Footprint::Bytes { addr: b, width },
            });
        }
    }
    None
}
