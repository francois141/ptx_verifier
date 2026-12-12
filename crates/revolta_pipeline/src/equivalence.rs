//! The equivalence branch: symbolic outputs in, a verdict out. It never sees a graph.

use std::time::{Duration, Instant};

use revolta_common::logging::info;
use revolta_equivalence::check::{
    EquivCheckOptions, EquivCheckReport, EquivOutcome, check_output_equivalence_with,
};
use revolta_equivalence::numeric::verify_verdict;
use revolta_expr::SymbolicOutputs;
use revolta_expr::symbolic_simplified::rewrite::{self, Rewrites};

use crate::types::{Element, EquivalenceVerdict};

pub fn check_equivalence(
    reference: &SymbolicOutputs,
    optimized: &SymbolicOutputs,
    arrays: &[String],
    options: &EquivCheckOptions,
) -> (EquivalenceVerdict, Option<EquivCheckReport>, Duration) {
    info!("[equivalence] checking arrays {}", arrays.join(", "));
    let start = Instant::now();

    let rewritten = |outputs| match options.rewrites {
        Rewrites::Activations => rewrite::rewrite_activations(outputs),
        Rewrites::Disabled => None,
    };

    let reference_rewritten = rewritten(reference);
    let optimized_rewritten = rewritten(optimized);
    let rewrite_time = start.elapsed();

    let reference = reference_rewritten.as_ref().unwrap_or(reference);
    let optimized = optimized_rewritten.as_ref().unwrap_or(optimized);
    let (verdict, report) = decide_outputs(reference, optimized, arrays, options);

    let elapsed = start.elapsed().as_secs_f64();
    info!("[equivalence] {verdict} in {elapsed:.3}s");

    (verdict, report, rewrite_time)
}

fn decide_outputs(
    reference: &SymbolicOutputs,
    optimized: &SymbolicOutputs,
    arrays: &[String],
    options: &EquivCheckOptions,
) -> (EquivalenceVerdict, Option<EquivCheckReport>) {
    let report = match check_output_equivalence_with(reference, optimized, arrays, options) {
        Ok(report) => report,
        Err(e) => {
            let reason = e.to_string();
            return (EquivalenceVerdict::Failed { reason }, None);
        }
    };

    let verdict = match &report.outcome {
        EquivOutcome::Equivalent => EquivalenceVerdict::Equivalent {
            checked: report.elements_checked,
            total: report.elements_total,
        },
        EquivOutcome::NotEquivalent { mismatches } => {
            let claimed: Vec<Element> = mismatches
                .iter()
                .map(|mismatch| (mismatch.array.clone(), mismatch.index))
                .collect();

            let (refuted, unproven) = confirm_differences(reference, optimized, &claimed);

            if refuted.is_empty() {
                EquivalenceVerdict::Unproven { elements: unproven }
            } else {
                EquivalenceVerdict::Refuted { elements: refuted }
            }
        }
    };

    (verdict, Some(report))
}

/// Split elements some backend claimed different into those the numeric oracle separates
/// (refuted) and the rest (unproven).
pub fn confirm_differences(
    reference: &SymbolicOutputs,
    optimized: &SymbolicOutputs,
    elements: &[Element],
) -> (Vec<Element>, Vec<Element>) {
    info!(
        "[equivalence] numeric oracle: confirming {} claimed difference(s)",
        elements.len()
    );

    let separated = |(array, index): &Element| {
        let sides = reference
            .element(array, *index)
            .zip(optimized.element(array, *index));

        sides.is_some_and(|(a, b)| {
            verify_verdict(&reference.arena, a, &optimized.arena, b, false).is_ok()
        })
    };

    elements.iter().cloned().partition(separated)
}
