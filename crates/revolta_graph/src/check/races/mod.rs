//! The race stages: questions of the extracted memory order's transitive closure
//! ([`crate::check::synchronization::order`]). [`conflict`] requires every two overlapping effects
//! of which one writes, unless they commute, to be ordered; [`rules`] enforces the ordering
//! rules the producer declared over its events' properties. Both skip the events the producer
//! declared unchecked ([`declared`]).

pub(crate) mod conflict;
pub(crate) mod declared;
pub(crate) mod rules;
