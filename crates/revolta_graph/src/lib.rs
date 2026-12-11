//! The typed operation/event graph of one candidate execution, which Revolta's analysis records,
//! and the graph checks over it ([`check`]). The analysis runs no check, and the checks read
//! nothing of the analysis but the graph and the `revolta_expr` values it stores.
//!
//! # Contract
//!
//! * **Events** are numbered densely in the order the analysis executed them: an [`EventId`] is
//!   the event's position in the candidate trace. Every edge the graph encodes runs from a
//!   smaller to a larger position, which [`EventGraph::validate`] checks; consumers must not
//!   assume it of a graph that failed validation.
//! * **Threads** are CTA threads, or AMD waves whose lanes issue together
//!   ([`Provenance::unit`]).
//! * **Execution contexts** ([`ExecContext`]): a `Thread` event is part of that thread's program
//!   order of issuance; an `Async` event (an asynchronous operation's memory effect or
//!   completion) is in no thread's program order; a `Generation` event is a synchronization
//!   generation's completion.
//! * **Typed edges**: program order (per-thread event sequence), contribution
//!   (`Contribute`/`Exit`/`AsyncComplete` event -> generation, typed by
//!   [`ContributionKind`]), release (generation -> `Resume`), spawn (`AsyncIssue` -> the op's
//!   effects) and completion (effects -> `AsyncComplete` -> tracking generations). The graph
//!   asserts no happens-before relation: which edge kinds order which effects, and under which
//!   validated prerequisites, is each checker's declared contract.
//! * **Tentative associations**: generation membership of arrivals and waits, the generation an
//!   async completion is tracked by, and read-from (the last write before a read in trace order)
//!   are what the candidate execution produced, not facts proved for all schedules.
//! * **Memory effects** ([`MemAccess`]) carry space, mode, ordering kind, proxy, a canonical
//!   footprint (byte ranges, or Tensor Memory lane x column rectangles) and, for writes, the
//!   stored value as expressions of the analysis's arena. Thread-private local memory is not
//!   recorded.
//! * **Terminal state** ([`Terminal`]) says whether the candidate execution completed, got
//!   stuck (with each blocked thread's wait condition) or was aborted by the analysis; a partial
//!   graph still validates.
//! * **Properties and declarations** ([`Key`], [`Declaration`]): every event has intrinsic
//!   key/value properties, and the producer may annotate more; over them it declares its ISA's
//!   ordering rules, the events the checks leave unchecked, and the pairs its hardware performs
//!   in order. The checks have no per-ISA knowledge beyond these declarations.
//! * **Provenance** ([`Provenance`]) records the launch, target and the model assumptions the
//!   producer executed under.

mod builder;
mod check;
mod dump;
mod graph;
mod ids;
mod model;
mod properties;
mod validate;

pub use builder::{BarrierWait, Effect, GraphBuilder, GroupWait, OrdinaryAccess};
pub use check::{
    ByteLocation, ConflictKind, Deadlock, Finding, GraphConclusion, GraphReport, Location,
    PrefixViolation, Property, PropertyResult, PropertySummary, RuleViolation, Unresolved,
    Unseparated, Verdict, check_graph,
};
pub use graph::EventGraph;
pub use ids::{
    AccessId, AsyncOpId, EventId, GenerationId, ProgramPoint, SyncObjectId, ThreadIx, ValueId,
};
pub use model::*;
pub use properties::{
    Agreement, Condition, Declaration, InOrder, Key, Path, Pattern, Placement, Requirement, Rule,
    Scope, Step, TMEM_LANES, Unchecked, Value,
};
pub use validate::GraphDefect;
