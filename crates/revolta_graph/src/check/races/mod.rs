//! The race stage: a question of the extracted memory order's transitive closure
//! ([`crate::check::synchronization::order`]). [`conflict`] requires every two overlapping
//! effects of which one writes, unless they commute, to be ordered; [`declared`] holds the
//! pairs the producer declared in order.

pub(crate) mod conflict;
pub(crate) mod declared;
