//! PTX kernels end to end, one module per suite, over the kernels in this directory's
//! outcome folders (`success/`, `check_failure/`, `execution_error/`, ...).

#[macro_use]
#[path = "../common/mod.rs"]
mod common;

mod accepted_tests;
mod aggregation_tests;
mod graph_tests;
mod grid_tests;
mod memory_conflict_tests;
mod negative_equivalence_tests;
mod prefix_tests;
mod rejected_tests;
mod rule_tests;
mod separation_tests;
mod soundness_tests;
mod tcgen05_completion_tests;
