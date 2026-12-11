//! Graph checks over an [`EventGraph`](crate::EventGraph), in four stages. Checks never run symbolic
//! analysis or equivalence checking, and have no per-ISA code: they read the graph's
//! synchronization and the rules its producer declared (`framework.md`, `checks.md`).
//!
//! | # | Stage                 | Order     | Module                              |
//! |---|-----------------------|-----------|-------------------------------------|
//! | 1 | generation separation | execution | [`synchronization::separation`]     |
//! | 2 | prefix completion     | execution | [`synchronization::prefix`]         |
//! | 3 | data races            | memory    | [`races::conflict`]                 |
//! | 4 | declared rules        | memory    | [`races::rules`]                    |
//!
//! Both orders are extracted by [`synchronization::order`]; [`suite`] runs the stages, and a
//! kernel's conclusion is theirs alone.

mod races;
mod result;
mod suite;
mod synchronization;

pub use races::conflict::{ByteLocation, ConflictKind, Location};
pub use races::rules::RuleViolation;
pub use result::{Property, PropertyResult, Unresolved, Verdict};
pub use suite::{Deadlock, Finding, GraphConclusion, GraphReport, PropertySummary, check_graph};
pub use synchronization::prefix::PrefixViolation;
pub use synchronization::separation::Unseparated;
