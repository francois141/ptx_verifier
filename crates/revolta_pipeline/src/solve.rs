//! A kernel's outputs against a spec, by the caller's solver. Both solvers first require the
//! kernel to write exactly the spec's elements; the canonical decision procedure then decides
//! each element, while the Lean solver states each one, and proves them if given a prover.

use std::collections::HashMap;

use revolta_common::logging::info;
use revolta_common::timing::timed;
use revolta_equivalence::check::{EquivCheckOptions, EquivCheckReport};
use revolta_expr::SymbolicOutputs;
use revolta_expr::lower::Lowering;
use revolta_lean::{Claim, Domain, to_lean};
use revolta_spec::{ParsedSpec, SpecError};
use rug::Rational;

use crate::equivalence::check_equivalence;
use crate::types::{
    EquivalenceVerdict, InvalidSpec, LeanChallenge, LeanProver, LeanSolution, Solution, SolveError,
    Solver, Spec, SpecCheckTimes,
};

/// The namespace of the Lean module the Lean solver writes, unless the caller names one.
pub const DEFAULT_LEAN_NAMESPACE: &str = "RevoltaChallenge";

/// `Domain::InputsWithin` the rational `bound` (`88`), or `Domain::AllReals` without one.
pub fn domain(bound: Option<&str>) -> Result<Domain, String> {
    match bound {
        None => Ok(Domain::AllReals),
        Some(text) => text
            .parse::<Rational>()
            .map(Domain::InputsWithin)
            .map_err(|_| format!("input bound `{text}` is not a rational such as 88")),
    }
}

/// `Claim::Within` the rational `tolerance` (`1/1000`), or `Claim::Equal` without one.
pub fn claim(tolerance: Option<&str>) -> Result<Claim, String> {
    match tolerance {
        None => Ok(Claim::Equal),
        Some(text) => text
            .parse::<Rational>()
            .map(Claim::Within)
            .map_err(|_| format!("tolerance `{text}` is not a rational such as 1/1000")),
    }
}

impl Spec {
    pub fn new(parsed: &ParsedSpec, dims: &HashMap<String, u64>) -> Result<Self, InvalidSpec> {
        let (env, outputs) =
            revolta_spec::instantiate(parsed, dims).map_err(InvalidSpec::Instantiate)?;

        let mut arrays: Vec<String> = Vec::new();
        for output in &parsed.outputs {
            if !arrays.contains(&output.array) {
                arrays.push(output.array.clone());
            }
        }

        if arrays.is_empty() {
            return Err(InvalidSpec::NoOutputs);
        }

        Ok(Self {
            env,
            outputs,
            arrays,
        })
    }

    /// The arrays the spec defines, in declaration order: the arrays a kernel is checked on.
    pub fn arrays(&self) -> &[String] {
        &self.arrays
    }

    /// The first array `kernel` does not write exactly the spec's indices of: each spec
    /// output defines every flat index of its shape but its `unwritten` elements.
    fn index_set_mismatch(
        &self,
        kernel: &SymbolicOutputs,
    ) -> Result<Option<EquivalenceVerdict>, SpecError> {
        let footprint = revolta_spec::footprint(&self.outputs, &self.env)?;

        let mismatch_of = |name: &String| {
            let mut expected: Vec<u64> = footprint
                .iter()
                .filter(|(array, _)| array == name)
                .flat_map(|(_, indices)| indices.iter().copied())
                .collect();

            expected.sort_unstable();
            expected.dedup();

            let written: Vec<u64> = kernel
                .outputs
                .iter()
                .find(|(array, _)| array == name)
                .map_or_else(Vec::new, |(_, elements)| {
                    elements.iter().map(|&(index, _)| index).collect()
                });

            let unwritten = absent_from(&expected, &written);
            let unexpected = absent_from(&written, &expected);
            let same_indices = unwritten.is_empty() && unexpected.is_empty();

            (!same_indices).then(|| EquivalenceVerdict::IndexSetMismatch {
                array: name.clone(),
                unwritten,
                unexpected,
            })
        };

        Ok(self.arrays.iter().find_map(mismatch_of))
    }
}

/// The `indices` that `sorted`, in ascending order, does not hold.
fn absent_from(indices: &[u64], sorted: &[u64]) -> Vec<u64> {
    indices
        .iter()
        .copied()
        .filter(|index| sorted.binary_search(index).is_err())
        .collect()
}

/// The canonical solver's verdict on `kernel` against `spec`, with its report when it ran.
/// `options.sample` also caps the spec's unfolding (a Sum-heavy spec over a big footprint is
/// impractical to unroll), so `kernel` is compared on that prefix of each array, then restored.
pub fn check_against_spec(
    kernel: &mut SymbolicOutputs,
    spec: &Spec,
    options: &EquivCheckOptions,
) -> Result<(EquivalenceVerdict, Option<EquivCheckReport>), SpecError> {
    let (verdict, report, _) = check_against_spec_timed(kernel, spec, options)?;

    Ok((verdict, report))
}

/// [`check_against_spec`], with the times of its stages before the decision procedure.
fn check_against_spec_timed(
    kernel: &mut SymbolicOutputs,
    spec: &Spec,
    options: &EquivCheckOptions,
) -> Result<(EquivalenceVerdict, Option<EquivCheckReport>, SpecCheckTimes), SpecError> {
    // Before sampling truncates either side, so a sampled prefix cannot hide an unwritten element.
    if let Some(mismatch) = spec.index_set_mismatch(kernel)? {
        return Ok((mismatch, None, SpecCheckTimes::default()));
    }

    let untruncated: u64 = kernel
        .outputs
        .iter()
        .filter(|(name, _)| spec.arrays.contains(name))
        .map(|(_, elements)| elements.len() as u64)
        .sum();

    let (baseline, unfold) = timed(|| -> Result<SymbolicOutputs, SpecError> {
        Ok(revolta_spec::unfold(&spec.outputs, &spec.env, options.sample)?.lower()?)
    });
    let baseline = baseline?;

    let written = (options.sample > 0).then(|| {
        let written = kernel.outputs.clone();

        for (name, elements) in &mut kernel.outputs {
            if spec.arrays.contains(name) {
                elements.truncate(options.sample as usize);
            }
        }

        written
    });

    let (mut verdict, mut report, rewrite) =
        check_equivalence(kernel, &baseline, &spec.arrays, options);

    if let Some(written) = written {
        kernel.outputs = written;
    }

    if let Some(report) = &mut report {
        report.elements_total = untruncated;
    }

    if let EquivalenceVerdict::Equivalent { checked, total } = &mut verdict {
        *total = (*total).max(untruncated);
        *checked = (*checked).min(*total);
    }

    Ok((verdict, report, SpecCheckTimes { unfold, rewrite }))
}

/// Lean statements of `claim` comparing every element of `kernel` with `spec`'s.
pub fn state_against_spec(
    kernel: &SymbolicOutputs,
    spec: &Spec,
    claim: &Claim,
    domain: &Domain,
    namespace: &str,
) -> Result<LeanSolution, SpecError> {
    if let Some(mismatch) = spec.index_set_mismatch(kernel)? {
        return Ok(LeanSolution::Stopped(mismatch));
    }

    let baseline = revolta_spec::unfold(&spec.outputs, &spec.env, 0)?.lower_as(Lowering::Exact)?;
    let stated = to_lean(kernel, &baseline, &spec.arrays, claim, domain, namespace);

    Ok(match stated {
        Ok(module) => LeanSolution::Stated(LeanChallenge {
            module: module.text,
            statements: module.statements,
        }),
        Err(e) => LeanSolution::Stopped(EquivalenceVerdict::Failed {
            reason: format!("no Lean statements: {e}"),
        }),
    })
}

impl Solution {
    /// The equivalence branch's verdict as `decide` weighs it: Lean statements leave
    /// equivalence undecided until a prover discharges them.
    pub fn verdict(&self) -> EquivalenceVerdict {
        match self {
            Solution::Canonical { verdict, .. } => verdict.clone(),
            Solution::Lean(LeanSolution::Stated(challenge)) => EquivalenceVerdict::Failed {
                reason: format!(
                    "left to Lean: {} statement(s) to prove",
                    challenge.statements
                ),
            },
            Solution::Lean(LeanSolution::Attempted { proof, .. }) => EquivalenceVerdict::Failed {
                reason: format!(
                    "left to Lean: {} of {} statement(s) proved, a proof decide does not weigh",
                    proof.check.proved_statements, proof.check.statements
                ),
            },
            Solution::Lean(LeanSolution::Stopped(verdict)) => verdict.clone(),
        }
    }
}

/// `outputs`, or why the kernel has none, against `spec` by `solver`.
pub(crate) fn solve(
    outputs: Result<&mut SymbolicOutputs, &str>,
    spec: &Spec,
    solver: &Solver,
) -> Result<Solution, SolveError> {
    let kernel = match outputs {
        Ok(kernel) => kernel,
        Err(why) => {
            let verdict = EquivalenceVerdict::Failed {
                reason: format!("kernel: {why}"),
            };

            return Ok(match solver {
                Solver::Canonical(_) => Solution::Canonical {
                    verdict,
                    report: None,
                    times: SpecCheckTimes::default(),
                },
                Solver::Lean { .. } => Solution::Lean(LeanSolution::Stopped(verdict)),
            });
        }
    };

    match solver {
        Solver::Canonical(options) => {
            let (verdict, report, times) =
                check_against_spec_timed(kernel, spec, options).map_err(SolveError::Spec)?;

            Ok(Solution::Canonical {
                verdict,
                report,
                times,
            })
        }
        Solver::Lean {
            claim,
            domain,
            namespace,
            prover,
        } => {
            let stated = state_against_spec(kernel, spec, claim, domain, namespace)
                .map_err(SolveError::Spec)?;

            match (stated, prover) {
                (LeanSolution::Stated(challenge), Some(prover)) => {
                    prove(challenge, claim, prover).map(Solution::Lean)
                }
                (stated, _) => Ok(Solution::Lean(stated)),
            }
        }
    }
}

/// `prover`'s attempt at `challenge`, a module stating `claim` of each output.
pub fn prove(
    challenge: LeanChallenge,
    claim: &Claim,
    prover: &LeanProver,
) -> Result<LeanSolution, SolveError> {
    let claimed = match claim {
        Claim::Equal => "equal to".to_string(),
        Claim::Within(tolerance) => format!("within {tolerance} of"),
    };

    info!(
        "[lean] challenge generated: {} proof obligations, each output {claimed} the spec",
        challenge.statements
    );

    // `prove` logs each step itself.
    let proof = revolta_lean::prove(
        &challenge.module,
        &prover.directory,
        prover.project.as_deref(),
        &prover.agent,
        &prover.server,
        &|_| {},
    )
    .map_err(SolveError::Prover)?;

    Ok(LeanSolution::Attempted {
        challenge,
        proof: Box::new(proof),
    })
}
