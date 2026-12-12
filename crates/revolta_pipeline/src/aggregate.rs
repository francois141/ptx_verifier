//! Aggregation: the only place the two branches' results meet.

use revolta_graph::GraphConclusion;

use crate::types::{Decision, EquivalenceVerdict, KernelEvidence, Verdict};

pub fn decide(equivalence: &EquivalenceVerdict, kernels: &[KernelEvidence]) -> Decision {
    let mut established = Vec::new();
    let mut rejected = Vec::new();
    let mut missing = Vec::new();

    let described = format!("equivalence: {equivalence}");

    match equivalence {
        EquivalenceVerdict::Equivalent { .. } => established.push(described),
        EquivalenceVerdict::Refuted { .. } | EquivalenceVerdict::IndexSetMismatch { .. } => {
            rejected.push(described)
        }
        EquivalenceVerdict::Unproven { .. } | EquivalenceVerdict::Failed { .. } => {
            missing.push(described)
        }
    }

    for kernel in kernels {
        let label = kernel.label;

        match kernel.report.conclusion() {
            GraphConclusion::Verified => {
                established.push(format!("{label}: every graph check passed"))
            }
            GraphConclusion::Rejected { failed, deadlock } => {
                rejected.extend(deadlock.iter().map(|stuck| format!("{label}: {stuck}")));
                rejected.extend(failed.iter().map(|check| format!("{label}: {check}")));
            }
            GraphConclusion::Unknown { reasons } => {
                missing.extend(reasons.iter().map(|reason| format!("{label}: {reason}")));
            }
        }
    }

    let (verdict, evidence) = if !rejected.is_empty() {
        (Verdict::Reject, rejected)
    } else if !missing.is_empty() {
        (Verdict::Unknown, missing)
    } else {
        (Verdict::Accept, established)
    };

    Decision { verdict, evidence }
}
