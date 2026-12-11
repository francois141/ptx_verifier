//! The event-graph viewer: a test (or any producer) records each kernel run it performs as a
//! JSON document in a run store ([`write_run`]), and [`write_page`] turns the store into one
//! self-contained HTML page showing every event in its thread, async or
//! synchronization-object lane, the typed edges between them, the graph checks' findings
//! resolved to events, and the PTX source behind each program point.
//!
//! `just viz` records every `revolta_pipeline` test run (`REVOLTA_VIZ_DIR=<dir> cargo test -p
//! revolta_pipeline`) and builds the page (`revolta viz <dir> -o <page>.html`).

mod export;
mod json;
mod page;
mod store;

pub use export::{Outcome, Run};
pub use page::write_page;
pub use store::{RunId, write_run};
